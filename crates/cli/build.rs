//! Compile `db/` into the index that ships inside the binary, so a fresh
//! install works offline. A broken database fails the build with the same
//! messages `dbc check` prints.

use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../db");
    println!("cargo::rerun-if-changed={}", dir.display());

    let index = db::compile(&dir).unwrap_or_else(|problems| {
        for problem in &problems {
            println!("cargo::error={problem}");
        }
        std::process::exit(1);
    });
    let out = std::env::var_os("OUT_DIR").unwrap();
    let out = Path::new(&out);
    std::fs::write(out.join("index.json"), serde_json::to_string(&index).unwrap()).unwrap();

    // The icons also ship inside the binary, so the settings page can show
    // them without a network. Discord never sees these copies: it loads icons
    // from wherever the database is published.
    let mut paths: Vec<&str> = index
        .generic
        .values()
        .chain(index.categories.values().flatten().filter_map(|entry| entry.icon.as_ref()))
        .map(|address| db::icon_file(address))
        .collect();
    paths.sort();
    paths.dedup();
    let mut icons = String::from("pub static ICONS: &[(&str, &[u8])] = &[\n");
    for relative in paths {
        let absolute = dir.join(relative).canonicalize().unwrap();
        icons.push_str(&format!("    ({relative:?}, include_bytes!({:?})),\n", absolute.display().to_string()));
    }
    icons.push_str("];\n");
    std::fs::write(out.join("icons.rs"), icons).unwrap();

    describe_for_windows();
}

/// What Explorer, Task Manager and a signature say about the programs.
#[cfg(windows)]
fn describe_for_windows() {
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/fetchcord.ico");
    println!("cargo::rerun-if-changed={}", icon.display());
    winresource::WindowsResource::new()
        .set_icon(icon.to_str().unwrap())
        .set("ProductName", "FetchCord")
        .set("FileDescription", "FetchCord")
        .set("CompanyName", "FetchCord")
        .set("LegalCopyright", "MIT License")
        .compile()
        .unwrap();
}

#[cfg(not(windows))]
fn describe_for_windows() {}
