//! Where the user's Personal API key comes from, the access token last
//! obtained with it, and the files they are kept in.
//!
//! The key file holds either the key or a command that prints it, such as
//! a password manager's ([`KeySource`]); a key may also come from
//! elsewhere, such as an environment variable. Tokens are cached in a
//! file of their own, with a fingerprint of their source, so a key from
//! elsewhere is never written down, a token is only used with its own
//! source, and a cached token is used without running the command.
//!
//! Both files grant access to the account (a key until it expires, a
//! token for a day), so they are written readable by the user only, and
//! replaced in one step so a reader never sees half of one.

use std::io::Write;
use std::path::Path;

use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::constants::RENEW_MARGIN_S;
use crate::{Error, Result, key_command};

/// Where a Personal API key comes from.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeySource {
    /// The key itself.
    Key { api_key: String },
    /// A command that prints the key, run through the shell.
    Command { key_command: String },
}

impl std::fmt::Debug for KeySource {
    /// Leaves a key out, so it never reaches a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeySource::Key { .. } => f.write_str("Key(..)"),
            KeySource::Command { key_command } => {
                f.debug_tuple("Command").field(key_command).finish()
            }
        }
    }
}

impl KeySource {
    pub fn key(api_key: &str) -> Self {
        KeySource::Key {
            api_key: api_key.trim().to_string(),
        }
    }

    pub fn command(command: &str) -> Self {
        KeySource::Command {
            key_command: command.trim().to_string(),
        }
    }

    /// The key: as it is, or printed by the command.
    pub fn get(&self) -> Result<String> {
        match self {
            KeySource::Key { api_key } => Ok(api_key.clone()),
            KeySource::Command { key_command } => key_command::run(key_command),
        }
    }

    /// The command, if the key comes from one.
    pub fn command_line(&self) -> Option<&str> {
        match self {
            KeySource::Command { key_command } => Some(key_command),
            KeySource::Key { .. } => None,
        }
    }

    /// A SHA-256 of the source, in hex: enough to tell sources apart
    /// without keeping a key.
    fn fingerprint(&self) -> String {
        let text = match self {
            KeySource::Key { api_key } => format!("key:{}", api_key.trim()),
            KeySource::Command { key_command } => format!("command:{}", key_command.trim()),
        };
        hex::encode(Sha256::digest(text.as_bytes()))
    }

    fn is_empty(&self) -> bool {
        match self {
            KeySource::Key { api_key } => api_key.trim().is_empty(),
            KeySource::Command { key_command } => key_command.trim().is_empty(),
        }
    }
}

/// The `exp` claim of a JWT, read without checking its signature: Garmin
/// signs its tokens and checks them itself; the client only needs to know
/// when one expires.
pub fn expiry_of(jwt: &str) -> Option<DateTime<Utc>> {
    let payload = jwt.split('.').nth(1)?.trim_end_matches('=');
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let exp = claims.get("exp")?.as_f64()?;
    DateTime::from_timestamp(exp.is_finite().then_some(exp as i64)?, 0)
}

/// Whether `token` is still good at `now`: it does not expire within the
/// renewal margin. A token that does not say when it expires is used
/// until Garmin refuses it.
pub fn usable(token: &str, now: DateTime<Utc>) -> bool {
    !expiry_of(token).is_some_and(|t| (t - now).num_seconds() < RENEW_MARGIN_S)
}

/// The token cache's contents.
#[derive(Serialize, Deserialize)]
struct TokenFile {
    access_token: String,
    /// [`KeySource::fingerprint`] of the source the token was obtained
    /// with.
    source_sha256: String,
}

/// The file's text; `None` when there is no file.
fn read(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::Io(path.display().to_string(), e)),
    }
}

/// The source in the key file at `path`; `None` when there is no file.
pub fn load_source(path: &Path) -> Result<Option<KeySource>> {
    let Some(text) = read(path)? else {
        return Ok(None);
    };
    let source: KeySource = serde_json::from_str(&text).map_err(|e| Error::Unexpected {
        what: format!("the key file {}", path.display()),
        detail: e.to_string(),
    })?;
    if source.is_empty() {
        return Err(Error::NoKey);
    }
    Ok(Some(source))
}

/// Keeps `source` in the key file at `path`.
pub fn save_source(path: &Path, source: &KeySource) -> Result<()> {
    write_private(
        path,
        &serde_json::to_vec(source).expect("a source serialises"),
    )
}

/// The token cached at `path` for `source`, if there is one. A cache that
/// is missing, unreadable or for another source holds none: a new token
/// is obtained instead.
pub fn load_token(path: &Path, source: &KeySource) -> Option<String> {
    let file: TokenFile = serde_json::from_str(&read(path).ok()??).ok()?;
    (file.source_sha256 == source.fingerprint()).then_some(file.access_token)
}

/// Caches `token` at `path`, with its source's fingerprint (not a key).
pub fn save_token(path: &Path, source: &KeySource, token: &str) -> Result<()> {
    let file = TokenFile {
        access_token: token.to_string(),
        source_sha256: source.fingerprint(),
    };
    write_private(
        path,
        &serde_json::to_vec(&file).expect("a token serialises"),
    )
}

/// Writes `bytes` to `path`, readable by the user only, creating its
/// folder.
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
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
    let write = || -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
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

    #[test]
    fn uses_a_token_until_it_nears_expiry() {
        let now = Utc::now();
        let token = token_expiring(now + chrono::Duration::hours(2));
        assert_eq!(
            expiry_of(&token).unwrap().timestamp(),
            now.timestamp() + 7200
        );
        assert!(usable(&token, now));
        assert!(!usable(&token, now + chrono::Duration::minutes(61)));
        assert_eq!(expiry_of("not-a-jwt"), None);
        assert!(usable("not-a-jwt", now));
    }

    #[test]
    fn debug_output_leaves_a_key_out() {
        assert_eq!(format!("{:?}", KeySource::key("SECRET")), "Key(..)");
        let command = KeySource::command("pass-cli item view pass://a/b/c");
        assert!(format!("{command:?}").contains("pass-cli"));
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn keeps_a_key_or_a_command_privately() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/garmin.json");
        assert_eq!(load_source(&path).unwrap(), None);

        save_source(&path, &KeySource::key(" KEY\n")).unwrap();
        assert_eq!(load_source(&path).unwrap(), Some(KeySource::key("KEY")));
        #[cfg(unix)]
        assert_eq!(mode(&path), 0o600);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#"{"api_key":"KEY"}"#
        );

        let command = KeySource::command("printf KEY");
        save_source(&path, &command).unwrap();
        assert_eq!(load_source(&path).unwrap(), Some(command.clone()));
        assert_eq!(command.command_line(), Some("printf KEY"));
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );

        delete(&path).unwrap();
        delete(&path).unwrap();
        assert_eq!(load_source(&path).unwrap(), None);
    }

    #[test]
    fn a_key_file_without_a_key_means_entering_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.json");
        for empty in [r#"{"api_key": " "}"#, r#"{"key_command": ""}"#] {
            std::fs::write(&path, empty).unwrap();
            assert!(matches!(load_source(&path), Err(Error::NoKey)));
        }
        std::fs::write(&path, "[]").unwrap();
        assert!(matches!(load_source(&path), Err(Error::Unexpected { .. })));
    }

    #[test]
    fn caches_tokens_for_their_own_source_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("token.json");
        let key = KeySource::key("KEY");
        assert_eq!(load_token(&path, &key), None);

        save_token(&path, &key, "T").unwrap();
        assert_eq!(load_token(&path, &key).as_deref(), Some("T"));
        assert_eq!(
            load_token(&path, &KeySource::key(" KEY\n")).as_deref(),
            Some("T")
        );
        assert_eq!(load_token(&path, &KeySource::key("OTHER")), None);
        assert_eq!(load_token(&path, &KeySource::command("KEY")), None);
        #[cfg(unix)]
        assert_eq!(mode(&path), 0o600);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("KEY"), "the key is not kept: {text}");

        let command = KeySource::command("printf KEY");
        save_token(&path, &command, "C").unwrap();
        assert_eq!(load_token(&path, &command).as_deref(), Some("C"));

        std::fs::write(&path, "not json").unwrap();
        assert_eq!(load_token(&path, &command), None);
    }
}
