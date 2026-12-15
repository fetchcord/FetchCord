use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Bumped only when a change would break older clients reading the index.
pub const INDEX_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Os,
    Cpu,
    Gpu,
    Terminal,
    Shell,
    De,
    Wm,
    Host,
    Chassis,
}

impl Category {
    pub const ALL: [Category; 9] = [
        Category::Os,
        Category::Cpu,
        Category::Gpu,
        Category::Terminal,
        Category::Shell,
        Category::De,
        Category::Wm,
        Category::Host,
        Category::Chassis,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Category::Os => "os",
            Category::Cpu => "cpu",
            Category::Gpu => "gpu",
            Category::Terminal => "terminal",
            Category::Shell => "shell",
            Category::De => "de",
            Category::Wm => "wm",
            Category::Host => "host",
            Category::Chassis => "chassis",
        }
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Category {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Category::ALL
            .into_iter()
            .find(|c| c.as_str() == s)
            .ok_or_else(|| {
                let all: Vec<_> = Category::ALL.iter().map(|c| c.as_str()).collect();
                format!("unknown category `{s}` (expected one of: {})", all.join(", "))
            })
    }
}

/// An entry as contributors write it, in `db/<category>/<id>.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryFile {
    /// Display name, e.g. "Arch Linux".
    pub name: String,
    /// Regexes, matched case-insensitively anywhere in the detected string.
    #[serde(rename = "match")]
    pub patterns: Vec<String>,
    /// Image file name inside `db/icons/<category>/`.
    pub icon: Option<String>,
    /// Legacy: a Discord application that already carries this entry's art.
    /// Only for entries inherited from the original FetchCord; new entries
    /// should ship an `icon` instead.
    pub app_id: Option<String>,
    /// Breaks ties when several entries match; higher wins. Rarely needed,
    /// because the longest match already wins among equal priorities.
    #[serde(default)]
    pub priority: i32,
}

/// An entry as published in the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(rename = "match")]
    pub patterns: Vec<String>,
    /// Address relative to the index, with a content version:
    /// `icons/os/arch.png?v=1a2b3c4d`. See [`crate::icon_file`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priority: i32,
}

fn is_zero(n: &i32) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub version: u32,
    pub categories: BTreeMap<Category, Vec<Entry>>,
    /// Fallback icons by field name ("memory" -> "icons/generic/memory.png"),
    /// for fields with no entry of their own or no category at all.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub generic: BTreeMap<String, String>,
}
