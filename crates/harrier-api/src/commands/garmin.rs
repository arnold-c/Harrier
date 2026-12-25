//! Garmin Connect: the Personal API key, the sync options and syncing;
//! see `harrier_service::garmin`.

use chrono::NaiveDate;
use harrier_service::garmin::{GarminAccount, GarminStatus, GarminSync};
use harrier_service::jobs::Job;

use crate::{AppResult, Session};

fn status(state: &Session) -> AppResult<GarminStatus> {
    let account = GarminAccount::default_account().ok();
    Ok(state.lib.garmin_status(account.as_ref())?)
}

commands! {
    /// Whether Harrier has a Garmin Connect Personal API key, and how the
    /// last sync went.
    fn garmin_status(state: &Session) -> AppResult<GarminStatus> {
        status(state)
    }

    fn garmin_get(state: &Session) -> AppResult<GarminSync> {
        Ok(state.lib.garmin_options()?)
    }

    /// Saves the sync options and syncs on their schedule; turning automatic
    /// sync on syncs now.
    fn garmin_set(state: &Session, garmin: GarminSync) -> AppResult<()> {
        let was_on = state.lib.garmin_options()?.enabled;
        state.lib.set_garmin_options(&garmin)?;
        state.schedule_garmin(&garmin);
        if garmin.enabled && !was_on {
            state.sync_garmin_if_connected();
        }
        Ok(())
    }

    /// Fetches new activities now, from `since` on when given (otherwise from
    /// a little before the last sync). Returns the job id.
    fn garmin_sync(state: &Session, since: Option<NaiveDate>) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::SyncGarmin { since }) as u32)
    }

    /// Forgets which activities were fetched from `since` on (all when
    /// `null`), so the next sync fetches them again. Returns how many.
    fn garmin_fetch_again(state: &Session, since: Option<NaiveDate>) -> AppResult<u32> {
        Ok(state.lib.garmin_fetch_again(since)? as u32)
    }

    /// Keeps the Personal API key created on Garmin Connect, once Garmin
    /// accepts it, and syncs if automatic sync is on.
    fn garmin_set_key(state: &Session, key: String) -> AppResult<GarminStatus> {
        let name = GarminAccount::default_account()?.set_key(&key)?;
        state.lib.set_garmin_account(name)?;
        state.sync_garmin_if_enabled();
        status(state)
    }

    /// Gets the Personal API key from `command` from now on, such as a
    /// password manager's `pass-cli item view pass://…`, once the key it
    /// prints is accepted; syncs if automatic sync is on. The command runs
    /// now, then only when a new token is needed. A server refuses it.
    fn garmin_set_key_command(state: &Session, command: String) -> AppResult<GarminStatus> {
        let name = GarminAccount::default_account()?.set_key_command(&command)?;
        state.lib.set_garmin_account(name)?;
        state.sync_garmin_if_enabled();
        status(state)
    }

    /// Forgets the Personal API key. Garmin keeps it until it expires or is
    /// deleted on Garmin Connect.
    fn garmin_forget_key(state: &Session) -> AppResult<GarminStatus> {
        GarminAccount::default_account()?.forget_key()?;
        state.lib.set_garmin_account(None)?;
        status(state)
    }
}
