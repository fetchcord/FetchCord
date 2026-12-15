//! The compiler must reject every kind of broken entry with a useful message.

use std::fs;
use std::path::{Path, PathBuf};

/// A fresh database directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("os")).unwrap();
    fs::create_dir_all(dir.join("icons/os")).unwrap();
    dir
}

fn messages(dir: &Path) -> Vec<String> {
    match db::compile(dir) {
        Ok(_) => Vec::new(),
        Err(problems) => problems.into_iter().map(|p| p.message).collect(),
    }
}

#[test]
fn compiles_a_valid_entry_with_icon() {
    let dir = scratch("valid");
    fs::write(dir.join("README.md"), "ignored").unwrap();
    fs::write(dir.join("icons/os/arch.png"), [0u8; 16]).unwrap();
    fs::write(dir.join("os/arch.toml"), "name = \"Arch Linux\"\nmatch = ['\\barch\\b']\nicon = \"arch.png\"\n").unwrap();

    let index = db::compile(&dir).unwrap();
    let entry = &index.categories[&db::Category::Os][0];
    assert_eq!(entry.id, "arch");
    // The address carries a version taken from the icon's content.
    let icon = entry.icon.clone().unwrap();
    assert_eq!(icon, "icons/os/arch.png?v=69691905");
    assert_eq!(db::icon_file(&icon), "icons/os/arch.png");
    assert_eq!(
        serde_json::to_string(&index).unwrap(),
        r#"{"version":1,"categories":{"os":[{"id":"arch","name":"Arch Linux","match":["\\barch\\b"],"icon":"icons/os/arch.png?v=69691905"}]}}"#
    );

    // A changed icon gets a new address; the same bytes always give the same one.
    fs::write(dir.join("icons/os/arch.png"), [1u8; 16]).unwrap();
    let changed = db::compile(&dir).unwrap().categories[&db::Category::Os][0].icon.clone().unwrap();
    assert_ne!(changed, icon);
    assert!(changed.starts_with("icons/os/arch.png?v="));
}

#[test]
fn reports_every_problem() {
    let dir = scratch("broken");
    fs::create_dir_all(dir.join("distro")).unwrap();
    fs::write(dir.join("os/Bad Name.toml"), "").unwrap();
    fs::write(dir.join("os/notes.txt"), "").unwrap();
    fs::write(dir.join("os/a.toml"), "name = \"A\"\nmatch = ['(']\n").unwrap();
    fs::write(dir.join("os/b.toml"), "name = \"B\"\nmatch = ['x']\nicon = \"missing.png\"\n").unwrap();
    fs::write(dir.join("os/c.toml"), "name = \"C\"\nmatch = ['X']\napp_id = \"abc\"\n").unwrap();
    fs::write(dir.join("os/d.toml"), "name = \"D\"\nmatch = []\nicon = \"../../etc/passwd\"\n").unwrap();
    fs::write(dir.join("os/e.toml"), "name = \"E\"\nmatch = ['e']\ncolour = \"red\"\n").unwrap();
    fs::write(dir.join("os/f.toml"), "name = \" \"\nmatch = ['']\nicon = \"f.svg\"\n").unwrap();

    let got = messages(&dir).join("\n");
    for expected in [
        "unknown category `distro`",
        "file name must be lowercase",
        "only .toml entry files",
        "bad pattern `(`",
        "icon file `icons/os/missing.png` does not exist",
        "pattern `X` is already used by `b`",
        "`app_id` must be a numeric",
        "`match` needs at least one pattern",
        "`icon` must be a plain file name",
        "unknown field `colour`",
        "`name` must not be empty",
        "empty pattern would match everything",
        "icon must be one of",
    ] {
        assert!(got.contains(expected), "missing `{expected}` in:\n{got}");
    }
}
