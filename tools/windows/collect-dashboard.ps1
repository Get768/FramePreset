[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BaselineExe,
    [Parameter(Mandatory)][string]$RustExe,
    [Parameter(Mandatory)][string]$Report
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or -not $env:RUNNER_TEMP) {
    throw 'The dashboard collector requires the disposable standard hosted Windows x64 runner.'
}
$utf8=[Text.UTF8Encoding]::new($false,$true)
$reportPath=[IO.Path]::GetFullPath($Report)
$temporaryRoot=[IO.Path]::GetFullPath($env:RUNNER_TEMP).TrimEnd('\','/') + [IO.Path]::DirectorySeparatorChar
if (-not $reportPath.StartsWith($temporaryRoot,[StringComparison]::OrdinalIgnoreCase) -or
    (-not (Test-Path -LiteralPath (Split-Path -Parent $reportPath) -PathType Container)) -or (Test-Path -LiteralPath $reportPath)) {
    throw 'Use an unused report in the existing runner scratch directory.'
}
$baseline=(Resolve-Path -LiteralPath $BaselineExe).Path; $preview=(Resolve-Path -LiteralPath $RustExe).Path
if (-not $baseline.StartsWith($temporaryRoot,[StringComparison]::OrdinalIgnoreCase) -or
    -not $preview.StartsWith($temporaryRoot,[StringComparison]::OrdinalIgnoreCase) -or $baseline -eq $preview) { throw 'Both packages must be extracted into distinct runner scratch directories.' }
$journal=[ordered]@{
    mode='Dashboard'; repeats=3; status='collecting'; diagnosticCode='STARTING'; failureAt='none'; profileCleanupWarnings=0
    baseline_sha256=(Get-FileHash -LiteralPath $baseline -Algorithm SHA256).Hash.ToLowerInvariant()
    rust_sha256=(Get-FileHash -LiteralPath $preview -Algorithm SHA256).Hash.ToLowerInvariant()
    runs=@()
}
function Save-Journal([Collections.IDictionary]$Data,[string]$Path) {
    # Replace atomically on the same volume; a failed write preserves the last completed repetition.
    $pending=$Path+'.pending'
    [IO.File]::WriteAllText($pending,($Data | ConvertTo-Json -Depth 7),$utf8)
    [IO.File]::Move($pending,$Path,$true)
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class FramePresetBenchmarkWindow {
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd,uint relation);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint pid);
    public static bool IsOwnedVisibleDashboard(IntPtr hwnd,uint expected) {
        uint pid;
        return hwnd!=IntPtr.Zero && IsWindowVisible(hwnd) && GetWindow(hwnd,4)==IntPtr.Zero
            && GetWindowThreadProcessId(hwnd,out pid)!=0 && pid==expected;
    }
}
'@
function Read-PrivateWorkingSet([int]$ProcessId) {
    try {
        $counters=@(Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $ProcessId" `
            -OperationTimeoutSec 2 -ErrorAction Stop)
        if ($counters.Count -eq 1 -and $counters[0].IDProcess -eq $ProcessId -and $counters[0].WorkingSetPrivate -gt 0) {
            return [long]$counters[0].WorkingSetPrivate
        }
    } catch { }
    return $null # Not a zero sample, a shared working set, or a privately committed byte count.
}
function Close-MeasuredDashboard($Process) {
    if ($Process.HasExited -or -not $Process.CloseMainWindow() -or -not $Process.WaitForExit(8000) -or $Process.ExitCode -ne 0) {
        throw 'The dashboard did not close normally with exit zero.'
    }
}
function Measure-Dashboard([string]$Program,[string]$Label,[int]$Repeat,[string]$Profile) {
    $process=$null; $exitClean=$false
    $script:stage='PROFILE_CREATE'
    [void][IO.Directory]::CreateDirectory($Profile)
    try {
        $script:stage='PROCESS_START'
        $start=[Diagnostics.ProcessStartInfo]::new(); $start.FileName=$Program; $start.WorkingDirectory=[IO.Path]::GetDirectoryName($Program)
        $start.UseShellExecute=$false; $start.Environment['LOCALAPPDATA']=$Profile
        $clock=[Diagnostics.Stopwatch]::StartNew(); $process=[Diagnostics.Process]::Start($start)
        if ($null -eq $process) { throw 'Process launch did not return an owned process.' }
        $script:stage='DASHBOARD_READY'; $ready=$false
        do {
            $process.Refresh()
            if ($process.HasExited) { throw 'The app closed before it exposed its dashboard.' }
            if ([FramePresetBenchmarkWindow]::IsOwnedVisibleDashboard($process.MainWindowHandle,[uint32]$process.Id) -and
                $process.WaitForInputIdle(100)) { $ready=$true; break }
            Start-Sleep -Milliseconds 40
        } while ($clock.ElapsedMilliseconds -lt 25000)
        if (-not $ready) { throw 'The dashboard did not become ready.' }
        $startup=[Math]::Round($clock.Elapsed.TotalMilliseconds,2)
        Start-Sleep -Seconds 5
        $script:stage='CPU_START'; $process.Refresh()
        $cpuStart=$process.TotalProcessorTime.TotalMilliseconds; $clock.Restart()
        $samples=@(for ($i=1; $i -le 6; $i++) {
            Start-Sleep -Milliseconds ([Math]::Max(1,5000*$i-[int]$clock.ElapsedMilliseconds))
            $script:stage='PROCESS_DURING_MEASURE'; $process.Refresh()
            if ($process.HasExited) { throw 'The app exited during the observation window.' }
            $script:stage='PRIVATE_COMMIT'; $committed=$process.PrivateMemorySize64
            if ($committed -le 0) { throw 'Private committed memory was unavailable.' }
            [ordered]@{
                elapsed_ms=[Math]::Round($clock.Elapsed.TotalMilliseconds,2)
                private_working_set_bytes=Read-PrivateWorkingSet $process.Id
                private_bytes=$committed
            }
        })
        $script:stage='CPU_END'; $process.Refresh()
        $cpu=[Math]::Round($process.TotalProcessorTime.TotalMilliseconds-$cpuStart,2)
        $wall=[Math]::Round($clock.Elapsed.TotalMilliseconds,2)
        if ($cpu -lt 0 -or $wall -lt 28000 -or $startup -le 0) { throw 'Invalid observation window or CPU delta.' }
        $script:stage='CLEAN_CLOSE'
        Close-MeasuredDashboard $process
        $exitClean=$true
        return [ordered]@{
            app=$Label; mode='Dashboard'; repetition=$Repeat; launch_to_visible_idle_ms=$startup
            steady_wall_ms=$wall; steady_process_cpu_ms=$cpu; samples=$samples; exitedCleanly=$true
        }
    } finally {
        if ($process) {
            # Never keep an orphan. A forced stop is cleanup only; that repetition is incomplete.
            if (-not $exitClean) {
                try {
                    if (-not $process.HasExited) { $process.Kill($true); [void]$process.WaitForExit(3000) }
                } catch { $script:stage='PROCESS_CLEANUP'; throw }
            }
            $process.Dispose()
        }
    }
}
$script:stage='JOURNAL_INITIAL'; $exitCode=1; $activeProfile=$null
try {
    Save-Journal $journal $reportPath
    for ($i=1; $i -le 3; $i++) {
        $order=if ($i % 2 -eq 1) { @('python','rust') } else { @('rust','python') }
        foreach ($label in $order) {
            $journal.failureAt="$label-$i"
            $program=if ($label -eq 'python') { $baseline } else { $preview }
            $activeProfile=Join-Path (Split-Path -Parent $reportPath) ("profile-$label-$i-"+[guid]::NewGuid().ToString('N'))
            $run=Measure-Dashboard $program $label $i $activeProfile
            $journal.runs+=@($run); $script:stage='JOURNAL_REPETITION'
            Save-Journal $journal $reportPath
            try {
                if (Test-Path -LiteralPath $activeProfile) { Remove-Item -LiteralPath $activeProfile -Recurse -Force -ErrorAction Stop }
            } catch { $journal.profileCleanupWarnings++ }
            $activeProfile=$null
        }
    }
    $journal.status='complete'; $journal.diagnosticCode='OK'; $journal.failureAt='none'; $script:stage='JOURNAL_COMPLETE'
    Save-Journal $journal $reportPath
    $exitCode=0
} catch {
    $journal.status='failed'; $journal.diagnosticCode=$script:stage
    try { Save-Journal $journal $reportPath } catch { }
    Write-Warning "Dashboard collector stage: $($journal.diagnosticCode); repetition: $($journal.failureAt)."
} finally {
    try {
        if ($activeProfile -and (Test-Path -LiteralPath $activeProfile)) { Remove-Item -LiteralPath $activeProfile -Recurse -Force -ErrorAction Stop }
    } catch { }
}
exit $exitCode
