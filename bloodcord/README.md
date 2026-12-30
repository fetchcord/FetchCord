# BloodCord

FetchCord in Blood, for fun. Windows x64 prototype. Independent of the Rust build.

Use PowerShell 7, Blood 0.0.28 and a working Windows Blood toolchain
(Clang with lld-link, MSVC and the Windows SDK). From this directory:

```powershell
blood check
blood test
blood build -o bloodcord.exe
./test-ipc.ps1
./run.ps1
```

The preview prints one rotation locally. The smoke test uses a private mock pipe.
Neither connects to Discord.

To display your OS, processor, first GPU and RAM usage on your profile,
start Discord desktop, stop any other FetchCord instance and run
`./run.ps1 -Live`. Ctrl+C stops it. Restart after a Discord disconnect.

Blood takes one JSON snapshot on stdin and generates a SET_ACTIVITY request.
It selects the card, handles missing GPUs, limits text length and serializes
the payload. PowerShell supplies Windows CIM data, matches simple patterns
in the repo's db entries, and handles the timer and Discord named pipe.
Memory refreshes every 15 seconds. Hardware names are read once at startup.

This experiment uses the project's public app ID and hosted icon URLs.
It doesn't read your regular FetchCord settings or privacy overrides.
There is no tray, /specs, multi-machine coordination or automatic reconnect.
