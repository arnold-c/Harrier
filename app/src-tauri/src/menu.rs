//! The app's menu bar. Each item's id is a UI action id; choosing an item
//! emits `MenuAction` with it. The UI owns the key bindings, so items start
//! without accelerators and the UI sets them with `set_menu_shortcuts`.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::menu::{
    IsMenuItem, Menu, MenuItem, MenuItemBuilder, MenuItemKind, PredefinedMenuItem, Submenu,
};
use tauri::{AppHandle, Runtime, Wry};
use tauri_specta::Event;

use crate::error::AppResult;

/// A menu item was chosen; the UI runs the action with that id
/// ("import-files", "import-folder", "import-scan", "export-library",
/// "search", "settings").
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct MenuAction(pub String);

/// The accelerator for one menu item, such as "Cmd+Shift+O", or none.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct MenuShortcut {
    pub id: String,
    pub accelerator: Option<String>,
}

/// Adds Settings… to the app menu, and the import, search and export items
/// to the top of the default menu bar's File menu (which holds Close
/// Window), or to a new File menu if there is none.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let import_files = item("import-files", "Import Files…")?;
    let import_folder = item("import-folder", "Import Folder…")?;
    let import_scan = item("import-scan", "Scan Watched Folders…")?;
    let search = item("search", "Search…")?;
    let export = item("export-library", "Export Library…")?;
    let (sep1, sep2, sep3) = (
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
    );
    let ours: [&dyn IsMenuItem<Wry>; 7] = [
        &import_files,
        &import_folder,
        &import_scan,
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
    // macOS keeps Settings… in the app menu, after About; elsewhere it
    // heads the File menu.
    let app_menu = menu
        .items()?
        .first()
        .and_then(|i| i.as_submenu().cloned())
        .filter(|_| cfg!(target_os = "macos"));
    match app_menu {
        Some(m) => m.insert_items(&[&settings, &PredefinedMenuItem::separator(app)?], 2)?,
        None => file.insert(&settings, 0)?,
    }
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        let _ = MenuAction(event.id().0.clone()).emit(app);
    });
    Ok(())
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
