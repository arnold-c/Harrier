//! The commands the UI's generated bindings (`ui/src/api/bindings.ts`)
//! call are the ones defined here, or the desktop app's own, and send the
//! arguments these read.

use std::collections::BTreeMap;

use harrier_api::commands::signatures;

/// Commands only the desktop app answers (`app/src-tauri`).
const APP_ONLY: &[&str] = &[
    "set_library_location",
    "restore_library",
    "reset_library",
    "set_menu_shortcuts",
    "set_menu_athletes",
    "connect_server",
    "disconnect_server",
];

/// Commands left out of the bindings, called by `api/client.ts`.
const RAW: &[&str] = &["get_streams", "resolve_requests_raw"];

/// An argument's name as Tauri and serde's `camelCase` send it.
fn camel(snake: &str) -> String {
    let mut parts = snake.split('_');
    let first = parts.next().unwrap_or_default().to_string();
    parts.fold(first, |mut out, part| {
        let mut chars = part.chars();
        if let Some(c) = chars.next() {
            out.extend(c.to_uppercase());
            out.push_str(chars.as_str());
        }
        out
    })
}

/// Each command the bindings invoke, with the argument keys they send.
fn invoked() -> BTreeMap<String, Vec<String>> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/src/api/bindings.ts");
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .filter_map(|line| {
            let call = &line[line.find("__TAURI_INVOKE<")?..];
            let rest = &call[call.find(">(\"")? + 3..];
            let (name, rest) = rest.split_once('"')?;
            let rest = rest.strip_prefix(", ")?;
            let keys = if rest.starts_with("undefined") {
                Vec::new()
            } else {
                let inner = rest.strip_prefix('{')?.split_once('}')?.0;
                inner
                    .split(',')
                    .map(str::trim)
                    .filter(|k| !k.is_empty())
                    .map(str::to_string)
                    .collect()
            };
            Some((name.to_string(), keys))
        })
        .collect()
}

#[test]
fn the_bindings_call_commands_with_the_arguments_they_read() {
    let ours: BTreeMap<&str, &[&str]> = signatures().collect();
    let invoked = invoked();
    assert!(invoked.len() > 100, "read the bindings");
    for (name, keys) in &invoked {
        if APP_ONLY.contains(&name.as_str()) {
            continue;
        }
        let args = ours
            .get(name.as_str())
            .unwrap_or_else(|| panic!("{name} is in the bindings but not a command"));
        let expected: Vec<String> = args.iter().map(|a| camel(a)).collect();
        assert_eq!(keys, &expected, "{name}'s arguments");
    }
}

#[test]
fn every_typed_command_is_in_the_bindings() {
    let invoked = invoked();
    for (name, _) in signatures() {
        if !RAW.contains(&name) {
            assert!(
                invoked.contains_key(name),
                "{name} is missing from the bindings"
            );
        }
    }
}

#[test]
fn camel_case_matches_tauri() {
    assert_eq!(camel("start_s"), "startS");
    assert_eq!(camel("max_candidates"), "maxCandidates");
    assert_eq!(camel("id"), "id");
}
