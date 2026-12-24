[CmdletBinding()]
param([ValidateSet('Run','Fixture')][string]$Mode='Run',[string]$App,[string]$Report,[string]$Folder,[uint32]$Peer=0,[switch]$HudLifetime)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$script:dashboardReady=$false; $script:firstStableMs=0; $script:secondStableMs=0; $script:fixtureAHandedOff=$false; $script:fixtureBMoved=$false; $script:fixtureBLostForeground=$false
$script:hudProofExitZero=$false; $script:fixtureAGracefulExit=$false
$script:allOwnedProcessesExited=$false; $script:hudScratchRemoved=$false; $script:cleanupUsedForcedStop=$false
function Record([string]$Status,[string]$Reason,[int[]]$Seen=@()) {
    if (-not $Report) { throw 'Set the explicit scratch report path.' }
    $record=[ordered]@{
        status=$Status; protocol='owned native Win32 foreground windows'; reason=$Reason
        observedSyntheticPids=@($Seen); productionHudVerifiedByAppExit=($Status -eq 'passed')
        dashboardReady=$script:dashboardReady; firstStableMs=$script:firstStableMs; secondStableMs=$script:secondStableMs
        fixtureAHandedOff=$script:fixtureAHandedOff
        hudLifetimeFixture=$HudLifetime.IsPresent; fixtureBMovedWhileForeground=$script:fixtureBMoved
        fixtureBClosedAndLostForeground=$script:fixtureBLostForeground
        minimizedHudLifecycleVerifiedByAppExit=($HudLifetime -and $Status -eq 'passed')
    }
    if ($HudLifetime) {
        $record.hudProofExitedZero=$script:hudProofExitZero
        $record.fixtureAGracefulExit=$script:fixtureAGracefulExit
        $record.allOwnedProcessesExited=$script:allOwnedProcessesExited
        $record.hudScratchRemoved=$script:hudScratchRemoved
        $record.cleanupUsedForcedStop=$script:cleanupUsedForcedStop
    }
    $record | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath $Report -Encoding utf8 -NoNewline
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
    [StructLayout(LayoutKind.Sequential)] private struct Bounds { public int Left,Top,Right,Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct MonitorInfo { public uint Size; public Bounds Monitor,Work; public uint Flags; }
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window,out Bounds rect);
    [DllImport("user32.dll")] private static extern IntPtr MonitorFromWindow(IntPtr window,uint flags);
    [DllImport("user32.dll",ExactSpelling=true)] private static extern bool GetMonitorInfoW(IntPtr monitor,ref MonitorInfo info);
    [DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr window,IntPtr after,int x,int y,int cx,int cy,uint flags);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window,out uint pid);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(uint pid);
    [DllImport("user32.dll")] private static extern IntPtr OpenInputDesktop(uint f,bool i,uint a);
    [DllImport("user32.dll")] private static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("kernel32.dll")] private static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll")] private static extern uint GetCurrentProcessId();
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
    public static string OwnedPosition(IntPtr window,uint pid) {
        Bounds r;
        return IsOwnedVisibleMainWindow(window,pid) && GetWindowRect(window,out r) ? r.Left+":"+r.Top : null;
    }
    public static bool MoveOwnForegroundWindow(IntPtr window,uint pid) {
        Bounds r; uint owner;
        if (pid!=GetCurrentProcessId() || GetForegroundWindow()!=window || !IsOwnedVisibleMainWindow(window,pid) ||
            GetWindowThreadProcessId(window,out owner)==0 || owner!=pid || !GetWindowRect(window,out r)) return false;
        MonitorInfo info=new MonitorInfo();
        info.Size=(uint)Marshal.SizeOf(typeof(MonitorInfo));
        IntPtr monitor=MonitorFromWindow(window,2);
        if (monitor==IntPtr.Zero || !GetMonitorInfoW(monitor,ref info)) return false;
        int x=r.Left,y=r.Top;
        if (r.Right+48<=info.Work.Right) x+=48;
        else if (r.Left-48>=info.Work.Left) x-=48;
        else if (r.Bottom+48<=info.Work.Bottom) y+=48;
        else if (r.Top-48>=info.Work.Top) y-=48;
        else return false;
        // Move only the currently active fixture's own HWND, without focus or z-order changes.
        if (!SetWindowPos(window,IntPtr.Zero,x,y,0,0,0x15)) return false;
        Bounds after;
        return GetForegroundWindow()==window && GetWindowRect(window,out after) &&
            (after.Left!=r.Left || after.Top!=r.Top);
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
    $moveAck=Join-Path $Folder 'move-ack.txt'; $closeAck=Join-Path $Folder 'close-ack.txt'
    $state=@{handled=''; closeRequested=$false}; $timer=New-Object Windows.Forms.Timer; $timer.Interval=80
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
            '^move:[0-9]{1,2}$' {
                if ($HudLifetime -and [FramePresetFocusSmoke]::MoveOwnForegroundWindow($form.Handle,[uint32]$PID)) {
                    [IO.File]::WriteAllText($moveAck,$command)
                    $state.handled=$command
                }
            }
            '^close$' { $state.closeRequested=$true; $form.Close() }
        }
    })
    $form.Add_Shown({ [IO.File]::WriteAllText($ready,[string]$PID); $timer.Start() })
    try { [Windows.Forms.Application]::Run($form) } finally { $timer.Dispose(); $form.Dispose() }
    if ($HudLifetime -and $state.closeRequested) {
        # A normal Close acknowledgement is emitted only after the actual
        # form loop returned and its controls were successfully disposed.
        $bytes=[Text.Encoding]::ASCII.GetBytes([string]$PID)
        $stream=[IO.File]::Open($closeAck,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try { $stream.Write($bytes,0,$bytes.Length) } finally { $stream.Dispose() }
    }
    exit 0
}
if (-not $App -or -not $Report -or -not (Test-Path -LiteralPath $App -PathType Leaf)) { throw 'Use -App and -Report.' }
if ($HudLifetime -and (Test-Path -LiteralPath $Report)) { throw 'Use a fresh HUD lifetime receipt path.' }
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
    $fixtureArguments=@('-NoLogo','-NoProfile','-NonInteractive','-STA','-File',$PSCommandPath,
        '-Mode','Fixture','-Folder',$Directory,'-Peer',[string]$Other)
    if ($HudLifetime) { $fixtureArguments+=@('-HudLifetime') }
    return New-TestProcess $fixtureHost $fixtureArguments $Directory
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
function Move-SecondAndVerify($Child,[string]$Directory,$Program) {
    $Child.Refresh()
    $window=$Child.MainWindowHandle
    $initial=[FramePresetFocusSmoke]::OwnedPosition($window,[uint32]$Child.Id)
    if (-not $initial -or [FramePresetFocusSmoke]::ForegroundProcess() -ne $Child.Id) { return $false }
    $ack=Join-Path $Directory 'move-ack.txt'
    if (Test-Path -LiteralPath $ack) { throw 'Unexpected fixture move ACK already exists.' }
    Request $Directory 'move:1'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($Child.HasExited -or $Program.HasExited) { return $false }
        if ([IO.File]::Exists($ack)) {
            try {
                if ([IO.File]::ReadAllText($ack) -ceq 'move:1') {
                    $position=[FramePresetFocusSmoke]::OwnedPosition($window,[uint32]$Child.Id)
                    return ($position -and $position -cne $initial -and [FramePresetFocusSmoke]::ForegroundProcess() -eq $Child.Id)
                }
            } catch [IO.IOException] { }
        }
        Start-Sleep -Milliseconds 35
    } while ($clock.ElapsedMilliseconds -lt 2000)
    return $false
}
function Test-HudCloseAck([string]$Directory,[int]$Expected) {
    try {
        $item=Get-Item -LiteralPath (Join-Path $Directory 'close-ack.txt')
        $pidString=[string]$Expected
        return (-not $item.PSIsContainer -and -not ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
            $item.Length -eq $pidString.Length -and [IO.File]::ReadAllText($item.FullName) -ceq $pidString)
    } catch { return $false }
}
function Stop-OwnedHudProcess($Child,[string]$Directory,[bool]$AppExitProof=$false) {
    # Use only the original Process objects returned by Start. Never resolve a
    # recyclable numeric PID or terminate an unverified process tree.
    $out=[ordered]@{started=($null -ne $Child); exited=($null -eq $Child); graceful=$false;
        forced=$false; error=$false; acknowledged=$false; exitCode=$null}
    if ($null -eq $Child) { return $out }
    $identity=0
    try {
        $identity=$Child.Id
        $out.exited=$Child.HasExited
        if (-not $out.exited -and $Directory) {
            Request $Directory 'close'
            $out.exited=$Child.WaitForExit(2000)
        }
    } catch { $out.error=$true }
    if (-not $out.exited) {
        $out.forced=$true
        try { if (-not $Child.HasExited) { $Child.Kill() } } catch { $out.error=$true }
        try { $out.exited=$Child.WaitForExit(2200) } catch { $out.error=$true }
    }
    try {
        $out.exited=$Child.HasExited
        if ($out.exited) {
            $out.exitCode=$Child.ExitCode
            if ($Directory -and $identity -gt 0) { $out.acknowledged=Test-HudCloseAck $Directory $identity }
            $out.graceful=($out.exitCode -eq 0 -and -not $out.forced -and -not $out.error -and
                $(if ($Directory) {$out.acknowledged} else {$AppExitProof}))
        }
    } catch { $out.error=$true; $out.graceful=$false }
    try { $Child.Dispose() } catch { $out.error=$true; $out.graceful=$false }
    return $out
}
function Remove-HudFixtureScratch([string]$Root,[hashtable]$ClosedChildren,[bool]$AppExited) {
    # Never recursively erase a new or unexpected output in this extra gate.
    $rootInfo=Get-Item -LiteralPath $Root
    if (-not $rootInfo.PSIsContainer -or ($rootInfo.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected HUD fixture cleanup root.'
    }
    $clean=$true
    foreach ($dir in $ClosedChildren.Keys) {
        # A process whose exit cannot be confirmed may still be using its folder.
        if (-not $ClosedChildren[$dir]) { $clean=$false; continue }
        try {
            $item=Get-Item -LiteralPath $dir
            if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                $item.Parent.FullName -ine $rootInfo.FullName) { throw 'Unexpected HUD fixture cleanup directory.' }
            $leaves=@(Get-ChildItem -LiteralPath $dir -Force)
            foreach ($leaf in $leaves) {
                if ($leaf.PSIsContainer -or ($leaf.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                    $leaf.Name -cnotin @('control.txt','ready.txt','handoff.txt','move-ack.txt','close-ack.txt') -or
                    $leaf.Length -gt 128) { throw 'Unexpected HUD fixture cleanup entry.' }
            }
            foreach ($leaf in $leaves) {
                try { [IO.File]::Delete($leaf.FullName) } catch { $clean=$false }
            }
            [IO.Directory]::Delete($dir)
        } catch { $clean=$false }
    }
    if ($AppExited -and $clean) {
        try { [IO.Directory]::Delete($Root) } catch { $clean=$false }
    } else { $clean=$false }
    return $clean
}
function Resolve-HudOutcome([string]$Provisional,[string]$Reason,[bool]$Evidence,
                            [bool]$Exited,[bool]$Graceful,[bool]$ScratchClean) {
    if ($Provisional -ceq 'failed') { return @{status='failed';reason=$Reason;exitCode=1} }
    if (-not $Exited -or -not $Graceful) {
        return @{status='unavailable';reason='An owned process exit was forced, unconfirmed, or lacked its expected graceful evidence.';exitCode=77}
    }
    if (-not $ScratchClean) {
        return @{status='failed';reason='HUD fixture scratch contained an unexpected entry or a cleanup error.';exitCode=1}
    }
    if ($Provisional -ceq 'passed' -and $Evidence) { return @{status='passed';reason=$Reason;exitCode=0} }
    if ($Provisional -ceq 'skipped') { return @{status='skipped';reason=$Reason;exitCode=77} }
    return @{status='unavailable';reason='The HUD run did not establish every required foreground or lifecycle check.';exitCode=77}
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
$one=$two=$program=$null; $result=1; $observed=@(); $hudStatus='failed'; $hudReason='The native focus harness did not meet its contract.'
try {
    $two=Start-Fixture $bFolder 0; Wait-Fixture $two $bFolder
    $one=Start-Fixture $aFolder $two.Id; Wait-Fixture $one $aFolder
    $flag=if ($HudLifetime) {'--hud-minimize-foreground-smoke'} else {'--foreground-smoke'}
    $program=New-TestProcess (Resolve-Path -LiteralPath $App).Path @($flag,[string]$one.Id,[string]$two.Id) $work
    Wait-Dashboard $program
    $script:dashboardReady=$true
    # Keep A active through several 250-ms production HUD ticks, even if opening the dashboard briefly takes focus.
    $first=Wait-StableForeground $one $aFolder $program 1050 4800
    $script:firstStableMs=$first.elapsedMs
    if (-not $first.ok) {
        $reason='Normal Windows focus rules did not keep owned fixture A active after dashboard readiness.'
        if ($HudLifetime) { $hudStatus='skipped'; $hudReason=$reason } else { Record 'skipped' $reason }
        $result=77
    } else {
        $observed+=$one.Id
        $script:fixtureAHandedOff=Grant-SecondFromFirst $one $aFolder $program
        # B still requests ordinary focus if the API refused a handoff; reject synthetic or assumed focus.
        $second=if ($HudLifetime) {Wait-StableForeground $two $bFolder $program 1050 4800}
            else {Wait-StableForeground $two $bFolder $program 550 3800 -FinishesOnSuccess}
        $script:secondStableMs=$second.elapsedMs
        if (-not $second.ok) {
            $reason='Normal Windows focus rules did not activate owned fixture B long enough.'
            if ($HudLifetime) { $hudStatus='skipped'; $hudReason=$reason } else { Record 'skipped' $reason $observed }
            $result=77
        } else {
            $observed+=$two.Id
            if ($HudLifetime) {
                $script:fixtureBMoved=Move-SecondAndVerify $two $bFolder $program
                if (-not $script:fixtureBMoved) { throw 'Fixture B did not move its own foreground HWND.' }
                $moved=Wait-StableForeground $two $bFolder $program 650 2800
                if (-not $moved.ok) { throw 'Fixture B did not remain in the foreground after its move.' }
                Request $bFolder 'close'
                $script:fixtureBLostForeground=($two.WaitForExit(2500) -and $two.ExitCode -eq 0 -and
                    (Test-HudCloseAck $bFolder $two.Id) -and [FramePresetFocusSmoke]::ForegroundProcess() -ne $two.Id)
                if (-not $script:fixtureBLostForeground) { throw 'HUD_FIXTURE_B_CLOSE_UNCONFIRMED' }
            }
            if (-not $program.WaitForExit(17000)) { throw 'Preview did not finish its native focus acceptance.' }
            if ($program.ExitCode -ne 0) { throw "Preview did not see both real focused windows (exit $($program.ExitCode))." }
            $reason=if ($HudLifetime) {'Minimized HUD followed both owned foreground fixtures, including B moving and closing, then verified HUD dismissal and dashboard shutdown.'}
                else {'Win32 foreground followed both owned windows and the preview exited successfully.'}
            if ($HudLifetime) {
                $script:hudProofExitZero=$true; $hudStatus='passed'; $hudReason=$reason
            } else { Record 'passed' $reason $observed }
            $result=0
        }
    }
} catch {
    if ($HudLifetime) {
        if ($_.Exception.Message -ceq 'HUD_FIXTURE_B_CLOSE_UNCONFIRMED') {
            $hudStatus='unavailable'; $hudReason='Fixture B did not confirm a graceful close and foreground loss.'
        } else {
            $hudStatus='failed'; $hudReason='The native focus harness or application did not meet its contract.'
        }
    } else { Record 'failed' 'The native focus harness or application did not meet its contract.' $observed }
    Write-Error -ErrorAction Continue $_.Exception.Message
} finally {
    if ($HudLifetime) {
        $clean=@{}
        $owned=@(
            @{name='app'; instance=$program; directory=''; verified=$script:hudProofExitZero},
            @{name='a'; instance=$one; directory=$aFolder; verified=$false},
            @{name='b'; instance=$two; directory=$bFolder; verified=$false}
        )
        foreach ($child in $owned) {
            try { $clean[$child.name]=Stop-OwnedHudProcess $child.instance $child.directory $child.verified }
            catch { $clean[$child.name]=@{exited=$false; graceful=$false; forced=$false; exitCode=$null; error=$true} }
        }
        $script:allOwnedProcessesExited=($clean.app.exited -and $clean.a.exited -and $clean.b.exited)
        $script:fixtureAGracefulExit=($clean.a.graceful -and $clean.a.exitCode -eq 0)
        $script:cleanupUsedForcedStop=($clean.app.forced -or $clean.a.forced -or $clean.b.forced)
        $cleanExit=($clean.app.graceful -and $script:fixtureAGracefulExit -and $clean.b.graceful)
        try {
            $script:hudScratchRemoved=Remove-HudFixtureScratch $work @{$aFolder=$clean.a.exited; $bFolder=$clean.b.exited} $clean.app.exited
        } catch { $script:hudScratchRemoved=$false }
        $evidence=($result -eq 0 -and $script:hudProofExitZero -and $clean.app.exitCode -eq 0 -and
            $script:dashboardReady -and $script:firstStableMs -ge 1050 -and $script:secondStableMs -ge 1050 -and
            $observed.Count -eq 2 -and $observed[0] -ne $observed[1] -and $script:fixtureAHandedOff -and
            $script:fixtureBMoved -and $script:fixtureBLostForeground -and -not $script:cleanupUsedForcedStop)
        $final=Resolve-HudOutcome $hudStatus $hudReason $evidence $script:allOwnedProcessesExited $cleanExit $script:hudScratchRemoved
        $result=$final.exitCode
        # There is no provisional passing receipt. This is emitted only after
        # all owned process and scratch cleanup attempts have completed.
        Record $final.status $final.reason $observed
    } else {
        if ($program) {
            try { if (-not $program.HasExited) { $program.Kill($true); [void]$program.WaitForExit(3000) } }
            finally { $program.Dispose() }
        }
        Stop-Fixture $one $aFolder; Stop-Fixture $two $bFolder
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}
exit $result
