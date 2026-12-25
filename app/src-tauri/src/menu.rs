//! The app's menu bar. Each item's id is a UI action id; choosing an item
//! emits `MenuAction` with it. The UI owns the key bindings, so items start
//! without accelerators and the UI sets them with `set_menu_shortcuts`;
//! only Quit Harrier, which the app answers itself, keeps ⌘Q.

use serde::{Deserialize, Serialize};
use specta::Type;
use harrier_service::athletes::AthleteName;
use tauri::menu::{
    AboutMetadata, CheckMenuItemBuilder, IsMenuItem, Menu, MenuItem, MenuItemBuilder,
    MenuItemKind, PredefinedMenuItem, Submenu,
};
use tauri::{AppHandle, Runtime, Wry};
use tauri_specta::Event;

use crate::error::AppResult;
use crate::updater::{self, CHECK_FOR_UPDATES};

/// A menu item was chosen; the UI runs the action with that id
/// ("import-files", "import-folder", "import-scan", "garmin-sync",
/// "duplicates-scan", "recompute-every-athlete", "export-library",
/// "search", "settings", the Activity menu's "activity-group" and
/// "activity-merge", and the Athlete menu's "athlete-open:<id>",
/// "athlete-new", "athlete-settings", "body-import", "thresholds-edit"
/// and "zones-…").
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct MenuAction(pub String);

/// The id of Harrier's own Quit item, which takes the place of the
/// predefined one on macOS. That one's `terminate:` ends the app without
/// `RunEvent::ExitRequested`, so without the chance to back up first and
/// say when that fails (see `lib.rs`); this one asks to exit, as closing
/// the last window does.
const QUIT: &str = "quit";

/// Credits for the data Harrier bundles, shown in the About box.
const CREDITS: &str = "Place names from GeoNames (geonames.org), CC BY 4.0.\n\
     Exercise names from openGym's catalogue (AGPL-3.0) and ExerciseDB (MIT).";

/// Harrier's documentation site, linked from the About box.
const WEBSITE: &str = "https://harrier.callumarnold.com";

/// The id of the Athlete menu's Switch Athlete submenu, which the UI
/// fills with `set_menu_athletes`.
const ATHLETES_MENU: &str = "athletes";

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
    let recompute_all = item(
        "recompute-every-athlete",
        "Recompute Metrics for Every Athlete",
    )?;
    let search = item("search", "Search…")?;
    let export = item("export-library", "Export Library…")?;
    let (sep1, sep2, sep3) = (
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
    );
    let ours: [&dyn IsMenuItem<Wry>; 11] = [
        &import_files,
        &import_folder,
        &import_gc,
        &import_scan,
        &garmin_sync,
        &duplicates_scan,
        &recompute_all,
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
    replace_about(app, &menu)?;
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
    replace_predefined(app_menu, "Quit", || {
        MenuItemBuilder::with_id(QUIT, "Quit Harrier")
            .accelerator("CmdOrCtrl+Q")
            .build(app)
    })
}

/// Puts an About item that credits the bundled data ([`CREDITS`]) in place
/// of the default one, in the app menu on macOS and the Help menu
/// elsewhere.
fn replace_about(app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<()> {
    for submenu in menu.items()?.iter().filter_map(|i| i.as_submenu().cloned()) {
        replace_predefined(&submenu, "About", || {
            PredefinedMenuItem::about(app, None, Some(about_metadata(app)))
        })?;
    }
    Ok(())
}

/// Puts the item `make` builds in place of `submenu`'s predefined item
/// labelled `label` and more ("About Harrier" on macOS, "&About" with its
/// mnemonic elsewhere), if it has one.
fn replace_predefined<I: IsMenuItem<Wry>>(
    submenu: &Submenu<Wry>,
    label: &str,
    make: impl FnOnce() -> tauri::Result<I>,
) -> tauri::Result<()> {
    let at = submenu.items()?.iter().position(|i| {
        matches!(i, MenuItemKind::Predefined(p)
            if p.text().is_ok_and(|t| t.trim_start_matches('&').starts_with(label)))
    });
    if let Some(at) = at {
        submenu.remove_at(at)?;
        submenu.insert(&make()?, at)?;
    }
    Ok(())
}

/// What the About box shows: the default menu's name, version and
/// copyright, with the credits. macOS shows only `credits`, and Windows
/// and Linux only `comments`, so both carry them.
fn about_metadata(app: &AppHandle) -> AboutMetadata<'static> {
    let info = app.package_info();
    AboutMetadata {
        name: Some(info.name.clone()),
        version: Some(info.version.to_string()),
        copyright: app.config().bundle.copyright.clone(),
        license: Some(env!("CARGO_PKG_LICENSE").to_string()),
        website: Some(WEBSITE.to_string()),
        comments: Some(CREDITS.to_string()),
        credits: Some(CREDITS.to_string()),
        ..Default::default()
    }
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

/// The Athlete menu: switching athletes and adding one, their profile (in Settings),
/// body-metric import, thresholds and zones. It goes before the Window
/// menu, or last if there is none.
fn add_athlete_menu(app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let bike_power = item("zones-bike-power", "Bike Power…")?;
    let run_power = item("zones-run-power", "Run Power…")?;
    let run_pace = item("zones-run-pace", "Run Pace…")?;
    let hr = item("zones-hr", "Heart Rate…")?;
    let zone_items: [&dyn IsMenuItem<Wry>; 4] = [&bike_power, &run_power, &run_pace, &hr];
    let zones = Submenu::with_items(app, "Edit Zones", true, &zone_items)?;
    let switch = Submenu::with_id(app, ATHLETES_MENU, "Switch Athlete", true)?;
    let new_athlete = item("athlete-new", "New Athlete…")?;
    let settings = item("athlete-settings", "Athlete Profile…")?;
    let import = item("body-import", "Import Body Metrics…")?;
    let thresholds = item("thresholds-edit", "Edit Thresholds…")?;
    let (sep1, sep2, sep3) = (
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
    );
    let items: [&dyn IsMenuItem<Wry>; 9] = [
        &switch,
        &new_athlete,
        &sep1,
        &settings,
        &sep2,
        &import,
        &sep3,
        &thresholds,
        &zones,
    ];
    let athlete = Submenu::with_items(app, "Athlete", true, &items)?;
    insert_before_window(menu, &athlete)
}

/// Lists the athletes in the Athlete menu's Switch Athlete submenu,
/// ticking `current`.
#[tauri::command]
#[specta::specta]
pub fn set_menu_athletes(
    app: AppHandle,
    athletes: Vec<AthleteName>,
    current: Option<i64>,
) -> AppResult<()> {
    let Some(menu) = app.menu() else {
        return Ok(());
    };
    let Some(switch) = find_submenu(&menu.items()?, ATHLETES_MENU) else {
        return Ok(());
    };
    for _ in 0..switch.items()?.len() {
        switch.remove_at(0)?;
    }
    for a in athletes {
        let item = CheckMenuItemBuilder::with_id(format!("athlete-open:{}", a.id), &a.name)
            .checked(Some(a.id) == current)
            .build(&app)?;
        switch.append(&item)?;
    }
    Ok(())
}

/// The submenu with this id, searching submenus too.
fn find_submenu<R: Runtime>(items: &[MenuItemKind<R>], id: &str) -> Option<Submenu<R>> {
    items.iter().find_map(|i| match i {
        MenuItemKind::Submenu(s) if s.id().0 == id => Some(s.clone()),
        MenuItemKind::Submenu(s) => find_submenu(&s.items().ok()?, id),
        _ => None,
    })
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
