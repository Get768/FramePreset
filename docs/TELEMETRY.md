# What FramePreset measures

## Start a live capture

On Windows x64, choose **Start overlay**, then switch to an ordinary game or desktop app. FramePreset follows the foreground process and its monitor and clears the preceding readings on a switch. When the shell or FramePreset itself has focus, the overlay stays on the last tracked monitor. **Stop overlay** hides the HUD and ends the collector session it owns. The HUD starts without a PID, a game profile, or a configured collector. The displayed app identifier is based on the executable; window captions are not read or saved. CPU, GPU and memory sensors remain available when provided by the system, with dashes for missing data.

Live frame measurements need the official standalone **PresentMon Console** (`PresentMon-2.6.1-x64.exe` or `PresentMon-2.3.1-x64.exe`). A verified collector included beside a packaged app can be discovered automatically; otherwise select the official console executable once under **FPS overlay → Optional FPS collector**. The app does not search disks or PATH, download a collector, request elevation, modify services, read application memory, or disable protections. Protected and exclusive fullscreen surfaces may not show an external overlay. FramePreset cannot guarantee that any game, anti-cheat software or organization permits it.

FramePreset verifies the binary against the published SHA-256 digest for one of the two supported releases. It executes a temporary, verified copy outside the game or download directory so neighboring DLLs from those folders are not loaded. Select the console executable and CSVs from a local drive, not over a network, through a link, or under a redirected folder. The FramePreset source ZIP does not contain PresentMon. FramePreset does not place third-party components under its own license.

For PID `1234`, the command is the following. The session name is unique per capture.

```text
PresentMon.exe --process_id 1234 --session_name FramePreset-<unique> --v1_metrics --output_stdout --no_console_stats --no_track_input --terminate_on_proc_exit
```

FramePreset reads stdout without writing a capture file or sending data online. The automatic session has no fixed time limit. Its collector stops when the app exits, the foreground target changes, or the user stops the overlay. On normal closure FramePreset stops only its own ETW session and collection process; it never terminates the game. Some Windows permissions or renderer configurations may prevent live capture. FramePreset does not try to bypass those restrictions. You can import an existing CSV without installing PresentMon.

## Metrics and limitations

- **What FPS means:** this is the selected process's rate of calling Present (`msBetweenPresents`), not a measurement of how many frames your monitor displayed. Different swap chains are not combined. Among chains with recent data, FramePreset chooses the one with the most valid intervals since capture or reset. It may take a few frames to identify the dominant chain in a process with several surfaces.
- **Current FPS:** the number of recent intervals divided by their total duration. The calculation uses the shortest recent window at least 0.5 seconds long, or all available intervals if there are fewer. **Average FPS:** `1000 × N / sum(ms)` over the last 4,096 intervals or fewer for the selected swap chain. It is not the arithmetic mean of per-frame FPS readings.
- **1% low and 0.1% low:** `1000 / mean(k slowest intervals in ms)`, where `k = ceil(N × 0.01)` or `ceil(N × 0.001)`, respectively. FramePreset waits for 100 and 1,000 valid intervals, respectively. Other programs may use different percentile definitions.
- The chart shows at most 120 recent intervals in milliseconds. Reset clears the rolling stats. If no valid interval arrives for 2.5 seconds, FramePreset hides stale readings rather than showing zero. A paused game, a changed PID, the driver state, or ETW permissions can affect the feed. Imported data is labeled as a recording, not live data.
- If the CSV provides `msUntilRenderComplete` or `MsRenderPresentLatency`, **Present-to-render-complete time** is shown separately. It is not total system latency, click-to-photon latency, CPU render time, or a hardware input measurement. Missing or zero values are not estimated. These intervals do not reliably distinguish generated frames from native frames and are not displayed FPS.
- **CSV input:** requires `ProcessID`, `SwapChainAddress`, `TimeInSeconds` and `msBetweenPresents`, with case-insensitive headers. Optional columns are allowed. Duplicate headers are rejected. Multi-PID recordings require explicit PID selection. Reads are sequential and limited to 64 MiB, 600,000 lines, 16,384 characters per line and 32 swap chains per PID. Zero, negative or nonfinite intervals, values outside 0.001 ms–24 hours and non-increasing timestamps on the same chain are ignored. The first interval may be absent.

## Verification and references

`python -B -m unittest discover -s tests -p test_telemetry.py -v` checks the statistics, CSV parser, mixed PIDs, swap chains, encodings, reset, stale readings, and rejection of an unknown executable. These portable tests do not replace live ETW and overlay verification on Windows with a running game. They establish neither anti-cheat compatibility nor an FPS gain.

- [Standalone Console 2.6.1 flags and CSV format](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md); [V1 CSV field names in the implementation](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/PresentMon/CsvOutput.cpp).
- [Standalone Console 2.3.1 flags and CSV format](https://github.com/GameTechDev/PresentMon/blob/v2.3.1/README-ConsoleApplication.md).
- [Official 2.6.1 release assets and SHA-256 digests](https://github.com/GameTechDev/PresentMon/releases/expanded_assets/v2.6.1): Console x64 `809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a`.
- [Official 2.3.1 release assets and SHA-256 digests](https://github.com/GameTechDev/PresentMon/releases/expanded_assets/v2.3.1): Console x64 `364e5d98d4d134bd54dd25c22ed2ca2f4883f8bc3ed6502bee0c151e3436d30c`.
