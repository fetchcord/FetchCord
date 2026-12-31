# BloodCord

**Windows x64 only · Experimental**

A small FetchCord port written in [Blood](https://github.com/anomalyco/blood) for fun. The settings window, Discord connection and hardware detection run in the same executable. There is no browser interface or local web server.

![BloodCord on Windows with a five-card rotation, the processor card editor and a live preview using sample values](../docs/bloodcord-windows.jpg)

## Try it

Open `bloodcord.exe` to preview cards locally. Stop other FetchCord instances before selecting **Go live**. That button saves the current draft and shares the visible cards through Discord desktop.

- **Rotation** shows the cards in order. **Add card** offers 15 presets and a blank card. Use **+ Value** to insert a reading into either line, then pick icons, a duration and the card's position.
- **Detected values** lets you replace a reading, hide it everywhere or choose among multiple drives, GPUs and displays. Leave the replacement empty for automatic detection.
- **Profile buttons** adds up to two web links. Discord may hide these on your own profile.
- **Behavior** controls sign-in startup, pausing for games or named programs, artwork, uptime and optional Fastfetch detection. **Import FetchCord** reads `%APPDATA%\fetchcord\config.toml` into a draft. Review the draft before saving. Import skips device picks, custom service addresses, Fastfetch paths and application update settings.
- **Sharing** optionally links Discord for `/specs`. Review the rows and comparison setting first. Shared requests are handled while live. **Unlink** removes the local link.
- **Save settings** applies edits to the running rotation. **Revert** restores the last saved setup. **Hide to tray** keeps the app running. Click the tray icon to reopen it.

## Build from this branch

Use Blood 0.0.28 with Clang, LLD, the MSVC C++ build tools and Windows SDK. Run these commands in the `bloodcord` directory from an x64 Developer Command Prompt with Blood and LLVM on PATH. The resource compiler embeds the FetchCord icon and preview artwork.

```bat
blood check
blood test
rc /nologo /fo bloodcord.res bloodcord.rc
set "LINK=bloodcord.res"
blood build -o bloodcord.exe
set "LINK="
bloodcord.exe --dry-run
```

The first build fetches the locked Blood packages. The built executable can run on its own. Fastfetch is optional. Only select a trusted local copy of `fastfetch.exe`.

## Command line

| Command | Behavior |
| --- | --- |
| `bloodcord.exe` | Open the native editor in preview mode or restore the existing window |
| `bloodcord.exe --live` | Open the editor and start the saved rotation |
| `bloodcord.exe --background` | Start live in the tray |
| `bloodcord.exe --dry-run` | Print the Discord payloads without publishing |
| `bloodcord.exe report` | Print detected values after overrides and matched artwork |
| `bloodcord.exe doctor` | Check the Discord pipe, settings location and pause state |
| `bloodcord.exe init` | Create the default JSON settings if absent |
| `bloodcord.exe autostart status` | Show the saved startup preference. Also accepts `enable`, `disable` and `move` |

Use `--config FILE` for another JSON profile or `--db FILE` for a version 1 database index.

## Data and limitations

Settings are separate from regular FetchCord, in `%LOCALAPPDATA%\BloodCord.json`. The adjacent `.link` file holds a private bearer credential after linking. Keep it private. Optional database refreshes cache the published FetchCord index next to the settings file.

The normal presence uses local Discord IPC. When enabled, database refresh contacts fetchcord.org. Linking and multi-PC coordination use the FetchCord relay. Discord receives the hardware values you choose to display. Check disk, hostname and other identifiers before sharing.

This branch has no binary auto-updater. Windows detection and the preview cover a subset of FetchCord's sensor and icon combinations. The optional Fastfetch adapter uses whatever sensor data the selected binary returns. Account linking, comparisons and multi-PC handoff are experimental and have not been verified end to end.

See the [regular FetchCord project](https://github.com/fetchcord/FetchCord/tree/master) for supported releases and the [artwork credits](../db/icons/NOTICE.md) for icon sources.
