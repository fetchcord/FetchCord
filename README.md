# rigcord

Show your system information as Discord Rich Presence: distro, CPU, GPU, memory, mainboard, terminal and more, rotating as a set of cards with matching logos.

A from-scratch rewrite in Rust of the idea behind the original [FetchCord](https://github.com/fetchcord/FetchCord). It is a single binary for Linux, Windows and macOS, and adding a new distro or piece of hardware is one small file and one image.

Only Linux has been run so far. Windows and macOS are written but untested.

## Installing

With a [Rust toolchain](https://rustup.rs) installed, on Linux, macOS or Windows:

```bash
cargo install --git https://github.com/nyannoying1337/rigcord rigcord
```

Then `rigcord` runs it, and `rigcord ui` opens the settings page.

## Running

Discord's desktop client must be open.

```bash
cargo run -p rigcord               # run until Ctrl+C
cargo run -p rigcord -- ui         # settings page in your browser
cargo run -p rigcord -- report     # what was detected, and which logos matched
cargo run -p rigcord -- --dry-run  # print what would be sent, then exit
```

[fastfetch](https://github.com/fastfetch-cli/fastfetch) is used for detection when it is installed. Without it, a built-in fallback covers the basics.

## Running it as a background app

The downloads on the releases page start rigcord as a background app: no
terminal, no window. Opening it runs the presence and shows the settings page
in your browser; opening it again brings that page back. The page has a
**Start at login** switch and a **Quit rigcord** button (both under *Discord
connection*).

| System  | Download                 | Notes |
| ------- | ------------------------ | ----- |
| macOS   | `rigcord-…-darwin.dmg`   | Drag rigcord to Applications. It is not signed with an Apple developer certificate, so the first time, right-click it and choose **Open**. It has no Dock icon. |
| Windows | `rigcord-…-msvc.zip`     | Double-click `rigcord-app.exe`. `rigcord.exe` is the same program for use in a terminal. |
| Linux   | `rigcord-…-x86_64.AppImage` | Make it executable and open it. |

From a terminal the same thing is `rigcord app` (add `--background` to skip
opening the page). Plain `rigcord` still runs in the foreground until Ctrl+C.

Without fastfetch installed, rigcord asks the system itself: on macOS and
Windows it finds the model, GPU, displays and battery as well as the basics.
With fastfetch it also knows the terminal, package count and more.

## Starting at login

Install the binary somewhere permanent first, then turn autostart on:

```bash
cargo install --path crates/cli
rigcord autostart enable
```

`rigcord autostart status` says whether it is on, and `rigcord autostart disable` turns it off. Nothing needs administrator rights: Linux gets a systemd user service (or an autostart entry where there is no systemd user session), macOS a launch agent, and Windows a value in your user's `Run` registry key. If Discord is not open yet, rigcord waits for it.

## Setting it up as your own

rigcord needs no setup: it ships with the project's Discord application and icon address built in. Two settings, on the settings page under "Discord connection", let you replace them:

1. A Discord application of your own, from the [developer portal](https://discord.com/developers/applications). Its name is what shows as the activity title.
2. An icon address of your own: a public https address serving `index.json` and the `icons` folder.

A fork gets the second one automatically. In the repository's settings, set Pages > Source to "GitHub Actions"; every push that touches `db/` then publishes the icons and the compiled `index.json` to `https://<user>.github.io/<repository>/`.

Running copies fetch `index.json` from the icon address when they start and once a day, so a new entry reaches everyone without a new release. Turn that off with `update_database = false`.

## Adding to the database

See [db/README.md](db/README.md). In short:

```bash
cargo run -p db --bin dbc -- new os "My Distro"
cargo run -p db --bin dbc -- check
```

## Security of database updates

A running copy downloads one file, `index.json`, from the icon address. That download is treated as untrusted:

- It is read into memory, never written to disk and never executed. Nothing else is downloaded.
- It must be valid JSON in the index format, at most 2 MiB, fetched over https with no redirects. Anything else is refused and the built-in database is used.
- Every field is checked. Icon addresses must be exactly `icons/<folder>/<file>.png` (or jpg, webp, gif), so they cannot point outside the icons folder or at another site. Ids, names, patterns and application ids have strict shapes and size limits.

The worst a tampered index can do is change which logo from the same site appears on a card. Set `update_database = false` to never download it.

## Releasing

Pushing a tag such as `v0.1.0` builds binaries for Linux, macOS (Apple silicon and Intel) and Windows and attaches them, with checksums, to a GitHub release. Every push and pull request runs the tests on all three systems.

## Layout

| Path | What it is |
| --- | --- |
| `crates/cli` | The `rigcord` binary: config, cards, run loop, settings page |
| `crates/probe` | System detection: fastfetch plus a native fallback |
| `crates/db` | Database format, validator, matcher and the `dbc` tool |
| `crates/rpc` | Discord local IPC client |
| `db/` | The database: one TOML file per entry, and the icons |
| `tools/` | Scripts that draw the generic icons and fetch brand logos |
| `.github/workflows/` | CI, release builds, and publishing the database |

## Credits

- Match patterns and legacy Discord application IDs started from the original FetchCord's tables (MIT).
- Brand logo shapes come from [Simple Icons](https://simpleicons.org) (CC0). They are trademarks of their owners; see [db/icons/NOTICE.md](db/icons/NOTICE.md).

MIT licensed.
