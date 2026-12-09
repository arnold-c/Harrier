//! The app's menu bar. Each item's id is a UI action id; choosing an item
//! emits `MenuAction` with it. The UI owns the key bindings, so items start
//! without accelerators and the UI sets them with `set_menu_shortcuts`.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::menu::{
    Menu, MenuItem, MenuItemBuilder, MenuItemKind, PredefinedMenuItem, SubmenuBuilder,
};
use tauri::{AppHandle, Runtime};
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

/// Adds Settings… to the app menu and a File menu to the default menu bar.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let file = SubmenuBuilder::new(app, "File")
        .item(&item("import-files", "Import Files…")?)
        .item(&item("import-folder", "Import Folder…")?)
        .item(&item("import-scan", "Scan Watched Folders…")?)
        .separator()
        .item(&item("search", "Search…")?)
        .separator()
        .item(&item("export-library", "Export Library…")?)
        .build()?;
    let menu = Menu::default(app)?;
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
    // After the app menu, before Edit.
    menu.insert(&file, 1)?;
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
