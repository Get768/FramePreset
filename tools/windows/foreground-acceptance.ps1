[CmdletBinding()]
param([ValidateSet('Run','Fixture')][string]$Mode='Run',[string]$App,[string]$Report,[string]$Folder,[uint32]$Peer=0)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$script:dashboardReady=$false; $script:firstStableMs=0; $script:secondStableMs=0; $script:fixtureAHandedOff=$false
function Record([string]$Status,[string]$Reason,[int[]]$Seen=@()) {
    if (-not $Report) { throw 'Set the explicit scratch report path.' }
    [ordered]@{
        status=$Status; protocol='owned native Win32 foreground windows'; reason=$Reason
        observedSyntheticPids=@($Seen); productionHudVerifiedByAppExit=($Status -eq 'passed')
        dashboardReady=$script:dashboardReady; firstStableMs=$script:firstStableMs; secondStableMs=$script:secondStableMs
        fixtureAHandedOff=$script:fixtureAHandedOff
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
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr window,uint command);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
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
    public static bool IsOwnedVisibleMainWindow(IntPtr window,uint expected) {
        uint owner;
        return window!=IntPtr.Zero && IsWindowVisible(window) && GetWindow(window,4)==IntPtr.Zero
            && GetWindowThreadProcessId(window,out owner)!=0 && owner==expected;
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
    $control=Join-Path $Folder 'control.txt'; $ready=Join-Path $Folder 'ready.txt'; $handoff=Join-Path $Folder 'handoff.txt'
    $state=@{handled=''}; $timer=New-Object Windows.Forms.Timer; $timer.Interval=80
    $timer.Add_Tick({
        if (-not [IO.File]::Exists($control)) { return }
        try { $command=[IO.File]::ReadAllText($control) } catch [IO.IOException] { return }
        if ($command -eq $state.handled) { return }
        switch -Regex ($command) {
            '^focus:[0-9]{1,2}$' {
                [void][FramePresetFocusSmoke]::SetForegroundWindow($form.Handle)
                if ([FramePresetFocusSmoke]::ForegroundProcess() -eq $PID) { $state.handled=$command }
            }
            '^grant:[0-9]{1,2}$' {
                if ($Peer -gt 0 -and [FramePresetFocusSmoke]::ForegroundProcess() -eq $PID) {
                    if ([FramePresetFocusSmoke]::AllowSetForegroundWindow($Peer)) { [IO.File]::WriteAllText($handoff,$command) }
                    $state.handled=$command
                }
            }
            '^close$' { $form.Close() }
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
function Request([string]$Directory,[string]$Command) {
    $path=Join-Path $Directory 'control.txt'
    for ($i=0; $i -lt 4; $i++) {
        try { [IO.File]::WriteAllText($path,$Command); return }
        catch [IO.IOException] { if ($i -eq 3) { throw }; Start-Sleep -Milliseconds 15 }
    }
}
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
function Wait-Dashboard($Program) {
    $clock=[Diagnostics.Stopwatch]::StartNew(); $first=0L
    do {
        if ($Program.HasExited) { throw "Preview exited before its dashboard was ready (exit $($Program.ExitCode))." }
        $Program.Refresh()
        $window=$Program.MainWindowHandle
        if ([FramePresetFocusSmoke]::IsOwnedVisibleMainWindow($window,[uint32]$Program.Id) -and $Program.WaitForInputIdle(100)) {
            if ($first -eq 0) { $first=$clock.ElapsedMilliseconds+1 }
            elseif (($clock.ElapsedMilliseconds+1)-$first -ge 120) { return }
        } else { $first=0L }
        Start-Sleep -Milliseconds 35
    } while ($clock.ElapsedMilliseconds -lt 4200)
    throw 'Preview did not expose a visible, message-idle dashboard before the focus check.'
}
function Wait-StableForeground($Child,[string]$Directory,$Program,[int]$Minimum,[int]$Deadline,[switch]$FinishesOnSuccess) {
    $clock=[Diagnostics.Stopwatch]::StartNew(); $begin=-1L; $giveNext=0L; $sequence=0; $best=0L
    do {
        if ($Child.HasExited) { throw 'An owned foreground fixture exited unexpectedly.' }
        $now=$clock.ElapsedMilliseconds
        $held=([FramePresetFocusSmoke]::ForegroundProcess() -eq $Child.Id)
        if ($held) {
            if ($begin -lt 0) { $begin=$now }
            $best=[Math]::Max($best,$now-$begin)
            if ($now-$begin -ge $Minimum) { return @{ok=$true; elapsedMs=$now-$begin} }
        } else {
            $begin=-1L
            if ($now -ge $giveNext) {
                $sequence++
                Request $Directory "focus:$sequence"
                $giveNext=$now+350
            }
        }
        if ($Program.HasExited) {
            if ($FinishesOnSuccess -and $held -and $Program.ExitCode -eq 0) { return @{ok=$true; elapsedMs=$now-$begin} }
            throw "Preview exited before the required independent foreground proof (exit $($Program.ExitCode))."
        }
        Start-Sleep -Milliseconds 30
    } while ($clock.ElapsedMilliseconds -lt $Deadline)
    return @{ok=$false; elapsedMs=$best}
}
function Grant-SecondFromFirst($One,[string]$Directory,$Program) {
    $clock=[Diagnostics.Stopwatch]::StartNew(); $next=0L; $sequence=0; $grant=''; $ack=Join-Path $Directory 'handoff.txt'
    do {
        if ($Program.HasExited) { throw 'Preview exited before switching to the second owned window.' }
        if ($One.HasExited) { throw 'Fixture A exited before granting the second target.' }
        if ([FramePresetFocusSmoke]::ForegroundProcess() -ne $One.Id) { return $false }
        if ($grant -and [IO.File]::Exists($ack)) {
            try { if ([IO.File]::ReadAllText($ack) -eq $grant) { return $true } } catch [IO.IOException] { }
        }
        $now=$clock.ElapsedMilliseconds
        if ($now -ge $next) {
            $sequence++; $grant="grant:$sequence"; Request $Directory $grant
            $next=$now+170
        }
        Start-Sleep -Milliseconds 25
    } while ($clock.ElapsedMilliseconds -lt 500)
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
    Wait-Dashboard $program
    $script:dashboardReady=$true
    # Keep A active through several 250-ms production HUD ticks, even if opening the dashboard briefly takes focus.
    $first=Wait-StableForeground $one $aFolder $program 1050 4800
    $script:firstStableMs=$first.elapsedMs
    if (-not $first.ok) {
        Record 'skipped' 'Normal Windows focus rules did not keep owned fixture A active after dashboard readiness.'
        $result=77
    } else {
        $observed+=$one.Id
        $script:fixtureAHandedOff=Grant-SecondFromFirst $one $aFolder $program
        # B still requests ordinary focus if the API refused a handoff; reject synthetic or assumed focus.
        $second=Wait-StableForeground $two $bFolder $program 550 3800 -FinishesOnSuccess
        $script:secondStableMs=$second.elapsedMs
        if (-not $second.ok) {
            Record 'skipped' 'Normal Windows focus rules did not activate owned fixture B long enough.' $observed
            $result=77
        } else {
            $observed+=$two.Id
            if (-not $program.WaitForExit(17000)) { throw 'Preview did not finish its native focus acceptance.' }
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
