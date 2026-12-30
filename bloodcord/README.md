# BloodCord

FetchCord in Blood, for fun. A standalone Windows x64 experiment, independent
of the Rust build. All application code and tests are Blood. The executable
calls Win32 directly and needs no shell, Fastfetch or background helper.

From this directory with Blood 0.0.28, Clang, lld-link, MSVC and the Windows SDK:

```text
blood check
blood test
blood build -o bloodcord.exe
.\bloodcord.exe --dry-run
```

Running without arguments also previews the JSON locally. Tests use a
private mock pipe and never contact Discord.

To publish your Windows edition, CPU, primary display adapter and RAM usage,
start Discord desktop, stop any other FetchCord instance and run
`.\bloodcord.exe --live`. Ctrl+C stops it. Restart after a disconnect.
Hardware is detected once and memory is refreshed every 15 seconds.

The executable uses the project's public app ID and hosted icon URLs.
It reads simple single-line hardware match arrays from the sibling
`../db` directory relative to the executable. It falls back to built-in
vendor and Windows icons when copied out on its own.

This prototype does not read your FetchCord settings or privacy overrides.
It omits tray integration, /specs, multi-machine coordination and reconnects.
Windows ANSI API strings that are invalid UTF-8 may fall back to generic
labels or missing artwork.
