[CmdletBinding()]
param([ValidateSet('Run','Fixture')][string]$Mode='Run',[string]$App,[string]$Report,[string]$Folder,[uint32]$Peer=0)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
function Record([string]$Status,[string]$Reason,[int[]]$Seen=@()) {
    if (-not $Report) { throw 'Set the explicit scratch report path.' }
    [ordered]@{
        status=$Status; protocol='owned native Win32 foreground windows'; reason=$Reason
        observedSyntheticPids=@($Seen); productionHudVerifiedByAppExit=($Status -eq 'passed')
    } | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath $Report -Encoding utf8 -NoNewline
}
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    if ($Mode -eq 'Fixture') { exit 1 }
    Record 'skipped' 'This check requires native Windows.'
    exit 77
}
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or -not $env:RUNNER_TEMP) {
    throw 'Only run the focus-changing check on a disposable standard GitHub-hosted desktop.'
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class FramePresetFocusSmoke {
    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window,out uint pid);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(uint pid);
    [DllImport("user32.dll")] private static extern IntPtr OpenInputDesktop(uint f,bool i,uint a);
    [DllImport("user32.dll")] private static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("kernel32.dll")] private static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] private static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    private static extern bool GetUserObjectInformation(IntPtr handle,int index,StringBuilder value,uint bytes,out uint needed);
    public static uint ForegroundProcess() {
        uint pid=0; IntPtr window=GetForegroundWindow();
        if (window!=IntPtr.Zero) GetWindowThreadProcessId(window,out pid);
        return pid;
    }
    private static string DesktopName(IntPtr obj) {
        if (obj==IntPtr.Zero) return null;
        StringBuilder value=new StringBuilder(256); uint needed;
        return GetUserObjectInformation(obj,2,value,512,out needed)?value.ToString():null;
    }
    public static bool OnActiveInputDesktop() {
        IntPtr input=OpenInputDesktop(0,false,1);
        if (input==IntPtr.Zero) return false;
        try {
            string expected=DesktopName(input),actual=DesktopName(GetThreadDesktop(GetCurrentThreadId()));
            return expected!=null && actual!=null && String.Equals(expected,actual,StringComparison.OrdinalIgnoreCase);
        } finally { CloseDesktop(input); }
    }
}
'@
if ($Mode -eq 'Fixture') {
    if (-not $Folder -or -not ([IO.Path]::GetFullPath($Folder).StartsWith([IO.Path]::GetFullPath($env:RUNNER_TEMP).TrimEnd('\','/')+'\Rust foreground probe ',
        [StringComparison]::OrdinalIgnoreCase))) { throw 'Invalid fixture scratch folder.' }
    Add-Type -AssemblyName System.Windows.Forms
    $form = New-Object Windows.Forms.Form
    $form.Text='FramePreset foreground test fixture'; $form.Width=430; $form.Height=270
    $control=Join-Path $Folder 'control.txt'; $ready=Join-Path $Folder 'ready.txt'
    $state=@{handled=''}; $timer=New-Object Windows.Forms.Timer; $timer.Interval=80
    $timer.Add_Tick({
        if (-not [IO.File]::Exists($control)) { return }
        try { $command=[IO.File]::ReadAllText($control) } catch [IO.IOException] { return }
        if ($command -eq $state.handled) { return }
        switch ($command) {
            'focus' {
                [void][FramePresetFocusSmoke]::SetForegroundWindow($form.Handle)
                if ([FramePresetFocusSmoke]::ForegroundProcess() -eq $PID) { $state.handled=$command }
            }
            'grant' {
                if ($Peer -gt 0 -and [FramePresetFocusSmoke]::ForegroundProcess() -eq $PID) {
                    [void][FramePresetFocusSmoke]::AllowSetForegroundWindow($Peer)
                    $state.handled=$command
                }
            }
            'close' { $form.Close() }
        }
    })
    $form.Add_Shown({ [IO.File]::WriteAllText($ready,[string]$PID); $timer.Start() })
    try { [Windows.Forms.Application]::Run($form) } finally { $timer.Dispose(); $form.Dispose() }
    exit 0
}
if (-not $App -or -not $Report -or -not (Test-Path -LiteralPath $App -PathType Leaf)) { throw 'Use -App and -Report.' }
if (-not [FramePresetFocusSmoke]::OnActiveInputDesktop()) {
    Record 'skipped' 'The runner does not have a matching active input desktop.'
    exit 77
}
$work=Join-Path $env:RUNNER_TEMP ('Rust foreground probe '+[Guid]::NewGuid().ToString('N'))
$aFolder=Join-Path $work 'Fixture A'; $bFolder=Join-Path $work 'Fixture B'
[void][IO.Directory]::CreateDirectory($aFolder); [void][IO.Directory]::CreateDirectory($bFolder)
$fixtureHost=Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
function New-TestProcess([string]$File,[string[]]$Arguments,[string]$Directory) {
    $info=[Diagnostics.ProcessStartInfo]::new(); $info.FileName=$File; $info.WorkingDirectory=$Directory
    $info.UseShellExecute=$false; $info.CreateNoWindow=$true
    foreach ($arg in $Arguments) { [void]$info.ArgumentList.Add($arg) }
    return [Diagnostics.Process]::Start($info)
}
function Start-Fixture([string]$Directory,[uint32]$Other) {
    return New-TestProcess $fixtureHost @('-NoLogo','-NoProfile','-NonInteractive','-STA','-File',$PSCommandPath,
        '-Mode','Fixture','-Folder',$Directory,'-Peer',[string]$Other) $Directory
}
function Request([string]$Directory,[string]$Command) { [IO.File]::WriteAllText((Join-Path $Directory 'control.txt'),$Command) }
function Wait-Fixture($Child,[string]$Directory) {
    $clock=[Diagnostics.Stopwatch]::StartNew(); $ready=Join-Path $Directory 'ready.txt'
    do {
        if ($Child.HasExited) { throw "Owned window fixture exited with code $($Child.ExitCode)." }
        if ([IO.File]::Exists($ready)) {
            try { if ([IO.File]::ReadAllText($ready) -eq [string]$Child.Id) { return } } catch [IO.IOException] { }
        }
        Start-Sleep -Milliseconds 80
    } while ($clock.ElapsedMilliseconds -lt 7000)
    throw 'An owned fixture failed to open a regular desktop window.'
}
function Wait-Foreground($Child,[string]$Directory,$Program) {
    Request $Directory 'focus'; $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($Child.HasExited) { throw 'An owned foreground fixture exited unexpectedly.' }
        if ([FramePresetFocusSmoke]::ForegroundProcess() -eq $Child.Id) { return $true }
        if ($Program.HasExited) { throw "Preview exited before focus was verified (exit $($Program.ExitCode))." }
        Start-Sleep -Milliseconds 35
    } while ($clock.ElapsedMilliseconds -lt 4000)
    return $false
}
function Stop-Fixture($Child,[string]$Directory) {
    if ($null -eq $Child) { return }
    try {
        if (-not $Child.HasExited) {
            Request $Directory 'close'
            if (-not $Child.WaitForExit(2000)) { $Child.Kill($true); [void]$Child.WaitForExit(2000) }
        }
    } finally { $Child.Dispose() }
}
$one=$two=$program=$null; $result=1; $observed=@()
try {
    $two=Start-Fixture $bFolder 0; Wait-Fixture $two $bFolder
    $one=Start-Fixture $aFolder $two.Id; Wait-Fixture $one $aFolder
    $program=New-TestProcess (Resolve-Path -LiteralPath $App).Path @('--foreground-smoke',[string]$one.Id,[string]$two.Id) $work
    if (-not (Wait-Foreground $one $aFolder $program)) {
        Record 'skipped' 'Normal Windows focus rules did not activate owned fixture A.'
        $result=77
    } else {
        $observed+=$one.Id; Request $aFolder 'grant'; $dwell=[Diagnostics.Stopwatch]::StartNew()
        do {
            if ($program.HasExited) { throw 'Preview exited before focus switched to fixture B.' }
            if ([FramePresetFocusSmoke]::ForegroundProcess() -ne $one.Id) { break }
            Start-Sleep -Milliseconds 35
        } while ($dwell.ElapsedMilliseconds -lt 2700)
        if ($dwell.ElapsedMilliseconds -lt 2700) {
            Record 'skipped' 'The runner did not keep fixture A focused long enough.' $observed
            $result=77
        } elseif (-not (Wait-Foreground $two $bFolder $program)) {
            Record 'skipped' 'Normal Windows focus rules did not activate owned fixture B.' $observed
            $result=77
        } else {
            $observed+=$two.Id
            if (-not $program.WaitForExit(11000)) { throw 'Preview did not finish its native focus acceptance.' }
            if ($program.ExitCode -ne 0) { throw "Preview did not see both real focused windows (exit $($program.ExitCode))." }
            Record 'passed' 'Win32 foreground followed both owned windows and the preview exited successfully.' $observed
            $result=0
        }
    }
} catch {
    Record 'failed' 'The native focus harness or application did not meet its contract.' $observed
    Write-Error -ErrorAction Continue $_.Exception.Message
} finally {
    if ($program) {
        try { if (-not $program.HasExited) { $program.Kill($true); [void]$program.WaitForExit(3000) } }
        finally { $program.Dispose() }
    }
    Stop-Fixture $one $aFolder; Stop-Fixture $two $bFolder
    Remove-Item -LiteralPath $work -Recurse -Force
}
exit $result
