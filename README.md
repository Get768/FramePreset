# FramePreset

Game graphics presets and an FPS overlay for Windows. Pick a game, compare the proposed config edits, and decide whether to apply them. FramePreset keeps the original file so you can put it back.

## Quick start

Extract the entire ZIP and run **FramePreset.cmd**. The source distribution requires an installed **64-bit CPython 3.11 or later with Tcl/Tk**. It has no pip dependencies. If the Windows `py` launcher is not registered, open PowerShell in the extracted folder and use the path to your Python installation:

```powershell
& "C:\Path\To\Python\python.exe" -E -s -B -m aethertune
```

Choose **Try a sample** on the dashboard. Select **Balanced** or **Competitive**, inspect the diff, and choose **Back up and apply**. Restore the file from **Backup history**. This exercise runs entirely on a sample file; it does not touch any installed game.

## Interface language

Open **Settings → Interface language** and choose **Save**. FramePreset remembers the selection on the current computer and redraws immediately. The default follows your preferred Windows display language when supported; if none match, the app uses US English.

The interface supports English, Russian, Spanish, Brazilian Portuguese, German, French, Simplified Chinese, Japanese, Turkish, and Polish. The repository and CLI are in English. Native Windows dialog controls, game names, config keys, file paths and diagnostics from external tools keep their original language or spelling.

## What you can do

- **Check the PC.** Inspect the CPU, GPU, memory, disks and display. Watch live CPU/RAM readings and available sensors. A dash means no reading. [Hardware and game discovery](docs/inventory-and-discovery.md).
- **Tune a supported game.** Four graphics presets adjust settings already recorded by **Frostpunk 2 (Steam)**. **Hollow Knight (Steam)** exposes a manual Unity job-worker limit. Other titles are monitor-only; matching an engine name does not authorize edits. The read-only inspector also handles JSON, XML, INI/CFG and simple YAML. [Profiles, file formats and rollback](docs/CONFIGS.md).
- **Start the HUD with one click.** Choose **Start overlay** and switch to a game or desktop app. FramePreset draws its own external HUD and follows the active window without asking for a PID. An available, verified **PresentMon Console x64 2.3.1 or 2.6.1** can supply FPS, lows and frame times; without it or without valid frames, the HUD shows available system metrics only. Use windowed or borderless applications. The HUD follows the foreground app to its monitor. Protected or exclusive fullscreen surfaces may not display the HUD. CSV playback is separate from live capture. [Capture and metric definitions](docs/TELEMETRY.md).
- **Use a temporary power plan.** Select an existing Windows plan. FramePreset records the previous one before switching. If another program later changes the plan, automatic rollback stops instead of overwriting that choice. Try the standard switch first. Optional administrator approval is limited to one explicit switch between installed Windows stock plans; FramePreset itself is not elevated. [Approval and recovery](docs/POWER-APPROVAL.md).
- **Adjust one game's process priority.** Select and confirm a verified supported process explicitly. FramePreset uses standard-user rights, changes only Normal to Above normal, and can undo the temporary change. [Scope and verification](docs/PROCESS-PRIORITY.md).

FramePreset does not inject code into games, change drivers or registry keys, stop services, or purge shader caches. It cannot guarantee that a publisher allows overlays. It does not force upscalers or frame generation into games that do not support them. Local preferences and backups live under `%LOCALAPPDATA%\FramePreset`.

## Architecture

```
FramePreset.cmd                   Windows launcher
aethertune/__main__.py            Desktop and diagnostic entry points
aethertune/ui.py, theme.py        Dashboard, navigation and settings
aethertune/i18n.py, locales/      Locale selection and UTF-8 message catalogs
aethertune/workbench.py           Game library, config review and rollback UI
aethertune/capture_ui.py          One-click HUD and recorded trace controls
aethertune/auto_capture.py        Foreground detection and owned collector lifecycle
aethertune/graphs.py              Measured-sample chart geometry
aethertune/hardware.py            Win32, DXGI, CIM and optional sensors
aethertune/games.py               Launcher manifests and engine evidence
aethertune/configs.py             Profiles, validation, backups and restoration
aethertune/telemetry.py           PresentMon input and frame statistics
aethertune/overlay.py             External HUD and global shortcuts
aethertune/power.py, state.py     Power-session journal and local preferences
aethertune/power_elevation.py    Fixed Windows powercfg approval boundary
aethertune/process_priority.py  Verified one-process priority read, apply and restore
tests/                           Isolated regression tests
tools/                           Optional packaging, icon generator and GUI smoke
```

## Verification

```console
python -B -m aethertune --diagnose
python -B -m unittest discover -s tests -v
python -B -m aethertune --analyze-csv examples/synthetic-frames.csv
python -B -m aethertune --gui-smoke  # Requires a desktop display
```

Portable logic, UI handlers and CLI commands were verified on Linux. The example trace is synthetic, not a PC benchmark. A visible Windows UI, live ETW and real games still need a native test. [Verification scope](docs/QA.md). This download contains source and a launcher, not a standalone executable; see [optional Windows packaging](docs/PACKAGING-WINDOWS.md).

## Third-Party Projects and Documentation

- [Intel PresentMon](https://github.com/GameTechDev/PresentMon) supplies the optional external console collector. FramePreset uses its documented [console and CSV interface](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md) and checks the published executable digests for [2.3.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.3.1) and [2.6.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1). PresentMon code and binaries are not bundled.
- [CPython](https://github.com/python/cpython), [tkinter](https://docs.python.org/3/library/tkinter.html) and [Tcl/Tk](https://www.tcl.tk/) provide the interpreter and desktop widgets. This source distribution includes none of their binaries. An optional portable build retains the official runtime's [licenses and notices](https://docs.python.org/3/license.html).
- [Epic's scalability reference](https://dev.epicgames.com/documentation/en-us/unreal-engine/scalability-reference-for-unreal-engine) and [Unity's command-line reference](https://docs.unity3d.com/2021.1/Documentation/Manual/CommandLineArguments.html) informed the supported settings. No engine code is included.
- Microsoft documents the Windows APIs used here: [DXGI adapter descriptions](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1), [extended window styles](https://learn.microsoft.com/en-us/windows/win32/winmsg/extended-window-styles), [RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey), [powercfg](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options), and [preferred UI languages](https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getuserpreferreduilanguages).

FramePreset's own code and documentation: [MIT License](LICENSE), Copyright (c) 2026 Get768. Third-party components retain their own licenses. Product names and links do not imply endorsement.
