//! The Connect app's OAuth2 tokens and the file they are kept in.
//!
//! The file has python-garminconnect's `garmin_tokens.json` layout, so a
//! token file it saved can be used as is. It holds a refresh token that
//! grants lasting access to the account, so it is written readable by the
//! user only, and replaced in one step so a reader never sees half of it.

use std::io::Write;
use std::path::Path;

use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::constants::REFRESH_MARGIN_S;
use crate::{Error, Result};

/// An access token, the refresh token that renews it, and the OAuth
/// client both belong to.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub di_token: String,
    pub di_refresh_token: Option<String>,
    pub di_client_id: Option<String>,
}

impl std::fmt::Debug for Tokens {
    /// Leaves the tokens out, so they never reach a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("di_client_id", &self.di_client_id)
            .field("expires_at", &self.expires_at())
            .finish_non_exhaustive()
    }
}

/// The claims of a JWT, read without checking its signature: Garmin
/// signs its tokens and checks them itself; the client only needs to know
/// when one expires and whose it is.
fn claims(jwt: &str) -> Option<serde_json::Value> {
    let payload = jwt.split('.').nth(1)?.trim_end_matches('=');
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The `client_id` claim of a token, if it has one.
pub(crate) fn client_id_of(jwt: &str) -> Option<String> {
    claims(jwt)?.get("client_id")?.as_str().map(str::to_string)
}

impl Tokens {
    /// When the access token expires, if it says.
    pub fn expires_at(&self) -> Option<DateTime<Utc>> {
        let exp = claims(&self.di_token)?.get("exp")?.as_f64()?;
        DateTime::from_timestamp(exp.is_finite().then_some(exp as i64)?, 0)
    }

    /// Whether the access token expires within the refresh margin of
    /// `now`. A token that does not say when it expires is used until
    /// Garmin refuses it.
    pub fn expires_soon(&self, now: DateTime<Utc>) -> bool {
        self.expires_at()
            .is_some_and(|t| (t - now).num_seconds() < REFRESH_MARGIN_S)
    }
}

/// The tokens in the file at `path`; `None` when there is no file.
pub fn load(path: &Path) -> Result<Option<Tokens>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Error::Io(path.display().to_string(), e)),
    };
    let tokens: Tokens = serde_json::from_str(&text).map_err(|e| Error::Unexpected {
        what: format!("the token file {}", path.display()),
        detail: e.to_string(),
    })?;
    if tokens.di_token.is_empty() {
        return Err(Error::SignedOut);
    }
    Ok(Some(tokens))
}

/// Writes the tokens to `path`, readable by the user only, creating its
/// folder.
pub fn save(path: &Path, tokens: &Tokens) -> Result<()> {
    let io = |e| Error::Io(path.display().to_string(), e);
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    if let Some(dir) = dir {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let name = path
        .file_name()
        .map_or("tokens".into(), |n| n.to_string_lossy());
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let json = serde_json::to_vec(tokens).expect("tokens serialise");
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

/// Deletes the token file, if there is one.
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

    pub fn tokens_expiring(at: DateTime<Utc>) -> Tokens {
        Tokens {
            di_token: jwt(serde_json::json!({"exp": at.timestamp(), "client_id": "C"})),
            di_refresh_token: Some("refresh".into()),
            di_client_id: Some("C".into()),
        }
    }

    #[test]
    fn reads_expiry_and_client_from_the_token() {
        let now = Utc::now();
        let t = tokens_expiring(now + chrono::Duration::hours(1));
        assert_eq!(
            t.expires_at().unwrap().timestamp(),
            (now.timestamp() + 3600)
        );
        assert!(!t.expires_soon(now));
        assert!(t.expires_soon(now + chrono::Duration::minutes(50)));
        assert_eq!(client_id_of(&t.di_token).as_deref(), Some("C"));

        let opaque = Tokens {
            di_token: "not-a-jwt".into(),
            ..t
        };
        assert_eq!(opaque.expires_at(), None);
        assert!(!opaque.expires_soon(now));
    }

    #[test]
    fn debug_output_leaves_the_tokens_out() {
        let t = tokens_expiring(Utc::now());
        let shown = format!("{t:?}");
        assert!(!shown.contains(&t.di_token) && !shown.contains("refresh"));
    }

    #[test]
    fn saves_privately_and_loads_python_garminconnect_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/garmin_tokens.json");
        assert_eq!(load(&path).unwrap(), None);

        let t = tokens_expiring(Utc::now());
        save(&path, &t).unwrap();
        assert_eq!(load(&path).unwrap(), Some(t.clone()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        save(&path, &t).unwrap();
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );

        // python-garminconnect's layout.
        std::fs::write(
            &path,
            r#"{"di_token": "a.b.c", "di_refresh_token": "r", "di_client_id": null}"#,
        )
        .unwrap();
        let loaded = load(&path).unwrap().unwrap();
        assert_eq!(loaded.di_refresh_token.as_deref(), Some("r"));
        assert_eq!(loaded.di_client_id, None);

        delete(&path).unwrap();
        delete(&path).unwrap();
        assert_eq!(load(&path).unwrap(), None);
    }

    #[test]
    fn a_file_without_tokens_means_signing_in_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.json");
        std::fs::write(&path, r#"{"di_token": "", "di_refresh_token": null}"#).unwrap();
        assert!(matches!(load(&path), Err(Error::SignedOut)));
        std::fs::write(&path, "[]").unwrap();
        assert!(matches!(load(&path), Err(Error::Unexpected { .. })));
    }
}
