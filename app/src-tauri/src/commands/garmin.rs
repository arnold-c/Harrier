//! Garmin Connect: signing in on Garmin's own page, the sync options and
//! syncing. See `harrier_service::garmin`.

use std::path::PathBuf;
use std::sync::mpsc;

use chrono::NaiveDate;
use harrier_garmin::sign_in::{self, Ticket};
use harrier_service::garmin::{GarminAccount, GarminStatus, GarminSync};
use harrier_service::jobs::Job;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_specta::Event;

use crate::error::AppResult;
use crate::state::AppState;

/// The sign-in window's label. It shows Garmin's page, and the
/// capabilities grant IPC to the main window only, so the page cannot
/// reach the app.
const SIGN_IN_WINDOW: &str = "garmin-sign-in";

/// How a sign-in on Garmin's page ended: signed in (as `account`, when
/// Garmin gave a name), failed with `error`, or cancelled by closing the
/// window (neither).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct GarminSignIn {
    pub signed_in: bool,
    pub account: Option<String>,
    pub error: Option<String>,
}

fn status(state: &AppState) -> AppResult<GarminStatus> {
    let account = GarminAccount::default_account().ok();
    Ok(state.lib.garmin_status(account.as_ref())?)
}

/// Whether Harrier is signed in to Garmin Connect, and how the last sync
/// went.
#[tauri::command(async)]
#[specta::specta]
pub fn garmin_status(state: State<'_, AppState>) -> AppResult<GarminStatus> {
    status(&state)
}

#[tauri::command(async)]
#[specta::specta]
pub fn garmin_get(state: State<'_, AppState>) -> AppResult<GarminSync> {
    Ok(state.lib.garmin_options()?)
}

/// Saves the sync options and syncs on their schedule; turning automatic
/// sync on syncs now.
#[tauri::command(async)]
#[specta::specta]
pub fn garmin_set(state: State<'_, AppState>, garmin: GarminSync) -> AppResult<()> {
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
#[tauri::command(async)]
#[specta::specta]
pub fn garmin_sync(state: State<'_, AppState>, since: Option<NaiveDate>) -> AppResult<u32> {
    Ok(state.jobs.submit(Job::SyncGarmin { since }) as u32)
}

/// Forgets which activities were fetched from `since` on (all when
/// `null`), so the next sync fetches them again. Returns how many.
#[tauri::command(async)]
#[specta::specta]
pub fn garmin_fetch_again(state: State<'_, AppState>, since: Option<NaiveDate>) -> AppResult<u32> {
    Ok(state.lib.garmin_fetch_again(since)? as u32)
}

/// Signs in with the tokens python-garminconnect saved (its
/// `garmin_tokens.json`, or the folder holding it).
#[tauri::command(async)]
#[specta::specta]
pub fn garmin_use_tokens(state: State<'_, AppState>, path: PathBuf) -> AppResult<GarminStatus> {
    let account = GarminAccount::default_account()?;
    let name = account.use_tokens_from(&path)?;
    state.lib.garmin_signed_in(name)?;
    state.sync_garmin_if_enabled();
    status(&state)
}

#[tauri::command(async)]
#[specta::specta]
pub fn garmin_sign_out(state: State<'_, AppState>) -> AppResult<GarminStatus> {
    GarminAccount::default_account()?.sign_out()?;
    state.lib.garmin_signed_in(None)?;
    status(&state)
}

/// Opens Garmin's sign-in page in a window of its own. Once the user has
/// signed in there, the window closes and a `GarminSignIn` event says how
/// it went; closing the window cancels.
#[tauri::command(async)]
#[specta::specta]
pub fn garmin_sign_in(app: AppHandle) -> AppResult<()> {
    if let Some(window) = app.get_webview_window(SIGN_IN_WINDOW) {
        window.set_focus()?;
        return Ok(());
    }
    let (tx, rx) = mpsc::channel::<Option<Ticket>>();
    let on_ticket = tx.clone();
    let window = WebviewWindowBuilder::new(
        &app,
        SIGN_IN_WINDOW,
        WebviewUrl::External(sign_in::page_url()),
    )
    .title("Sign in to Garmin Connect")
    .inner_size(520.0, 760.0)
    .center()
    // The page ends by loading its service URL with the ticket; that
    // load is stopped, so the ticket goes nowhere else.
    .on_navigation(move |url| match sign_in::ticket_in(url) {
        Some(ticket) => {
            let _ = on_ticket.send(Some(ticket));
            false
        }
        None => true,
    })
    .build()?;
    window.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            let _ = tx.send(None);
        }
    });
    std::thread::spawn(move || {
        let outcome = match rx.recv() {
            Ok(Some(ticket)) => finish_sign_in(&app, &ticket),
            _ => GarminSignIn {
                signed_in: false,
                account: None,
                error: None,
            },
        };
        if let Some(window) = app.get_webview_window(SIGN_IN_WINDOW) {
            let _ = window.close();
        }
        let _ = outcome.emit(&app);
    });
    Ok(())
}

/// Trades the ticket for tokens, records whose account it is and, with
/// automatic sync on, syncs.
fn finish_sign_in(app: &AppHandle, ticket: &Ticket) -> GarminSignIn {
    let state = app.state::<AppState>();
    let signed_in = GarminAccount::default_account()
        .and_then(|account| account.sign_in(ticket))
        .and_then(|name| state.lib.garmin_signed_in(name.clone()).map(|_| name));
    match signed_in {
        Ok(account) => {
            state.sync_garmin_if_enabled();
            GarminSignIn {
                signed_in: true,
                account,
                error: None,
            }
        }
        Err(e) => GarminSignIn {
            signed_in: false,
            account: None,
            error: Some(e.to_string()),
        },
    }
}
