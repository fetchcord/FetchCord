use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::matcher::build_regex;
use crate::schema::{Category, Entry, EntryFile, Index, INDEX_VERSION};

/// Formats Discord's media proxy is documented to accept.
const ICON_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
const MAX_ICON_BYTES: u64 = 512 * 1024;

/// One thing wrong with the database, tied to the file that caused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

/// Turn a display name into an entry id: "Pop!_OS" -> "pop-os".
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

fn is_slug(s: &str) -> bool {
    !s.is_empty() && slugify(s) == s
}

/// Validate a database directory and compile it into an index.
///
/// Reports every problem it can find rather than stopping at the first, so a
/// contributor fixes a pull request in one round.
pub fn compile(dir: &Path) -> Result<Index, Vec<Problem>> {
    let mut problems = Vec::new();
    let mut categories: BTreeMap<Category, Vec<Entry>> = BTreeMap::new();

    for path in sorted_children(dir, &mut problems) {
        if !path.is_dir() {
            continue; // top-level files (README etc.) are not part of the data
        }
        let dir_name = file_name(&path);
        if dir_name == "icons" {
            continue;
        }
        match dir_name.parse::<Category>() {
            Ok(category) => {
                let entries = compile_category(dir, category, &path, &mut problems);
                categories.insert(category, entries);
            }
            Err(message) => problems.push(Problem { path, message }),
        }
    }

    let generic = compile_generic(dir, &mut problems);

    if problems.is_empty() {
        Ok(Index { version: INDEX_VERSION, categories, generic })
    } else {
        Err(problems)
    }
}

fn compile_category(
    root: &Path,
    category: Category,
    dir: &Path,
    problems: &mut Vec<Problem>,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    // pattern -> id of the entry that first used it
    let mut seen: HashMap<String, String> = HashMap::new();

    for path in sorted_children(dir, problems) {
        let mut fail = |message: String| problems.push(Problem { path: path.clone(), message });

        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            fail("only .toml entry files belong here".into());
            continue;
        }
        let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
        if !is_slug(&id) {
            fail("file name must be lowercase letters, digits and single dashes".into());
            continue;
        }
        let file: EntryFile = match fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| toml::from_str(&text).map_err(|e| e.message().to_owned()))
        {
            Ok(file) => file,
            Err(message) => {
                fail(message);
                continue;
            }
        };

        if file.name.trim().is_empty() {
            fail("`name` must not be empty".into());
        }
        if file.patterns.is_empty() {
            fail("`match` needs at least one pattern".into());
        }
        for pattern in &file.patterns {
            if pattern.is_empty() {
                fail("empty pattern would match everything".into());
            } else if let Err(e) = build_regex(pattern) {
                fail(format!("bad pattern `{pattern}`: {e}"));
            } else if let Some(other) = seen.insert(pattern.to_lowercase(), id.clone()) {
                fail(format!("pattern `{pattern}` is already used by `{other}`"));
            }
        }
        if let Some(app_id) = &file.app_id {
            if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
                fail(format!("`app_id` must be a numeric Discord application id, got `{app_id}`"));
            }
        }
        let icon = file.icon.as_deref().and_then(|icon| {
            match check_icon(root, category, icon) {
                Ok(relative) => Some(relative),
                Err(message) => {
                    fail(message);
                    None
                }
            }
        });

        entries.push(Entry {
            id,
            name: file.name.trim().to_owned(),
            patterns: file.patterns,
            icon,
            app_id: file.app_id,
            priority: file.priority,
        });
    }
    entries
}

/// The fallback icons in `icons/generic/`, keyed by file name without extension.
fn compile_generic(root: &Path, problems: &mut Vec<Problem>) -> BTreeMap<String, String> {
    let dir = root.join("icons").join("generic");
    let mut generic = BTreeMap::new();
    if !dir.is_dir() {
        return generic;
    }
    for path in sorted_children(&dir, problems) {
        if path.is_dir() {
            continue; // e.g. the svg sources
        }
        match check_icon_path(root, "generic", file_name(&path)) {
            Ok(relative) => {
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
                generic.insert(stem.to_owned(), relative);
            }
            Err(message) => problems.push(Problem { path, message }),
        }
    }
    generic
}

/// Check an entry's icon and return its path relative to the index.
fn check_icon(root: &Path, category: Category, icon: &str) -> Result<String, String> {
    check_icon_path(root, category.as_str(), icon)
}

fn check_icon_path(root: &Path, folder: &str, icon: &str) -> Result<String, String> {
    let (stem, extension) = icon.rsplit_once('.').unwrap_or((icon, ""));
    if !is_slug(stem) {
        return Err(format!("`icon` must be a plain file name like `arch.png`, got `{icon}`"));
    }
    if !ICON_EXTENSIONS.contains(&extension) {
        return Err(format!("icon must be one of: {}", ICON_EXTENSIONS.join(", ")));
    }
    let relative = format!("icons/{folder}/{icon}");
    let bytes = fs::read(root.join(&relative)).map_err(|_| format!("icon file `{relative}` does not exist"))?;
    let size = bytes.len() as u64;
    if size > MAX_ICON_BYTES {
        return Err(format!("icon is {} KiB; the limit is {} KiB", size / 1024, MAX_ICON_BYTES / 1024));
    }
    // Discord's image proxy caches by address, failures included, and for a
    // long time. A version taken from the content gives a changed icon (or
    // one that was briefly unreachable) a fresh address.
    Ok(format!("{relative}?v={:08x}", fnv1a(&bytes)))
}

/// The file an icon address from the index refers to, without its version.
pub fn icon_file(address: &str) -> &str {
    address.split('?').next().unwrap_or(address)
}

/// 32-bit FNV-1a: tiny, stable across platforms, and plenty to tell two
/// versions of one icon apart.
fn fnv1a(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193))
}

/// Directory children in name order, so output never depends on the filesystem.
fn sorted_children(dir: &Path, problems: &mut Vec<Problem>) -> Vec<PathBuf> {
    match fs::read_dir(dir) {
        Ok(read) => {
            let mut paths: Vec<PathBuf> = read.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            paths.sort();
            paths
        }
        Err(e) => {
            problems.push(Problem { path: dir.to_owned(), message: e.to_string() });
            Vec::new()
        }
    }
}

fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or_default()
}
