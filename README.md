# FramePreset Rust Preview

A separate native rewrite of FramePreset, not an update to the Python installer. This preview has no embedded browser, Python runtime or Cargo dependencies. Its Win32 interface uses ordinary keyboard-accessible controls and a small GDI HUD.

- **Start overlay** opens an external, non-activating Windows panel with measured CPU and physical memory usage. It follows the active app's monitor while leaving the last position in place when FramePreset or the desktop has focus. It does not collect window captions, read application memory, or request elevation.
- The [system HUD](docs/HUD-LIFETIME.md) can stay on while the dashboard is minimized. Stop the overlay or close FramePreset to remove it.
- Live monitoring is system-only: missing values are shown as dashes. **Open CSV…** imports a [local PresentMon v1 recording](docs/RECORDING-IMPORT.md) without starting a collector or changing the file. The recording screen labels FPS and frame times as historical and never sends them to the live HUD. After a successful import, **Save summary…** writes a local text report to a new name you select. It never replaces an existing file.
- [Compare recordings](docs/COMPARE.md) places two explicit local traces side by side for the same five-second interval. It reports Present-call intervals and counts, not displayed FPS or a claim of optimization. The system HUD can stay on during comparison; it never uses the recordings as live data.
- If a CSV includes several process IDs, enter the desired **CSV process ID** and choose **Apply PID**. Files being written, redirected locations and files over 64 MiB are not accepted. The preview does not edit game settings or supply the Python application's configuration profiles.
- **Steam** opens a read-only library view. Scan the locally configured Steam client or choose one library folder. Results are catalog entries, not permission to change a game.
- Select a verified **Frostpunk 2 (Steam)** row to open the read-only preset preview. Choose a preset and **Preview changes** to see current and proposed values with line numbers. No apply action is available and the preview does not predict an FPS gain.
- The selector switches among English, Russian, Spanish, Brazilian Portuguese, German, French, Simplified Chinese, Japanese, Turkish and Polish. An explicit selector choice is saved in the Rust preview’s own Windows preference folder. Startup uses a saved choice, then your first supported Windows display language, then English.
- The copper startup pulse is decorative, lasts at most 400 ms and is skipped when Windows disables client-area animation. The window and controls are ready without it.
- Protected or exclusive fullscreen surfaces may not display an external overlay.

## Build and validate

Windows x64, Rust 1.85+ and the MSVC C++ build tools:

```powershell
cargo test --offline
cargo build --offline --release --target x86_64-pc-windows-msvc
$exe = Join-Path $PWD 'target/x86_64-pc-windows-msvc/release/FramePreset.exe'
$p = Start-Process $exe -ArgumentList '--gui-smoke' -PassThru
if (!$p.WaitForExit(20000)) { $p.Kill(); throw 'GUI smoke timed out' }
if ($p.ExitCode) { throw "GUI smoke failed: $($p.ExitCode)" }
```

The smoke opens the real window and runs the normal overlay command. It checks layered/no-activate/transparent style bits, observable RAM, and closes both windows. It does not launch a game, capture FPS, enable a service, or use real keystrokes. For an independent focus test in an isolated Windows session, --foreground-smoke PID_A PID_B requires two caller-owned fixture windows to become foreground in that order. It reads no titles, writes no report, and exits nonzero after a bounded timeout.

On a non-Windows host, `cargo test --offline` and `cargo run --offline -- --self-test` exercise layout, animation, CPU/RAM arithmetic and monitor placement. `cargo check --offline --release --target x86_64-pc-windows-gnu` also validates the Win32 source against the installed target. This does not substitute for native execution.

For an offline parser/chart check, run --csv-self-test. On Windows, --csv-gui-smoke <absolute-path-to-examples/synthetic-frames.csv> exercises the same local-file validation, worker and native recording renderer without opening the modal picker. The example is synthetic.

Use --steam-self-test from the source directory to scan the synthetic fixture. On Windows, --steam-gui-smoke <absolute-path-to-examples/steam-fixture> exercises the same worker and native list without reading your installed Steam client.

The Windows --preset-gui-smoke command verifies the normal before/after renderer using built-in synthetic rows; it does not read Local AppData or an installed game. See [Frostpunk 2 preview scope](docs/FROSTPUNK-PREVIEW.md).

See [language preferences and isolated restart testing](docs/PREFERENCES.md) and [parity and measurement gates](docs/PARITY.md). FramePreset's code and original assets are under the [MIT License](LICENSE).
