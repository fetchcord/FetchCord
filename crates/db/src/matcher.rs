use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt;

use regex::{Regex, RegexBuilder};

use crate::schema::{Category, Entry, Index, INDEX_VERSION};

/// Compile a database pattern. Every pattern in the database goes through
/// here, so validation and matching can never disagree about the dialect.
pub fn build_regex(pattern: &str) -> Result<Regex, regex::Error> {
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
    Pattern { category: Category, id: String, pattern: String, source: regex::Error },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Json(e) => write!(f, "index is not valid: {e}"),
            LoadError::Version(v) => {
                write!(f, "index version {v} is not supported (expected {INDEX_VERSION})")
            }
            LoadError::Pattern { category, id, pattern, source } => {
                write!(f, "{category}/{id}: bad pattern `{pattern}`: {source}")
            }
        }
    }
}

impl std::error::Error for LoadError {}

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
}
