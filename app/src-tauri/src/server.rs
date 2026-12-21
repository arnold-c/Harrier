//! The main window: this computer's library, or a Harrier server's own
//! pages, which send their commands to the server over HTTP
//! (docs/adr/0001-optional-library-server.md).

use tauri::{AppHandle, Url, WebviewUrl, WebviewWindowBuilder, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::error::AppResult;
use crate::state::set_server;

/// The main window's label, which the capabilities name.
const MAIN_WINDOW: &str = "main";

/// A server page navigates here to go back to this computer's library
/// (`LibrarySettings.svelte`). `.invalid` never resolves, so nothing is
/// requested if the app does not intercept it.
const DISCONNECT_HOST: &str = "harrier-disconnect.invalid";

/// Tells a server's pages that they are in the app, so they offer to
/// disconnect (`ui/src/api/server.ts`).
const SHELL_FLAG: &str = "window.__HARRIER_SHELL__ = true;";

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

/// Opens the server's pages in the main window once it answers. Until it
/// does, offers to try again or to go back to this computer's library.
pub fn open_server(app: &AppHandle, origin: String) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            let error = match harrier_api::check_server(&origin) {
                Ok(_) => match server_window(&app, &origin) {
                    Ok(()) => return,
                    Err(e) => e,
                },
                Err(e) => e,
            };
            let retry = app
                .dialog()
                .message(format!(
                    "{error}\n\nIs harrier-server running, and is this Mac on its \
                     network (Tailscale)?"
                ))
                .title("Harrier server unreachable")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Try Again".into(),
                    "Use This Mac's Library".into(),
                ))
                .blocking_show();
            if !retry {
                disconnect(&app);
            }
        }
    });
}

fn server_window(app: &AppHandle, origin: &str) -> Result<(), String> {
    let url: Url = origin.parse().map_err(|e| format!("{origin}: {e}"))?;
    let handle = app.clone();
    main_window(app, WebviewUrl::External(url))
        .initialization_script(SHELL_FLAG)
        .on_navigation(move |url| {
            if url.host_str() != Some(DISCONNECT_HOST) {
                return true;
            }
            let app = handle.clone();
            // Not from inside the navigation handler.
            std::thread::spawn(move || disconnect(&app));
            false
        })
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Forgets the server and restarts on this computer's library.
fn disconnect(app: &AppHandle) -> ! {
    let _ = set_server(app, None);
    app.restart();
}

/// Checks that a Harrier server answers at `address` (`https://` assumed
/// when it has no scheme), then restarts showing its library instead of
/// this computer's.
#[tauri::command(async)]
#[specta::specta]
pub fn connect_server(app: AppHandle, address: String) -> AppResult<()> {
    let origin = harrier_api::origin_from_input(&address)?;
    harrier_api::check_server(&origin)?;
    set_server(&app, Some(&origin))?;
    app.restart();
}
