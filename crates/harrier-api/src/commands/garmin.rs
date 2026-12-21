//! Garmin Connect: the sync options and syncing. Signing in on Garmin's
//! own page is the desktop app's; see `harrier_service::garmin`.

use std::path::PathBuf;

use chrono::NaiveDate;
use harrier_service::garmin::{GarminAccount, GarminStatus, GarminSync};
use harrier_service::jobs::Job;

use crate::{AppResult, Host};

fn status(state: &Host) -> AppResult<GarminStatus> {
    let account = GarminAccount::default_account().ok();
    Ok(state.lib.garmin_status(account.as_ref())?)
}

commands! {
    /// Whether Harrier is signed in to Garmin Connect, and how the last sync
    /// went.
    fn garmin_status(state: &Host) -> AppResult<GarminStatus> {
        status(state)
    }

    fn garmin_get(state: &Host) -> AppResult<GarminSync> {
        Ok(state.lib.garmin_options()?)
    }

    /// Saves the sync options and syncs on their schedule; turning automatic
    /// sync on syncs now.
    fn garmin_set(state: &Host, garmin: GarminSync) -> AppResult<()> {
        let was_on = state.lib.garmin_options()?.enabled;
        state.lib.set_garmin_options(&garmin)?;
        state.schedule_garmin(&garmin);
        if garmin.enabled && !was_on {
            state.sync_garmin_if_signed_in();
        }
        Ok(())
    }

    /// Fetches new activities now, from `since` on when given (otherwise from
    /// a little before the last sync). Returns the job id.
    fn garmin_sync(state: &Host, since: Option<NaiveDate>) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::SyncGarmin { since }) as u32)
    }

    /// Forgets which activities were fetched from `since` on (all when
    /// `null`), so the next sync fetches them again. Returns how many.
    fn garmin_fetch_again(state: &Host, since: Option<NaiveDate>) -> AppResult<u32> {
        Ok(state.lib.garmin_fetch_again(since)? as u32)
    }

    /// Signs in with the tokens python-garminconnect saved (its
    /// `garmin_tokens.json`, or the folder holding it).
    fn garmin_use_tokens(state: &Host, path: PathBuf) -> AppResult<GarminStatus> {
        let account = GarminAccount::default_account()?;
        let name = account.use_tokens_from(&path)?;
        state.lib.garmin_signed_in(name)?;
        state.sync_garmin_if_enabled();
        status(state)
    }

    fn garmin_sign_out(state: &Host) -> AppResult<GarminStatus> {
        GarminAccount::default_account()?.sign_out()?;
        state.lib.garmin_signed_in(None)?;
        status(state)
    }
}
