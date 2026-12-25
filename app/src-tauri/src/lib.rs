//! Harrier desktop app: wires the commands, events, menu and state into
//! Tauri. The commands are `harrier-api`'s, answered through one handler
//! by name, plus the few only the app can answer (`commands`). All domain
//! logic lives in the `harrier-*` crates.

mod commands;
mod error;
mod menu;
mod server;
mod state;
mod updater;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU8;
use std::sync::atomic::Ordering::SeqCst;

use harrier_api::Closing;
use harrier_api::rpc::Reply;
use serde_json::Value;
use tauri::ipc::{Invoke, InvokeBody, InvokeError, InvokeResponseBody};
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_specta::{Builder, CollectedCommands, Commands, collect_events};

use error::AppError;
use menu::MenuAction;
use state::{AppState, ChartScriptChanged, JobsProgress};

/// The app's own commands. The return type pins the closure's runtime,
/// which `generate_handler!` cannot infer on its own.
fn app_handler() -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::library::set_library_location,
        commands::library::restore_library,
        commands::library::reset_library,
        menu::set_menu_shortcuts,
        menu::set_menu_athletes,
        server::connect_server,
        server::disconnect_server,
    ]
}

/// Every command, `harrier-api`'s first, with the types of all but the
/// raw-byte ones (`get_streams`, `resolve_requests_raw`) for the bindings.
fn commands() -> Commands<Wry> {
    let app = app_handler();
    Commands(
        Arc::new(move |invoke: Invoke<Wry>| {
            if harrier_api::commands::is_command(invoke.message.command()) {
                answer(invoke);
                true
            } else {
                app(invoke)
            }
        }),
        Arc::new(|types: &mut specta::Types| CollectedCommands {
            functions: [
                harrier_api::commands::specta_functions(types),
                specta::function::collect_functions![
                    commands::library::set_library_location,
                    commands::library::restore_library,
                    commands::library::reset_library,
                    menu::set_menu_shortcuts,
                    menu::set_menu_athletes,
                    server::connect_server,
                    server::disconnect_server,
                ](types),
            ]
            .concat(),
            accessor_names: BTreeMap::new(),
        }),
    )
}

/// Runs a `harrier-api` command off the main thread and replies with its
/// JSON, its raw bytes, or its error.
fn answer(invoke: Invoke<Wry>) {
    let Invoke {
        message, resolver, ..
    } = invoke;
    let Some(state) = message.webview_ref().try_state::<AppState>() else {
        resolver.reject(AppError {
            message: "no library is open".into(),
        });
        return;
    };
    let host = state.host.clone();
    let name = message.command().to_string();
    let args = match message.payload() {
        InvokeBody::Json(args) => args.clone(),
        InvokeBody::Raw(_) => Value::Null,
    };
    // The athlete the window has open.
    let athlete = message
        .headers()
        .get(harrier_api::commands::ATHLETE_HEADER)
        .and_then(|v| v.to_str().ok());
    let athlete = match harrier_api::commands::athlete_from_header(athlete) {
        Ok(athlete) => athlete,
        Err(e) => {
            resolver.reject(e);
            return;
        }
    };
    resolver.respond_async_serialized(async move {
        let reply = tauri::async_runtime::spawn_blocking(move || {
            harrier_api::commands::dispatch(&host, athlete, &name, args)
        })
        .await
        .map_err(|e| InvokeError::from(AppError::from(e)))?;
        match reply {
            Some(Ok(Reply::Json(value))) => Ok(InvokeResponseBody::Json(value.to_string())),
            Some(Ok(Reply::Bytes(bytes))) => Ok(InvokeResponseBody::Raw(bytes)),
            Some(Err(e)) => Err(InvokeError::from(e)),
            None => Err(InvokeError::from(AppError {
                message: "unknown command".into(),
            })),
        }
    });
}

/// Opens this computer's library and its window. Should the library not
/// open (another app or a server has it), the window still opens, so that
/// Settings → Library → Server can connect to the server instead.
fn open_library(app: &AppHandle) -> tauri::Result<()> {
    match AppState::open(app) {
        Ok(state) => {
            app.manage(state);
        }
        Err(e) => app
            .dialog()
            .message(format!(
                "Harrier could not open the library: {e}\n\nTo use a Harrier server's \
                 library, choose Settings → Library → Server."
            ))
            .title("Library not opened")
            .kind(MessageDialogKind::Error)
            .show(|_| {}),
    }
    menu::install(app)?;
    server::open_local(app)
}

fn specta_builder() -> Builder<Wry> {
    Builder::<Wry>::new()
        .commands(commands())
        .events(collect_events![
            JobsProgress,
            MenuAction,
            ChartScriptChanged
        ])
        .dangerously_cast_bigints_to_number()
        // One TypeScript type per Rust type, so names stay stable.
        .disable_serde_phases()
        // Floats as `number`, not `number | null`: JSON values are finite;
        // gaps travel in the binary envelope. Keep in step with
        // crates/harrier-query/tests/ipc_types.rs.
        .semantic_types(
            specta_typescript::semantic::Configuration::empty().enable_lossless_floats(),
        )
}

/// Writes `ui/src/api/bindings.ts`. Runs on every debug build start.
pub fn export_bindings() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/api/bindings.ts");
    specta_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("failed to export TypeScript bindings");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();
    #[cfg(debug_assertions)]
    export_bindings();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            match state::saved_server(app.handle()) {
                Some(origin) => {
                    // The server's pages get the menu bar's items through
                    // server-frame.html.
                    menu::install(app.handle())?;
                    server::open_server(app.handle(), origin);
                }
                None => open_library(app.handle())?,
            }
            updater::check(app.handle(), updater::Asked::AtLaunch);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Harrier")
        .run(|app, event| match event {
            // A restart (connecting to a server, moving the library) is
            // not a close: it goes ahead without a backup.
            tauri::RunEvent::ExitRequested { code, .. }
                if code == Some(tauri::RESTART_EXIT_CODE) =>
            {
                QUITTING.store(DONE, SeqCst);
            }
            tauri::RunEvent::ExitRequested { api, .. } => {
                match QUITTING.compare_exchange(NOT_YET, BACKING_UP, SeqCst, SeqCst) {
                    Ok(_) => {
                        api.prevent_exit();
                        quit_after_backing_up(app.clone());
                    }
                    // Asked again while the backup runs: it quits after.
                    Err(BACKING_UP) => api.prevent_exit(),
                    Err(_) => {}
                }
            }
            // Ended without asking (the Dock's Quit, logging out): back up
            // now, as it can't be put off. A failure can only be logged.
            tauri::RunEvent::Exit if QUITTING.load(SeqCst) == NOT_YET => {
                if let Err(why) = back_up_on_close(app) {
                    eprintln!("Harrier: {why}");
                }
            }
            _ => {}
        });
}

/// Where quitting is: the backup on close not yet run, running, or done
/// (or given up on), when the app may go.
static QUITTING: AtomicU8 = AtomicU8::new(NOT_YET);
const NOT_YET: u8 = 0;
const BACKING_UP: u8 = 1;
const DONE: u8 = 2;

/// Backs up as the app quits, if the library's settings say to, off the
/// main thread, then quits. A backup that fails is said first: while a
/// window is open, with the choice to stay (to change the backup folder,
/// say); once none is, before quitting.
fn quit_after_backing_up(app: AppHandle) {
    std::thread::spawn(move || {
        if let Err(why) = back_up_on_close(&app) {
            let dialog = app
                .dialog()
                .message(format!(
                    "{why}\n\nCheck the backup folder in Settings → Library → Backups."
                ))
                .title("Backup on close failed")
                .kind(MessageDialogKind::Warning);
            let quit = if app.webview_windows().is_empty() {
                dialog
                    .buttons(MessageDialogButtons::OkCustom("Quit".into()))
                    .blocking_show();
                true
            } else {
                dialog
                    .buttons(MessageDialogButtons::OkCancelCustom(
                        "Quit Anyway".into(),
                        "Don't Quit".into(),
                    ))
                    .blocking_show()
            };
            if !quit {
                QUITTING.store(NOT_YET, SeqCst);
                return;
            }
        }
        QUITTING.store(DONE, SeqCst);
        app.exit(0);
    });
}

/// Backs the library up as the app quits, if its settings say to: this
/// computer's at once, or a server's by telling the server, which backs
/// up itself. `Err` with why when a backup was wanted and could not be
/// made. A server that can't be reached is only logged: whether it backs
/// up on close is not known.
fn back_up_on_close(app: &AppHandle) -> Result<(), String> {
    match (app.try_state::<AppState>(), state::saved_server(app)) {
        (Some(state), _) => state
            .host
            .back_up_now_on_close()
            .map(|_| ())
            .map_err(|e| format!("Harrier could not back up the library before quitting: {e}.")),
        (None, Some(origin)) => match harrier_api::tell_server_closing(&origin) {
            Closing::Done => Ok(()),
            Closing::Refused(why) => {
                Err(format!("The server could not back up its library: {why}."))
            }
            Closing::Unreachable(why) => {
                eprintln!("Harrier: backing up on close: {why}");
                Ok(())
            }
        },
        (None, None) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    /// `cargo test -p harrier-app` regenerates the bindings without
    /// launching the app, and fails if a type cannot be exported.
    #[test]
    fn export_bindings() {
        super::export_bindings();
    }
}
