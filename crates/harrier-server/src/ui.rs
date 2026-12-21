//! The UI: the files of `yarn build` (`ui/dist`), from a folder or built
//! into the binary. The page is marked as served by a server, so the UI
//! sends its commands over HTTP (`ui/src/api/server.ts`).

use std::path::PathBuf;

/// Where the UI's files come from.
#[derive(Debug, Clone)]
pub enum Ui {
    /// A folder holding a UI build.
    Folder(PathBuf),
    /// The build embedded in this binary (the `embed-ui` feature).
    #[cfg(feature = "embed-ui")]
    BuiltIn,
}

#[cfg(feature = "embed-ui")]
#[derive(rust_embed::RustEmbed)]
#[folder = "../../ui/dist/"]
struct BuiltIn;

impl Ui {
    /// The UI built into this binary, if it has one.
    pub fn built_in() -> Option<Self> {
        #[cfg(feature = "embed-ui")]
        return Some(Self::BuiltIn);
        #[cfg(not(feature = "embed-ui"))]
        None
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        match self {
            Self::Folder(dir) => std::fs::read(dir.join(path)).ok(),
            #[cfg(feature = "embed-ui")]
            Self::BuiltIn => {
                use rust_embed::RustEmbed;
                BuiltIn::get(path).map(|f| f.data.into_owned())
            }
        }
    }
}

/// A file to send.
#[derive(Debug)]
pub struct Asset {
    pub body: Vec<u8>,
    pub content_type: &'static str,
    pub cache_control: &'static str,
}

/// The marker `ui/src/api/server.ts` looks for.
const MARKER: &str = concat!(
    "<meta name=\"harrier-server\" content=\"",
    env!("CARGO_PKG_VERSION"),
    "\">"
);

/// The file for a `GET` of `path`: the asset itself, or the page for any
/// other path without an extension (the UI's own routes).
pub fn asset(ui: &Ui, path: &str) -> Option<Asset> {
    let path = path.trim_start_matches('/');
    if path
        .split('/')
        .any(|segment| segment == ".." || segment.contains('\\'))
    {
        return None;
    }
    let file = if path.is_empty() { "index.html" } else { path };
    match ui.read(file) {
        Some(body) if file == "index.html" => Some(page(body)),
        Some(body) => Some(Asset {
            body,
            content_type: content_type(file),
            // Vite names these after their contents.
            cache_control: if file.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            },
        }),
        None if !file.rsplit('/').next().unwrap_or(file).contains('.') => {
            ui.read("index.html").map(page)
        }
        None => None,
    }
}

/// The page, marked as served by a server.
fn page(body: Vec<u8>) -> Asset {
    let html = String::from_utf8_lossy(&body);
    let at = html.find("<head>").map_or(0, |i| i + "<head>".len());
    let marked = format!("{}{MARKER}{}", &html[..at], &html[at..]);
    Asset {
        body: marked.into_bytes(),
        content_type: "text/html; charset=utf-8",
        cache_control: "no-cache",
    }
}

fn content_type(file: &str) -> &'static str {
    match file.rsplit_once('.').map(|(_, ext)| ext) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("ico") => "image/x-icon",
        Some("wasm") => "application/wasm",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> (tempfile::TempDir, Ui) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("index.html"),
            "<!doctype html><html><head><title>Harrier</title></head></html>",
        )
        .unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("assets/index-abc.js"), "export {}").unwrap();
        std::fs::write(dir.path().join("favicon.svg"), "<svg/>").unwrap();
        let ui = Ui::Folder(dir.path().to_path_buf());
        (dir, ui)
    }

    fn text(a: &Asset) -> String {
        String::from_utf8(a.body.clone()).unwrap()
    }

    #[test]
    fn the_page_is_marked_as_served_by_a_server() {
        let (_dir, ui) = ui();
        let page = asset(&ui, "/").unwrap();
        assert!(
            text(&page).starts_with("<!doctype html><html><head><meta name=\"harrier-server\"")
        );
        assert_eq!(page.content_type, "text/html; charset=utf-8");
    }

    #[test]
    fn the_uis_routes_get_the_page() {
        let (_dir, ui) = ui();
        assert!(text(&asset(&ui, "/settings").unwrap()).contains("harrier-server"));
        assert!(asset(&ui, "/missing.js").is_none());
    }

    #[test]
    fn assets_are_cached_and_typed() {
        let (_dir, ui) = ui();
        let js = asset(&ui, "/assets/index-abc.js").unwrap();
        assert_eq!(js.content_type, "text/javascript; charset=utf-8");
        assert!(js.cache_control.contains("immutable"));
        let icon = asset(&ui, "/favicon.svg").unwrap();
        assert_eq!(icon.content_type, "image/svg+xml");
        assert_eq!(icon.cache_control, "no-cache");
    }

    #[test]
    fn nothing_outside_the_folder() {
        let (_dir, ui) = ui();
        assert!(asset(&ui, "/../secret.txt").is_none());
        assert!(asset(&ui, "/assets/../../secret").is_none());
    }
}
