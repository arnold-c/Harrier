//! Syncing activities from Garmin Connect: new activities' original files
//! are downloaded and read as the auto-import reads files from a watched
//! folder, so they wait for review (or are imported at once), match
//! recordings of the same session from other devices, and stay away once
//! skipped for good or deleted.
//!
//! Garmin is reached through its Personal API, with a key the user
//! creates on Garmin Connect. Each athlete has their own key, in a file of
//! their own outside every library ([`Library::garmin_account`]), so
//! backups never carry it and each athlete syncs from their own account.
//! What each athlete fetched, their options and when they last synced are
//! theirs too.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use harrier_garmin::constants::KEY_ENV_VAR;
use harrier_garmin::{ActivitySummary, Client, KeySource, Transport, archive, credentials};
use harrier_store::remote;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::app_dir;
use crate::{ImportOutcome, ImportReport, Library, Result, ServiceError};

/// The setting the options are kept under.
pub const SETTING: &str = "garmin";
/// The setting the sync's own record is kept under.
const STATE: &str = "garmin_state";
/// The provider fetched activities are recorded under.
pub const PROVIDER: &str = "garmin";
/// The variable naming another key file, for development and tests.
pub const KEY_ENV: &str = "HARRIER_GARMIN_KEY_FILE";
/// The key file every library on the computer shared before keys were
/// each athlete's; an athlete who synced then takes a copy.
pub const KEY_FILE: &str = "garmin_personal_api.json";
/// The athlete setting naming their key file, in the key folder.
const KEY_FILE_SETTING: &str = "garmin_key_file";
/// The file earlier versions kept the Connect app's sign-in tokens in,
/// beside where the key file now is. It grants lasting access to the
/// account, so it is deleted once it is no longer used.
const LEGACY_TOKENS_FILE: &str = "garmin_tokens.json";
/// Each sync looks this far back from the last one, for activities that
/// reached Connect late (a watch synced days afterwards).
const LOOKBACK_DAYS: i64 = 14;
/// The first sync looks this far back, unless the options say otherwise.
const FIRST_SYNC_DAYS: i64 = 30;
/// The shortest interval between automatic syncs.
pub const MIN_INTERVAL_MINUTES: u32 = 15;

/// Garmin Connect sync options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct GarminSync {
    /// Sync at start-up and every `interval_minutes` while Harrier runs.
    pub enabled: bool,
    pub interval_minutes: u32,
    /// Hold new activities for review; otherwise import them at once.
    pub review: bool,
    /// Never fetch activities from before this day. Without it, the first
    /// sync fetches the last 30 days.
    pub since: Option<NaiveDate>,
}

impl Default for GarminSync {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_minutes: 60,
            review: true,
            since: None,
        }
    }
}

impl GarminSync {
    /// How often to sync automatically, none when off.
    pub fn every(&self) -> Option<std::time::Duration> {
        self.enabled.then(|| {
            std::time::Duration::from_secs(
                u64::from(self.interval_minutes.max(MIN_INTERVAL_MINUTES)) * 60,
            )
        })
    }

    /// The first day a sync after `last_sync` (none yet) fetches, on
    /// `today`.
    fn window_start(&self, last_sync: Option<DateTime<Utc>>, today: NaiveDate) -> NaiveDate {
        let start = match last_sync {
            Some(t) => t.date_naive() - Duration::days(LOOKBACK_DAYS),
            None => today - Duration::days(FIRST_SYNC_DAYS),
        };
        self.since.map_or(start, |s| start.max(s))
    }
}

/// The sync's own record in a library.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct SyncState {
    /// Whose account the library was last connected to, as Garmin names
    /// it.
    account: Option<String>,
    last_sync: Option<DateTime<Utc>>,
    last_error: Option<String>,
}

/// The sync as the settings show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GarminStatus {
    /// Whether there is a Personal API key to sync with.
    pub connected: bool,
    pub account: Option<String>,
    /// Where a key the user gives Harrier is kept.
    pub key_path: Option<String>,
    /// The environment variable the key comes from, when it does: it then
    /// takes the place of a kept key, and is changed where it is set.
    pub key_env: Option<String>,
    /// The command the key comes from, when it does.
    pub key_command: Option<String>,
    /// When the last sync that reached Garmin finished.
    pub last_sync: Option<DateTime<Utc>>,
    /// Why the last sync stopped or what it could not fetch.
    pub last_error: Option<String>,
    /// Activities fetched into this library so far.
    pub fetched: u32,
}

/// What a sync fetched, and why it stopped early, if it did. Activities
/// read before it stopped stay read.
#[derive(Debug, Default)]
pub struct GarminSyncReport {
    pub reports: Vec<ImportReport>,
    pub stopped: Option<String>,
}

/// The folder the key file is in by default: [`crate::app_dir`] on macOS,
/// `$XDG_CONFIG_HOME/harrier` elsewhere. It holds none of a library's
/// entries, so backups never carry the key and resetting a library keeps
/// it.
fn default_key_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return app_dir();
    }
    let home = PathBuf::from(std::env::var_os("HOME").filter(|v| !v.is_empty())?);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from);
    Some(config.join("harrier"))
}

/// The key file `HARRIER_GARMIN_KEY_FILE` names for every athlete, for
/// development and tests.
fn key_file_from_env() -> Option<PathBuf> {
    std::env::var_os(KEY_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Whether `name` is a key file name Harrier gives an athlete, so a name
/// read from a library cannot point anywhere else.
fn own_key_file(name: &str) -> bool {
    name.strip_prefix("garmin_personal_api-")
        .and_then(|rest| rest.strip_suffix(".json"))
        .is_some_and(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The key in [`KEY_ENV_VAR`], if it holds one.
fn key_from_env() -> Option<String> {
    std::env::var(KEY_ENV_VAR)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// A Garmin Connect account: where its Personal API key comes from, where
/// its tokens are cached, and how Garmin is reached.
pub struct GarminAccount {
    /// Where Harrier keeps a key the user gives it.
    key_file: PathBuf,
    /// A key from the environment, such as a password manager's `run`
    /// command fills in. It takes the place of the key file's.
    env_key: Option<String>,
    transport: Box<dyn Transport>,
    /// The sign-in tokens an earlier version kept, to delete.
    legacy_tokens: Option<PathBuf>,
}

impl GarminAccount {
    pub fn new(key_file: PathBuf, transport: Box<dyn Transport>) -> Self {
        Self {
            key_file,
            env_key: None,
            transport,
            legacy_tokens: None,
        }
    }

    /// Uses `key` (none: the key file's) as if it came from
    /// [`KEY_ENV_VAR`].
    pub fn with_env_key(self, key: Option<String>) -> Self {
        Self {
            env_key: key,
            ..self
        }
    }

    /// The account with the key in [`KEY_ENV_VAR`], else in `key_file`,
    /// over HTTPS.
    pub fn open(key_file: PathBuf) -> Self {
        Self::new(key_file, Box::new(harrier_garmin::Http::default())).with_env_key(key_from_env())
    }

    pub fn key_path(&self) -> &Path {
        &self.key_file
    }

    /// Where tokens are cached: beside the key file, as `<name>.token.json`.
    fn token_path(&self) -> PathBuf {
        self.key_file.with_extension("token.json")
    }

    /// Whether the key comes from [`KEY_ENV_VAR`].
    pub fn key_from_env(&self) -> bool {
        self.env_key.is_some()
    }

    /// Where the key comes from: the environment, else the key file.
    fn source(&self) -> Result<Option<KeySource>> {
        match &self.env_key {
            // A password manager's reference left unresolved: Harrier was
            // started without the manager's `run` command.
            Some(key) if key.contains("://") => Err(ServiceError::Invalid(format!(
                "{KEY_ENV_VAR} holds a secret reference, not a key; start Harrier \
                 through your password manager, such as `pass-cli run --env-file .env -- …`"
            ))),
            Some(key) => Ok(Some(KeySource::key(key))),
            None => Ok(credentials::load_source(&self.key_file)?),
        }
    }

    /// The command the key comes from, if it does.
    pub fn key_command(&self) -> Option<String> {
        let source = self.source().ok()??;
        source.command_line().map(str::to_string)
    }

    /// Whether there is a key to sync with. Garmin may still refuse it, and
    /// a command may not give it.
    pub fn connected(&self) -> bool {
        matches!(self.source(), Ok(Some(_)))
    }

    /// A client for `source`, with the token cached for it, that caches
    /// every token it obtains.
    fn client_for(&self, source: KeySource) -> Client<'_> {
        let path = self.token_path();
        let token = credentials::load_token(&path, &source);
        let cached = source.clone();
        Client::new(self.transport.as_ref(), source)
            .with_token(token)
            .on_token(move |t| credentials::save_token(&path, &cached, t))
    }

    fn client(&self) -> Result<Client<'_>> {
        let source = self.source()?.ok_or(harrier_garmin::Error::NoKey)?;
        Ok(self.client_for(source))
    }

    /// Keeps the key `source` gives once Garmin accepts it, replacing any
    /// kept before. Returns the user's name.
    fn set_source(&self, source: KeySource) -> Result<Option<String>> {
        if self.key_from_env() {
            return Err(ServiceError::Invalid(format!(
                "the Garmin Connect key comes from {KEY_ENV_VAR}; change it where that is set"
            )));
        }
        let mut client = self.client_for(source.clone());
        client.renew_token()?;
        credentials::save_source(&self.key_file, &source)?;
        self.delete_legacy_tokens();
        // Connected even if the name cannot be had just now.
        Ok(client
            .profile()
            .ok()
            .and_then(|p| p.name().map(str::to_string)))
    }

    /// Keeps `key` once Garmin accepts it. Returns the user's name.
    pub fn set_key(&self, key: &str) -> Result<Option<String>> {
        if key.trim().is_empty() {
            return Err(ServiceError::Invalid(
                "enter the Personal API key Garmin Connect showed".into(),
            ));
        }
        self.set_source(KeySource::key(key))
    }

    /// Gets the key from `command` from now on, such as a password
    /// manager's, once it gives a key Garmin accepts. It runs now and then
    /// only when a new token is needed, about once a day. Returns the
    /// user's name.
    pub fn set_key_command(&self, command: &str) -> Result<Option<String>> {
        if command.trim().is_empty() {
            return Err(ServiceError::Invalid(
                "enter a command that prints the key, such as \
                 `pass-cli item view pass://<vault>/<item>/<field>`"
                    .into(),
            ));
        }
        self.set_source(KeySource::command(command))
    }

    /// Forgets the kept key and the cached token. A key from the
    /// environment stays in use.
    pub fn forget_key(&self) -> Result<()> {
        self.delete_legacy_tokens();
        credentials::delete(&self.token_path())?;
        Ok(credentials::delete(&self.key_file)?)
    }

    fn delete_legacy_tokens(&self) {
        if let Some(path) = &self.legacy_tokens {
            let _ = credentials::delete(path);
        }
    }
}

/// A report for an activity that could not be fetched.
fn failed(source: &str, e: &impl ToString) -> ImportReport {
    ImportReport {
        path: source.into(),
        index: 0,
        outcome: ImportOutcome::Failed {
            error: e.to_string(),
        },
    }
}

impl Library {
    /// The athlete's Garmin Connect account: the key in [`KEY_ENV_VAR`],
    /// else in their own key file in the key folder (outside every library,
    /// so backups never carry it), over HTTPS. `HARRIER_GARMIN_KEY_FILE`
    /// names one key file for every athlete instead.
    pub fn garmin_account(&self) -> Result<GarminAccount> {
        if let Some(path) = key_file_from_env() {
            return Ok(GarminAccount::open(path));
        }
        let dir = default_key_dir().ok_or_else(|| {
            ServiceError::Invalid(format!(
                "no home folder for the Garmin Connect key; set {KEY_ENV}"
            ))
        })?;
        self.garmin_account_in(&dir)
    }

    /// The athlete's account, with their key file in `dir`.
    fn garmin_account_in(&self, dir: &Path) -> Result<GarminAccount> {
        let path = dir.join(self.garmin_key_file(dir)?);
        Ok(GarminAccount {
            legacy_tokens: Some(dir.join(LEGACY_TOKENS_FILE)),
            ..GarminAccount::open(path)
        })
    }

    /// The name of the athlete's key file in `dir`, given on first use. An
    /// athlete who synced while every library shared one key file takes a
    /// copy of it (and its token) then; the shared file stays, for other
    /// libraries.
    fn garmin_key_file(&self, dir: &Path) -> Result<String> {
        if let Some(serde_json::Value::String(name)) = self.athlete_setting(KEY_FILE_SETTING)?
            && own_key_file(&name)
        {
            return Ok(name);
        }
        let name = format!("garmin_personal_api-{}.json", self.fresh_key_id());
        let shared = dir.join(KEY_FILE);
        if self.athlete_setting(STATE)?.is_some() && shared.is_file() {
            // Copies keep the file readable by the user only.
            let own = dir.join(&name);
            std::fs::copy(&shared, &own)
                .map_err(|e| ServiceError::Io(own.display().to_string(), e))?;
            let token = shared.with_extension("token.json");
            if token.is_file() {
                let _ = std::fs::copy(&token, own.with_extension("token.json"));
            }
        }
        self.set_athlete_setting(KEY_FILE_SETTING, &name.clone().into())?;
        Ok(name)
    }

    /// A new id for a key file, unlikely ever to be given twice.
    fn fresh_key_id(&self) -> String {
        use sha2::{Digest, Sha256};
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seed = format!(
            "{}:{}:{nanos}:{}",
            self.root().display(),
            self.athlete(),
            std::process::id()
        );
        hex::encode(&Sha256::digest(seed.as_bytes())[..8])
    }

    /// Deletes the athlete's own key file and cached token, as they are
    /// removed.
    pub(crate) fn delete_garmin_key(&self) -> Result<()> {
        match (key_file_from_env(), default_key_dir()) {
            (None, Some(dir)) => self.delete_garmin_key_in(&dir),
            _ => Ok(()),
        }
    }

    fn delete_garmin_key_in(&self, dir: &Path) -> Result<()> {
        if let Some(serde_json::Value::String(name)) = self.athlete_setting(KEY_FILE_SETTING)?
            && own_key_file(&name)
        {
            let path = dir.join(name);
            credentials::delete(&path.with_extension("token.json"))?;
            credentials::delete(&path)?;
        }
        Ok(())
    }

    pub fn garmin_options(&self) -> Result<GarminSync> {
        self.athlete_setting(SETTING)?
            .map_or(Ok(GarminSync::default()), |v| {
                serde_json::from_value(v).map_err(|e| ServiceError::Invalid(e.to_string()))
            })
    }

    pub fn set_garmin_options(&self, options: &GarminSync) -> Result<()> {
        if options.interval_minutes < MIN_INTERVAL_MINUTES {
            return Err(ServiceError::Invalid(format!(
                "sync at most every {MIN_INTERVAL_MINUTES} minutes"
            )));
        }
        let value =
            serde_json::to_value(options).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_athlete_setting(SETTING, &value)
    }

    fn garmin_state(&self) -> Result<SyncState> {
        Ok(self
            .athlete_setting(STATE)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    fn set_garmin_state(&self, state: &SyncState) -> Result<()> {
        let value =
            serde_json::to_value(state).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_athlete_setting(STATE, &value)
    }

    /// The sync's status with `account`'s key.
    pub fn garmin_status(&self, account: Option<&GarminAccount>) -> Result<GarminStatus> {
        let state = self.garmin_state()?;
        let connected = account.is_some_and(GarminAccount::connected);
        let from_env = account.is_some_and(GarminAccount::key_from_env);
        let fetched = remote::fetched(&self.conn(), self.athlete(), PROVIDER)?.len();
        Ok(GarminStatus {
            connected,
            // The name was recorded with a kept key, whose account the
            // environment's may not be.
            account: state.account.filter(|_| connected && !from_env),
            key_path: account.map(|a| a.key_path().display().to_string()),
            key_env: from_env.then(|| KEY_ENV_VAR.to_string()),
            key_command: account.and_then(GarminAccount::key_command),
            last_sync: state.last_sync,
            last_error: state.last_error,
            fetched: fetched as u32,
        })
    }

    /// Records whose account the library is connected to (none when the
    /// key is forgotten), clearing the last sync's error.
    pub fn set_garmin_account(&self, account: Option<String>) -> Result<()> {
        let state = SyncState {
            account,
            last_error: None,
            ..self.garmin_state()?
        };
        self.set_garmin_state(&state)
    }

    /// Forgets which activities were fetched from `from` on (all when
    /// `None`), so the next sync fetches them again. Files already read
    /// are recognised and left alone; ones skipped for good stay skipped.
    pub fn garmin_fetch_again(&self, from: Option<NaiveDate>) -> Result<usize> {
        let from = from.map(|d| d.and_hms_opt(0, 0, 0).expect("midnight").and_utc());
        Ok(remote::forget(
            &self.conn(),
            self.athlete(),
            PROVIDER,
            from,
        )?)
    }

    /// Fetches the activities on Garmin Connect from `since` on (by
    /// default, from a little before the last sync) that this library has
    /// not fetched before, and reads them as the auto-import does.
    /// `progress` gets the activities fetched and to fetch.
    pub fn sync_garmin(
        &self,
        account: &GarminAccount,
        since: Option<NaiveDate>,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<GarminSyncReport> {
        let options = self.garmin_options()?;
        let mut state = self.garmin_state()?;
        let now = Utc::now();
        let from = since.unwrap_or_else(|| options.window_start(state.last_sync, now.date_naive()));
        let result = self.fetch_new(account, from, options.review, progress);
        match &result {
            Ok(sync) => {
                state.last_sync = Some(now);
                state.last_error = sync.stopped.clone().or_else(|| {
                    sync.reports.iter().find_map(|r| match &r.outcome {
                        ImportOutcome::Failed { error } => Some(format!("{}: {error}", r.path)),
                        _ => None,
                    })
                });
            }
            Err(e) => state.last_error = Some(e.to_string()),
        }
        self.set_garmin_state(&state)?;
        result
    }

    fn fetch_new(
        &self,
        account: &GarminAccount,
        from: NaiveDate,
        review: bool,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<GarminSyncReport> {
        let mut client = account.client()?;
        let listed = client.activities_since(from)?;
        let known = remote::fetched(&self.conn(), self.athlete(), PROVIDER)?;
        // Oldest first, as they happened.
        let new: Vec<ActivitySummary> = listed
            .into_iter()
            .rev()
            .filter(|a| !known.contains(&a.activity_id.to_string()))
            .collect();
        let mut sync = GarminSyncReport::default();
        progress(0, new.len());
        for (i, activity) in new.iter().enumerate() {
            match self.fetch_activity(&mut client, activity, review) {
                Ok(reports) => sync.reports.extend(reports),
                Err(e) => {
                    sync.stopped = Some(e.to_string());
                    break;
                }
            }
            progress(i + 1, new.len());
        }
        Ok(sync)
    }

    /// Downloads one activity's original file and reads it. Errors that
    /// stop the whole sync are returned; others are reported for the
    /// activity. It is recorded as fetched unless it is worth trying again.
    fn fetch_activity(
        &self,
        client: &mut Client<'_>,
        activity: &ActivitySummary,
        review: bool,
    ) -> std::result::Result<Vec<ImportReport>, harrier_garmin::Error> {
        let source = format!("Garmin Connect activity {}", activity.activity_id);
        let download = client
            .original(activity.activity_id)
            .and_then(archive::unpack);
        let (reports, settled) = match download {
            Err(e) if e.stops_sync() => return Err(e),
            // Activities without a file (entered by hand on Connect) are
            // not offered again.
            Err(e @ harrier_garmin::Error::Status { status: 404, .. }) => {
                (vec![failed(&source, &e)], true)
            }
            Err(e) => (vec![failed(&source, &e)], false),
            Ok(files) if files.is_empty() => {
                (vec![failed(&source, &"the download holds no file")], true)
            }
            Ok(files) => {
                let reports: Vec<ImportReport> = files
                    .iter()
                    .flat_map(|(_, bytes)| self.auto_import_bytes(bytes, &source, review))
                    .collect();
                let settled = !reports
                    .iter()
                    .any(|r| matches!(r.outcome, ImportOutcome::Failed { .. }));
                (reports, settled)
            }
        };
        if settled {
            let recorded = remote::record(
                &self.conn(),
                self.athlete(),
                PROVIDER,
                &activity.activity_id.to_string(),
                activity.start_utc(),
                Utc::now(),
            );
            if let Err(e) = recorded {
                return Ok(vec![failed(&source, &e)]);
            }
        }
        Ok(reports)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_garmin::{Request, Response};
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    const RIDE: &str = "20240920-091232-activity_17083981009.fit";
    const SKI: &str = "20250102-112940-activity_17896212725.fit";

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(harrier_fixtures::path("activities").join(name)).unwrap()
    }

    fn zipped(name: &str, data: &[u8]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut out);
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
        zip.finish().unwrap();
        out.into_inner()
    }

    /// A stand-in Garmin Connect: an activity list, original files by id
    /// (404 for others), and the requests it was sent.
    #[derive(Clone, Default)]
    struct Connect {
        list: Arc<Mutex<Vec<serde_json::Value>>>,
        files: Arc<Mutex<Vec<(u64, Response)>>>,
        sent: Arc<Mutex<Vec<Request>>>,
        /// Tokens answered with 401.
        refused: Arc<Mutex<Vec<String>>>,
    }

    impl Connect {
        fn refuse_token(&self, token: &str) {
            self.refused.lock().unwrap().push(token.into());
        }

        fn add(&self, id: u64, start: &str, file: Response) {
            self.list.lock().unwrap().insert(
                0,
                serde_json::json!({"activityId": id, "startTimeGMT": start}),
            );
            self.files.lock().unwrap().push((id, file));
        }

        fn downloads(&self) -> Vec<String> {
            self.sent
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.url.contains("/download-service/"))
                .map(|r| r.url.rsplit('/').next().unwrap().to_string())
                .collect()
        }

        /// Keys exchanged for tokens so far.
        fn exchanges(&self) -> usize {
            self.sent
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.url.contains("/personalapitoken-service/"))
                .count()
        }

        /// The token each request for data was sent with.
        fn bearers(&self) -> Vec<String> {
            self.sent
                .lock()
                .unwrap()
                .iter()
                .filter_map(|r| r.header_value("Authorization")?.strip_prefix("Bearer "))
                .map(str::to_string)
                .collect()
        }

        fn list_starts(&self) -> Vec<String> {
            self.sent
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.url.contains("/activitylist-service/"))
                .flat_map(|r| r.query.iter().filter(|(k, _)| k == "startDate"))
                .map(|(_, v)| v.clone())
                .collect()
        }
    }

    impl Transport for Connect {
        fn send(&self, r: &Request) -> harrier_garmin::Result<Response> {
            self.sent.lock().unwrap().push(r.clone());
            let answer = |status, body: Vec<u8>| Response { status, body };
            let bearer = r
                .header_value("Authorization")
                .and_then(|a| a.strip_prefix("Bearer "));
            if bearer.is_some_and(|t| self.refused.lock().unwrap().iter().any(|x| x == t)) {
                return Ok(answer(401, vec![]));
            }
            if r.url.contains("/activitylist-service/") {
                let start = r.query.iter().find(|(k, _)| k == "start").unwrap();
                let list = self.list.lock().unwrap();
                let page = if start.1 == "0" { list.clone() } else { vec![] };
                return Ok(answer(200, serde_json::to_vec(&page).unwrap()));
            }
            if r.url.contains("/userprofile-service/") {
                return Ok(answer(200, br#"{"displayName": "Ada"}"#.to_vec()));
            }
            if r.url.contains("/personalapitoken-service/") {
                // Keys `KEY` and `OTHER` work, each with a token of its own.
                return Ok(match r.header_value("Authorization") {
                    Some("ApiKey KEY") => answer(200, b"T1".to_vec()),
                    Some("ApiKey OTHER") => answer(200, b"T2".to_vec()),
                    _ => answer(401, vec![]),
                });
            }
            let id: u64 = r.url.rsplit('/').next().unwrap().parse().unwrap();
            let files = self.files.lock().unwrap();
            Ok(files
                .iter()
                .find(|(i, _)| *i == id)
                .map_or(answer(404, vec![]), |(_, r)| r.clone()))
        }
    }

    fn ok(body: Vec<u8>) -> Response {
        Response { status: 200, body }
    }

    /// A library, a Connect stand-in and an account with no key yet.
    fn setup() -> (tempfile::TempDir, Library, Connect, GarminAccount) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let connect = Connect::default();
        let account = GarminAccount::new(
            dir.path().join("config").join(KEY_FILE),
            Box::new(connect.clone()),
        );
        (dir, lib, connect, account)
    }

    /// Gives the account the key the stand-in accepts.
    fn connect_account(account: &GarminAccount) -> Option<String> {
        account.set_key("KEY").unwrap()
    }

    fn sync(lib: &Library, account: &GarminAccount) -> GarminSyncReport {
        lib.sync_garmin(account, None, &mut |_, _| {}).unwrap()
    }

    #[test]
    fn each_athlete_has_their_own_key_and_one_who_synced_takes_the_shared_one() {
        let dir = tempfile::tempdir().unwrap();
        let keys = dir.path().join("keys");
        std::fs::create_dir_all(&keys).unwrap();
        let me = Library::open(&dir.path().join("lib")).unwrap();
        let sam = me.for_athlete(me.create_athlete("Sam").unwrap().id);
        // As before keys were each athlete's: one key, and I synced.
        credentials::save_source(&keys.join(KEY_FILE), &KeySource::key("KEY")).unwrap();
        me.set_garmin_account(Some("Ada".into())).unwrap();

        let mine = me.garmin_account_in(&keys).unwrap();
        let theirs = sam.garmin_account_in(&keys).unwrap();
        assert_ne!(mine.key_path(), theirs.key_path());
        assert_eq!(mine.key_path().parent(), Some(keys.as_path()));
        let kept = |a: &GarminAccount| credentials::load_source(a.key_path()).unwrap();
        assert_eq!(
            kept(&mine),
            Some(KeySource::key("KEY")),
            "took the shared key"
        );
        assert_eq!(kept(&theirs), None, "Sam had not synced");
        assert!(keys.join(KEY_FILE).is_file(), "left for other libraries");
        let again = me.garmin_account_in(&keys).unwrap();
        assert_eq!(again.key_path(), mine.key_path(), "the same file each time");

        // A name in the library that is not one Harrier gives is not used.
        sam.set_athlete_setting(KEY_FILE_SETTING, &"../../.ssh/id_rsa".into())
            .unwrap();
        let name = sam.garmin_account_in(&keys).unwrap();
        let name = name.key_path().file_name().unwrap().to_str().unwrap();
        assert!(own_key_file(name), "{name}");

        me.delete_garmin_key_in(&keys).unwrap();
        assert!(!mine.key_path().exists());
        assert!(keys.join(KEY_FILE).is_file());
    }

    #[test]
    fn a_key_garmin_accepts_is_kept_and_names_the_account() {
        let (_dir, lib, connect, account) = setup();
        assert!(!account.connected());
        assert!(matches!(
            lib.sync_garmin(&account, None, &mut |_, _| {}),
            Err(ServiceError::Garmin(harrier_garmin::Error::NoKey))
        ));
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert!(!status.connected);
        assert!(status.last_error.unwrap().contains("Personal API key"));

        assert!(account.set_key("  ").is_err());
        assert!(matches!(
            account.set_key("WRONG"),
            Err(ServiceError::Garmin(harrier_garmin::Error::KeyRefused))
        ));
        assert!(!account.connected(), "a refused key is not kept");

        assert_eq!(account.set_key(" KEY\n").unwrap().as_deref(), Some("Ada"));
        assert!(account.connected());
        assert_eq!(
            credentials::load_source(account.key_path()).unwrap(),
            Some(KeySource::key("KEY"))
        );
        lib.set_garmin_account(Some("Ada".into())).unwrap();
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert!(status.connected && status.last_error.is_none());
        assert_eq!(status.account.as_deref(), Some("Ada"));
        assert_eq!(status.key_env, None);

        // The cached token is used, not exchanged again.
        let before = connect.exchanges();
        sync(&lib, &account);
        assert_eq!(connect.exchanges(), before);
        assert_eq!(connect.bearers().last().map(String::as_str), Some("T1"));

        account.forget_key().unwrap();
        assert!(!account.token_path().exists());
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert!(!status.connected);
        assert_eq!(status.account, None);
    }

    #[test]
    fn a_key_from_the_environment_takes_the_kept_ones_place_and_is_never_written() {
        let (dir, lib, connect, account) = setup();
        connect_account(&account);
        lib.set_garmin_account(Some("Ada".into())).unwrap();
        let account = account.with_env_key(Some("OTHER".into()));
        assert!(account.connected() && account.key_from_env());
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert_eq!(status.key_env.as_deref(), Some(KEY_ENV_VAR));
        assert_eq!(status.account, None, "perhaps not the kept key's account");
        assert!(account.set_key("KEY").is_err(), "changed where it is set");

        // The kept key's token is not used with the environment's key, and
        // the environment's key is cached by fingerprint only.
        let before = connect.exchanges();
        sync(&lib, &account);
        assert_eq!(connect.exchanges(), before + 1);
        assert_eq!(connect.bearers().last().map(String::as_str), Some("T2"));
        sync(&lib, &account);
        assert_eq!(connect.exchanges(), before + 1, "its token is cached");
        for file in std::fs::read_dir(dir.path().join("config")).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!text.contains("OTHER"), "{text}");
        }
        assert_eq!(
            credentials::load_source(account.key_path()).unwrap(),
            Some(KeySource::key("KEY")),
            "the kept key stays for when the environment has none"
        );

        // A reference the password manager never resolved.
        let unresolved = account.with_env_key(Some("pass://Personal/Garmin/key".into()));
        assert!(!unresolved.connected());
        let e = lib
            .sync_garmin(&unresolved, None, &mut |_, _| {})
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("secret reference") && e.contains("pass-cli run"),
            "{e}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_key_command_runs_only_when_a_new_token_is_needed() {
        let (dir, lib, connect, account) = setup();
        assert!(account.set_key_command(" ").is_err());
        let e = account.set_key_command("exit 2").unwrap_err().to_string();
        assert!(e.contains("command") && e.contains('2'), "{e}");
        assert!(account.set_key_command("printf WRONG").is_err());
        assert!(
            !account.connected(),
            "a command giving no good key is not kept"
        );

        // The command counts its runs in a file.
        let runs = dir.path().join("runs");
        let command = format!("echo run >> '{}'; printf KEY", runs.display());
        let count = || {
            std::fs::read_to_string(&runs)
                .map(|t| t.lines().count())
                .unwrap_or(0)
        };
        assert_eq!(
            account.set_key_command(&command).unwrap().as_deref(),
            Some("Ada")
        );
        assert_eq!(count(), 1);
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert!(status.connected);
        assert_eq!(status.key_command.as_deref(), Some(command.as_str()));

        // Syncs use the cached token, without running it.
        sync(&lib, &account);
        sync(&lib, &account);
        assert_eq!(count(), 1);
        assert_eq!(connect.bearers().last().map(String::as_str), Some("T1"));
        // A refused token runs it again.
        credentials::save_token(
            &account.token_path(),
            &KeySource::command(&command),
            "STALE",
        )
        .unwrap();
        connect.refuse_token("STALE");
        sync(&lib, &account);
        assert_eq!(count(), 2);
        for file in std::fs::read_dir(dir.path().join("config")).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!text.contains("\"KEY\""), "no key is kept: {text}");
        }

        // Its failure stops the sync and shows.
        credentials::save_source(account.key_path(), &KeySource::command("exit 4")).unwrap();
        assert!(lib.sync_garmin(&account, None, &mut |_, _| {}).is_err());
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert!(
            status
                .last_error
                .unwrap()
                .contains("command for the Garmin Connect key")
        );

        account.forget_key().unwrap();
        assert_eq!(lib.garmin_status(Some(&account)).unwrap().key_command, None);
    }

    #[test]
    fn the_sign_in_tokens_of_earlier_versions_are_deleted() {
        let (dir, _lib, connect, _account) = setup();
        let legacy = dir.path().join("config").join(LEGACY_TOKENS_FILE);
        let account = GarminAccount {
            legacy_tokens: Some(legacy.clone()),
            ..GarminAccount::new(dir.path().join("config").join(KEY_FILE), Box::new(connect))
        };
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(&legacy, r#"{"di_token": "a.b.c"}"#).unwrap();
        assert!(account.set_key("WRONG").is_err());
        assert!(legacy.exists(), "kept until a key works");
        connect_account(&account);
        assert!(!legacy.exists());
    }

    #[test]
    fn fetches_new_activities_once_for_review() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, connect, account) = setup();
        connect_account(&account);
        let today = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        connect.add(1, &today, ok(zipped("1_ACTIVITY.fit", &fixture(RIDE))));
        connect.add(2, &today, ok(fixture(SKI)));

        let first = sync(&lib, &account);
        assert_eq!(first.stopped, None);
        assert_eq!(first.reports.len(), 2);
        assert!(
            first
                .reports
                .iter()
                .all(|r| matches!(r.outcome, ImportOutcome::Staged { .. })),
            "{:?}",
            first.reports
        );
        assert_eq!(first.reports[0].path, "Garmin Connect activity 1");
        assert_eq!(lib.staged().unwrap().len(), 2);
        assert_eq!(connect.downloads(), ["1", "2"], "oldest first");

        // Nothing new: nothing downloaded.
        assert!(sync(&lib, &account).reports.is_empty());
        assert_eq!(connect.downloads().len(), 2);
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert_eq!(status.fetched, 2);
        assert!(status.last_sync.is_some());

        // Fetching again finds the files already read.
        assert_eq!(lib.garmin_fetch_again(None).unwrap(), 2);
        let again = sync(&lib, &account);
        assert!(
            again
                .reports
                .iter()
                .all(|r| matches!(r.outcome, ImportOutcome::Duplicate { .. }))
        );
    }

    #[test]
    fn without_review_activities_are_imported() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, connect, account) = setup();
        connect_account(&account);
        lib.set_garmin_options(&GarminSync {
            review: false,
            ..Default::default()
        })
        .unwrap();
        connect.add(5, "2026-01-01 08:00:00", ok(fixture(SKI)));
        let r = sync(&lib, &account);
        assert!(matches!(
            r.reports[0].outcome,
            ImportOutcome::Imported { .. }
        ));
        assert_eq!(lib.list_activities(&Default::default()).unwrap().len(), 1);
    }

    #[test]
    fn activities_without_a_file_are_reported_once_and_failures_retried() {
        let (_dir, lib, connect, account) = setup();
        connect_account(&account);
        connect.add(
            1,
            "2026-01-01 08:00:00",
            Response {
                status: 404,
                body: vec![],
            },
        );
        connect.add(
            2,
            "2026-01-01 09:00:00",
            Response {
                status: 500,
                body: vec![],
            },
        );
        let first = sync(&lib, &account);
        assert_eq!(first.reports.len(), 2);
        assert!(
            first
                .reports
                .iter()
                .all(|r| matches!(r.outcome, ImportOutcome::Failed { .. }))
        );
        assert!(
            lib.garmin_status(Some(&account))
                .unwrap()
                .last_error
                .unwrap()
                .contains("activity 1")
        );
        sync(&lib, &account);
        assert_eq!(connect.downloads(), ["1", "2", "2"]);
    }

    #[test]
    fn rate_limiting_stops_the_sync_keeping_what_was_read() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, connect, account) = setup();
        connect_account(&account);
        connect.add(1, "2026-01-01 08:00:00", ok(fixture(SKI)));
        connect.add(
            2,
            "2026-01-01 09:00:00",
            Response {
                status: 429,
                body: vec![],
            },
        );
        connect.add(3, "2026-01-01 10:00:00", ok(fixture(RIDE)));
        let r = sync(&lib, &account);
        assert_eq!(r.reports.len(), 1);
        assert!(r.stopped.as_deref().unwrap().contains("limiting"));
        assert_eq!(connect.downloads(), ["1", "2"]);
        assert_eq!(lib.garmin_status(Some(&account)).unwrap().fetched, 1);
    }

    #[test]
    fn syncs_look_back_from_the_last_one_within_the_options() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 30).unwrap();
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        let options = GarminSync::default();
        assert_eq!(options.window_start(None, today), d(5, 31));
        let last = d(6, 20).and_hms_opt(12, 0, 0).unwrap().and_utc();
        assert_eq!(options.window_start(Some(last), today), d(6, 6));
        let since = GarminSync {
            since: Some(d(6, 10)),
            ..options
        };
        assert_eq!(since.window_start(Some(last), today), d(6, 10));
        assert_eq!(since.window_start(None, today), d(6, 10));

        let (_dir, lib, connect, account) = setup();
        connect_account(&account);
        lib.sync_garmin(&account, Some(d(1, 2)), &mut |_, _| {})
            .unwrap();
        assert_eq!(connect.list_starts(), ["2026-01-02"]);
    }

    #[test]
    fn options_are_checked_and_say_how_often_to_sync() {
        let (_dir, lib, _c, _a) = setup();
        let options = lib.garmin_options().unwrap();
        assert_eq!(options, GarminSync::default());
        assert_eq!(options.every(), None);
        let on = GarminSync {
            enabled: true,
            interval_minutes: 30,
            ..options
        };
        lib.set_garmin_options(&on).unwrap();
        assert_eq!(lib.garmin_options().unwrap(), on);
        assert_eq!(on.every(), Some(std::time::Duration::from_secs(1800)));
        assert!(
            lib.set_garmin_options(&GarminSync {
                interval_minutes: 5,
                ..on
            })
            .is_err()
        );
    }
}
