//! A small streaming walker over `quick-xml` that reports element paths by
//! local name, so readers can ignore namespace prefixes such as `gpxtpx:`.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::{ImportError, Result};

/// One step of the walk. `path` holds local element names from the root down
/// to and including the current element.
pub enum Node<'a> {
    Open {
        path: &'a [String],
        attrs: Vec<(String, String)>,
    },
    /// The element's text, reported when it closes (only if non-empty).
    Text {
        path: &'a [String],
        text: &'a str,
    },
    Close {
        path: &'a [String],
    },
}

fn xml_err(e: impl std::fmt::Display) -> ImportError {
    ImportError::Xml(e.to_string())
}

fn local(name: &str) -> String {
    name.to_string()
}

fn attrs(e: &BytesStart) -> Vec<(String, String)> {
    e.attributes()
        .filter_map(|a| a.ok())
        .map(|a| {
            let value = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|v| v.into_owned())
                .unwrap_or_default();
            (local(a.key.local_name().as_ref()), value)
        })
        .collect()
}

/// Walks the document, calling `f` for every element open, text and close.
pub fn walk(bytes: &[u8], mut f: impl FnMut(Node)) -> Result<()> {
    // Text is trimmed once per element, after entities are joined back in.
    let mut reader = Reader::from_reader(bytes);
    let mut path: Vec<String> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    loop {
        match reader.read_event().map_err(xml_err)? {
            Event::Start(e) => {
                path.push(local(e.local_name().as_ref()));
                texts.push(String::new());
                f(Node::Open {
                    path: &path,
                    attrs: attrs(&e),
                });
            }
            Event::Empty(e) => {
                path.push(local(e.local_name().as_ref()));
                f(Node::Open {
                    path: &path,
                    attrs: attrs(&e),
                });
                f(Node::Close { path: &path });
                path.pop();
            }
            Event::Text(t) => {
                if let Some(buf) = texts.last_mut() {
                    buf.push_str(&t.xml10_content());
                }
            }
            Event::CData(t) => {
                if let Some(buf) = texts.last_mut() {
                    buf.push_str(&t.into_inner());
                }
            }
            Event::GeneralRef(r) => {
                if let Some(buf) = texts.last_mut() {
                    let entity = format!("&{};", AsRef::<str>::as_ref(&r));
                    buf.push_str(&quick_xml::escape::unescape(&entity).map_err(xml_err)?);
                }
            }
            Event::End(_) => {
                let text = texts.pop().unwrap_or_default();
                let text = text.trim();
                if !text.is_empty() {
                    f(Node::Text { path: &path, text });
                }
                f(Node::Close { path: &path });
                path.pop();
            }
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// Local name of the document's root element, if it parses that far.
pub fn root_name(bytes: &[u8]) -> Option<String> {
    let mut reader = Reader::from_reader(bytes);
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => return Some(local(e.local_name().as_ref())),
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// True when the last elements of `path` are `suffix`.
pub fn ends_with(path: &[String], suffix: &[&str]) -> bool {
    path.len() >= suffix.len()
        && path[path.len() - suffix.len()..]
            .iter()
            .zip(suffix)
            .all(|(a, b)| a == b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_with_local_names_and_entities() {
        let doc = br#"<?xml version="1.0"?><a xmlns:x="u"><x:b k="1">R &amp; D</x:b><c/></a>"#;
        let mut seen = Vec::new();
        walk(doc, |n| match n {
            Node::Open { path, attrs } => seen.push(format!("open {} {:?}", path.join("/"), attrs)),
            Node::Text { path, text } => seen.push(format!("text {} {text}", path.join("/"))),
            Node::Close { path } => seen.push(format!("close {}", path.join("/"))),
        })
        .unwrap();
        assert_eq!(
            seen,
            [
                "open a [(\"x\", \"u\")]",
                "open a/b [(\"k\", \"1\")]",
                "text a/b R & D",
                "close a/b",
                "open a/c []",
                "close a/c",
                "close a",
            ]
        );
        assert_eq!(root_name(doc).as_deref(), Some("a"));
    }
}
