//! Checks the fingerprints a real server sees. Needs a network connection:
//! `cargo test -p proxy-core --features impersonate --test impersonation_live -- --ignored`
#![cfg(feature = "impersonate")]

use std::process::Command;

use proxy_core::{
    ImpersonatedBrowser, ImpersonationConfig, ImpersonationProfile, ProxyConfig, ProxyService,
    Storage,
};
use serde_json::Value;

const FINGERPRINT_URL: &str = "https://tls.peet.ws/api/all";
const CHROME_154_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
     AppleWebKit/537.36 (KHTML, like Gecko) Chrome/154.0.0.0 Safari/537.36";

// Recorded from Chrome 154.0.8037.98 on macOS, without Mandar in between.
const CHROME_154_JA4: &str = "t13d1517h2_8daaf6152771_cb7bf5808d99";
const CHROME_154_HTTP2: &str = "1:65536;2:0;4:6291456;6:262144|15663105|0|m,a,s,p";
const CHROME_154_PEETPRINT: &str = "fc97c1cdfb1409c9a9326c1b726d1dee";

async fn fingerprint_through_proxy(
    impersonation: ImpersonationConfig,
    user_agent: &'static str,
) -> Value {
    let data_dir = tempfile_dir();
    let config = ProxyConfig {
        listen_port: 0,
        impersonation,
        ..ProxyConfig::default()
    };
    let storage = Storage::open_in_memory().expect("open storage");
    let proxy = ProxyService::new_with_config(&data_dir, storage, config).expect("create proxy");
    let status = proxy.start().await.expect("start proxy");

    let proxy_url = format!("http://127.0.0.1:{}", status.listen_port);
    let output = tokio::task::spawn_blocking(move || {
        Command::new("curl")
            .args(["--silent", "--show-error", "--insecure", "--max-time", "30"])
            .args(["--proxy", &proxy_url, "--user-agent", user_agent])
            .args(["--header", "X-Mandar-Test: kept", FINGERPRINT_URL])
            .output()
            .expect("run curl")
    })
    .await
    .expect("join curl");
    proxy.stop().await.expect("stop proxy");
    std::fs::remove_dir_all(&data_dir).expect("remove data dir");

    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "fingerprint response is not JSON ({error}): {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn tempfile_dir() -> std::path::PathBuf {
    let data_dir = std::env::temp_dir().join(format!("mandar-live-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&data_dir).expect("create data dir");
    data_dir
}

fn impersonating(browser: ImpersonatedBrowser) -> ImpersonationConfig {
    ImpersonationConfig {
        enabled: true,
        browser,
    }
}

fn assert_matches_chrome_154(fingerprint: &Value) {
    assert_eq!(fingerprint["http_version"], "h2");
    assert_eq!(fingerprint["tls"]["ja4"], CHROME_154_JA4);
    assert_eq!(fingerprint["tls"]["peetprint_hash"], CHROME_154_PEETPRINT);
    assert_eq!(fingerprint["http2"]["akamai_fingerprint"], CHROME_154_HTTP2);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a network connection"]
async fn matching_the_client_gives_chrome_its_own_fingerprint() {
    let fingerprint = fingerprint_through_proxy(
        impersonating(ImpersonatedBrowser::MatchClient),
        CHROME_154_USER_AGENT,
    )
    .await;

    assert_matches_chrome_154(&fingerprint);
    assert_eq!(fingerprint["user_agent"], CHROME_154_USER_AGENT);
    assert!(fingerprint.to_string().contains("x-mandar-test: kept"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a network connection"]
async fn a_chosen_profile_applies_to_every_client() {
    let fingerprint = fingerprint_through_proxy(
        impersonating(ImpersonatedBrowser::Profile {
            profile: ImpersonationProfile::Chrome154,
        }),
        "curl/8.7.1",
    )
    .await;

    assert_matches_chrome_154(&fingerprint);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a network connection"]
async fn other_clients_and_the_off_switch_keep_the_plain_fingerprint() {
    let (unmatched_client, switched_off) = tokio::join!(
        fingerprint_through_proxy(
            impersonating(ImpersonatedBrowser::MatchClient),
            "curl/8.7.1"
        ),
        fingerprint_through_proxy(ImpersonationConfig::default(), CHROME_154_USER_AGENT),
    );

    assert_ne!(switched_off["tls"]["ja4"], CHROME_154_JA4);
    assert_eq!(unmatched_client["tls"]["ja4"], switched_off["tls"]["ja4"]);
}
