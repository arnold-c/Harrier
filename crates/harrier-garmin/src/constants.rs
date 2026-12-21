//! Where Garmin's Personal API lives and the paths Harrier calls, as its
//! [documentation](https://developer.garmin.com/gc-developer-program/personal/swagger-docs/)
//! gives them.

/// The Personal API host.
pub const PERSONAL_API: &str = "https://personal.connectapi.garmin.com";

/// Where a Personal API key is exchanged for an access token.
pub const TOKEN: &str = "/personalapitoken-service/personal-api/personal-api-key/token";

/// The activity list, newest first, filtered by `startDate`.
pub const ACTIVITY_SEARCH: &str = "/activitylist-service/activities/search/activities";

/// An activity's original file, as a zip, under its id.
pub const ORIGINAL_FILE: &str = "/download-service/files/activity";

/// The user's profile settings, which hold their display name.
pub const USER_SETTINGS: &str = "/userprofile-service/userprofile/settings";

/// The environment variable a Personal API key may be given in: the one
/// Garmin's own client reads, so one password manager entry serves both.
pub const KEY_ENV_VAR: &str = "GARMIN_PERSONAL_API_KEY";

/// The Garmin Connect page where users create Personal API keys.
pub const KEY_PAGE: &str = "https://connect.garmin.com/app/settings/personalApiToken";

/// Seconds before an access token's expiry at which a new one is
/// obtained. Tokens last a day; Garmin's own client renews them within
/// an hour of expiry.
pub const RENEW_MARGIN_S: i64 = 3600;
