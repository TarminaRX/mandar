use std::ffi::CStr;

use crate::types::{ImpersonationProfile, ImpersonationProfileInfo};

type VersionedProfile = (u32, ImpersonationProfile);

// Newest first. Each number is the oldest browser version that gets the profile.
const CHROME_PROFILES: [VersionedProfile; 3] = [
    (152, ImpersonationProfile::Chrome154),
    (150, ImpersonationProfile::Chrome151),
    (0, ImpersonationProfile::Chrome146),
];
const FIREFOX_PROFILES: [VersionedProfile; 3] = [
    (155, ImpersonationProfile::Firefox160),
    (153, ImpersonationProfile::Firefox153),
    (0, ImpersonationProfile::Firefox147),
];
const SAFARI_PROFILES: [VersionedProfile; 3] = [
    (27, ImpersonationProfile::Safari270),
    (26, ImpersonationProfile::Safari260),
    (0, ImpersonationProfile::Safari184),
];
const IOS_PROFILES: [VersionedProfile; 3] = [
    (27, ImpersonationProfile::Safari270),
    (26, ImpersonationProfile::Safari260Ios),
    (0, ImpersonationProfile::Safari184),
];

const ALL_PROFILES: [ImpersonationProfile; 10] = [
    ImpersonationProfile::Chrome154,
    ImpersonationProfile::Chrome151,
    ImpersonationProfile::Chrome146,
    ImpersonationProfile::Firefox160,
    ImpersonationProfile::Firefox153,
    ImpersonationProfile::Firefox147,
    ImpersonationProfile::Safari270,
    ImpersonationProfile::Safari260,
    ImpersonationProfile::Safari260Ios,
    ImpersonationProfile::Safari184,
];

pub(crate) fn profile_catalog() -> Vec<ImpersonationProfileInfo> {
    ALL_PROFILES
        .iter()
        .map(|profile| ImpersonationProfileInfo {
            profile: *profile,
            label: profile_label(*profile),
        })
        .collect()
}

fn profile_label(profile: ImpersonationProfile) -> &'static str {
    match profile {
        ImpersonationProfile::Chrome154 => "Chrome 154",
        ImpersonationProfile::Chrome151 => "Chrome 151",
        ImpersonationProfile::Chrome146 => "Chrome 146",
        ImpersonationProfile::Firefox160 => "Firefox 160",
        ImpersonationProfile::Firefox153 => "Firefox 153",
        ImpersonationProfile::Firefox147 => "Firefox 147",
        ImpersonationProfile::Safari270 => "Safari 27",
        ImpersonationProfile::Safari260 => "Safari 26",
        ImpersonationProfile::Safari260Ios => "Safari 26 (iOS)",
        ImpersonationProfile::Safari184 => "Safari 18.4",
    }
}

pub(super) fn curl_target(profile: ImpersonationProfile) -> &'static CStr {
    match profile {
        ImpersonationProfile::Chrome154 => c"chrome154",
        ImpersonationProfile::Chrome151 => c"chrome151",
        ImpersonationProfile::Chrome146 => c"chrome146",
        ImpersonationProfile::Firefox160 => c"firefox160",
        ImpersonationProfile::Firefox153 => c"firefox153",
        ImpersonationProfile::Firefox147 => c"firefox147",
        ImpersonationProfile::Safari270 => c"safari270",
        ImpersonationProfile::Safari260 => c"safari260",
        ImpersonationProfile::Safari260Ios => c"safari260_ios",
        ImpersonationProfile::Safari184 => c"safari184",
    }
}

/// Returns `None` for anything that is not a known browser, so apps and scripts keep the plain
/// client instead of pairing their own headers with a browser handshake.
pub(super) fn profile_for_user_agent(user_agent: &str) -> Option<ImpersonationProfile> {
    if !user_agent.starts_with("Mozilla/5.0 ") {
        return None;
    }

    // Every iOS browser runs on WebKit, whatever its own name is.
    if user_agent.contains("(iPhone;") || user_agent.contains("(iPad;") {
        let version = major_version_after(user_agent, "Version/")
            .or_else(|| major_version_after(user_agent, " OS "))?;
        return Some(newest_profile_up_to(&IOS_PROFILES, version));
    }
    if let Some(version) = major_version_after(user_agent, "Firefox/") {
        return Some(newest_profile_up_to(&FIREFOX_PROFILES, version));
    }
    if let Some(version) = major_version_after(user_agent, "Chrome/") {
        return Some(newest_profile_up_to(&CHROME_PROFILES, version));
    }
    if user_agent.contains("(Macintosh;") && user_agent.contains(" Safari/") {
        let version = major_version_after(user_agent, "Version/")?;
        return Some(newest_profile_up_to(&SAFARI_PROFILES, version));
    }
    None
}

fn major_version_after(user_agent: &str, marker: &str) -> Option<u32> {
    let (_, after_marker) = user_agent.split_once(marker)?;
    let digit_count = after_marker
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    after_marker[..digit_count].parse().ok()
}

fn newest_profile_up_to(
    profiles: &[VersionedProfile; 3],
    client_version: u32,
) -> ImpersonationProfile {
    let [newest, middle, oldest] = profiles;
    if client_version >= newest.0 {
        return newest.1;
    }
    if client_version >= middle.0 {
        return middle.1;
    }
    oldest.1
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC_CHROME: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
         AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{version}.0.0.0 Safari/537.36";
    const MAC_SAFARI: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
         AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{version} Safari/605.1.15";
    const WINDOWS_FIREFOX: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:{version}) \
         Gecko/20100101 Firefox/{version}";
    const IPHONE_SAFARI: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) \
         AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{version} Mobile/15E148 Safari/604.1";

    fn profile_for(template: &str, version: &str) -> Option<ImpersonationProfile> {
        profile_for_user_agent(&template.replace("{version}", version))
    }

    #[test]
    fn browsers_get_the_closest_profile_not_newer_than_themselves() {
        use ImpersonationProfile::*;

        let cases = [
            (MAC_CHROME, "120", Chrome146),
            (MAC_CHROME, "149", Chrome146),
            (MAC_CHROME, "151", Chrome151),
            (MAC_CHROME, "152", Chrome154),
            (MAC_CHROME, "170", Chrome154),
            (WINDOWS_FIREFOX, "140.0", Firefox147),
            (WINDOWS_FIREFOX, "154.0", Firefox153),
            (WINDOWS_FIREFOX, "161.0", Firefox160),
            (MAC_SAFARI, "18.4", Safari184),
            (MAC_SAFARI, "26.1", Safari260),
            (MAC_SAFARI, "27.3", Safari270),
            (IPHONE_SAFARI, "26.0", Safari260Ios),
            (IPHONE_SAFARI, "27.0", Safari270),
        ];
        for (template, version, expected) in cases {
            assert_eq!(profile_for(template, version), Some(expected), "{version}");
        }
    }

    #[test]
    fn chrome_on_ios_is_treated_as_safari() {
        let user_agent = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) \
             AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/154.0.0.0 Mobile/15E148 Safari/604.1";
        assert_eq!(
            profile_for_user_agent(user_agent),
            Some(ImpersonationProfile::Safari260Ios)
        );
    }

    #[test]
    fn apps_and_scripts_are_left_alone() {
        let user_agents = [
            "",
            "curl/8.7.1",
            "okhttp/4.12.0",
            "python-requests/2.32.3",
            "MyApp/1.0 CFNetwork/1568.100.1 Darwin/24.0.0",
            "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
        ];
        for user_agent in user_agents {
            assert_eq!(profile_for_user_agent(user_agent), None, "{user_agent}");
        }
    }
}
