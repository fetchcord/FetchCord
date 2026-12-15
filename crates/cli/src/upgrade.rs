//! Replace this copy of FetchCord with a newer release.
//!
//! The file comes from the project's GitHub releases over https, must match
//! the checksum published with it, and must start and name its own version
//! before it takes the old one's place. If anything fails, the old copy
//! stays as it is.
//!
//! Only copies that were downloaded by hand are touched: the AppImage, the
//! macOS application, and the program from an archive. What a package
//! manager or cargo put there is theirs to update.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::update::Release;

/// A release file is about 10 MiB; anything far beyond that is not ours.
const LIMIT: u64 = 150 * 1024 * 1024;
/// Where the new files wait, next to what they replace.
const STAGE: &str = ".fetchcord-update";
const OLD: &str = "fetchcord-old";

#[derive(Debug, PartialEq, Clone, Copy)]
enum Kind {
    AppImage,
    /// `fetchcord.app`
    Bundle,
    /// The program itself, from a .tar.gz or .zip.
    Archive,
}

/// What an update would replace.
#[derive(Debug, PartialEq, Clone)]
pub struct Installed {
    kind: Kind,
    /// The AppImage, the application, or the program.
    path: PathBuf,
}

/// This copy, if it is one that may replace itself.
pub fn installed() -> Result<Installed, String> {
    let image = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this program's own path: {e}"))?;
    let found = classify(image.as_deref(), &exe)?;
    let path = std::fs::canonicalize(&found.path).map_err(|e| format!("{}: {e}", found.path.display()))?;
    Ok(Installed { path, ..found })
}

fn classify(image: Option<&Path>, exe: &Path) -> Result<Installed, String> {
    if let Some(image) = image {
        return Ok(Installed { kind: Kind::AppImage, path: image.to_owned() });
    }
    let has = |name: &str| exe.components().any(|part| part.as_os_str().eq_ignore_ascii_case(name));
    if has("target") {
        return Err("this copy was built from source".to_owned());
    }
    if has(".cargo") {
        return Err("this copy was installed with cargo".to_owned());
    }
    if has("WinGet") {
        return Err("this copy was installed with winget; use `winget upgrade`".to_owned());
    }
    if has("Program Files") || has("Program Files (x86)") {
        return Err("only an administrator may change Program Files; run the new installer to update".to_owned());
    }
    if ["/usr/bin", "/usr/sbin", "/bin", "/nix", "/snap", "/app"].iter().any(|place| exe.starts_with(place)) {
        return Err("this copy belongs to your package manager".to_owned());
    }
    if has("AppTranslocation") {
        return Err("move FetchCord to Applications first; macOS runs it from a temporary place".to_owned());
    }
    let bundle = exe.ancestors().find(|path| path.extension().is_some_and(|e| e == "app") && path.join("Contents/MacOS") == exe.parent().unwrap_or(path));
    Ok(match bundle {
        Some(app) => Installed { kind: Kind::Bundle, path: app.to_owned() },
        None => Installed { kind: Kind::Archive, path: exe.to_owned() },
    })
}

/// The release file for this kind of copy on this system.
fn asset(kind: Kind, version: &str) -> String {
    let arch = std::env::consts::ARCH;
    let (system, archive) = match std::env::consts::OS {
        "windows" => ("pc-windows-msvc", "zip"),
        "macos" => ("apple-darwin", "tar.gz"),
        _ => ("unknown-linux-gnu", "tar.gz"),
    };
    match kind {
        Kind::AppImage => format!("fetchcord-v{version}-{arch}.AppImage"),
        Kind::Bundle => format!("fetchcord-v{version}-{arch}-{system}.dmg"),
        Kind::Archive => format!("fetchcord-v{version}-{arch}-{system}.{archive}"),
    }
}

fn download(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(600))
        // GitHub hands release files out from a second address.
        .redirects(3)
        .https_only(true)
        .user_agent(concat!("fetchcord/", env!("CARGO_PKG_VERSION")))
        .build();
    let response = agent.get(url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("{url} answered {code}"),
        ureq::Error::Transport(e) => format!("could not download {url}: {:?}", e.kind()),
    })?;
    let mut body = Vec::new();
    response.into_reader().take(limit + 1).read_to_end(&mut body).map_err(|e| format!("{url}: {e}"))?;
    if body.len() as u64 > limit {
        return Err(format!("{url} is larger than expected"));
    }
    Ok(body)
}

/// The checksum of `name` in a SHA256SUMS file.
fn checksum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(char::is_whitespace)?;
        let genuine = sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
        (genuine && file.trim_start_matches([' ', '*']) == name).then(|| sum.to_ascii_lowercase())
    })
}

fn sha256(data: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, data).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn quiet(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    command
}

fn must(command: &mut Command) -> Result<String, String> {
    let name = Path::new(command.get_program()).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let output = command.output().map_err(|e| format!("could not run {name}: {e}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(format!("{name} failed: {}", String::from_utf8_lossy(&output.stderr).trim()))
}

/// Download `release` and put it in this copy's place. The running program
/// is the old one until it is started again.
pub fn install(installed: &Installed, release: &Release) -> Result<(), String> {
    let folder = installed.path.parent().ok_or("this copy is not in a folder")?;
    let stage = folder.join(STAGE);
    // Left over from an update that was interrupted.
    let _ = std::fs::remove_dir_all(&stage);
    // Finding out that we may not write here comes before any download.
    std::fs::create_dir(&stage).map_err(|e| format!("FetchCord may not change files in {}: {e}", folder.display()))?;
    let done = install_from(installed, release, &stage);
    let _ = std::fs::remove_dir_all(&stage);
    done
}

fn install_from(installed: &Installed, release: &Release, stage: &Path) -> Result<(), String> {
    let version = release.version.as_str();
    let base = format!("https://github.com/{}/releases/download/v{version}", release.repository);
    let name = asset(installed.kind, version);
    let sums = download(&format!("{base}/SHA256SUMS"), 64 * 1024)?;
    let expected = checksum(&String::from_utf8_lossy(&sums), &name).ok_or_else(|| format!("the release has no {name}"))?;
    let data = download(&format!("{base}/{name}"), LIMIT)?;
    if sha256(&data) != expected {
        return Err(format!("{name} does not match its published checksum"));
    }
    let file = stage.join(&name);
    std::fs::write(&file, data).map_err(|e| format!("{}: {e}", file.display()))?;

    match installed.kind {
        Kind::AppImage => {
            executable(&file)?;
            starts(&file, version)?;
            swap(&[(file, installed.path.clone())], stage)
        }
        Kind::Bundle => {
            let (mount, app) = (stage.join("image"), stage.join("fetchcord.app"));
            std::fs::create_dir(&mount).map_err(|e| e.to_string())?;
            must(Command::new("/usr/bin/hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&mount).arg(&file))?;
            let copied = must(Command::new("/usr/bin/ditto").arg(mount.join("fetchcord.app")).arg(&app));
            let _ = must(Command::new("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&mount));
            copied?;
            starts(&app.join("Contents/MacOS/fetchcord"), version)?;
            swap(&[(app, installed.path.clone())], stage)
        }
        Kind::Archive => {
            // Windows has had tar, which also reads .zip, since 2018.
            let tar = match std::env::var_os("SystemRoot") {
                Some(root) if cfg!(windows) => PathBuf::from(root).join("System32").join("tar.exe"),
                _ => PathBuf::from("tar"),
            };
            must(quiet(&tar).arg("-xf").arg(&file).arg("-C").arg(stage))?;
            let inside = stage.join(name.trim_end_matches(".tar.gz").trim_end_matches(".zip"));
            let program = format!("fetchcord{}", std::env::consts::EXE_SUFFIX);
            starts(&inside.join(&program), version)?;
            let mut moves = Vec::new();
            if cfg!(windows) {
                // Two programs sit side by side; both move on together.
                let folder = installed.path.parent().ok_or("this copy is not in a folder")?;
                for program in ["fetchcord.exe", "fetchcord-app.exe"] {
                    if folder.join(program).exists() {
                        moves.push((inside.join(program), folder.join(program)));
                    }
                }
                if !moves.iter().any(|(_, to)| *to == installed.path) {
                    return Err("this copy was renamed".to_owned());
                }
            } else {
                moves.push((inside.join(program), installed.path.clone()));
            }
            swap(&moves, stage)
        }
    }
}

fn executable(_file: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_file, std::fs::Permissions::from_mode(0o755)).map_err(|e| format!("{}: {e}", _file.display()))?;
    }
    Ok(())
}

/// The new program has to run on this computer, and be what it claims.
fn starts(program: &Path, version: &str) -> Result<(), String> {
    let said = must(quiet(program).arg("--version").env_remove("APPIMAGE").env_remove("APPDIR"))
        .map_err(|e| format!("the new version does not start here: {e}"))?;
    if said.trim() == format!("fetchcord {version}") {
        Ok(())
    } else {
        Err(format!("the new version calls itself `{}`", said.trim()))
    }
}

/// Where a replaced file goes: a running program on Windows can be renamed
/// but not deleted, so it waits beside the new one for the next start.
fn aside(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{OLD}-{name}"))
}

/// Move every new file into place, or none of them.
fn swap(moves: &[(PathBuf, PathBuf)], stage: &Path) -> Result<(), String> {
    if let Some((from, _)) = moves.iter().find(|(from, _)| !from.exists()) {
        return Err(format!("the download has no {}", from.strip_prefix(stage).unwrap_or(from).display()));
    }
    let mut done: Vec<&PathBuf> = Vec::new();
    for (from, to) in moves {
        let old = aside(to);
        discard(&old);
        let moved = std::fs::rename(to, &old).and_then(|()| {
            std::fs::rename(from, to).inspect_err(|_| {
                let _ = std::fs::rename(&old, to);
            })
        });
        if let Err(e) = moved {
            for to in done {
                discard(to);
                let _ = std::fs::rename(aside(to), to);
            }
            return Err(format!("could not replace {}: {e}", to.display()));
        }
        done.push(to);
    }
    for (_, to) in moves {
        discard(&aside(to));
    }
    Ok(())
}

fn discard(path: &Path) {
    let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
}

/// Remove what the last update had to leave behind.
pub fn tidy() {
    let Ok(installed) = installed() else { return };
    discard(&aside(&installed.path));
    if cfg!(windows) {
        for program in ["fetchcord.exe", "fetchcord-app.exe"] {
            discard(&aside(&installed.path.with_file_name(program)));
        }
        // After an update the list of installed programs still names the
        // version the installer brought.
        if installed.path.with_file_name("unins000.exe").exists() {
            let _ = must(quiet(Path::new("reg")).args(listed_version(env!("CARGO_PKG_VERSION"))));
        }
    }
}

/// Arguments for `reg` that correct the version in Windows' list of
/// installed programs. The name of the key is the installer's `AppId`.
fn listed_version(version: &str) -> [&str; 9] {
    const ENTRY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\FetchCord_is1";
    ["add", ENTRY, "/v", "DisplayVersion", "/t", "REG_SZ", "/d", version, "/f"]
}

/// The arguments to carry on with: the same ones, without opening the page.
fn arguments(now: impl Iterator<Item = String>) -> Vec<String> {
    let mut args: Vec<String> = now.filter(|arg| arg != UPDATED).collect();
    if !args.iter().any(|arg| arg == "app") {
        args.insert(0, "app".to_owned());
    }
    if !args.iter().any(|arg| arg == "--background") {
        args.push("--background".to_owned());
    }
    if !args.iter().any(|arg| arg == "--foreground") {
        args.push("--foreground".to_owned());
    }
    args
}

/// Tells the new copy to wait for the old one to be gone.
pub const UPDATED: &str = "--updated";

/// Start the new version of the background app. On Linux this does not
/// return: the new program takes over this very process, so a service
/// manager watching it notices nothing. Elsewhere the caller quits next.
pub fn restart(installed: &Installed) -> Result<(), String> {
    let args = arguments(std::env::args().skip(1));
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::process::CommandExt;
        let error = Command::new(&installed.path).args(args).exec();
        Err(format!("could not start the new version: {error}"))
    }
    #[cfg(target_os = "macos")]
    {
        // `open` hands the application to the system, so that it is not a
        // child of ours and outlives us, also under launchd.
        if installed.kind == Kind::Bundle {
            return must(Command::new("/usr/bin/open").args(["-n", "-g"]).arg(&installed.path).arg("--args").args(args).arg(UPDATED)).map(|_| ());
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let mut command = quiet(&installed.path);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        command.args(args).arg(UPDATED).spawn().map(|_| ()).map_err(|e| format!("could not start the new version: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_copies_downloaded_by_hand_replace_themselves() {
        let kind = |exe: &str| classify(None, Path::new(exe)).map(|found| found.kind);
        assert_eq!(classify(Some(Path::new("/home/a/fetchcord.AppImage")), Path::new("/tmp/.mount/usr/bin/fetchcord")),
            Ok(Installed { kind: Kind::AppImage, path: "/home/a/fetchcord.AppImage".into() }));
        assert_eq!(classify(None, Path::new("/Applications/fetchcord.app/Contents/MacOS/fetchcord")),
            Ok(Installed { kind: Kind::Bundle, path: "/Applications/fetchcord.app".into() }));
        assert_eq!(kind("/home/a/fetchcord/fetchcord"), Ok(Kind::Archive));
        for theirs in ["/usr/bin/fetchcord", "/home/a/.cargo/bin/fetchcord", "/home/a/src/target/debug/fetchcord", "/nix/store/x/bin/fetchcord",
            "/c/Users/a/AppData/Local/Microsoft/WinGet/Packages/x/fetchcord.exe", "/c/Program Files/FetchCord/fetchcord-app.exe",
            "/private/var/folders/x/AppTranslocation/y/d/fetchcord.app/Contents/MacOS/fetchcord"] {
            assert!(kind(theirs).is_err(), "{theirs}");
        }
    }

    #[test]
    fn finds_the_checksum_of_exactly_one_file() {
        let (a, b) = ("a".repeat(64), "B".repeat(64));
        let sums = format!("{a}  fetchcord-v1.0.0.zip\n{b} *fetchcord-v1.0.0.dmg\nnonsense  fetchcord-v1.0.0.txt\n");
        assert_eq!(checksum(&sums, "fetchcord-v1.0.0.zip"), Some(a));
        assert_eq!(checksum(&sums, "fetchcord-v1.0.0.dmg"), Some("b".repeat(64)));
        assert_eq!(checksum(&sums, "fetchcord-v1.0.0.txt"), None);
        assert_eq!(checksum(&sums, "v1.0.0.zip"), None);
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn swapping_replaces_everything_or_nothing() {
        let dir = std::env::temp_dir().join(format!("fetchcord-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let stage = dir.join(STAGE);
        std::fs::create_dir_all(&stage).unwrap();
        let write = |path: &Path, text: &str| std::fs::write(path, text).unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let moves = [(stage.join("one"), dir.join("one")), (stage.join("two"), dir.join("two"))];
        write(&dir.join("one"), "old");
        write(&dir.join("two"), "old");
        write(&stage.join("one"), "new");
        // One new file is missing: nothing is touched.
        assert!(swap(&moves, &stage).is_err());
        assert_eq!((read("one"), read("two")), ("old".into(), "old".into()));
        // The second place cannot be filled: the first is put back.
        write(&stage.join("two"), "new");
        std::fs::remove_file(dir.join("two")).unwrap();
        assert!(swap(&moves, &stage).is_err());
        assert_eq!(read("one"), "old");
        write(&stage.join("one"), "new");
        write(&dir.join("two"), "old");
        swap(&moves, &stage).unwrap();
        assert_eq!((read("one"), read("two")), ("new".into(), "new".into()));
        assert!(!aside(&dir.join("one")).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn carries_on_with_the_same_arguments() {
        let args = |now: &[&str]| arguments(now.iter().map(|s| s.to_string()));
        assert_eq!(args(&[]), ["app", "--background", "--foreground"]);
        assert_eq!(
            args(&["app", "--background", "--config", "/a b", UPDATED]),
            ["app", "--background", "--config", "/a b", "--foreground"]
        );
    }
}
