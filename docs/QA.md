# Verification

## Covered by portable tests

- Hardware and game discovery: synthetic launcher manifests, engine evidence, ambiguous or unknown values, and representative hardware responses.
- Configuration files: encoding, byte-order marks, CRLF, duplicate keys, bounds, approved paths and backup integrity. Digest mismatches detected at validation block edits and rollback. Close the game and other editors; unrelated writers are not locked out.
- UI handlers: an isolated sample passes through preview, cancellation, confirmed application and exact restoration. Selecting another game drops the previous plan.
- Telemetry: the PresentMon v1 format, distinct PIDs and swapchains, rolling FPS, 1% and 0.1% lows, stale signals, and refusal to start an unrecognized tool. The example recording is explicitly synthetic.
- Test power backend: interleaved instances, external conflicts and restoring only the plan owned by the closing instance. The optional administrator request uses mocked broker, UI-consent, read-back and rollback tests; they never change a real Windows power scheme.
- Game process priority: synthetic installations and fake handles verify scoped consent, process identity, policy refusal and rollback. See the [opt-in single-child Windows test](PROCESS-PRIORITY.md); default tests do not modify any host process priority.
- CLI: version, help, import diagnostics and CSV analysis were exercised from a path containing spaces and non-ASCII characters.
- Signal presentation: the dashboard and capture page graph measured samples only. Paused and stale views show no numeric frame data; recording and live paths are labeled separately.
- Localization: identical UTF-8 catalog keys and named placeholders; Windows/POSIX locale matching and fallback; language persistence; localized safety prompts; Unicode text transfer through Tcl without a display. Commercial profile IDs, native numeric values and config bytes are unaffected.

## Native Windows checks still open

1. Launch **FramePreset.cmd** on Windows x64 with Python 3.11+ and Tcl/Tk. Open each of the seven pages, check DPI scaling and try the global shortcuts. Run `python -B -m aethertune --gui-smoke` to instantiate all seven pages and switch languages using only temporary preferences. The more extensive display-backed integration script, `python -B tools/smoke_gui.py`, creates only isolated samples. Check long French and German labels and glyph coverage for Chinese and Japanese at common Windows DPI settings.
2. On the dashboard, open a sample profile and confirm the preview, cancel and rollback paths. Before testing an installed game, save its graphics settings in the game and close it. Confirm the full filename before applying.
3. Choose **Start overlay** before configuring a collector. The HUD should appear with available system metrics. Switch between two ordinary windows; verify the foreground process changes without another click and old FPS does not follow it. Repeat with a verified collector to check live ETW against an ordinary renderable app. Stop, confirm the owned session ends, and verify overlay click-through and focus. If available, repeat with a second display and check that moving the foreground window moves the HUD without taking focus. Protected and exclusive fullscreen surfaces remain subject to Windows and app restrictions.
4. Compare device inventory and sensor values with Windows and the hardware vendor's tools. Missing sensors are normal; FramePreset does not install a driver.
5. Run the exact source's optional native HUD test in an isolated interactive Windows session, with both test windows owned by FramePreset:

   ```powershell
   $env:FRAMEPRESET_NATIVE_HUD_TEST="1"
   python -B -m unittest tests.test_overlay.NativeHudTests -v
   Remove-Item Env:FRAMEPRESET_NATIVE_HUD_TEST
   ```

   It checks focus and window hit testing without sending mouse input, starting a game or registering global shortcuts. The built-in GUI smoke also opens the actual HUD and verifies that pause and CSV replay hide a controlled synthetic trace.
6. For power recovery and explicit administrator approval, follow the [disposable Windows VM checklist](POWER-APPROVAL.md). UAC display and effective native plan changes are not proven by the mock tests.

The portable suite and CLI passed on Linux. A desktop window, live Windows hardware and a real game were not available during that check. The source ZIP is not a prebuilt Windows application. The optional runtime packager's validation and layout checks were tested with controlled archives; a complete standalone build has not yet been run on Windows.
