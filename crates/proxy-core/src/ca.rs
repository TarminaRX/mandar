use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use http::uri::Authority;
use hudsucker::certificate_authority::CertificateAuthority;
use moka::future::Cache;
use rcgen::{
    string::Ia5String, BasicConstraints, Certificate, CertificateParams, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose, SanType,
};
use rustls::crypto::{ring, CryptoProvider};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::{Duration as TimeDuration, OffsetDateTime};

use crate::error::ProxyError;
use crate::types::CaInfo;

const ROOT_CA_COMMON_NAME: &str = "Mandar Root CA";
const ROOT_CA_CERT_FILE_NAME: &str = "ca.pem";
const ROOT_CA_KEY_FILE_NAME: &str = "ca-key.pem";
const ROOT_CA_VALIDITY_DAYS: i64 = 3650;
const LEAF_CERT_VALIDITY_DAYS: i64 = 365;
const LEAF_CERT_NOT_BEFORE_OFFSET_SECONDS: i64 = 60;
const LEAF_CONFIG_CACHE_CAPACITY: u64 = 1024;
const LEAF_CONFIG_CACHE_TTL_SECONDS: u64 = 3600;
const FALLBACK_LEAF_HOST: &str = "mandar.local";
pub const TRUST_PROBE_HOST: &str = FALLBACK_LEAF_HOST;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaExportFormat {
    Pem,
    Der,
}

#[derive(Clone)]
pub struct CaAuthority {
    inner: Arc<CaAuthorityInner>,
}

struct CaAuthorityInner {
    cert_pem: Vec<u8>,
    cert_der: Vec<u8>,
    info: CaInfo,
    issuer: Issuer<'static, KeyPair>,
    provider: Arc<CryptoProvider>,
    cache: Cache<String, Arc<ServerConfig>>,
    fallback_config: Arc<ServerConfig>,
}

impl CaAuthority {
    pub fn load_or_create(data_dir: &Path) -> Result<Self, ProxyError> {
        ensure_default_crypto_provider();

        std::fs::create_dir_all(data_dir)?;

        let cert_path = data_dir.join(ROOT_CA_CERT_FILE_NAME);
        let key_path = data_dir.join(ROOT_CA_KEY_FILE_NAME);

        let (cert_pem, _key_pem, issuer) = if cert_path.is_file() && key_path.is_file() {
            load_existing_material(&cert_path, &key_path)?
        } else {
            generate_ca_material(data_dir)?
        };

        Self::from_material(cert_pem, issuer)
    }

    pub fn regenerate(data_dir: &Path) -> Result<Self, ProxyError> {
        ensure_default_crypto_provider();

        let (cert_pem, _key_pem, issuer) = generate_ca_material(data_dir)?;
        Self::from_material(cert_pem, issuer)
    }

    pub fn ca_info(&self) -> CaInfo {
        self.inner.info.clone()
    }

    pub fn export_cert(&self, dest: &Path, format: CaExportFormat) -> Result<String, ProxyError> {
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }

        let exported_bytes: &[u8] = match format {
            CaExportFormat::Pem => self.cert_pem_bytes(),
            CaExportFormat::Der => self.cert_der_bytes(),
        };
        std::fs::write(dest, exported_bytes)?;

        dest.to_str()
            .map(str::to_owned)
            .ok_or_else(|| ProxyError::Validation("export path is not valid UTF-8".to_owned()))
    }

    pub fn cert_pem_bytes(&self) -> &[u8] {
        &self.inner.cert_pem
    }

    pub fn cert_der_bytes(&self) -> &[u8] {
        &self.inner.cert_der
    }

    /// Signs a certificate for `TRUST_PROBE_HOST`, so callers can ask the system whether it accepts this CA.
    pub fn issue_trust_probe_pem(&self) -> Result<String, ProxyError> {
        let (certificate, _leaf_key) = sign_leaf_certificate(&self.inner.issuer, TRUST_PROBE_HOST)?;
        Ok(certificate.pem())
    }

    fn from_material(
        cert_pem: String,
        issuer: Issuer<'static, KeyPair>,
    ) -> Result<Self, ProxyError> {
        let parsed_pem = pem::parse(cert_pem.as_bytes()).map_err(|error| {
            ProxyError::Ca(format!("failed to parse CA certificate PEM: {error}"))
        })?;
        let cert_der = parsed_pem.contents().to_vec();
        let info = parse_ca_info(&cert_der)?;

        let provider = Arc::new(ring_crypto_provider());
        let fallback_config = build_leaf_server_config(&issuer, &provider, FALLBACK_LEAF_HOST)?;

        let cache = Cache::builder()
            .max_capacity(LEAF_CONFIG_CACHE_CAPACITY)
            .time_to_live(Duration::from_secs(LEAF_CONFIG_CACHE_TTL_SECONDS))
            .build();

        Ok(Self {
            inner: Arc::new(CaAuthorityInner {
                cert_pem: cert_pem.into_bytes(),
                cert_der,
                info,
                issuer,
                provider,
                cache,
                fallback_config,
            }),
        })
    }
}

impl CertificateAuthority for CaAuthority {
    async fn gen_server_config(&self, authority: &Authority) -> Arc<ServerConfig> {
        let host_key = normalize_authority_host(authority.host());

        if let Some(cached_config) = self.inner.cache.get(&host_key).await {
            return cached_config;
        }

        let generated_config =
            match build_leaf_server_config(&self.inner.issuer, &self.inner.provider, &host_key) {
                Ok(config) => config,
                Err(error) => {
                    tracing::warn!(
                        host = %host_key,
                        error = %error,
                        "failed to generate leaf certificate, using fallback TLS config"
                    );
                    Arc::clone(&self.inner.fallback_config)
                }
            };

        let config_to_cache = Arc::clone(&generated_config);
        self.inner.cache.insert(host_key, config_to_cache).await;
        generated_config
    }
}

#[allow(deprecated)]
pub(crate) fn ring_crypto_provider() -> CryptoProvider {
    ring::default_provider()
}

fn ensure_default_crypto_provider() {
    let _ = ring_crypto_provider().install_default();
}

fn normalize_authority_host(host: &str) -> String {
    host.trim().trim_matches(['[', ']']).to_ascii_lowercase()
}

fn load_existing_material(
    cert_path: &Path,
    key_path: &Path,
) -> Result<(String, String, Issuer<'static, KeyPair>), ProxyError> {
    let cert_pem = std::fs::read_to_string(cert_path)?;
    let key_pem = std::fs::read_to_string(key_path)?;

    let key_pair = KeyPair::from_pem(&key_pem)
        .map_err(|error| ProxyError::Ca(format!("failed to parse CA private key: {error}")))?;
    let issuer = Issuer::from_ca_cert_pem(&cert_pem, key_pair)
        .map_err(|error| ProxyError::Ca(format!("failed to parse root CA certificate: {error}")))?;

    Ok((cert_pem, key_pem, issuer))
}

fn generate_ca_material(
    data_dir: &Path,
) -> Result<(String, String, Issuer<'static, KeyPair>), ProxyError> {
    let key_pair = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
        .map_err(|error| ProxyError::Ca(format!("failed to generate root CA key: {error}")))?;

    let now = OffsetDateTime::now_utc();
    let mut params = CertificateParams::default();
    params.not_before = now - TimeDuration::minutes(5);
    params.not_after = now + TimeDuration::days(ROOT_CA_VALIDITY_DAYS);

    let mut distinguished_name = DistinguishedName::new();
    distinguished_name.push(DnType::CommonName, ROOT_CA_COMMON_NAME);
    params.distinguished_name = distinguished_name;
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];

    let certificate = params
        .self_signed(&key_pair)
        .map_err(|error| ProxyError::Ca(format!("failed to sign root CA certificate: {error}")))?;

    let cert_pem = certificate.pem();
    let key_pem = key_pair.serialize_pem();

    write_ca_files(data_dir, &cert_pem, &key_pem)?;

    let issuer = Issuer::new(params, key_pair);
    Ok((cert_pem, key_pem, issuer))
}

fn write_ca_files(data_dir: &Path, cert_pem: &str, key_pem: &str) -> Result<(), ProxyError> {
    std::fs::create_dir_all(data_dir)?;

    let cert_path = data_dir.join(ROOT_CA_CERT_FILE_NAME);
    let key_path = data_dir.join(ROOT_CA_KEY_FILE_NAME);

    std::fs::write(&cert_path, cert_pem.as_bytes())?;
    std::fs::write(&key_path, key_pem.as_bytes())?;
    restrict_key_permissions(&key_path)?;

    Ok(())
}

#[cfg(unix)]
fn restrict_key_permissions(path: &Path) -> Result<(), ProxyError> {
    use std::os::unix::fs::PermissionsExt;

    let permissions = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(path, permissions)?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_key_permissions(_path: &Path) -> Result<(), ProxyError> {
    Ok(())
}

fn parse_ca_info(cert_der: &[u8]) -> Result<CaInfo, ProxyError> {
    let (_remaining, parsed_certificate) = x509_parser::parse_x509_certificate(cert_der)
        .map_err(|error| ProxyError::Ca(format!("failed to parse CA certificate DER: {error}")))?;

    let common_name = parsed_certificate
        .subject()
        .iter_common_name()
        .next()
        .and_then(|attribute| attribute.as_str().ok())
        .map(str::to_owned)
        .unwrap_or_else(|| ROOT_CA_COMMON_NAME.to_owned());

    let validity = parsed_certificate.validity();
    let valid_from_ms = validity.not_before.timestamp().saturating_mul(1000);
    let valid_to_ms = validity.not_after.timestamp().saturating_mul(1000);
    let fingerprint_sha256 = format_sha256_fingerprint(cert_der);

    Ok(CaInfo {
        common_name,
        fingerprint_sha256,
        valid_from_ms,
        valid_to_ms,
    })
}

fn format_sha256_fingerprint(cert_der: &[u8]) -> String {
    let digest = Sha256::digest(cert_der);
    digest
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<String>>()
        .join(":")
}

fn sign_leaf_certificate(
    issuer: &Issuer<'static, KeyPair>,
    host: &str,
) -> Result<(Certificate, KeyPair), ProxyError> {
    let normalized_host = normalize_authority_host(host);
    if normalized_host.is_empty() || normalized_host.len() > 253 {
        return Err(ProxyError::Ca(format!("invalid certificate host '{host}'")));
    }

    let leaf_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
        .map_err(|error| ProxyError::Ca(format!("failed to generate leaf key: {error}")))?;

    let now = OffsetDateTime::now_utc();
    let mut params = CertificateParams::default();
    params.not_before = now - TimeDuration::seconds(LEAF_CERT_NOT_BEFORE_OFFSET_SECONDS);
    params.not_after = now + TimeDuration::days(LEAF_CERT_VALIDITY_DAYS);

    let mut distinguished_name = DistinguishedName::new();
    distinguished_name.push(DnType::CommonName, normalized_host.clone());
    params.distinguished_name = distinguished_name;

    match normalized_host.parse::<IpAddr>() {
        Ok(ip_address) => {
            params
                .subject_alt_names
                .push(SanType::IpAddress(ip_address));
        }
        Err(_) => {
            let dns_name = Ia5String::try_from(normalized_host.as_str()).map_err(|error| {
                ProxyError::Ca(format!("invalid DNS name '{normalized_host}': {error}"))
            })?;
            params.subject_alt_names.push(SanType::DnsName(dns_name));
        }
    }

    params.is_ca = IsCa::NoCa;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;

    let certificate = params
        .signed_by(&leaf_key, issuer)
        .map_err(|error| ProxyError::Ca(format!("failed to sign leaf certificate: {error}")))?;

    Ok((certificate, leaf_key))
}

fn build_leaf_server_config(
    issuer: &Issuer<'static, KeyPair>,
    provider: &Arc<CryptoProvider>,
    host: &str,
) -> Result<Arc<ServerConfig>, ProxyError> {
    let (certificate, leaf_key) = sign_leaf_certificate(issuer, host)?;

    let private_key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));

    let server_config = ServerConfig::builder_with_provider(Arc::clone(provider))
        .with_safe_default_protocol_versions()
        .map_err(|error| ProxyError::Ca(format!("failed to configure TLS versions: {error}")))?
        .with_no_client_auth()
        .with_single_cert(vec![certificate.der().clone()], private_key)
        .map_err(|error| ProxyError::Ca(format!("failed to build leaf TLS config: {error}")))?;

    let mut server_config = server_config;
    server_config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];

    Ok(Arc::new(server_config))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn temp_data_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mandar-ca-test-{name}-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn load_or_create_persists_and_reloads_same_ca() {
        let data_dir = temp_data_dir("reload");

        let created = CaAuthority::load_or_create(&data_dir).expect("create CA");
        let reloaded = CaAuthority::load_or_create(&data_dir).expect("reload CA");

        assert_eq!(
            created.ca_info().fingerprint_sha256,
            reloaded.ca_info().fingerprint_sha256
        );
        assert_eq!(created.cert_der_bytes(), reloaded.cert_der_bytes());
        assert_eq!(created.ca_info().common_name, ROOT_CA_COMMON_NAME);
        assert!(created.ca_info().valid_to_ms > created.ca_info().valid_from_ms);

        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn regenerate_replaces_root_ca_material() {
        let data_dir = temp_data_dir("regenerate");

        let original = CaAuthority::load_or_create(&data_dir).expect("create CA");
        let regenerated = CaAuthority::regenerate(&data_dir).expect("regenerate CA");

        assert_ne!(
            original.ca_info().fingerprint_sha256,
            regenerated.ca_info().fingerprint_sha256
        );
        assert_eq!(
            regenerated.ca_info().fingerprint_sha256,
            CaAuthority::load_or_create(&data_dir)
                .expect("reload regenerated CA")
                .ca_info()
                .fingerprint_sha256
        );

        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn trust_probe_is_issued_by_the_root_ca() {
        let data_dir = temp_data_dir("probe");
        let authority = CaAuthority::load_or_create(&data_dir).expect("create CA");

        let probe_pem = authority.issue_trust_probe_pem().expect("issue probe");
        let probe_der = pem::parse(probe_pem).expect("parse probe PEM");
        let (_, probe) =
            x509_parser::parse_x509_certificate(probe_der.contents()).expect("parse probe");
        let (_, root) =
            x509_parser::parse_x509_certificate(authority.cert_der_bytes()).expect("parse root");

        assert_eq!(probe.issuer(), root.subject());
        probe
            .verify_signature(Some(root.public_key()))
            .expect("probe is signed by the root");

        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[tokio::test]
    async fn gen_server_config_supports_dns_and_ip_authorities() {
        let data_dir = temp_data_dir("leaf");
        let authority = CaAuthority::load_or_create(&data_dir).expect("create CA");

        let dns_config = authority
            .gen_server_config(&Authority::from_static("example.com"))
            .await;
        let ip_config = authority
            .gen_server_config(&Authority::from_static("127.0.0.1:443"))
            .await;

        assert!(!dns_config.alpn_protocols.is_empty());
        assert!(!ip_config.alpn_protocols.is_empty());
        assert!(Arc::ptr_eq(
            &dns_config,
            &authority
                .gen_server_config(&Authority::from_static("example.com"))
                .await
        ));

        let _ = std::fs::remove_dir_all(&data_dir);
    }
}
