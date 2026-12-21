//! Commands only the desktop app answers, and what the server says
//! instead.

/// The server's answer to a desktop-only command: `Ok` for those that
/// have nothing to do here, `Err` with why for the rest. `None` when
/// `name` is not one.
pub fn answer(name: &str) -> Option<Result<(), &'static str>> {
    Some(match name {
        // The menu bar is the app's; a browser has none to update.
        "set_menu_shortcuts" => Ok(()),
        "set_library_location" => {
            Err("The library's folder is chosen where harrier-server runs: its --library option.")
        }
        "restore_library" | "reset_library" => Err(
            "Restore or reset the library on the server's computer: stop \
             harrier-server and use the desktop app there.",
        ),
        "garmin_sign_in" => Err("Sign in to Garmin Connect on the server's computer with \
             `harrier garmin sign-in`, or use python-garminconnect's tokens."),
        _ => return None,
    })
}
