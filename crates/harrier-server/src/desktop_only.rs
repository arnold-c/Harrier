//! Commands only the desktop app answers, and what the server says
//! instead. Some are shared commands the server refuses, as they would
//! let a page run programs on the server's computer, or write backups
//! where the page says, to download.

/// The server's answer to a desktop-only command: `Ok` for those that
/// have nothing to do here, `Err` with why for the rest. `None` when
/// `name` is not one.
pub fn answer(name: &str) -> Option<Result<(), &'static str>> {
    Some(match name {
        // The menu bar is the app's; a browser has none to update.
        "set_menu_shortcuts" | "set_menu_athletes" => Ok(()),
        "set_library_location" => {
            Err("The library's folder is chosen where harrier-server runs: its --library option.")
        }
        "restore_library" | "reset_library" => Err(
            "Restore or reset the library on the server's computer: stop \
             harrier-server and use the desktop app there.",
        ),
        "connect_server" | "disconnect_server" => {
            Err("Connect to a server from the Harrier app's settings on this computer.")
        }
        "export_library" => Err("Backups of a server's library stay on the server: set a \
             backup folder there in Settings → Library, then export again."),
        "garmin_set_key_command" => Err("A page cannot make the server run a command. Set it on \
             the server's computer with `harrier garmin set-key-command`, or enter the key itself."),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command the UI's bindings call is the shared one or answered
    /// here.
    #[test]
    fn every_command_in_the_bindings_has_an_answer() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/src/api/bindings.ts");
        let bindings = std::fs::read_to_string(path).unwrap();
        let names: Vec<&str> = bindings
            .lines()
            .filter_map(|line| {
                let call = &line[line.find("__TAURI_INVOKE<")?..];
                let rest = &call[call.find(">(\"")? + 3..];
                rest.split('"').next()
            })
            .collect();
        assert!(names.len() > 100, "read the bindings");
        for name in names {
            assert!(
                harrier_api::commands::is_command(name) || answer(name).is_some(),
                "{name} has no answer on the server"
            );
        }
    }
}
