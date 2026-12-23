# Local recording import

Choose **Open CSV…** and select a local PresentMon v1 export. The dashboard's live HUD continues to show system metrics only. The recording screen displays observed Present intervals, the rolling average and the 1% / 0.1% lows when sufficient samples are available. Its graph uses the most recent measured intervals; it does not smooth the samples or mix two processes' data. The example in `examples/synthetic-frames.csv` is synthetic.

If the file contains several PIDs, supply the PID to analyze and choose **Apply PID**. A recording is never sent anywhere or used as live FPS. The file stays unchanged. FramePreset refuses network paths, redirects, Windows device names, files still open for writing, and files over 64 MiB. An offline CSV reports the rate of calls to Present, not the number of images actually displayed by your monitor.

## Verification

- `--csv-self-test` runs the built-in synthetic recording through the actual parser and chart layout.
- On an isolated Windows x64 desktop, `--csv-gui-smoke <absolute-local-path>` drives the same read-only file opening, worker and native rendering route, without opening the modal picker. Its exit code is nonzero if the file cannot be opened, parsed or plotted.
- Separately test the normal **Open CSV…** control, cancel, Cyrillic file names, two-PID files, malformed files, local reparse points, and a fixture currently open for writing. Do not use a game or a live capture to test file intake.

Implementation references: [Win32 Open File dialog](https://learn.microsoft.com/windows/win32/api/commdlg/nf-commdlg-getopenfilenamew), [read-only file handles](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew), and [PresentMon's v1 CSV format](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md). No collector is distributed or launched by this preview.
