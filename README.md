# FetchCord in Blood

> **Windows x64 only · Just an experiment.** This branch tries out a native Windows version of FetchCord written in [Blood](https://github.com/anomalyco/blood).

Arrange your Discord cards, choose which hardware details to show and preview changes in one small Windows app. The settings editor lives inside the EXE.

![Native FetchCord editor with a rotation list, card controls and Discord preview using sample hardware](docs/bloodcord-windows.jpg)

[Build and try the experiment](bloodcord/README.md) · [Go to regular FetchCord](https://github.com/fetchcord/FetchCord/tree/master)

---

# FetchCord 4 (Rust)

The documentation below covers the regular cross-platform app. The Blood experiment has its own [build and usage instructions](bloodcord/README.md).

Show your system information as Discord Rich Presence: distro, CPU, GPU, memory, mainboard, terminal and more, rotating as a set of cards with matching logos.

![The settings page: the cards in rotation on the left, a live preview of the Discord profile on the right](docs/settings.png)

FetchCord 4 is a full Rust rewrite of the original FetchCord: a single binary for Linux, Windows and macOS, replacing the Python 3 implementation. No Python is required, fastfetch is optional (a built-in fallback covers the basics), and Discord's desktop client is required. Adding a new distro or piece of hardware is one small file and one image.

- **Rich Presence** that rotates through cards you arrange in a settings page, with a live preview.
- **`/specs` in Discord** posts the whole computer on request: every drive, GPU and display.
- **Runs in the background** with a tray icon, and can start at login.
- **Private by design**: no accounts, no telemetry, nothing stored on a server. See [PRIVACY.md](PRIVACY.md).

Join the community on [Discord](https://discord.gg/P4h9kdV).

Linux is where it is developed and used daily. On macOS the background app, linking and `/specs` have been tried by hand on an Apple silicon MacBook. Windows builds pass the automated tests on every change, but the newest features have had little use there yet.

FetchCord 4 keeps the Discord application id and `/specs` relay that rigcord used, so both work side by side. Its settings live in a folder of their own (`fetchcord`): coming from rigcord, set up your cards, start at login and the `/specs` link once more. Releasing, updating and the database formats are otherwise unchanged.

## Installing

Download the app for your system from the [releases page](https://github.com/fetchcord/FetchCord/releases/latest); the table under [Running it as a background app](#running-it-as-a-background-app) says which file.

Or, with a [Rust toolchain](https://rustup.rs) installed, on Linux, macOS or Windows:

```bash
cargo install --git https://github.com/fetchcord/FetchCord fetchcord
```

Then `fetchcord` runs it, and `fetchcord ui` opens the settings page.

## Running

Discord's desktop client must be open.

```bash
cargo run -p fetchcord               # run until Ctrl+C
cargo run -p fetchcord -- ui         # settings page in your browser
cargo run -p fetchcord -- report     # what was detected, and which logos matched
cargo run -p fetchcord -- --dry-run  # print what would be sent, then exit
cargo run -p fetchcord -- doctor     # check everything it depends on
```

If something does not work, start with `fetchcord doctor`. It checks the
settings file, fastfetch, Discord, the icon address and the `/specs` link,
and says what to do about each problem. Its output names no account, hostname
or home folder, so it can go straight into a bug report.

[fastfetch](https://github.com/fastfetch-cli/fastfetch) is used for detection when it is installed. Without it, a built-in fallback covers the basics.

## Running it as a background app

The downloads on the releases page start fetchcord as a background app: no
terminal, no window. Opening it runs the presence and shows the settings page
in your browser; opening it again brings that page back. It sits in the
system tray (the menu bar on macOS): click the icon for the settings page,
right-click it for **Open settings** and **Quit fetchcord**. The page itself has
a **Start at login** switch and a Quit button (under *Discord connection*),
for desktops without a tray.

| System  | Download                 | Notes |
| ------- | ------------------------ | ----- |
| macOS   | `fetchcord-…-darwin.dmg`   | Drag fetchcord to Applications. It is not signed with an Apple developer certificate, so macOS blocks it the first time: open **System Settings > Privacy & Security** and choose **Open Anyway** (before macOS 15, right-click it and choose **Open**). It has no Dock icon. |
| Windows | `fetchcord-…-setup.exe`  | Adds a Start menu entry and an uninstaller. Asks whether to install just for you, which needs no administrator, or for all users in `Program Files`, where FetchCord tells you about new versions but cannot install them itself. It is not signed yet, so Windows may warn: choose **More info > Run anyway**. |
| Windows, without installing | `fetchcord-…-msvc.zip` | Unzip it and open `fetchcord-app.exe`. In a terminal, `fetchcord.exe` is the command-line tool. |
| Linux   | `fetchcord-…-x86_64.AppImage` | Make it executable and open it. |

From a terminal the same thing is `fetchcord app` (add `--background` to skip
opening the page and let go of the terminal). Plain `fetchcord` still runs in
the foreground until Ctrl+C.

Storage is every built-in drive added up; removable and read-only drives
and small system partitions are left out unless ticked.

A machine with several GPUs or displays lists each one under *Detected
values* in the settings page. Tick the ones to show; with none ticked fetchcord
shows every real one and leaves out virtual ones (streaming, remote desktop
and VR displays). In the config file this is `[pick]`, for example
`gpu = ["NVIDIA GeForce RTX 4080"]` or `disk = ["C:\\", "D:\\"]`.

On Windows, `{resolution}` lists each active monitor, primary first, with
its brand and model when available. For example, `Samsung Odyssey G85SB:
3440x1440 @ 175 Hz`. Identical monitors get numbered labels so you can
pick them separately. Older resolution-only picks still match every
monitor running that mode.

Without fastfetch installed, fetchcord asks the system itself: on macOS and
Windows it finds the model, GPU, displays and battery as well as the basics.
With fastfetch it also knows the terminal, package count and more.

### GPU load, memory and temperature

`{gpu-usage}`, `{gpu-memory}` and `{gpu-temp}` describe the main GPU; the
**Graphics usage** card uses all three. What exists depends on the maker,
driver and system. A number the GPU does not report is left out, along with
the line it is on.

- **With fastfetch**, fetchcord shows whatever it reports, on every system.
- **On Linux**, the kernel fills the gaps: AMD cards report all three
  without fastfetch. Intel cards have no load figure of their own, so fetchcord
  adds up the GPU time of your programs; the desktop's compositor usually
  cannot be counted.
- **For NVIDIA without fastfetch**, `nvidia-smi` is asked instead.

They are only read when a card, `/specs` or the settings page shows them,
because asking can wake a laptop's sleeping GPU. This has been tried on an
Intel Arc on Linux and an Apple M5, which has no video memory of its own to
report; reports from other cards and systems are welcome.

### Install age

`{install-age}` is how long ago the system was installed, such as `412 days`.
It is the age of the root filesystem on Linux, of the first-run setup on
macOS, and the oldest install date in the registry on Windows. Restoring a
disk image or moving to a new drive can make it wrong.

## Answering /specs

Rich Presence has room for two lines. With `/specs`, typing the command in
Discord posts the whole computer: every drive, GPU and display, read at that
moment. `/specs-private` shows it only to you.

![A /specs card in Discord with the system's logo, then processor, graphics and memory with their current use, then each drive and each display](docs/specs-card.png)

It is off until you press **Link Discord** in the settings page (under
*Discord connection*) and approve the request that appears in your Discord
app. (If Discord is not open, the sign-in opens in your browser instead.)
From then on, while fetchcord runs, it
answers the command itself. Nothing is stored on any server: no hardware
details and no account. The card is named after the kind of computer
("Desktop"), not its hostname, and you can rename it. **Unlink** forgets the
link on that computer.

**Rows on the card** in the settings page chooses what is posted: untick
drives, the mainboard or anything else you would rather keep to yourself.

`/specs-compare @someone` puts your computer next to theirs in one message.
It keeps to the hardware; load, temperatures and single drives stay in `/specs`.
Both of you need fetchcord running and linked. Nothing is read from either
computer until the person you asked presses **Compare**; they can also
decline. It ends with a verdict: who has more memory and storage, and who has
gone longest without a reboot or a reinstall. Rows either of you hides are
not judged. **Allow comparisons** in the settings page turns comparing
off altogether.

With fetchcord on several computers, the command's `computer` option lists the
ones running, and **Default computer** decides which answers a plain `/specs`.

They take turns with the presence too: each shows its cards once, then the
next one does. When one quits, pauses or goes to sleep, the others carry on.
**With several computers** in the settings page changes that: **Only this
computer** keeps the others quiet while this one can show its cards, and
**Ignore the others** shows its cards all the time. In the config file this
is `several_computers = "turns"`, `"only"` or `"always"`. Each computer needs
to be linked and have Discord open.

The relay service is in [service/specs](service/specs), and
[PRIVACY.md](PRIVACY.md) says exactly what it sees.

## Staying out of the way

- **Pause for games** (off by default) clears the presence while a game
  started through Steam is running, so your profile shows the game. It
  works on Linux and Windows; games from other launchers are not detected.
  The `pause_when` list in the config file adds more programs to watch for
  by name, so presence also pauses while any of them is running.
- **New versions**: once a day the background app asks GitHub whether a newer
  release exists, installs it and restarts as the new version. It waits until
  the settings page has not been used for half an hour. `install_updates =
  false` makes it only say so in the settings page, and `check_updates =
  false` stops it from looking. `fetchcord update` updates right away.

  This works for the AppImage, the macOS application and the programs from an
  archive. Copies installed by winget, cargo or a Linux package manager are
  left to those.

## Starting at login

Install the binary somewhere permanent first, then turn autostart on:

```bash
cargo install --path crates/cli
fetchcord autostart enable
```

`fetchcord autostart status` says whether it is on, and `fetchcord autostart disable` turns it off. Nothing needs administrator rights: Linux gets a systemd user service (or an autostart entry where there is no systemd user session), macOS a launch agent, and Windows a value in your user's `Run` registry key. If Discord is not open yet, fetchcord waits for it.

If you move or rename the program, open it once: it notices that the old path is gone and starts from the new one. If the old copy is still there, that one keeps starting until you choose **Start this copy** in the settings or run `fetchcord autostart move`.

## Setting it up as your own

fetchcord needs no setup: it ships with the project's Discord application and icon address built in. Two settings, on the settings page under "Discord connection", let you replace them:

1. A Discord application of your own, from the [developer portal](https://discord.com/developers/applications). Its name is what shows as the activity title.
2. An icon address of your own: a public https address serving `index.json` and the `icons` folder.

A fork gets the second one automatically. In the repository's settings, set Pages > Source to "GitHub Actions"; every push that touches `db/` then publishes the icons and the compiled `index.json` to `https://<user>.github.io/<repository>/`. FetchCord's own copy is at <https://fetchcord.org/FetchCord/>, because the organization's pages use that domain.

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

## Security of program updates

An update is a program, so it is held to more:

- It comes only from this project's GitHub releases, over https. No setting
  can point it somewhere else. If the project is renamed or moved on GitHub,
  fetchcord follows GitHub's own forwarding to the new place.
- It must match the SHA-256 checksum published with the release, start on
  your computer, and report the expected version. Only then is the old copy
  replaced; if anything fails, the old one stays.

The checksum catches a damaged download. It does not protect against someone
who can publish releases in this repository, since they could publish a
matching checksum too. Set `install_updates = false` if you would rather
decide about each version yourself.

## Uninstalling

- **Windows, installed:** remove FetchCord under Settings > Apps. It turns off start at login and asks whether to delete your settings too.
- **Everything else:** run `fetchcord autostart disable` or turn off **Start at login**, quit FetchCord, and delete the program. Your settings are in the `fetchcord` folder under `~/.config` (Linux), `~/Library/Application Support` (macOS) or `%APPDATA%` (Windows).

## Code signing policy

The downloads are not signed yet. For Windows, the project is applying to the [SignPath Foundation](https://signpath.org). Once it is accepted, this applies: free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **What is signed:** the Windows programs and their installer, and only files that GitHub Actions built from this repository for a version tag.
- **Committers and reviewers:** [BlivionIaG](https://github.com/BlivionIaG), [luni-moon](https://github.com/luni-moon), [MrPotatoBobx](https://github.com/MrPotatoBobx) and [nyannoying1337](https://github.com/nyannoying1337). Every change to `master` goes through a pull request. One of them approves it, except that the two approvers below may merge their own.
- **Approvers:** [BlivionIaG](https://github.com/BlivionIaG) and [nyannoying1337](https://github.com/nyannoying1337). Only they can create version tags, and one of them approves each signature by hand.
- **Privacy:** [PRIVACY.md](PRIVACY.md) lists everything FetchCord sends, to whom, and how to turn it off.

## Releasing

Pushing a tag such as `v4.0.0` builds binaries for Linux, macOS (Apple silicon and Intel) and Windows and attaches them, with checksums, to a GitHub release. Every push and pull request runs the tests on all three systems.

## Layout

| Path | What it is |
| --- | --- |
| `crates/cli` | The `fetchcord` binary: config, cards, run loop, settings page |
| `crates/probe` | System detection: fastfetch plus a native fallback |
| `crates/db` | Database format, validator, matcher and the `dbc` tool |
| `crates/rpc` | Discord local IPC client |
| `service/specs` | The relay behind `/specs`, a Cloudflare Worker |
| `packaging/` | Icons and the files that make the DMG, the AppImage and the Windows installer |
| `db/` | The database: one TOML file per entry, and the icons |
| `tools/` | Scripts that draw the generic icons and fetch brand logos |
| `.github/workflows/` | CI, release builds, and publishing the database |

## Credits

- Original FetchCord and its contributors, for the project and the idea this rewrite carries forward.
- [nyannoying1337](https://github.com/nyannoying1337) and rigcord contributors, whose Rust implementation FetchCord 4 is based on.
- Match patterns and legacy Discord application IDs started from the original FetchCord's tables (MIT).
- Brand logo shapes come from [Simple Icons](https://simpleicons.org) (CC0). They are trademarks of their owners; see [db/icons/NOTICE.md](db/icons/NOTICE.md).

MIT licensed.
