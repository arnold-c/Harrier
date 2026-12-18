//! openGym's exercise names by catalogue id. An openGym backup names a
//! built-in exercise only by its id ("0025"); the app looks the name up in
//! its catalogue, and so does this.
//!
//! `catalogue.tsv` beside this file is generated from openGym's
//! `catalogue/exercises/<id>.json` by `just opengym-catalogue` (see the
//! `opengym_catalogue` example). Each line is `id<TAB>name`, or
//! `id<TAB>@other` for a drawing of another exercise (`variantOf`), which
//! the app reads as that exercise. Lines starting with `#` are comments.
//! Licences of the names: `NOTICE.md` beside this file.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// The generated table.
const BUNDLED: &str = include_str!("catalogue.tsv");

/// Exercise names and aliases by catalogue id.
#[derive(Debug, Default)]
pub struct Catalogue {
    names: HashMap<String, String>,
    aliases: HashMap<String, String>,
    /// Ids by name key (see [`name_key`]), the lowest id for a shared name.
    ids: HashMap<String, String>,
}

impl Catalogue {
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let Some((id, value)) = line.split_once('\t') else {
                continue;
            };
            match value.strip_prefix('@') {
                Some(target) => out.aliases.insert(id.to_string(), target.to_string()),
                None => out.names.insert(id.to_string(), value.to_string()),
            };
        }
        for (id, name) in &out.names {
            let slot = out.ids.entry(name_key(name)).or_insert_with(|| id.clone());
            if id < slot {
                *slot = id.clone();
            }
        }
        out
    }

    /// The table bundled with Harrier.
    pub fn bundled() -> &'static Self {
        static BUNDLE: OnceLock<Catalogue> = OnceLock::new();
        BUNDLE.get_or_init(|| Self::parse(BUNDLED))
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// The exercise's name as the app shows it ("Barbell Bench Press"),
    /// following an alias to the exercise it draws.
    pub fn name(&self, id: &str) -> Option<String> {
        let id = self.aliases.get(id).map_or(id, String::as_str);
        self.names.get(id).map(|n| cap_words(n))
    }

    /// The id of the exercise named `name`, ignoring case and punctuation:
    /// "Barbell bench press" and "barbell bench-press" alike.
    pub fn id_by_name(&self, name: &str) -> Option<&str> {
        self.ids.get(&name_key(name)).map(String::as_str)
    }
}

/// Lower case, words only.
fn name_key(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Capitalises each word as openGym's `capWords` does: a lower-case letter
/// at the start or after a space, "(", "-" or "/".
pub fn cap_words(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut boundary = true;
    for c in s.chars() {
        if boundary && c.is_lowercase() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        boundary = c.is_whitespace() || matches!(c, '(' | '-' | '/');
    }
    out
}

/// The fields of one `catalogue/exercises/<id>.json` the table keeps. A
/// drawing of another exercise has only `id` and `variantOf`.
#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "variantOf")]
    pub variant_of: Option<String>,
}

impl Entry {
    /// The entry's table row, or `None` when it has neither a name nor an
    /// exercise it draws.
    fn row(&self) -> Option<String> {
        let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let value = match (&self.variant_of, &self.name) {
            (Some(target), _) => format!("@{}", clean(target)),
            (None, Some(name)) if !name.trim().is_empty() => clean(name),
            _ => return None,
        };
        Some(format!("{}\t{value}", clean(&self.id)))
    }
}

/// The table for `entries`, sorted by id. `source` says which copy of the
/// catalogue it was read from (a commit, say). Fails with the ids of
/// entries that have neither a name nor an exercise they draw.
pub fn render(entries: &[Entry], source: &str) -> Result<String, String> {
    let unnamed: Vec<&str> = entries
        .iter()
        .filter(|e| e.row().is_none())
        .map(|e| e.id.as_str())
        .collect();
    if !unnamed.is_empty() {
        return Err(format!(
            "neither a name nor variantOf in: {}",
            unnamed.join(", ")
        ));
    }
    let mut rows: Vec<String> = entries.iter().filter_map(Entry::row).collect();
    rows.sort();
    let mut out = format!(
        "# openGym exercise names by catalogue id. Generated by `just opengym-catalogue`\n\
         # from catalogue/exercises of github.com/DuarteSantos8/openGym ({source}).\n\
         # Do not edit. Licences: NOTICE.md beside this file.\n"
    );
    for row in rows {
        out.push_str(&row);
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: Option<&str>, variant_of: Option<&str>) -> Entry {
        Entry {
            id: id.into(),
            name: name.map(Into::into),
            variant_of: variant_of.map(Into::into),
        }
    }

    #[test]
    fn renders_and_reads_back() {
        let table = render(
            &[
                entry("0025", Some("barbell bench press"), None),
                entry("0001", Some("3/4 sit-up"), None),
                entry("9999", None, Some("0025")),
            ],
            "commit abc123",
        )
        .unwrap();
        assert!(table.contains("(commit abc123)"));
        assert!(table.ends_with("0001\t3/4 sit-up\n0025\tbarbell bench press\n9999\t@0025\n"));
        let c = Catalogue::parse(&table);
        assert_eq!(c.len(), 2);
        assert_eq!(c.name("0025").as_deref(), Some("Barbell Bench Press"));
        assert_eq!(
            c.name("9999").as_deref(),
            Some("Barbell Bench Press"),
            "alias"
        );
        assert_eq!(c.name("0001").as_deref(), Some("3/4 Sit-Up"));
        assert_eq!(c.name("1234"), None);
        assert_eq!(c.id_by_name("Barbell bench-press"), Some("0025"));
        assert_eq!(c.id_by_name("bench press"), None);
    }

    #[test]
    fn reads_catalogue_files() {
        let variant: Entry =
            serde_json::from_str(r#"{"id": "0004", "variantOf": "5266"}"#).unwrap();
        assert_eq!(variant.row().as_deref(), Some("0004\t@5266"));
        let named: Entry = serde_json::from_str(
            r#"{"id": "0025", "name": "barbell  bench press", "category": "strength"}"#,
        )
        .unwrap();
        assert_eq!(named.row().as_deref(), Some("0025\tbarbell bench press"));
        let neither = entry("0099", None, None);
        assert_eq!(
            render(&[neither], "x").unwrap_err(),
            "neither a name nor variantOf in: 0099"
        );
    }

    #[test]
    fn capitalises_like_the_app() {
        assert_eq!(cap_words("dumbbell incline curl"), "Dumbbell Incline Curl");
        assert_eq!(cap_words("push-up (on knees)"), "Push-Up (On Knees)");
        assert_eq!(
            cap_words("45 degree hip extension"),
            "45 Degree Hip Extension"
        );
    }

    #[test]
    fn bundled_table_reads() {
        let c = Catalogue::bundled();
        if !c.is_empty() {
            assert_eq!(c.name("0025").as_deref(), Some("Barbell Bench Press"));
        }
    }
}
