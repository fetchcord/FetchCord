use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt;

use regex_lite::{Regex, RegexBuilder};

use crate::schema::{Category, Entry, Index, INDEX_VERSION};

/// Compile a database pattern. Every pattern in the database goes through
/// here, so validation and matching can never disagree about the dialect.
pub fn build_regex(pattern: &str) -> Result<Regex, regex_lite::Error> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        // The index can come from the network; keep one pattern from eating
        // unbounded memory.
        .size_limit(1 << 20)
        .build()
}

#[derive(Debug)]
pub enum LoadError {
    Json(serde_json::Error),
    Version(u32),
    /// The index parsed, but holds something an index never should.
    Invalid(String),
    Pattern { category: Category, id: String, pattern: String, source: regex_lite::Error },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Json(e) => write!(f, "index is not valid: {e}"),
            LoadError::Version(v) => {
                write!(f, "index version {v} is not supported (expected {INDEX_VERSION})")
            }
            LoadError::Invalid(what) => write!(f, "index refused: {what}"),
            LoadError::Pattern { category, id, pattern, source } => {
                write!(f, "{category}/{id}: bad pattern `{pattern}`: {source}")
            }
        }
    }
}

impl std::error::Error for LoadError {}

// An index can come from the network, so it is treated as untrusted: it may
// only hold what `dbc build` would have written, within generous size limits.
// Nothing in it is ever executed or written to disk; these checks keep a
// tampered index from pointing icons somewhere unexpected or wasting memory.
const MAX_ENTRIES: usize = 20_000;
const MAX_PATTERNS: usize = 32;
const MAX_PATTERN_LEN: usize = 256;
const MAX_NAME_LEN: usize = 100;
const MAX_ID_LEN: usize = 64;

fn check(index: &Index) -> Result<(), String> {
    let total: usize = index.categories.values().map(Vec::len).sum();
    if total > MAX_ENTRIES || index.generic.len() > MAX_ENTRIES {
        return Err(format!("more than {MAX_ENTRIES} entries"));
    }
    for (field, icon) in &index.generic {
        if !is_id(field) {
            return Err(format!("generic icon name `{}` is not a plain name", clip(field)));
        }
        check_icon(icon).map_err(|e| format!("generic icon for {field}: {e}"))?;
    }
    for (category, entries) in &index.categories {
        for entry in entries {
            if !is_id(&entry.id) {
                return Err(format!("{category}: id `{}` is not a plain name", clip(&entry.id)));
            }
            let at = format!("{category}/{}", entry.id);
            if entry.name.is_empty() || entry.name.len() > MAX_NAME_LEN || entry.name.chars().any(char::is_control) {
                return Err(format!("{at}: name is empty, too long or has control characters"));
            }
            if entry.patterns.is_empty() || entry.patterns.len() > MAX_PATTERNS {
                return Err(format!("{at}: needs between 1 and {MAX_PATTERNS} patterns"));
            }
            if entry.patterns.iter().any(|p| p.is_empty() || p.len() > MAX_PATTERN_LEN) {
                return Err(format!("{at}: a pattern is empty or longer than {MAX_PATTERN_LEN} characters"));
            }
            if let Some(icon) = &entry.icon {
                check_icon(icon).map_err(|e| format!("{at}: {e}"))?;
            }
            if let Some(app_id) = &entry.app_id {
                if !(15..=22).contains(&app_id.len()) || !app_id.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(format!("{at}: app_id is not a Discord application id"));
                }
            }
        }
    }
    Ok(())
}

/// Lowercase letters, digits and single hyphens: what `dbc` makes ids from.
fn is_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID_LEN
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

/// An icon address must be exactly `icons/<folder>/<name>.<ext>`, optionally
/// with `?v=<hex>`. Nothing that could leave the icons folder or the site:
/// no `..`, no extra slashes, no scheme, no host.
fn check_icon(address: &str) -> Result<(), String> {
    let bad = || format!("icon `{}` is not a plain icons/<folder>/<file> address", clip(address));
    let (path, version) = match address.split_once('?') {
        Some((path, query)) => (path, Some(query.strip_prefix("v=").ok_or_else(bad)?)),
        None => (address, None),
    };
    if let Some(version) = version {
        if version.is_empty() || version.len() > 16 || !version.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
    }
    let parts: Vec<&str> = path.split('/').collect();
    let ["icons", folder, file] = parts[..] else { return Err(bad()) };
    let (stem, extension) = file.rsplit_once('.').ok_or_else(bad)?;
    if !is_id(folder) || !is_id(stem) || !["png", "jpg", "jpeg", "webp", "gif"].contains(&extension) {
        return Err(bad());
    }
    Ok(())
}

/// Shorten untrusted text before it goes into an error message.
fn clip(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(40).collect()
}

struct Compiled {
    entry: Entry,
    regexes: Vec<Regex>,
}

/// A loaded index, ready for lookups.
pub struct Database {
    categories: BTreeMap<Category, Vec<Compiled>>,
    generic: BTreeMap<String, String>,
}

impl Database {
    pub fn new(index: Index) -> Result<Self, LoadError> {
        if index.version != INDEX_VERSION {
            return Err(LoadError::Version(index.version));
        }
        check(&index).map_err(LoadError::Invalid)?;
        let mut categories = BTreeMap::new();
        for (category, entries) in index.categories {
            let mut compiled = Vec::with_capacity(entries.len());
            for entry in entries {
                let regexes = entry
                    .patterns
                    .iter()
                    .map(|p| {
                        build_regex(p).map_err(|source| LoadError::Pattern {
                            category,
                            id: entry.id.clone(),
                            pattern: p.clone(),
                            source,
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                compiled.push(Compiled { entry, regexes });
            }
            categories.insert(category, compiled);
        }
        Ok(Database { categories, generic: index.generic })
    }

    pub fn from_json(json: &str) -> Result<Self, LoadError> {
        Self::new(serde_json::from_str(json).map_err(LoadError::Json)?)
    }

    /// Find the entry for a detected string such as "Arch Linux" or
    /// "AMD Ryzen 7 5800X".
    ///
    /// When several entries match, the highest `priority` wins, then the
    /// longest matched text ("kubuntu" beats "ubuntu"), then the id, so the
    /// result never depends on file order.
    pub fn lookup(&self, category: Category, text: &str) -> Option<&Entry> {
        self.categories
            .get(&category)?
            .iter()
            .filter_map(|c| {
                let longest = c.regexes.iter().filter_map(|r| r.find(text)).map(|m| m.len()).max()?;
                Some((c.entry.priority, longest, Reverse(c.entry.id.as_str()), &c.entry))
            })
            .max_by_key(|&(priority, longest, id, _)| (priority, longest, id))
            .map(|(_, _, _, entry)| entry)
    }

    /// The fallback icon for a field such as "memory", relative to the index.
    pub fn generic_icon(&self, field: &str) -> Option<&str> {
        self.generic.get(field).map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.categories.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, patterns: &[&str], priority: i32) -> Entry {
        Entry {
            id: id.into(),
            name: id.into(),
            patterns: patterns.iter().map(|p| p.to_string()).collect(),
            icon: None,
            app_id: None,
            priority,
        }
    }

    fn db(entries: Vec<Entry>) -> Database {
        let categories = BTreeMap::from([(Category::Os, entries)]);
        Database::new(Index { version: INDEX_VERSION, categories, generic: BTreeMap::new() }).unwrap()
    }

    fn hit<'a>(db: &'a Database, text: &str) -> Option<&'a str> {
        db.lookup(Category::Os, text).map(|e| e.id.as_str())
    }

    #[test]
    fn matches_case_insensitively() {
        let db = db(vec![entry("arch", &[r"\barch\b"], 0)]);
        assert_eq!(hit(&db, "Arch Linux"), Some("arch"));
        assert_eq!(hit(&db, "ArchLabs"), None);
    }

    #[test]
    fn longest_match_wins_regardless_of_order() {
        let a = entry("ubuntu", &["ubuntu"], 0);
        let b = entry("kubuntu", &["kubuntu"], 0);
        assert_eq!(hit(&db(vec![a.clone(), b.clone()]), "Kubuntu 24.04"), Some("kubuntu"));
        assert_eq!(hit(&db(vec![b, a]), "Kubuntu 24.04"), Some("kubuntu"));
    }

    #[test]
    fn priority_beats_length() {
        let db = db(vec![entry("asus", &["asus"], 0), entry("tuf", &["tuf"], 1)]);
        assert_eq!(hit(&db, "ASUS TUF GAMING B550"), Some("tuf"));
    }

    #[test]
    fn ties_resolve_by_id() {
        let db = db(vec![entry("b", &["linux"], 0), entry("a", &["linux"], 0)]);
        assert_eq!(hit(&db, "linux"), Some("a"));
    }

    #[test]
    fn rejects_unknown_version_and_bad_patterns() {
        let categories = BTreeMap::new();
        assert!(matches!(
            Database::new(Index { version: 99, categories, generic: BTreeMap::new() }),
            Err(LoadError::Version(99))
        ));
        let categories = BTreeMap::from([(Category::Os, vec![entry("x", &["("], 0)])]);
        assert!(matches!(
            Database::new(Index { version: INDEX_VERSION, categories, generic: BTreeMap::new() }),
            Err(LoadError::Pattern { .. })
        ));
    }

    #[test]
    fn refuses_an_index_that_holds_anything_unexpected() {
        let load = |entry: &str, generic: &str| {
            Database::from_json(&format!(
                r#"{{"version":1,"categories":{{"os":[{entry}]}},"generic":{{{generic}}}}}"#
            ))
            .err()
            .map(|e| e.to_string())
        };
        let good = r#"{"id":"arch","name":"Arch","match":["arch"],"icon":"icons/os/arch.png?v=0a1b2c3d","app_id":"740476198437650473"}"#;
        assert_eq!(load(good, r#""cpu-usage":"icons/generic/cpu-usage.png""#), None);

        let with = |field: &str, value: &str| {
            let mut entry: serde_json::Value = serde_json::from_str(good).unwrap();
            entry[field] = serde_json::from_str(value).unwrap();
            load(&entry.to_string(), "").expect("should be refused")
        };
        // Icons may not leave the icons folder or the site.
        for icon in [
            "https://evil.example/x.png",
            "//evil.example/x.png",
            "icons/../../secret.png",
            "icons/os/../x.png",
            "icons/os/arch.exe",
            "icons/os/arch.png?v=1&x=2",
            "icons/os/arch.png?redirect=https://evil.example",
            "icons/os/sub/arch.png",
            "/icons/os/arch.png",
            "icons/os/arch.png#x",
            "icons\\os\\arch.png",
        ] {
            let said = with("icon", &format!("{icon:?}"));
            assert!(said.contains("not a plain icons/"), "{icon}: {said}");
        }
        assert!(with("id", r#""../etc""#).contains("not a plain name"));
        assert!(with("app_id", r#""12; rm -rf""#).contains("not a Discord application id"));
        assert!(with("name", r#""a\u0007b""#).contains("control characters"));
        assert!(with("match", "[]").contains("patterns"));
        assert!(with("match", &format!("[{:?}]", "a".repeat(300))).contains("longer than"));
        assert!(load(good, r#""../x":"icons/generic/x.png""#).unwrap().contains("not a plain name"));
        assert!(load(good, r#""cpu":"http://evil.example/x.png""#).unwrap().contains("not a plain icons/"));
        // Unknown structure is not an index at all.
        assert!(Database::from_json(r#"{"version":1,"categories":{"malware":[]}}"#).is_err());
        assert!(Database::from_json("MZ\u{90}\u{0}binary").is_err());
    }
}
