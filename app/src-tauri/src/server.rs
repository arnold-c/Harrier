//! The main window: this computer's library, or a Harrier server's own
//! pages, which send their commands to the server over HTTP
//! (docs/adr/0001-optional-library-server.md). The server's pages go in a
//! frame of a page of the app's (`ui/public/server-frame.html`): Tauri
//! puts its IPC scripts into every main frame, where they would take the
//! place of the pages' HTTP transport, but not into frames.

use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder, Wry};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

use crate::error::AppResult;
use crate::state::{launched_with_library, set_server};

/// The main window's label, which the capabilities name.
const MAIN_WINDOW: &str = "main";

/// The page that frames a server's pages.
const SERVER_FRAME: &str = "server-frame.html";

fn main_window(app: &AppHandle, url: WebviewUrl) -> WebviewWindowBuilder<'_, Wry, AppHandle> {
    WebviewWindowBuilder::new(app, MAIN_WINDOW, url)
        .title("Harrier")
        .inner_size(1400.0, 900.0)
        .min_inner_size(900.0, 600.0)
}

/// Opens this computer's library in the main window.
pub fn open_local(app: &AppHandle) -> tauri::Result<()> {
    main_window(app, WebviewUrl::App("index.html".into())).build()?;
    Ok(())
}

/// The unreachable-server dialog's buttons.
const TRY_AGAIN: &str = "Try Again";
const USE_LOCAL: &str = "Use This Mac's Library";
const QUIT: &str = "Quit";

/// Opens the server's pages in the main window once it answers. Until it
/// does, offers to try again, to go back to this computer's library, or to
/// quit.
pub fn open_server(app: &AppHandle, origin: String) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            let error = match harrier_api::check_server(&origin) {
                Ok(_) => match server_window(&app, &origin) {
                    Ok(()) => return,
                    Err(e) => e.to_string(),
                },
                Err(e) => e,
            };
            let choice = app
                .dialog()
                .message(format!(
                    "{error}\n\nIs harrier-server running, and is this Mac on its \
                     network (Tailscale)?"
                ))
                .title("Harrier server unreachable")
                .kind(MessageDialogKind::Warning)
                // Quit is the cancel button, so Escape quits too.
                .buttons(MessageDialogButtons::YesNoCancelCustom(
                    TRY_AGAIN.into(),
                    USE_LOCAL.into(),
                    QUIT.into(),
                ))
                .blocking_show_with_result();
            match choice {
                MessageDialogResult::Custom(label) if label == TRY_AGAIN => {}
                MessageDialogResult::Custom(label) if label == USE_LOCAL => forget_server(&app),
                _ => {
                    app.exit(0);
                    return;
                }
            }
        }
    });
}

fn server_window(app: &AppHandle, origin: &str) -> tauri::Result<()> {
    // `origin` passed harrier_api::parse_origin, so as JSON it is a plain
    // string literal.
    let script = format!(
        "window.__HARRIER_SERVER_ORIGIN__ = {};",
        serde_json::Value::from(origin)
    );
    main_window(app, WebviewUrl::App(SERVER_FRAME.into()))
        .initialization_script(script)
        // The server's pages take drops themselves, as files to upload.
        .disable_drag_drop_handler()
        // What they save (backups, FIT workouts, page bundles) comes as
        // downloads, which WebKit drops without a handler; wry puts them
        // in the Downloads folder.
        .on_download(|_, _| true)
        .build()?;
    Ok(())
}

/// Forgets the server and restarts on this computer's library.
fn forget_server(app: &AppHandle) -> ! {
    let _ = set_server(app, None);
    app.restart();
}

/// Checks that a Harrier server answers at `address` (`https://` assumed
/// when it has no scheme), then restarts showing its library instead of
/// this computer's.
#[tauri::command(async)]
#[specta::specta]
pub fn connect_server(app: AppHandle, address: String) -> AppResult<()> {
    // After the restart, the launch's library would win over the server.
    if launched_with_library() {
        return Err("Harrier was started with a library folder (--library or \
                    HARRIER_LIBRARY, as `just dev <folder>` sets), which comes \
                    before a server. Start it without one to connect."
            .into());
    }
    let origin = harrier_api::origin_from_input(&address)?;
    harrier_api::check_server(&origin)?;
    set_server(&app, Some(&origin))?;
    app.restart();
}

/// Stops showing the server's library and restarts on this computer's.
/// Sent by the page framing a server's pages.
#[tauri::command(async)]
#[specta::specta]
pub fn disconnect_server(app: AppHandle) -> AppResult<()> {
    forget_server(&app);
}
