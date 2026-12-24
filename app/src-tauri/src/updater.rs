//! Updates to the app itself: a check at launch, and Check for Updates… in
//! the app menu. A newer release found in the latest GitHub release's
//! `latest.json` (`plugins.updater` in tauri.conf.json, written by the
//! release workflow) is offered in a dialog; accepting downloads it,
//! verifies its signature against the public key built into the app,
//! replaces the app and restarts. harrier-server is not touched: Homebrew
//! updates it.

use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::SeqCst;

use tauri::AppHandle;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The app menu item's id.
pub const CHECK_FOR_UPDATES: &str = "check-for-updates";

/// Who asked for the check: the launch, which stays quiet unless there is
/// an update, or the menu, which always answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    AtLaunch,
    FromMenu,
}

/// Set while a check, download or install runs, so a second one waits
/// its turn by not starting.
static CHECKING: AtomicBool = AtomicBool::new(false);

/// Checks for an update off the main thread and offers to install it.
/// Debug builds skip the check at launch, so `just dev` stays quiet.
pub fn check(app: &AppHandle, asked: Asked) {
    if asked == Asked::AtLaunch && cfg!(debug_assertions) {
        return;
    }
    if CHECKING.swap(true, SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(why) = check_and_offer(&app, asked) {
            match asked {
                Asked::AtLaunch => eprintln!("Harrier: checking for updates: {why}"),
                Asked::FromMenu => tell(&app, "Update failed", &why, MessageDialogKind::Error),
            }
        }
        CHECKING.store(false, SeqCst);
    });
}

fn check_and_offer(app: &AppHandle, asked: Asked) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let found = tauri::async_runtime::block_on(updater.check())
        .map_err(|e| format!("Harrier could not check for updates: {e}."))?;
    match found {
        Some(update) if offer(app, &update) => install(app, &update),
        Some(_) => Ok(()),
        None => {
            if asked == Asked::FromMenu {
                let message = format!(
                    "Harrier {} is the latest version.",
                    app.package_info().version
                );
                tell(app, "You're up to date", &message, MessageDialogKind::Info);
            }
            Ok(())
        }
    }
}

/// Asks whether to install the update now.
fn offer(app: &AppHandle, update: &Update) -> bool {
    app.dialog()
        .message(offer_message(update))
        .title("Update available")
        .kind(MessageDialogKind::Info)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Install and Restart".into(),
            "Later".into(),
        ))
        .blocking_show()
}

fn offer_message(update: &Update) -> String {
    let notes = update
        .body
        .as_deref()
        .map(str::trim)
        .filter(|notes| !notes.is_empty())
        .map(|notes| format!("\n\n{notes}"))
        .unwrap_or_default();
    format!(
        "Harrier {} is available; you have {}.{notes}",
        update.version, update.current_version
    )
}

/// Downloads, verifies and installs the update, then restarts into it.
/// A restart skips the backup on close (see `lib.rs`), as connecting to a
/// server does.
fn install(app: &AppHandle, update: &Update) -> Result<(), String> {
    tauri::async_runtime::block_on(update.download_and_install(|_, _| {}, || {}))
        .map_err(|e| format!("Harrier could not install version {}: {e}.", update.version))?;
    app.restart();
}

fn tell(app: &AppHandle, title: &str, message: &str, kind: MessageDialogKind) {
    app.dialog()
        .message(message)
        .title(title)
        .kind(kind)
        .blocking_show();
}
