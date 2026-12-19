//! What identifies this client to Garmin: hosts, OAuth client ids and the
//! Connect app's headers. These come from python-garminconnect
//! (`garminconnect/client/constants.py`, release 0.3.22); when Garmin
//! changes them, update them here from its latest release.

/// Garmin's single sign-on host.
pub const SSO: &str = "https://sso.garmin.com";

/// The Connect API host.
pub const CONNECT_API: &str = "https://connectapi.garmin.com";

/// Where service tickets are exchanged for tokens, and tokens refreshed.
pub const DI_TOKEN_URL: &str = "https://diauth.garmin.com/di-oauth2-service/oauth/token";

/// The grant type of a service-ticket exchange.
pub const DI_GRANT_TYPE: &str =
    "https://connectapi.garmin.com/di-oauth2-service/oauth/grant/service_ticket";

/// The Connect app's OAuth client ids, newest first; an exchange tries
/// each until one is accepted.
pub const DI_CLIENT_IDS: [&str; 4] = [
    "GARMIN_CONNECT_MOBILE_ANDROID_DI_2025Q2",
    "GARMIN_CONNECT_MOBILE_ANDROID_DI_2024Q4",
    "GARMIN_CONNECT_MOBILE_ANDROID_DI",
    "GARMIN_CONNECT_MOBILE_IOS_DI",
];

/// Headers the Connect Android app sends with every API and token request.
pub const NATIVE_HEADERS: [(&str, &str); 8] = [
    ("User-Agent", "GCM-Android-5.23"),
    (
        "X-Garmin-User-Agent",
        "com.garmin.android.apps.connectmobile/5.23; ; Google/sdk_gphone64_arm64/google; Android/33; Dalvik/2.1.0",
    ),
    ("X-Garmin-Paired-App-Version", "10861"),
    ("X-Garmin-Client-Platform", "Android"),
    ("X-App-Ver", "10861"),
    ("X-Lang", "en"),
    ("X-GCExperience", "GC5"),
    ("Accept-Language", "en-US,en;q=0.9"),
];

/// The activity list, newest first, filtered by `startDate`.
pub const ACTIVITY_SEARCH: &str = "/activitylist-service/activities/search/activities";

/// An activity's original file, as a zip, under its id.
pub const ORIGINAL_FILE: &str = "/download-service/files/activity";

/// The signed-in user's display and full names.
pub const SOCIAL_PROFILE: &str = "/userprofile-service/socialProfile";

/// Seconds before an access token's expiry at which it is refreshed.
pub const REFRESH_MARGIN_S: i64 = 900;
