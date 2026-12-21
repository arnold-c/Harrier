//! The user's Personal API key, the access token last obtained with it,
//! and the file both are kept in.
//!
//! The key grants access to the account until it expires, so the file is
//! written readable by the user only, and replaced in one step so a
//! reader never sees half of it.

use std::io::Write;
use std::path::Path;

use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::constants::RENEW_MARGIN_S;
use crate::{Error, Result};

/// A Personal API key, and the access token last obtained with it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    pub api_key: String,
    #[serde(default)]
    pub access_token: Option<String>,
}

impl std::fmt::Debug for Credentials {
    /// Leaves the key and token out, so they never reach a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("token_expires_at", &self.token_expires_at())
            .finish_non_exhaustive()
    }
}

/// The `exp` claim of a JWT, read without checking its signature: Garmin
/// signs its tokens and checks them itself; the client only needs to know
/// when one expires.
pub(crate) fn expiry_of(jwt: &str) -> Option<DateTime<Utc>> {
    let payload = jwt.split('.').nth(1)?.trim_end_matches('=');
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let exp = claims.get("exp")?.as_f64()?;
    DateTime::from_timestamp(exp.is_finite().then_some(exp as i64)?, 0)
}

impl Credentials {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            access_token: None,
        }
    }

    /// When the access token expires, if there is one and it says.
    pub fn token_expires_at(&self) -> Option<DateTime<Utc>> {
        expiry_of(self.access_token.as_deref()?)
    }

    /// The access token, unless there is none or it expires within the
    /// renewal margin of `now`. A token that does not say when it expires
    /// is used until Garmin refuses it.
    pub fn usable_token(&self, now: DateTime<Utc>) -> Option<&str> {
        let token = self.access_token.as_deref()?;
        let expiring = expiry_of(token).is_some_and(|t| (t - now).num_seconds() < RENEW_MARGIN_S);
        (!expiring).then_some(token)
    }
}

/// The credentials in the file at `path`; `None` when there is no file.
pub fn load(path: &Path) -> Result<Option<Credentials>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Error::Io(path.display().to_string(), e)),
    };
    let credentials: Credentials = serde_json::from_str(&text).map_err(|e| Error::Unexpected {
        what: format!("the key file {}", path.display()),
        detail: e.to_string(),
    })?;
    if credentials.api_key.trim().is_empty() {
        return Err(Error::NoKey);
    }
    Ok(Some(credentials))
}

/// Writes the credentials to `path`, readable by the user only, creating
/// its folder.
pub fn save(path: &Path, credentials: &Credentials) -> Result<()> {
    let io = |e| Error::Io(path.display().to_string(), e);
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    if let Some(dir) = dir {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let name = path
        .file_name()
        .map_or("credentials".into(), |n| n.to_string_lossy());
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let json = serde_json::to_vec(credentials).expect("credentials serialise");
    let write = || -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(&json)?;
        file.sync_all()?;
        std::fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e)
    })
}

/// Deletes the file, if there is one.
pub fn delete(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(Error::Io(path.display().to_string(), e))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An unsigned JWT with these claims.
    pub fn jwt(claims: serde_json::Value) -> String {
        let enc = |v: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v);
        format!(
            "{}.{}.sig",
            enc(br#"{"alg":"RS256"}"#),
            enc(claims.to_string().as_bytes())
        )
    }

    /// A token expiring at `at`.
    pub fn token_expiring(at: DateTime<Utc>) -> String {
        jwt(serde_json::json!({"exp": at.timestamp()}))
    }

    /// The key `KEY` with a token expiring at `at`.
    pub fn credentials_expiring(at: DateTime<Utc>) -> Credentials {
        Credentials {
            access_token: Some(token_expiring(at)),
            ..Credentials::new("KEY")
        }
    }

    #[test]
    fn uses_a_token_until_it_nears_expiry() {
        let now = Utc::now();
        let c = credentials_expiring(now + chrono::Duration::hours(2));
        assert_eq!(
            c.token_expires_at().unwrap().timestamp(),
            now.timestamp() + 7200
        );
        assert!(c.usable_token(now).is_some());
        assert!(
            c.usable_token(now + chrono::Duration::minutes(61))
                .is_none()
        );
        assert!(Credentials::new("KEY").usable_token(now).is_none());

        let opaque = Credentials {
            access_token: Some("not-a-jwt".into()),
            ..c
        };
        assert_eq!(opaque.token_expires_at(), None);
        assert_eq!(opaque.usable_token(now), Some("not-a-jwt"));
    }

    #[test]
    fn debug_output_leaves_the_key_and_token_out() {
        let c = credentials_expiring(Utc::now());
        let shown = format!("{c:?}");
        assert!(!shown.contains("KEY") && !shown.contains(c.access_token.as_deref().unwrap()));
    }

    #[test]
    fn saves_privately_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/garmin.json");
        assert_eq!(load(&path).unwrap(), None);

        let c = credentials_expiring(Utc::now());
        save(&path, &c).unwrap();
        assert_eq!(load(&path).unwrap(), Some(c.clone()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        save(&path, &c).unwrap();
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );

        std::fs::write(&path, r#"{"api_key": "K"}"#).unwrap();
        assert_eq!(load(&path).unwrap(), Some(Credentials::new("K")));

        delete(&path).unwrap();
        delete(&path).unwrap();
        assert_eq!(load(&path).unwrap(), None);
    }

    #[test]
    fn a_file_without_a_key_means_entering_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.json");
        std::fs::write(&path, r#"{"api_key": " "}"#).unwrap();
        assert!(matches!(load(&path), Err(Error::NoKey)));
        std::fs::write(&path, "[]").unwrap();
        assert!(matches!(load(&path), Err(Error::Unexpected { .. })));
    }
}
