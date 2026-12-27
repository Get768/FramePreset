# Import an existing recording

FramePreset Rust Preview reads local **PresentMon v1 metrics CSV** files. It does not open ETL files directly, start a live collector or put replayed frame metrics on the HUD.

- If you already have a v1 CSV, choose **Open CSV…** in FramePreset. If it contains more than one process, enter the process ID and select **Apply PID**.
- If you have an existing ETL recording, the [PresentMon 2.3.1 console](https://github.com/GameTechDev/PresentMon/releases/tag/v2.3.1) can convert it offline. Request `--v1_metrics` explicitly. A v2 metrics CSV cannot be made compatible by renaming columns; convert the original ETL again instead.

Example PowerShell command. Replace `1300` with the recorded process ID and choose an unused output filename:

```powershell
$output = '.\recording-v1.csv'
if (Test-Path -LiteralPath $output) { throw 'Choose a new output file.' }
& '.\PresentMon-2.3.1-x64.exe' --etl_file '.\recording.etl' --process_id 1300 --v1_metrics --no_console_stats --output_file $output
if ($LASTEXITCODE -ne 0) { throw 'PresentMon conversion failed.' }
```

Open the resulting CSV after PresentMon has finished writing. The recording screen shows historical Present-call timing, not a count of frames displayed by the monitor or proof that a preset improved performance. Use **Save summary…** to save those results to a new text file.
