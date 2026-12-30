# Local recording import and summaries

Choose **Open CSV…** and select a local PresentMon v1 export. The dashboard's live HUD continues to show system metrics only. The recording screen displays observed Present intervals, the rolling average and the 1% / 0.1% lows when sufficient samples are available. Its graph uses the most recent measured intervals; it does not smooth the samples or mix two processes' data. The example in `examples/synthetic-frames.csv` is synthetic.

If the file contains several PIDs, supply the PID to analyze and choose **Apply PID**. A recording is never sent anywhere or used as live FPS. The file stays unchanged. FramePreset refuses network paths, redirects, Windows device names, files still open for writing, and files over 64 MiB. An offline CSV reports the rate of calls to Present, not the number of images actually displayed by your monitor.

The importer accepts UTF-8 and UTF-16 with a byte-order mark. It can also read
UTF-16 without a mark when the recording starts with a recognizable ASCII
column header. Malformed UTF-8 or UTF-16 is rejected, including in unused
columns; re-export the recording as UTF-8 rather than editing individual rows.
The per-line limit counts characters, not the ending CR or LF. Rows with a
zero swap-chain address are counted as rejected, not grouped into a measured
stream. The selected process may contain up to 32 distinct valid swap-chain
addresses. If a 33rd is encountered, import is refused and no partial summary
is available: an omitted chain may otherwise be the dominant stream. Record a
shorter interval and import again. A new analyzer is required after this limit
is reached; clearing the statistics alone cannot recover omitted streams.

For a side-by-side comparison of two single-stream recordings, use [Compare recordings](COMPARE.md).

## Saving a summary

After a valid recording is displayed, choose **Save summary…**. With the keyboard, press Tab to focus that button, then Space. Press Escape in the Windows Save dialog to cancel. Pick a new `.txt` name on a fixed local drive. Cancel writes nothing. FramePreset never replaces an existing file, even if another program creates that name after you choose it. Network locations, redirects, Windows device names and alternate streams are rejected. Import and export also reject a path component longer than 255 UTF-16 code units before attempting to open it. This is a conservative application limit; the target volume may impose a shorter one. See [Windows path limits](https://learn.microsoft.com/en-us/windows/win32/fileio/maximum-file-path-limitation). The input CSV is unchanged.

The report has stable English field names and UTF-8 text. It includes the selected PID, sample and rejected-row counts, the latest and average Present rates, available lows, the latest frame interval and reported render latency. Missing measurements say “Unavailable.” The report does not include the input filename, source path, window title, application name, swap-chain address or original CSV rows. Offline Present rates are not measured display frames. The rolling statistics use up to 4,096 intervals in the selected process's analyzed stream.

## Verification

- `--csv-self-test` runs the built-in synthetic recording through the actual parser and chart layout.
- On an isolated Windows x64 desktop, `--csv-gui-smoke <absolute-local-path>` drives the same read-only file opening, worker and native rendering route, without opening the modal picker. Its exit code is nonzero if the file cannot be opened, parsed or plotted.
- The Windows preview package check uses the installed executable with a BOM-less UTF-16BE copy of the reviewed synthetic fixture and a second copy cut mid-code-unit. It requires successful import of the first, refusal of the second, and unchanged input bytes. The same check refuses an
  otherwise valid recording whose swap-chain addresses are all zero. This check is not a test of the modal picker or live capture.
- `--csv-export-self-test` runs the built-in synthetic recording through the production report formatter without writing a file.
- `--csv-export-gui-smoke` opens the same native recording screen and activates its real **Save summary…** control. In a new owned temp folder it supplies scripted choices for cancel, a new Unicode filename and an existing sentinel filename. It checks the report, input and sentinel bytes and the absence of leftover staging files. It does not open or automate the system Save dialog, nor does it use the normal preferences path.
- Separately test the real **Open CSV…** and **Save summary…** dialogs on a disposable Windows desktop. Include cancel, Cyrillic names, existing destinations, reparse paths, two-PID and malformed imports, and a fixture currently open for writing. Do not use a game or a live capture.

Implementation references: [Win32 Open File dialog](https://learn.microsoft.com/windows/win32/api/commdlg/nf-commdlg-getopenfilenamew), [Win32 Save File dialog](https://learn.microsoft.com/windows/win32/api/commdlg/nf-commdlg-getsavefilenamew), [file handles](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew), [no-replace file rename](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_rename_info), and [PresentMon's v1 CSV format](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md). No collector is distributed or launched by this preview.
