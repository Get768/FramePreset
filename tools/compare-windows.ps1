[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BaselineExe,
    [Parameter(Mandatory)][string]$RustExe,
    [ValidateSet('Dashboard','Hud')][string]$Mode = 'Dashboard',
    [ValidateRange(3,10)][int]$Repeats = 3,
    [Parameter(Mandatory)][string]$Report
)
$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw 'Windows is required.' }
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$baseline = (Resolve-Path -LiteralPath $BaselineExe).Path
$rewrite = (Resolve-Path -LiteralPath $RustExe).Path
$reportPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Report)
if (Test-Path -LiteralPath $reportPath) { throw 'Choose a new report path.' }
$sampleRoot = Join-Path ([IO.Path]::GetTempPath()) ('FramePreset-bench-' + [guid]::NewGuid().ToString())
[void](New-Item -ItemType Directory -Path $sampleRoot)
$originalLocal = $env:LOCALAPPDATA
function Find-Button($Process, [string[]]$Names) {
    $Process.Refresh()
    if (!$Process.MainWindowHandle) { return $null }
    $window = [Windows.Automation.AutomationElement]::FromHandle($Process.MainWindowHandle)
    foreach ($name in $Names) {
        $condition = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::NameProperty, $name)
        $button = $window.FindFirst([Windows.Automation.TreeScope]::Descendants, $condition)
        if ($button -and $button.Current.ProcessId -eq $Process.Id -and $button.Current.IsEnabled) {
            return $button
        }
    }
    return $null
}
function Measure-App([string]$Program, [string]$Label, [int]$Repeat) {
    $runHome = Join-Path $sampleRoot "$Label-$Repeat"
    [void](New-Item -ItemType Directory -Path $runHome)
    $env:LOCALAPPDATA = $runHome
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $proc = Start-Process -FilePath $Program -WorkingDirectory (Split-Path -LiteralPath $Program) -PassThru
    try {
        $ready = $false
        do {
            if ($proc.HasExited) { throw "$Label exited before opening a window ($($proc.ExitCode))." }
            $proc.Refresh()
            if ($proc.MainWindowHandle -and $proc.WaitForInputIdle(100)) { $ready=$true; break }
            Start-Sleep -Milliseconds 40
        } while ($clock.Elapsed.TotalSeconds -lt 25)
        if (!$ready) { throw "$Label did not reach a visible, message-idle window." }
        $startup = [Math]::Round($clock.Elapsed.TotalMilliseconds,2)
        if ($Mode -eq 'Hud') {
            # No external provider is allowed in this comparison. Both applications
            # have fresh state and must come from unbundled-provider release folders.
            $names = @('Start overlay','Запустить оверлей')
            $button = Find-Button $proc $names
            if (!$button) { throw "Cannot run equivalent HUD mode: Start is not exposed by $Label." }
            $pattern = $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
            $pattern.Invoke()
            $wait = [Diagnostics.Stopwatch]::StartNew()
            do {
                $active = Find-Button $proc @('Stop overlay','Остановить оверлей')
                if ($active) { break }
                Start-Sleep -Milliseconds 100
            } while ($wait.Elapsed.TotalSeconds -lt 5)
            if (!$active) { throw "Cannot verify that $Label opened its HUD." }
        }
        Start-Sleep -Seconds 5
        $proc.Refresh()
        $cpuStart = $proc.TotalProcessorTime.TotalMilliseconds
        $clock.Restart()
        $raw = @()
        for ($i=0; $i -lt 6; $i++) {
            Start-Sleep -Milliseconds ([Math]::Max(1, (5000*($i+1) - [int]$clock.ElapsedMilliseconds)))
            if ($proc.HasExited) { throw "$Label exited during steady-state measurement." }
            $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($proc.Id)"
            if (!$perf -or $null -eq $perf.WorkingSetPrivate) { throw "Private working set unavailable: $Label." }
            $proc.Refresh()
            $raw += [ordered]@{
                elapsed_ms=[Math]::Round($clock.Elapsed.TotalMilliseconds,2)
                private_working_set_bytes=[long]$perf.WorkingSetPrivate
                private_bytes=$proc.PrivateMemorySize64
            }
        }
        return [ordered]@{
            app=$Label; mode=$Mode; repetition=$Repeat; launch_to_visible_idle_ms=$startup
            steady_wall_ms=[Math]::Round($clock.Elapsed.TotalMilliseconds,2)
            steady_process_cpu_ms=[Math]::Round($proc.TotalProcessorTime.TotalMilliseconds-$cpuStart,2)
            samples=$raw
        }
    } finally {
        if (!$proc.HasExited) {
            [void]$proc.CloseMainWindow()
            if (!$proc.WaitForExit(8000)) { $proc.Kill(); $proc.WaitForExit() }
        }
        $proc.Dispose()
    }
}
try {
    if ($Mode -eq 'Hud') {
        foreach ($appPath in @($baseline,$rewrite)) {
            $base = Split-Path -LiteralPath $appPath
            foreach ($sub in @('assets','_internal\assets')) {
                $folder=Join-Path $base $sub
                if ((Test-Path -LiteralPath $folder) -and (Get-ChildItem -LiteralPath $folder -Filter 'PresentMon*.exe' -File)) {
                    throw 'HUD comparison requires both builds without a bundled capture provider.'
                }
            }
        }
    }
    $runs=@()
    for ($i=1; $i -le $Repeats; $i++) {
        if (($i % 2) -eq 1) {
            $runs+=Measure-App $baseline 'python' $i
            $runs+=Measure-App $rewrite 'rust' $i
        } else {
            $runs+=Measure-App $rewrite 'rust' $i
            $runs+=Measure-App $baseline 'python' $i
        }
    }
    [ordered]@{
        measured_utc=[DateTime]::UtcNow.ToString('o')
        os=[Environment]::OSVersion.VersionString
        architecture=[Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
        logical_cores=[Environment]::ProcessorCount
        baseline_sha256=(Get-FileHash -LiteralPath $baseline).Hash
        rust_sha256=(Get-FileHash -LiteralPath $rewrite).Hash
        mode=$Mode; repeats=$Repeats; runs=$runs
    } | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $reportPath -Encoding utf8 -NoNewline
} finally {
    $env:LOCALAPPDATA=$originalLocal
    Remove-Item -LiteralPath $sampleRoot -Recurse -Force
}
