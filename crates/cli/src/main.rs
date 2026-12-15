mod autostart;
mod config;
mod doctor;
mod presence;
mod games;
mod share;
mod tray;
mod turns;
mod ui;
mod update;
mod upgrade;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use db::Database;
use probe::{Field, Probe, Snapshot};

use config::{category_of, Config};

/// The database as it was when this binary was built (see build.rs).
const EMBEDDED_INDEX: &str = include_str!(concat!(env!("OUT_DIR"), "/index.json"));

const RETRY: Duration = Duration::from_secs(15);

const FOREGROUND: &str = "--foreground";

const USAGE: &str = "\
FetchCord - show your system information as Discord Rich Presence

usage:
  fetchcord              run until stopped (Ctrl+C)
  fetchcord app          run in the background and open the settings page;
                         started again, it reopens the page of the running copy
  fetchcord --dry-run    print what would be sent to Discord, then exit
  fetchcord report       show what was detected and which icons matched
  fetchcord doctor       check everything FetchCord depends on, and say what is wrong
  fetchcord update       install the newest release now
  fetchcord ui           open the settings page in your browser
  fetchcord init         write a default config file
  fetchcord autostart enable     start FetchCord whenever you log in
  fetchcord autostart disable    stop doing that
  fetchcord autostart move       start this copy instead of the one that starts now
  fetchcord autostart status     say whether it is enabled

options:
  --config FILE    use this config file
  --db PATH        use this database (a db/ directory or an index.json)
                   instead of the built-in one
  --no-open        with `ui`: print the address instead of opening a browser
  --port N         with `ui`: listen on this port instead of a free one
  --background     with `app`: do not open the settings page; started from a
                   terminal, let go of it (on Windows: no console window)
  --foreground     with `app --background`: stay attached to the terminal
  --version
";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// Started by a double click rather than from a shell: the windowless
/// Windows program, a macOS application bundle, or an AppImage.
fn started_as_app() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let named_app = exe.file_stem().is_some_and(|stem| stem == "fetchcord-app");
    let in_bundle = cfg!(target_os = "macos") && exe.to_string_lossy().contains(".app/Contents/MacOS/");
    named_app || in_bundle || std::env::var_os("APPIMAGE").is_some() || owns_console()
}

/// On Windows, whether the console window was made just for us: that is a
/// double click in Explorer, not a command typed into a terminal.
#[cfg(windows)]
fn owns_console() -> bool {
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut list = [0u32; 2];
    // SAFETY: the buffer holds the two entries the call is told it may write.
    unsafe { GetConsoleProcessList(list.as_mut_ptr(), 2) == 1 }
}
#[cfg(not(windows))]
fn owns_console() -> bool {
    false
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    if args.is_empty() && started_as_app() {
        args.push("app".to_owned());
    }
    let original = args.clone();
    let config_path = take_option(&mut args, "--config")?.map(PathBuf::from);
    let db_path = take_option(&mut args, "--db")?.map(PathBuf::from);
    let dry_run = take_flag(&mut args, "--dry-run");
    let no_open = take_flag(&mut args, "--no-open");
    let background = take_flag(&mut args, "--background");
    let foreground = take_flag(&mut args, FOREGROUND);
    // Set by a copy that just replaced itself with this one.
    let updated = take_flag(&mut args, upgrade::UPDATED);
    let port = match take_option(&mut args, "--port")? {
        Some(port) => port.parse::<u16>().map_err(|_| format!("--port: `{port}` is not a port number"))?,
        None => 0,
    };

    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version"] => {
            println!("fetchcord {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["init"] => init(config_path),
        ["autostart", "enable"] | ["--install-startup"] => {
            // Refuse to install a login item that would fail on every login.
            Config::load(config_path.clone())?;
            let launch = autostart::Launch::current(config_path.as_deref(), started_as_app())?;
            println!("{}", autostart::enable(&launch)?);
            if let Some(warning) = launch.warning() {
                eprintln!("{warning}");
            }
            Ok(())
        }
        ["autostart", "disable"] | ["--uninstall-startup"] => autostart::disable().map(|said| println!("{said}")),
        ["autostart", "move"] => autostart::take_over().map(|said| println!("{said}")),
        ["autostart", "status"] | ["--startup-status"] => {
            println!("{}", autostart::status()?);
            if let Some(other) = autostart::other() {
                let gone = if other.gone { ", which is gone" } else { "" };
                println!("it starts {}{gone}; `fetchcord autostart move` makes it start this copy", other.program.display());
            }
            Ok(())
        }
        ["ui"] => {
            let path = config_path
                .or_else(config::default_path)
                .ok_or("cannot work out where the config file goes; pass --config FILE")?;
            let database = load_database(db_path.as_deref())?;
            ui::serve(path, &database, db_path.as_deref().filter(|p| p.is_dir()), port, !no_open, None)
        }
        ["app"] => {
            let path = config_path
                .clone()
                .or_else(config::default_path)
                .ok_or("cannot work out where the config file goes; pass --config FILE")?;
            let open = !no_open && !background;
            for _ in 0..40 {
                if !updated || ui::running_instance(&path).is_none() {
                    break;
                }
                sleep(Duration::from_millis(500));
            }
            // One copy per config: a second start only brings up the page.
            if let Some(url) = ui::running_instance(&path) {
                if open {
                    ui::open_browser(&url);
                }
                println!("FetchCord is already running: {url}");
                return Ok(());
            }
            if background && !foreground && in_terminal() && detach(&original, &path)? {
                println!("FetchCord is running in the background; use its tray icon to open the settings or quit");
                return Ok(());
            }
            let database = load_database(db_path.as_deref())?;
            let for_presence = load_database(db_path.as_deref())?;
            // No config file yet is the normal first run: the defaults work.
            let config = Config::load_or_new(&path).unwrap_or_else(|_| {
                // Show nothing rather than cards nobody chose; the presence
                // loop says what is wrong and looks again.
                Config { cycles: Vec::new(), ..Config::default() }
            });
            let (presence_path, may_update) = (path.clone(), db_path.is_none());
            println!("FetchCord is running in the background; use its tray icon to open the settings or quit");
            hide_console();
            upgrade::tidy();
            autostart::repair();
            std::thread::spawn(move || run_presence(config, Some(presence_path), for_presence, may_update));
            // The settings page is served from its own thread and tells us
            // its address; the main thread belongs to the tray icon.
            let (ready, address) = std::sync::mpsc::channel();
            let app = ui::App { launch_config: config_path, ready: Some(ready) };
            let (serve_path, db_dir) = (path.clone(), db_path.clone().filter(|p| p.is_dir()));
            std::thread::spawn(move || {
                let served = ui::serve(serve_path, &database, db_dir.as_deref(), port, open, Some(app));
                // Quit was pressed on the page, or the page could not start.
                quit_app(if served.is_ok() { 0 } else { 1 });
            });
            let url = address.recv().map_err(|_| "the settings page could not start")?;
            let tray = tray::run(move |action| match action {
                tray::Action::OpenSettings => ui::open_browser(&url),
                tray::Action::Quit => {
                    ui::forget_instance(&path);
                    quit_app(0);
                }
            });
            if let Err(e) = tray {
                // A desktop without a tray: the page's Quit button remains.
                eprintln!("no tray icon: {e}");
            }
            loop {
                std::thread::park();
            }
        }
        ["report"] | ["--report-hardware"] => {
            let config = Config::load(config_path)?;
            report(&config, &load_database(db_path.as_deref())?);
            Ok(())
        }
        ["update"] => {
            let Some(release) = update::newer_release()? else {
                println!("FetchCord {} is the newest version", env!("CARGO_PKG_VERSION"));
                return Ok(());
            };
            let version = release.version.clone();
            let by_hand = |why| format!("{why}\nVersion {version} is at {}", update::RELEASES);
            let installed = upgrade::installed().map_err(by_hand)?;
            println!("installing FetchCord {version}");
            upgrade::install(&installed, &release).map_err(by_hand)?;
            println!("done; a copy that is already running keeps its version until it is started again");
            Ok(())
        }
        ["doctor"] => {
            let path = config_path.clone().or_else(config::default_path);
            let database = load_database(db_path.as_deref())?;
            doctor::run(path.as_deref(), Config::load(config_path), &database, |config| snapshot(config, true))
        }
        [] | ["run"] => {
            let config = Config::load(config_path.clone())?;
            let database = load_database(db_path.as_deref())?;
            if dry_run {
                print_plan(&config, &database);
                Ok(())
            } else {
                if background {
                    hide_console();
                }
                // A database given by hand is the one to use; don't replace it.
                run_presence(config, config_path, database, db_path.is_none())
            }
        }
        _ => Err(USAGE.into()),
    }
}

fn load_database(path: Option<&Path>) -> Result<Database, String> {
    let Some(path) = path else {
        return Database::from_json(EMBEDDED_INDEX).map_err(|e| format!("built-in database: {e}"));
    };
    if path.is_dir() {
        let index = db::compile(path).map_err(|problems| {
            problems.iter().map(|p| p.to_string()).collect::<Vec<_>>().join("\n")
        })?;
        return Database::new(index).map_err(|e| e.to_string());
    }
    let json = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Database::from_json(&json).map_err(|e| format!("{}: {e}", path.display()))
}

/// Read the machine. `everything` includes the GPU's sensors even when no
/// card shows them.
fn snapshot(config: &Config, everything: bool) -> Snapshot {
    let probe = Probe {
        fastfetch: Some(config.fastfetch.clone()).filter(|f| !f.is_empty()),
        gpu_sensors: everything || config.shows_gpu_sensors(),
        ..Probe::default()
    };
    let mut snapshot = probe.snapshot();
    presence::apply_overrides(config, &mut snapshot);
    snapshot
}

fn init(path: Option<PathBuf>) -> Result<(), String> {
    let path = path
        .or_else(config::default_path)
        .ok_or("cannot work out where the config file goes; pass --config FILE")?;
    if path.exists() {
        return Err(format!("{} already exists", path.display()));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(&path, config::DEFAULT_CONFIG).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

fn report(config: &Config, database: &Database) {
    let snapshot = snapshot(config, true);
    if let Some(error) = &snapshot.fastfetch_error {
        println!("note: {error}; using built-in detection only\n");
    }

    let mut missing = Vec::new();
    for field in Field::ALL {
        let value = snapshot.get(field);
        let matched = match (value, category_of(field)) {
            (Some(value), Some(category)) => match database.lookup(category, value) {
                Some(entry) => {
                    let art = match (&entry.icon, &entry.app_id) {
                        (Some(_), _) => "icon",
                        (None, Some(_)) => "legacy app",
                        (None, None) => "no icon yet",
                    };
                    format!("{category}/{} ({art})", entry.id)
                }
                None => {
                    missing.push((category, value));
                    "no entry".to_owned()
                }
            },
            _ => String::new(),
        };
        println!("{:<11} {:<46} {matched}", field.as_str(), value.unwrap_or("-"));
    }

    if !missing.is_empty() {
        println!("\nNot in the database yet. To add one, run this in the FetchCord repository");
        println!("(use the general name, not your exact model), then add an icon:");
        for (category, value) in missing {
            println!("  cargo run -p db --bin dbc -- new {category} \"{value}\"");
        }
    }
}

fn print_plan(config: &Config, database: &Database) {
    let plan = presence::plan(config, &snapshot(config, false), database);
    for cycle in &plan.cycles {
        println!(
            "card {}: {}s through {} application {}",
            cycle.number,
            cycle.seconds,
            if cycle.legacy { "legacy" } else { "the" },
            cycle.client_id
        );
        println!("{}\n", serde_json::to_string_pretty(&cycle.activity).unwrap());
    }
    for note in plan.notes() {
        println!("{note}");
    }
}

fn run_presence(
    mut config: Config,
    config_path: Option<PathBuf>,
    mut database: Database,
    may_update: bool,
) -> Result<(), String> {
    let mut updater = update::Updater::default();
    let turns = Arc::new(turns::Turns::default());
    // Answers /specs for as long as we run; idle unless this computer is linked.
    if let Some(path) = config_path.clone().or_else(config::default_path) {
        if let Ok(database) = Database::from_json(EMBEDDED_INDEX) {
            if config.specs_base().is_some() && share::linked(&path) {
                turns.expect();
            }
            let turns = Arc::clone(&turns);
            std::thread::spawn(move || share::listen(path, database, &turns, snapshot));
        }
    }
    // The connection is tied to one Discord application; cycles that use a
    // different one reconnect.
    let mut connection: Option<(String, rpc::Client)> = None;
    let mut waiting_for_discord = false;
    let mut paused_for_game = false;
    let mut paused_for_process: Option<String> = None;
    let mut shown_notes: Vec<String> = Vec::new();
    let mut config_error = String::new();

    loop {
        // Pick up changes saved by the settings page or an editor. A config
        // that no longer parses keeps the last good one running.
        match Config::load(config_path.clone()) {
            Ok(new) => {
                config = new;
                let skipped = config.skipped.join("\n");
                if !skipped.is_empty() && skipped != config_error {
                    eprintln!("left out of the settings, as this version does not know it:\n{skipped}");
                }
                config_error = skipped;
            }
            // The background app starts before any settings were saved.
            Err(_) if config_path.as_ref().is_some_and(|path| !path.exists()) => {
                config = Config::default();
                config_error.clear();
            }
            Err(e) if e != config_error => {
                eprintln!("{e}\nkeeping the previous settings");
                config_error = e;
            }
            Err(_) => {}
        }
        let source = (may_update && config.update_database).then_some(config.icon_base());
        if let Some(newer) = updater.poll(source, Instant::now()) {
            database = newer;
        }
        if !config.pause_when.is_empty() {
            let running = games::running_processes();
            if let Some(name) = games::matching_process(&config.pause_when, &running) {
                // Dropping the connection clears the presence, leaving the
                // profile to the program the user named.
                connection = None;
                turns.out();
                if paused_for_process.as_deref() != Some(name) {
                    eprintln!("Pausing: {name} is running.");
                    paused_for_process = Some(name.to_owned());
                }
                sleep(RETRY);
                continue;
            }
        }
        if let Some(name) = paused_for_process.take() {
            eprintln!("{name} closed, resuming.");
        }
        // Re-probe once per rotation: memory, battery and disk move.
        let plan = presence::plan(&config, &snapshot(&config, false), &database);
        let notes = plan.notes();
        if notes != shown_notes {
            for note in &notes {
                eprintln!("{note}");
            }
            shown_notes = notes;
        }
        if plan.cycles.is_empty() {
            // Stay alive: the settings page may be about to fix this.
            connection = None;
            turns.out();
            sleep(RETRY);
            continue;
        }

        let alone = config.several_computers == config::Several::Always;
        let only = config.several_computers == config::Several::Only;
        if alone {
            turns.out();
        } else {
            turns.follow(only);
        }
        // Another computer's turn: leave the profile to it.
        if !turns.mine() {
            connection = None;
            turns.wait(RETRY);
            continue;
        }

        for cycle in &plan.cycles {
            if !turns.mine() {
                break;
            }
            if config.pause_for_games && games::running() {
                // Dropping the connection clears the presence, leaving the
                // profile to the game. Look again shortly.
                if connection.take().is_some() || !paused_for_game {
                    eprintln!("a game is running; the presence is paused until it ends");
                }
                paused_for_game = true;
                turns.out();
                sleep(RETRY);
                break;
            }
            if paused_for_game {
                eprintln!("the game ended; showing the presence again");
                paused_for_game = false;
            }
            if connection.as_ref().is_some_and(|(id, _)| *id != cycle.client_id) {
                connection = None; // dropping the client closes the socket
            }
            if connection.is_none() {
                match rpc::Client::connect(&cycle.client_id) {
                    Ok((client, _)) => {
                        if waiting_for_discord {
                            eprintln!("connected to Discord");
                            waiting_for_discord = false;
                        }
                        connection = Some((cycle.client_id.clone(), client));
                    }
                    Err(rpc::Error::NotRunning) => {
                        turns.out();
                        if !waiting_for_discord {
                            eprintln!("Discord is not running; waiting for it");
                            waiting_for_discord = true;
                        }
                        sleep(RETRY);
                        continue;
                    }
                    Err(e) => {
                        turns.out();
                        eprintln!("cycle {}: could not connect: {e}", cycle.number);
                        sleep(RETRY);
                        continue;
                    }
                }
            }

            // Only a computer that can show its cards takes part.
            if !alone {
                turns.ready(only);
                if !turns.mine() {
                    break;
                }
            }
            let (_, client) = connection.as_mut().expect("connected above");
            match client.set_activity(Some(&cycle.activity)) {
                Ok(_) => turns.rest(Duration::from_secs(cycle.seconds)),
                // Discord refused this activity; the connection is still good.
                Err(e @ rpc::Error::Discord { .. }) => {
                    eprintln!("cycle {}: {e}", cycle.number);
                    sleep(Duration::from_secs(config::MIN_SECONDS));
                }
                // Discord went away; reconnect on the next cycle.
                Err(e) => {
                    eprintln!("lost the connection to Discord: {e}");
                    connection = None;
                    turns.out();
                    sleep(RETRY);
                }
            }
        }
        turns.done();
    }
}

/// End the background app. The thread that owns the tray icon does the
/// exiting; without a tray, or if that thread does not react, exit here.
fn quit_app(code: i32) {
    if !tray::stop(code) {
        std::process::exit(code);
    }
    // This may be the tray's own thread, which must get back to its loop to
    // act on the request, so the fallback waits elsewhere.
    std::thread::spawn(move || {
        sleep(Duration::from_secs(3));
        std::process::exit(code);
    });
}

/// Whether someone started us from a terminal. A service manager did not,
/// and it stops everything once the program it started is gone; login
/// entries written by 4.0.0 do not say `--foreground`.
fn in_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() || std::io::stdout().is_terminal() || std::io::stderr().is_terminal()
}

/// Start a detached copy in its own session and wait until it answers.
/// Returns `false` where `--background` only hides the window (Windows).
fn detach(args: &[String], config_path: &Path) -> Result<bool, String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};

        unsafe extern "C" {
            fn setsid() -> i32;
        }

        // Inside an AppImage our own path is a mount that goes away with us.
        let exe = match std::env::var_os("APPIMAGE") {
            Some(image) => PathBuf::from(image),
            None => std::env::current_exe().map_err(|e| format!("cannot find this program's own path: {e}"))?,
        };
        let mut command = Command::new(exe);
        command.args(args).arg(FOREGROUND);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: setsid runs in the child before exec and takes no pointers.
        unsafe {
            command.pre_exec(|| {
                if setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn().map_err(|e| format!("could not start in the background: {e}"))?;
        for _ in 0..100 {
            if ui::running_instance(config_path).is_some() {
                return Ok(true);
            }
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return Err(format!("could not start in the background: {status}"));
            }
            sleep(Duration::from_millis(50));
        }
        Ok(true)
    }
    #[cfg(not(unix))]
    {
        let _ = (args, config_path);
        Ok(false)
    }
}

/// Let go of the console window, for a copy started at sign-in on Windows.
/// Anything printed afterwards goes nowhere.
#[cfg(windows)]
fn hide_console() {
    extern "system" {
        fn FreeConsole() -> i32;
    }
    // SAFETY: takes no arguments and only detaches this process from its console.
    unsafe {
        FreeConsole();
    }
}
#[cfg(not(windows))]
fn hide_console() {}

/// Remove `flag VALUE` from the arguments and return the value.
fn take_option(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    let Some(at) = args.iter().position(|a| a == flag) else {
        return Ok(None);
    };
    if at + 1 >= args.len() {
        return Err(format!("{flag} needs a value"));
    }
    args.remove(at);
    Ok(Some(args.remove(at)))
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != flag);
    args.len() != before
}
