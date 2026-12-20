//! Syncing activities from Garmin Connect: new activities' original files
//! are downloaded and read as the auto-import reads files from a watched
//! folder, so they wait for review (or are imported at once), match
//! recordings of the same session from other devices, and stay away once
//! skipped for good or deleted.
//!
//! The sign-in is the user's, not the library's: its tokens live in one
//! file ([`default_tokens_path`]) that is not part of any library, so
//! every library on the computer can sync from the same account. What
//! each library fetched, its options and when it last synced are its own.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use harrier_garmin::{ActivitySummary, Client, Ticket, Tokens, Transport, archive, tokens};
use harrier_store::remote;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::{DEFAULT_FOLDER, adopt_file, application_support};
use crate::{BUNDLE_ID, ImportOutcome, ImportReport, Library, Result, ServiceError};

/// The setting the options are kept under.
pub const SETTING: &str = "garmin";
/// The setting the sync's own record is kept under.
const STATE: &str = "garmin_state";
/// The provider fetched activities are recorded under.
pub const PROVIDER: &str = "garmin";
/// The variable naming another token file, for development and tests.
pub const TOKENS_ENV: &str = "HARRIER_GARMIN_TOKENS";
/// The token file's name.
pub const TOKENS_FILE: &str = "garmin_tokens.json";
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
    /// Whose account the library was last signed in to, as Garmin names
    /// it.
    account: Option<String>,
    last_sync: Option<DateTime<Utc>>,
    last_error: Option<String>,
}

/// The sync as the settings show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GarminStatus {
    pub signed_in: bool,
    pub account: Option<String>,
    /// Where the tokens are kept.
    pub tokens_path: Option<String>,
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

/// The token file: `HARRIER_GARMIN_TOKENS`, else in [`crate::app_dir`] on
/// macOS (see [`macos_tokens_path`]) or `$XDG_CONFIG_HOME/harrier`
/// elsewhere. It is not one of a library's entries, so backups never
/// carry it and resetting a library keeps it.
pub fn default_tokens_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(TOKENS_ENV).filter(|v| !v.is_empty()) {
        return Some(p.into());
    }
    if cfg!(target_os = "macos") {
        return Some(macos_tokens_path(&application_support()?));
    }
    let home = PathBuf::from(std::env::var_os("HOME").filter(|v| !v.is_empty())?);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from);
    Some(config.join("harrier").join(TOKENS_FILE))
}

/// The token file in `support`'s `Harrier` folder, moved there from the
/// bundle-id folder earlier versions kept it in.
fn macos_tokens_path(support: &Path) -> PathBuf {
    adopt_file(
        &support.join(BUNDLE_ID).join(TOKENS_FILE),
        &support.join(DEFAULT_FOLDER).join(TOKENS_FILE),
    )
}

/// A Garmin Connect sign-in: where its tokens are kept, and how Garmin is
/// reached.
pub struct GarminAccount {
    tokens: PathBuf,
    transport: Box<dyn Transport>,
}

impl GarminAccount {
    pub fn new(tokens: PathBuf, transport: Box<dyn Transport>) -> Self {
        Self { tokens, transport }
    }

    /// The account in the default token file, over HTTPS.
    pub fn default_account() -> Result<Self> {
        let path = default_tokens_path().ok_or_else(|| {
            ServiceError::Invalid(format!(
                "no home folder for the Garmin Connect tokens; set {TOKENS_ENV}"
            ))
        })?;
        Ok(Self::new(path, Box::new(harrier_garmin::Http::default())))
    }

    pub fn tokens_path(&self) -> &Path {
        &self.tokens
    }

    /// Whether there are tokens to sync with. Garmin may still refuse
    /// them.
    pub fn signed_in(&self) -> bool {
        matches!(tokens::load(&self.tokens), Ok(Some(_)))
    }

    /// A client with these tokens that saves them whenever they are
    /// refreshed.
    fn client_with(&self, tokens: Tokens) -> Client<'_> {
        let path = self.tokens.clone();
        Client::new(self.transport.as_ref(), tokens).on_refresh(move |t| tokens::save(&path, t))
    }

    fn client(&self) -> Result<Client<'_>> {
        let tokens = tokens::load(&self.tokens)?.ok_or(harrier_garmin::Error::SignedOut)?;
        Ok(self.client_with(tokens))
    }

    /// The user's name, as Garmin gives it, checking the tokens work.
    fn verify(&self, tokens: Tokens) -> Result<Option<String>> {
        let profile = self.client_with(tokens).profile()?;
        Ok(profile.name().map(str::to_string))
    }

    /// Trades the ticket from Garmin's sign-in page for tokens and keeps
    /// them. Returns the user's name.
    pub fn sign_in(&self, ticket: &Ticket) -> Result<Option<String>> {
        let tokens = harrier_garmin::exchange_ticket(self.transport.as_ref(), ticket)?;
        tokens::save(&self.tokens, &tokens)?;
        // Signed in even if the name cannot be had just now.
        Ok(self.verify(tokens).unwrap_or(None))
    }

    /// Signs in with the tokens another program saved, such as
    /// python-garminconnect's `garmin_tokens.json` (or a folder holding
    /// it), once Garmin accepts them. Returns the user's name.
    ///
    /// Each program then refreshes its own copy; should Garmin retire the
    /// refresh token one of them used, that one has to sign in again.
    pub fn use_tokens_from(&self, file: &Path) -> Result<Option<String>> {
        let file = if file.is_dir() {
            file.join(TOKENS_FILE)
        } else {
            file.to_path_buf()
        };
        let tokens = tokens::load(&file)?.ok_or_else(|| {
            ServiceError::Invalid(format!("no Garmin Connect tokens in {}", file.display()))
        })?;
        tokens::save(&self.tokens, &tokens)?;
        match self.verify(tokens) {
            Ok(name) => Ok(name),
            Err(e) => {
                let _ = tokens::delete(&self.tokens);
                Err(e)
            }
        }
    }

    /// Forgets the tokens.
    pub fn sign_out(&self) -> Result<()> {
        Ok(tokens::delete(&self.tokens)?)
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
    pub fn garmin_options(&self) -> Result<GarminSync> {
        self.setting(SETTING)?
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
        self.set_setting(SETTING, &value)
    }

    fn garmin_state(&self) -> Result<SyncState> {
        Ok(self
            .setting(STATE)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    fn set_garmin_state(&self, state: &SyncState) -> Result<()> {
        let value =
            serde_json::to_value(state).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_setting(STATE, &value)
    }

    /// The sync's status with `account`'s sign-in.
    pub fn garmin_status(&self, account: Option<&GarminAccount>) -> Result<GarminStatus> {
        let state = self.garmin_state()?;
        let signed_in = account.is_some_and(GarminAccount::signed_in);
        let fetched = remote::fetched(&self.conn(), self.athlete(), PROVIDER)?.len();
        Ok(GarminStatus {
            signed_in,
            account: state.account.filter(|_| signed_in),
            tokens_path: account.map(|a| a.tokens_path().display().to_string()),
            last_sync: state.last_sync,
            last_error: state.last_error,
            fetched: fetched as u32,
        })
    }

    /// Records whose account the library is signed in to (none when signed
    /// out), clearing the last sync's error.
    pub fn garmin_signed_in(&self, account: Option<String>) -> Result<()> {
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
        std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../test-files/activities")
                .join(name),
        )
        .unwrap()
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
    }

    impl Connect {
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
            if r.url.contains("/activitylist-service/") {
                let start = r.query.iter().find(|(k, _)| k == "start").unwrap();
                let list = self.list.lock().unwrap();
                let page = if start.1 == "0" { list.clone() } else { vec![] };
                return Ok(answer(200, serde_json::to_vec(&page).unwrap()));
            }
            if r.url.contains("/userprofile-service/") {
                return Ok(answer(200, br#"{"fullName": "Ada"}"#.to_vec()));
            }
            if r.url.contains("/oauth/token") {
                let body = serde_json::json!({"access_token": "A", "refresh_token": "R"});
                return Ok(answer(200, body.to_string().into_bytes()));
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

    /// A library, a Connect stand-in and an account signed in to it.
    fn setup() -> (tempfile::TempDir, Library, Connect, GarminAccount) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let connect = Connect::default();
        let account = GarminAccount::new(
            dir.path().join("config/garmin_tokens.json"),
            Box::new(connect.clone()),
        );
        (dir, lib, connect, account)
    }

    fn sign_in(account: &GarminAccount) -> Option<String> {
        account
            .sign_in(&Ticket {
                ticket: "ST-1".into(),
                service_url: harrier_garmin::sign_in::service_url(),
            })
            .unwrap()
    }

    fn sync(lib: &Library, account: &GarminAccount) -> GarminSyncReport {
        lib.sync_garmin(account, None, &mut |_, _| {}).unwrap()
    }

    #[test]
    fn signing_in_keeps_the_tokens_and_names_the_account() {
        let (_dir, lib, _connect, account) = setup();
        assert!(!account.signed_in());
        assert!(matches!(
            lib.sync_garmin(&account, None, &mut |_, _| {}),
            Err(ServiceError::Garmin(harrier_garmin::Error::SignedOut))
        ));
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert!(!status.signed_in);
        assert!(status.last_error.unwrap().contains("sign in"));

        assert_eq!(sign_in(&account).as_deref(), Some("Ada"));
        assert!(account.signed_in());
        lib.garmin_signed_in(Some("Ada".into())).unwrap();
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert!(status.signed_in && status.last_error.is_none());
        assert_eq!(status.account.as_deref(), Some("Ada"));

        account.sign_out().unwrap();
        let status = lib.garmin_status(Some(&account)).unwrap();
        assert!(!status.signed_in);
        assert_eq!(status.account, None);
    }

    #[test]
    fn fetches_new_activities_once_for_review() {
        let (_dir, lib, connect, account) = setup();
        sign_in(&account);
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
        let (_dir, lib, connect, account) = setup();
        sign_in(&account);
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
        sign_in(&account);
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
    fn a_refused_session_stops_the_sync_keeping_what_was_read() {
        let (_dir, lib, connect, account) = setup();
        sign_in(&account);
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
        sign_in(&account);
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

    #[test]
    fn macos_tokens_move_from_the_bundle_id_folder_once() {
        let support = tempfile::tempdir().unwrap();
        let new = support.path().join("Harrier").join(TOKENS_FILE);
        let old = support.path().join(BUNDLE_ID).join(TOKENS_FILE);
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "old").unwrap();
        assert_eq!(macos_tokens_path(support.path()), new);
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "old");
        assert!(!old.exists());
    }

    #[test]
    fn uses_tokens_another_program_saved() {
        let (dir, _lib, _connect, account) = setup();
        let python = dir.path().join(".garminconnect");
        std::fs::create_dir_all(&python).unwrap();
        std::fs::write(
            python.join(TOKENS_FILE),
            r#"{"di_token": "a.b.c", "di_refresh_token": "r", "di_client_id": "C"}"#,
        )
        .unwrap();
        assert_eq!(
            account.use_tokens_from(&python).unwrap().as_deref(),
            Some("Ada")
        );
        assert!(account.signed_in());
        assert!(
            account
                .use_tokens_from(&dir.path().join("missing.json"))
                .is_err()
        );
    }
}
