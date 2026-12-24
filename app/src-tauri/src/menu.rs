//! The app's menu bar. Each item's id is a UI action id; choosing an item
//! emits `MenuAction` with it. The UI owns the key bindings, so items start
//! without accelerators and the UI sets them with `set_menu_shortcuts`;
//! only Quit Harrier, which the app answers itself, keeps ⌘Q.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::menu::{
    IsMenuItem, Menu, MenuItem, MenuItemBuilder, MenuItemKind, PredefinedMenuItem, Submenu,
};
use tauri::{AppHandle, Runtime, Wry};
use tauri_specta::Event;

use crate::error::AppResult;
use crate::updater::{self, CHECK_FOR_UPDATES};

/// A menu item was chosen; the UI runs the action with that id
/// ("import-files", "import-folder", "import-scan", "garmin-sync",
/// "duplicates-scan", "export-library", "search", "settings", the
/// Activity menu's "activity-group" and "activity-merge", and the Athlete
/// menu's "athlete-settings", "body-import", "thresholds-edit" and
/// "zones-…").
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct MenuAction(pub String);

/// The id of Harrier's own Quit item, which takes the place of the
/// predefined one on macOS. That one's `terminate:` ends the app without
/// `RunEvent::ExitRequested`, so without the chance to back up first and
/// say when that fails (see `lib.rs`); this one asks to exit, as closing
/// the last window does.
const QUIT: &str = "quit";

/// The accelerator for one menu item, such as "Cmd+Shift+O", or none.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct MenuShortcut {
    pub id: String,
    pub accelerator: Option<String>,
}

/// Adds Check for Updates… and Settings… to the app menu, the import, search and export items
/// to the top of the default menu bar's File menu (which holds Close
/// Window), or to a new File menu if there is none, and the Activity and
/// Athlete menus.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let import_files = item("import-files", "Import Files…")?;
    let import_folder = item("import-folder", "Import Folder…")?;
    let import_gc = item("import-gc-athlete", "Import GoldenCheetah Athlete…")?;
    let import_scan = item("import-scan", "Scan Watched Folders…")?;
    let garmin_sync = item("garmin-sync", "Sync Garmin Connect")?;
    let duplicates_scan = item("duplicates-scan", "Scan Library for Duplicates…")?;
    let search = item("search", "Search…")?;
    let export = item("export-library", "Export Library…")?;
    let (sep1, sep2, sep3) = (
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
    );
    let ours: [&dyn IsMenuItem<Wry>; 10] = [
        &import_files,
        &import_folder,
        &import_gc,
        &import_scan,
        &garmin_sync,
        &duplicates_scan,
        &sep1,
        &search,
        &sep2,
        &export,
    ];
    let menu = Menu::default(app)?;
    let existing = menu
        .items()?
        .iter()
        .filter_map(|i| i.as_submenu().cloned())
        .find(|s| s.text().is_ok_and(|t| t == "File"));
    let file = match existing {
        Some(file) => {
            // Keep the default items (Close Window) below ours.
            if !file.items()?.is_empty() {
                file.insert(&sep3, 0)?;
            }
            file.insert_items(&ours, 0)?;
            file
        }
        None => {
            let file = Submenu::with_items(app, "File", true, &ours)?;
            // After the app menu, before Edit.
            menu.insert(&file, 1)?;
            file
        }
    };
    let settings = item("settings", "Settings…")?;
    let check_for_updates = item(CHECK_FOR_UPDATES, "Check for Updates…")?;
    // macOS keeps Check for Updates… and Settings… in the app menu, after
    // About; elsewhere they head the File menu.
    let app_menu = menu
        .items()?
        .first()
        .and_then(|i| i.as_submenu().cloned())
        .filter(|_| cfg!(target_os = "macos"));
    match app_menu {
        Some(m) => {
            m.insert_items(
                &[
                    &check_for_updates,
                    &PredefinedMenuItem::separator(app)?,
                    &settings,
                    &PredefinedMenuItem::separator(app)?,
                ],
                2,
            )?;
            replace_quit(app, &m)?;
        }
        None => file.insert_items(&[&check_for_updates, &settings], 0)?,
    }
    add_activity_menu(app, &menu)?;
    add_athlete_menu(app, &menu)?;
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| match event.id().0.as_str() {
        QUIT => app.exit(0),
        CHECK_FOR_UPDATES => updater::check(app, updater::Asked::FromMenu),
        id => {
            let _ = MenuAction(id.to_string()).emit(app);
        }
    });
    Ok(())
}

/// Puts Harrier's own Quit item (⌘Q) in place of the predefined one.
fn replace_quit(app: &AppHandle, app_menu: &Submenu<Wry>) -> tauri::Result<()> {
    let predefined = app_menu.items()?.iter().position(|i| {
        matches!(i, MenuItemKind::Predefined(p) if p.text().is_ok_and(|t| t.starts_with("Quit")))
    });
    let Some(at) = predefined else {
        return Ok(());
    };
    app_menu.remove_at(at)?;
    let quit = MenuItemBuilder::with_id(QUIT, "Quit Harrier")
        .accelerator("CmdOrCtrl+Q")
        .build(app)?;
    app_menu.insert(&quit, at)
}

/// The Activity menu: grouping the activities picked in the list (or the
/// shown one with others), and merging. It goes before the Window menu,
/// or last if there is none.
fn add_activity_menu(app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let group = item("activity-group", "Group Activities…")?;
    let merge = item("activity-merge", "Merge With…")?;
    let items: [&dyn IsMenuItem<Wry>; 2] = [&group, &merge];
    let activity = Submenu::with_items(app, "Activity", true, &items)?;
    insert_before_window(menu, &activity)
}

/// Inserts a menu before the Window menu, or last if there is none.
fn insert_before_window(menu: &Menu<Wry>, submenu: &Submenu<Wry>) -> tauri::Result<()> {
    let window = menu.items()?.iter().position(|i| {
        i.as_submenu()
            .is_some_and(|s| s.text().is_ok_and(|t| t == "Window"))
    });
    match window {
        Some(at) => menu.insert(submenu, at),
        None => menu.append(submenu),
    }
}

/// The Athlete menu: athlete settings, body-metric import, thresholds and
/// zones. It goes before the Window menu, or last if there is none.
fn add_athlete_menu(app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let bike_power = item("zones-bike-power", "Bike Power…")?;
    let run_power = item("zones-run-power", "Run Power…")?;
    let run_pace = item("zones-run-pace", "Run Pace…")?;
    let hr = item("zones-hr", "Heart Rate…")?;
    let zone_items: [&dyn IsMenuItem<Wry>; 4] = [&bike_power, &run_power, &run_pace, &hr];
    let zones = Submenu::with_items(app, "Edit Zones", true, &zone_items)?;
    let settings = item("athlete-settings", "Athlete Settings…")?;
    let import = item("body-import", "Import Body Metrics…")?;
    let thresholds = item("thresholds-edit", "Edit Thresholds…")?;
    let (sep1, sep2) = (
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
    );
    let items: [&dyn IsMenuItem<Wry>; 6] = [&settings, &sep1, &import, &sep2, &thresholds, &zones];
    let athlete = Submenu::with_items(app, "Athlete", true, &items)?;
    insert_before_window(menu, &athlete)
}

/// Sets the accelerators shown on (and handled by) the menu items.
#[tauri::command]
#[specta::specta]
pub fn set_menu_shortcuts(app: AppHandle, shortcuts: Vec<MenuShortcut>) -> AppResult<()> {
    let Some(menu) = app.menu() else {
        return Ok(());
    };
    let items = menu.items()?;
    for s in shortcuts {
        if let Some(item) = find_item(&items, &s.id) {
            item.set_accelerator(s.accelerator.as_deref())?;
        }
    }
    Ok(())
}

/// The plain item with this id, searching submenus too.
fn find_item<R: Runtime>(items: &[MenuItemKind<R>], id: &str) -> Option<MenuItem<R>> {
    items.iter().find_map(|i| match i {
        MenuItemKind::MenuItem(m) if m.id().0 == id => Some(m.clone()),
        MenuItemKind::Submenu(s) => find_item(&s.items().ok()?, id),
        _ => None,
    })
}
