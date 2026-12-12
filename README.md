# rigcord

Show your system information as Discord Rich Presence: distro, CPU, GPU, memory, mainboard, terminal and more, rotating as a set of cards with matching logos.

A from-scratch rewrite in Rust of the idea behind the original [FetchCord](https://github.com/fetchcord/FetchCord). It is a single binary for Linux, Windows and macOS, and adding a new distro or piece of hardware is one small file and one image.

Only Linux has been run so far. Windows and macOS are written but untested.

## Running

Discord's desktop client must be open.

```bash
cargo run -p rigcord               # run until Ctrl+C
cargo run -p rigcord -- ui         # settings page in your browser
cargo run -p rigcord -- report     # what was detected, and which logos matched
cargo run -p rigcord -- --dry-run  # print what would be sent, then exit
```

[fastfetch](https://github.com/fastfetch-cli/fastfetch) is used for detection when it is installed. Without it, a built-in fallback covers the basics.

## Starting at login

Install the binary somewhere permanent first, then turn autostart on:

```bash
cargo install --path crates/cli
rigcord autostart enable
```

`rigcord autostart status` says whether it is on, and `rigcord autostart disable` turns it off. Nothing needs administrator rights: Linux gets a systemd user service (or an autostart entry where there is no systemd user session), macOS a launch agent, and Windows a value in your user's `Run` registry key. If Discord is not open yet, rigcord waits for it.

## Setting it up as your own

Logos are sent to Discord as image addresses, so they need two things:

1. A Discord application of your own, from the [developer portal](https://discord.com/developers/applications). Its name is what shows as the activity title.
2. The `db/icons` folder published at a public https address.

On GitHub the second one is automatic. In the repository's settings, set Pages > Source to "GitHub Actions"; every push that touches `db/` then publishes the icons and the compiled `index.json` to `https://<user>.github.io/<repository>/`. Use that address as the icon address.

Running copies fetch `index.json` from the icon address when they start and once a day, so a new entry reaches everyone without a new release. Turn that off with `update_database = false`.

Enter both on the settings page under "Discord connection". Until then, cards fall back to the original FetchCord's artwork where an entry has it.

## Adding to the database

See [db/README.md](db/README.md). In short:

```bash
cargo run -p db --bin dbc -- new os "My Distro"
cargo run -p db --bin dbc -- check
```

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
