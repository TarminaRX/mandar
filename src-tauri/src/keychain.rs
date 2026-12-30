use std::ffi::OsStr;
use std::io::Write;
use std::process::{Command, Output};

use proxy_core::{CaAuthority, ProxyError, TRUST_PROBE_HOST};
use serde::Serialize;
use tempfile::NamedTempFile;
use thiserror::Error;

const SECURITY_TOOL: &str = "/usr/bin/security";
const VERIFICATION_REJECTED_MARKER: &str = "Cert Verify Result";
const CANCELLED_MARKERS: [&str; 2] = ["canceled by the user", "User canceled"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CaTrust {
    Trusted,
    NotTrusted,
}

#[derive(Debug, Error)]
pub enum KeychainError {
    #[error("Cancelled")]
    Cancelled,

    #[error("{0}")]
    Certificate(#[from] ProxyError),

    #[error("Keychain could not be reached: {0}")]
    Io(#[from] std::io::Error),

    #[error("Keychain error: {0}")]
    CommandFailed(String),

    #[error("macOS still does not trust the certificate")]
    StillUntrusted,

    #[error("The certificate is still trusted. Remove it in Keychain Access.")]
    StillTrusted,
}

/// Asks macOS to judge a site certificate signed by this CA, the way Safari would.
pub fn read_trust(ca_authority: &CaAuthority) -> Result<CaTrust, KeychainError> {
    let ca_file = write_temporary_certificate(ca_authority.cert_pem_bytes())?;
    let probe_pem = ca_authority.issue_trust_probe_pem()?;
    let probe_file = write_temporary_certificate(probe_pem.as_bytes())?;

    let output = run_security_tool([
        OsStr::new("verify-cert"),
        OsStr::new("-L"),
        OsStr::new("-p"),
        OsStr::new("ssl"),
        OsStr::new("-n"),
        OsStr::new(TRUST_PROBE_HOST),
        OsStr::new("-c"),
        probe_file.path().as_os_str(),
        OsStr::new("-c"),
        ca_file.path().as_os_str(),
    ])?;

    interpret_verification(output.status.success(), &collect_messages(&output))
}

/// Trusts the CA for this user and for websites only. macOS asks for the password itself.
pub fn install(ca_authority: &CaAuthority) -> Result<CaTrust, KeychainError> {
    let ca_file = write_temporary_certificate(ca_authority.cert_pem_bytes())?;
    let login_keychain = find_login_keychain()?;

    let output = run_security_tool([
        OsStr::new("add-trusted-cert"),
        OsStr::new("-r"),
        OsStr::new("trustRoot"),
        OsStr::new("-p"),
        OsStr::new("ssl"),
        OsStr::new("-k"),
        OsStr::new(&login_keychain),
        ca_file.path().as_os_str(),
    ])?;
    require_success(&output)?;

    match read_trust(ca_authority)? {
        CaTrust::Trusted => Ok(CaTrust::Trusted),
        CaTrust::NotTrusted => Err(KeychainError::StillUntrusted),
    }
}

pub fn remove(ca_authority: &CaAuthority) -> Result<CaTrust, KeychainError> {
    let certificate_hash = ca_authority.ca_info().fingerprint_sha256.replace(':', "");
    let login_keychain = find_login_keychain()?;

    let output = run_security_tool([
        OsStr::new("delete-certificate"),
        OsStr::new("-t"),
        OsStr::new("-Z"),
        OsStr::new(&certificate_hash),
        OsStr::new(&login_keychain),
    ])?;
    require_success(&output)?;

    match read_trust(ca_authority)? {
        CaTrust::Trusted => Err(KeychainError::StillTrusted),
        CaTrust::NotTrusted => Ok(CaTrust::NotTrusted),
    }
}

fn find_login_keychain() -> Result<String, KeychainError> {
    let output = run_security_tool([OsStr::new("login-keychain")])?;
    require_success(&output)?;
    Ok(parse_keychain_path(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

fn parse_keychain_path(tool_output: &str) -> String {
    tool_output.trim().trim_matches('"').to_owned()
}

fn write_temporary_certificate(certificate_pem: &[u8]) -> Result<NamedTempFile, KeychainError> {
    let mut certificate_file = NamedTempFile::with_suffix(".pem")?;
    certificate_file.write_all(certificate_pem)?;
    certificate_file.flush()?;
    Ok(certificate_file)
}

fn run_security_tool<'a>(
    arguments: impl IntoIterator<Item = &'a OsStr>,
) -> Result<Output, KeychainError> {
    Ok(Command::new(SECURITY_TOOL).args(arguments).output()?)
}

fn collect_messages(output: &Output) -> String {
    let standard_output = String::from_utf8_lossy(&output.stdout);
    let standard_error = String::from_utf8_lossy(&output.stderr);
    format!("{standard_output}\n{standard_error}")
}

fn interpret_verification(succeeded: bool, messages: &str) -> Result<CaTrust, KeychainError> {
    if succeeded {
        return Ok(CaTrust::Trusted);
    }
    if messages.contains(VERIFICATION_REJECTED_MARKER) {
        return Ok(CaTrust::NotTrusted);
    }
    Err(KeychainError::CommandFailed(messages.trim().to_owned()))
}

fn require_success(output: &Output) -> Result<(), KeychainError> {
    if output.status.success() {
        return Ok(());
    }
    Err(interpret_failure(&collect_messages(output)))
}

fn interpret_failure(messages: &str) -> KeychainError {
    let was_cancelled = CANCELLED_MARKERS
        .iter()
        .any(|marker| messages.contains(marker));
    if was_cancelled {
        return KeychainError::Cancelled;
    }
    KeychainError::CommandFailed(messages.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_ca_is_not_trusted() {
        let data_dir = tempfile::tempdir().expect("create data dir");
        let ca_authority = CaAuthority::load_or_create(data_dir.path()).expect("create CA");

        let trust = read_trust(&ca_authority).expect("read trust");

        assert_eq!(trust, CaTrust::NotTrusted);
    }

    // `-r` treats the CA as trusted for this one check, so no real trust settings change.
    #[test]
    fn macos_accepts_the_probe_once_the_ca_is_trusted() {
        let data_dir = tempfile::tempdir().expect("create data dir");
        let ca_authority = CaAuthority::load_or_create(data_dir.path()).expect("create CA");
        let ca_file = write_temporary_certificate(ca_authority.cert_pem_bytes()).expect("write CA");
        let probe_pem = ca_authority.issue_trust_probe_pem().expect("issue probe");
        let probe_file = write_temporary_certificate(probe_pem.as_bytes()).expect("write probe");

        let output = run_security_tool([
            OsStr::new("verify-cert"),
            OsStr::new("-L"),
            OsStr::new("-p"),
            OsStr::new("ssl"),
            OsStr::new("-n"),
            OsStr::new(TRUST_PROBE_HOST),
            OsStr::new("-c"),
            probe_file.path().as_os_str(),
            OsStr::new("-r"),
            ca_file.path().as_os_str(),
        ])
        .expect("run security");

        assert!(matches!(
            interpret_verification(output.status.success(), &collect_messages(&output)),
            Ok(CaTrust::Trusted)
        ));
    }

    #[test]
    fn verification_distinguishes_rejection_from_tool_failure() {
        assert!(matches!(
            interpret_verification(true, "...certificate verification successful."),
            Ok(CaTrust::Trusted)
        ));
        assert!(matches!(
            interpret_verification(false, "Cert Verify Result: CSSMERR_TP_NOT_TRUSTED"),
            Ok(CaTrust::NotTrusted)
        ));
        assert!(matches!(
            interpret_verification(false, "Usage: verify-cert"),
            Err(KeychainError::CommandFailed(_))
        ));
    }

    #[test]
    fn dismissing_the_password_dialog_counts_as_cancelled() {
        for message in [
            "SecTrustSettingsSetTrustSettings: The authorization was canceled by the user.",
            "SecKeychainItemDelete: User canceled the operation.",
        ] {
            assert!(matches!(
                interpret_failure(message),
                KeychainError::Cancelled
            ));
        }
        assert!(matches!(
            interpret_failure("The authorization was denied."),
            KeychainError::CommandFailed(_)
        ));
    }

    #[test]
    fn keychain_path_loses_its_padding_and_quotes() {
        assert_eq!(
            parse_keychain_path("    \"/Users/me/Library/Keychains/login.keychain-db\"\n"),
            "/Users/me/Library/Keychains/login.keychain-db"
        );
    }
}
