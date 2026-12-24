# Compare offline recordings

Choose **Compare recordings** (the **A/B** button in the compact sidebar), choose a **Before** and an **After** PresentMon v1 CSV, and select **Compare**. All buttons support Tab and Space. Canceling a file picker leaves its selection unchanged. **Back** clears the session’s comparison. The app reads the two selected files but does not open a collector, change either file, create a report, or store the paths. If the system HUD was already on, it remains on. Return to the overview with **Back** to stop it, or close the dashboard.

## What is compared

The first timestamp of each single PID/swap-chain recording is time zero for that recording. The same 0.000–5.000 second interval is used on both sides. FramePreset counts only Present intervals that fit completely inside that interval. Both recordings must span five seconds, and at least 4.500 seconds of intervals must qualify on each side. The table shows the number of included intervals and their total measured duration, which can differ slightly at the window boundary.

**Present calls/s** divides the counted intervals by their combined measured duration. **Mean interval** is the arithmetic mean in milliseconds, and **P95 interval** is the nearest-rank 95th percentile in milliseconds. These are intervals between application calls to Present, not the number of frames actually displayed. No samples are smoothed, ranked as a win, or sent to the live system HUD.

Use two recordings of the same benchmark scene and capture steps, changing only the setting you want to measure. An application or graphics-API mismatch refuses the pair when both values are known; absent metadata is called out on screen. FramePreset does not know if the scene, hardware, driver, synchronization, frame generation or capture options matched. It cannot infer a performance gain or causality from two files.

## Refusals and bounds

- Each recording must have only one PID and swap chain across the whole file. Unlike the independent single-recording view, A/B never silently picks a swap chain or lets you mix process selections. Capture or export one stream at a time.
- The common slice rejects discordant timestamps and Present intervals (more than 0.20 ms apart), incomplete or short slices, and more than 8,192 in-window intervals on either side. Each disk input is read-only and bounded to 64 MiB, 600,000 rows and the existing record limits. Network paths and reparse points are refused. Two paths resolving to the same file are refused.
- The ordinary app never remembers the path, timestamps, app identity or runtime across sessions. Screen labels show only the two chosen basenames. Choosing a replacement clears the stale result.

## Verification

- `FramePreset --compare-self-test` uses the shipped synthetic traces and verifies 50 versus 100 intervals, 10 versus 20 Present calls/s, 100 versus 50 ms P95, and matching application/API metadata.
- On a disposable Windows desktop, `FramePreset.exe --compare-gui-smoke <absolute-before-fixture> <absolute-after-fixture>` opens the normal page, executes the normal comparison action, and paints the result. It supplies the fixture paths directly, so it does not exercise the modal pickers. Use the two `examples/synthetic-compare-*.csv` files, a 30-second outer watchdog, and compare their hashes before/after. An invalid, ambiguous, or same-file pair must exit nonzero instead of producing the fixture result.
- `FramePreset.exe --compare-hud-gui-smoke <absolute-before-fixture> <absolute-after-fixture>` also starts the regular system HUD and keeps the same visible, non-activating tool window while the dashboard is minimized and comparison completion is delivered. It restores the dashboard to render the known result and requires normal Close to destroy both windows. The mode still uses synthetic inputs and does not check screen pixels, modal pickers, or two external foreground apps. See [the HUD verification notes](HUD-LIFETIME.md) for that separate foreground fixture.
- Separately check the normal two pickers, cancellation, keyboard focus, a metadata warning, and a multi-stream refusal on an interactive Windows desktop. Do not use a game or live capture for smoke tests.

The side-by-side workflow was informed by [CapFrameX’s official comparison feature documentation](https://www.capframex.com/features). FramePreset’s code, math, limits, and UI are independent; no CapFrameX code or resources are included. Present fields follow [PresentMon’s console documentation](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md) and its [v1 CSV exporter](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/PresentMon/CsvOutput.cpp).
