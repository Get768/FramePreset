# Test only: native release-mode candidate, synthetic CSV, owned HWNDs, no game.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cnotin @('refs/heads/rust-installed-csv-no-overwrite-wip','refs/heads/rust-installed-csv-format-help-wip') -or
    $env:RUNNER_OS -cne 'Windows' -or -not $env:RUNNER_TEMP) { throw 'Incorrect qualification lane.' }
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class PickerProbe {
    delegate bool Callback(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Callback callback, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w,StringBuilder name,int n);
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr w,uint kind);
    [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr w);
    [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr w);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr w,int id);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr w);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr w);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern bool PostMessage(IntPtr w,uint message,IntPtr wp,IntPtr lp);
    [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)]
    static extern IntPtr SendText(IntPtr w,uint m,IntPtr p,string s,uint flags,uint ms,out IntPtr result);
    [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)]
    static extern IntPtr ReadText(IntPtr w,uint m,IntPtr p,StringBuilder s,uint flags,uint ms,out IntPtr result);
    public static bool Own(IntPtr window,uint pid) {
        uint observed; return window!=IntPtr.Zero && GetWindowThreadProcessId(window,out observed)!=0 && observed==pid;
    }
    public static string Kind(IntPtr window) {
        var name=new StringBuilder(128); GetClassName(window,name,128); return name.ToString();
    }
    public static IntPtr[] Top(uint pid) {
        var windows=new List<IntPtr>(); EnumWindows((w,_)=>
        {if(Own(w,pid)&&IsWindowVisible(w))windows.Add(w);return true;},IntPtr.Zero);
        return windows.ToArray();
    }
    public static IntPtr[] NameEdits(IntPtr dialog,uint pid) {
        var edits=new List<IntPtr>(); var combos=new List<IntPtr>();
        EnumChildWindows(dialog,(w,_)=>{
            if(!Own(w,pid)||!IsWindowVisible(w))return true;
            var kind=Kind(w); var id=GetDlgCtrlID(w);
            if(id==1152 && kind=="Edit") {edits.Add(w);return true;}
            if(id==1148 && (kind=="ComboBox" || kind=="ComboBoxEx32")) {combos.Add(w);return true;}
            if(kind=="Edit") for(var parent=GetParent(w);parent!=IntPtr.Zero&&parent!=dialog;parent=GetParent(parent)){
                if(GetDlgCtrlID(parent)==1148){edits.Add(w);break;}
            }
            return true;
        },IntPtr.Zero);
        edits.AddRange(combos);
        return edits.ToArray();
    }
    public static IntPtr SaveNameEdit(IntPtr dialog,uint pid) {
        var edits=new List<IntPtr>();
        EnumChildWindows(dialog,(w,_)=>{
            if(!Own(w,pid)||!IsWindowVisible(w)||Kind(w)!="Edit"||GetDlgCtrlID(w)!=1001)return true;
            var combo=GetParent(w);
            if(!Own(combo,pid)||Kind(combo)!="ComboBox"||GetDlgCtrlID(combo)!=0)return true;
            var current=TextOf(w);
            if(current=="FramePreset summary.txt" || current=="FramePreset summary")edits.Add(w);
            return true;
        },IntPtr.Zero);
        return edits.Count==1 ? edits[0] : IntPtr.Zero;
    }
    public static string ReadOwnedText(IntPtr w,uint pid) { return Own(w,pid) ? TextOf(w) : null; }
    static string TextOf(IntPtr w) {
        IntPtr result;
        var actual=new StringBuilder(2048);
        return ReadText(w,13,new IntPtr(actual.Capacity),actual,2,2000,out result)!=IntPtr.Zero ? actual.ToString() : null;
    }
    public static string ControlKinds(IntPtr dialog,uint pid) {
        var rows=new List<string>();
        EnumChildWindows(dialog,(w,_)=>{
            if(Own(w,pid)&&rows.Count<48)rows.Add(Kind(w)+":"+GetDlgCtrlID(w)+":"+IsWindowVisible(w));
            return rows.Count<48;
        },IntPtr.Zero);
        return String.Join(",",rows);
    }
    [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)]
    static extern IntPtr SendScalar(IntPtr w,uint m,IntPtr p,IntPtr l,uint flags,uint ms,out IntPtr result);
    public static bool TypeVerify(IntPtr w,string text) {
        IntPtr result;
        if(Kind(w)!="Edit" || text.Length==0 || text.Length>260)return false;
        // A normal edit operation, not a programmatic text reset. Only scalar
        // system messages to the specific Edit in the test application's modal.
        if(SendScalar(w,0xB1,IntPtr.Zero,new IntPtr(-1),2,500,out result)==IntPtr.Zero)return false;
        foreach(char ch in text) {
            if(SendScalar(w,0x102,new IntPtr(ch),new IntPtr(1),2,500,out result)==IntPtr.Zero)return false;
        }
        return TextOf(w)==text;
    }
    public static bool SetVerify(IntPtr w,string text) {
        IntPtr result;
        if(SendText(w,12,IntPtr.Zero,text,2,2000,out result)==IntPtr.Zero||result==IntPtr.Zero)return false;
        var actual=new StringBuilder(2048);
        return ReadText(w,13,new IntPtr(actual.Capacity),actual,2,2000,out result)!=IntPtr.Zero&&actual.ToString()==text;
    }
}
'@
function Await([scriptblock]$Test,[string]$Label) {
    for ($i=0; $i -lt 100; $i++) {
        $p.Refresh(); if ($p.HasExited) { throw "Preview quit before $Label." }
        $r = & $Test
        if ($r) { return $r }
        Start-Sleep -Milliseconds 100
    }
    throw "Timeout waiting for $Label."
}
function OwnedButton([IntPtr]$parent,[int]$Id) {
    $b=[PickerProbe]::GetDlgItem($parent,$Id)
    if ([PickerProbe]::Own($b,[uint32]$p.Id) -and [PickerProbe]::Kind($b) -ceq 'Button' -and
        [PickerProbe]::IsWindowVisible($b) -and [PickerProbe]::IsWindowEnabled($b)) { return $b }
}
function Click([IntPtr]$window,[int]$id) {
    $b=Await { OwnedButton $window $id } "button $id"
    if (-not [PickerProbe]::PostMessage($window,0x111,[IntPtr]$id,$b)) { throw "Could not click own button $id." }
}
function Dialog {
    Await {
        foreach ($w in [PickerProbe]::Top([uint32]$p.Id)) {
            if ([PickerProbe]::Kind($w) -ceq '#32770' -and [PickerProbe]::GetWindow($w,4) -eq $main -and (OwnedButton $w 2)) { return $w }
        }
    } 'owned common file dialog'
}
function Submit([IntPtr]$dialog,[string]$path,[switch]$isSave) {
    Write-Output ("Owned file dialog controls: "+[PickerProbe]::ControlKinds($dialog,[uint32]$p.Id))
    $candidates=@(Await {
        if ($isSave) {
            $modern = [PickerProbe]::SaveNameEdit($dialog,[uint32]$p.Id)
            if ($modern -ne [IntPtr]::Zero) { return $modern }
        }
        $targets=@([PickerProbe]::NameEdits($dialog,[uint32]$p.Id))
        if ($targets.Count -gt 0) { return $targets }
    } 'filename edit field or its named combo')
    $matched=$false
    foreach ($target in $candidates) {
        if (-not [PickerProbe]::Own($target,[uint32]$p.Id)) { continue }
        $wasTyped=if ($isSave) { [PickerProbe]::TypeVerify($target,$path) } else { [PickerProbe]::SetVerify($target,$path) }
        if ($wasTyped) { $matched=$true;break }
    }
    if (-not $matched) { throw 'Filename did not round-trip via a named native control.' }
    if ($isSave) {
        $accept=Await { OwnedButton $dialog 1 } 'owned Save button'
        if (-not [PickerProbe]::PostMessage($accept,0xF5,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'Could not click own Save button.' }
    } else { Click $dialog 1 }
    [void](Await { -not [PickerProbe]::IsWindow($dialog) } 'closed file dialog')
}
function Run-Quiet([string]$file,[string]$arguments) {
    $proc=Start-Process -FilePath $file -ArgumentList $arguments -PassThru
    try {
        if (-not $proc.WaitForExit(90000)) { throw 'Installer operation timed out.' }
        if ($proc.ExitCode -ne 0) { throw "Installer exit $($proc.ExitCode)." }
    } finally { if (-not $proc.HasExited) {$proc.Kill()} }
}

$base=Join-Path $env:RUNNER_TEMP ('Integrated picker '+[Guid]::NewGuid().ToString('N'))
$dir=Join-Path $base 'Install'
$docs=Join-Path $base ('Test '+[char]0x96ea)
$profile=Join-Path $base 'LocalAppData'
foreach ($folder in @($docs,$profile)) { [void][IO.Directory]::CreateDirectory($folder) }
$setup=@(Get-ChildItem 'dist/rust-windows-x64' -File -Filter '*-Setup.exe')
if ($setup.Count -ne 1) { throw 'Expected one integrated installer.' }
$record=Join-Path $docs ('Recording '+[char]0x96ea+'.csv')
$out=Join-Path $docs ('Summary '+[char]0x96ea+'.txt')
$sentinel=Join-Path $docs 'Unrelated.txt'
Copy-Item 'examples/synthetic-frames.csv' -Destination $record
[IO.File]::WriteAllText($sentinel,'untouched')
$hash=(Get-FileHash -LiteralPath $record).Hash
$sentinelHash=(Get-FileHash -LiteralPath $sentinel).Hash
$sentinelTime=(Get-Item -LiteralPath $sentinel).LastWriteTimeUtc.Ticks
$original=[string]$env:LOCALAPPDATA
$p=$null
$writtenHash=$null
try {
    $env:LOCALAPPDATA=$profile
    Run-Quiet $setup[0].FullName ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /DIR="'+$dir+'"')
    $exe=Join-Path $dir 'FramePreset.exe'
    $pack=Get-Content 'dist/rust-windows-x64/build-receipt.json' -Raw | ConvertFrom-Json
    if ((Get-FileHash -LiteralPath $exe).Hash -ine $pack.appExeSha256) { throw 'Installed binary differs from receipt.' }
    if ($env:GITHUB_REF -ceq 'refs/heads/rust-installed-csv-format-help-wip') {
        $other=Join-Path $base 'PresentMon v2 fixture.csv'
        [IO.File]::WriteAllLines($other,@(
            'Application,ProcessID,SwapChainAddress,PresentRuntime,CPUStartTime,FrameTime'
            'Example.exe,42,0xABC,DXGI,0.016,16'
            'Example.exe,42,0xABC,DXGI,0.032,16'
            'Example.exe,42,0xABC,DXGI,0.048,16'
        ),[Text.UTF8Encoding]::new($false))
        $otherHash=(Get-FileHash -LiteralPath $other).Hash
        foreach ($locale in @('en-US','ru')) {
            $bad=Start-Process $exe -WorkingDirectory $docs -ArgumentList ('--language '+$locale+' --csv-gui-smoke "'+$other+'"') -PassThru
            try {
                if (-not $bad.WaitForExit(20000) -or $bad.ExitCode -ne 3) { throw 'Installed app did not reject v2 columns.' }
            } finally { if (-not $bad.HasExited) { $bad.Kill(); [void]$bad.WaitForExit(5000) } }
        }
        if ((Get-FileHash -LiteralPath $other).Hash -cne $otherHash) { throw 'The v2 input was modified.' }
        Write-Output 'FRAMEPRESET_INSTALLED_CSV_FORMAT_REFUSAL_PASS v2=refused inputs_unchanged=yes en_us=yes ru=yes'
    }
    $p=Start-Process $exe -WorkingDirectory $docs -ArgumentList @('--language','en-US') -PassThru
    $main=Await {
        foreach ($w in [PickerProbe]::Top([uint32]$p.Id)) {
            if (OwnedButton $w 103) { return $w }
        }
    } 'ordinary dashboard'
    Click $main 103
    $open=Dialog
    Write-Output "Opening synthetic CSV."
    Submit $open $record
    Click $main 116
    $cancel=Dialog
    Click $cancel 2
    [void](Await { -not [PickerProbe]::IsWindow($cancel) } 'save cancellation')
    if (@(Get-ChildItem -LiteralPath $docs -Force).Count -ne 2) { throw 'Cancellation created unexpected entries.' }
    Click $main 116
    $occupied=Dialog
    Submit $occupied $sentinel -isSave
    if ((Get-FileHash -LiteralPath $sentinel).Hash -cne $sentinelHash -or
        (Get-Item -LiteralPath $sentinel).LastWriteTimeUtc.Ticks -ne $sentinelTime -or
        @(Get-ChildItem -LiteralPath $docs -Force).Count -ne 2) { throw 'Occupied report path was modified.' }
    Click $main 116
    $save=Dialog
    Write-Output "Saving synthetic summary."
    Submit $save $out -isSave
    try {
        [void](Await {Test-Path -LiteralPath $out -PathType Leaf} 'printed report')
    } catch {
        # Inspect only the throwaway test directories. Do not log paths or text.
        $known=@([IO.Path]::GetFileName($record),[IO.Path]::GetFileName($sentinel))
        $unexpected=@(Get-ChildItem -LiteralPath $docs -File -Force | Where-Object { $_.Name -notin $known })
        $default=@($unexpected | Where-Object { $_.Name -ceq 'FramePreset summary.txt' }).Count
        $double=@($unexpected | Where-Object { $_.Name -ceq ([IO.Path]::GetFileName($out)+'.txt') }).Count
        Write-Output "Synthetic output check: unexpectedFiles=$($unexpected.Count) defaultName=$default doubledExtension=$double"
        throw
    }
    $bytes=[IO.File]::ReadAllBytes($out)
    $text=[Text.UTF8Encoding]::new($false,$true).GetString($bytes)
    if ($bytes.Length -lt 70 -or $bytes.Length -gt 8192 -or $text -notmatch '(?i)present' -or $text -notmatch '(?m)^Process ID: 42\r?$' -or
        $text.Contains($record) -or $text.Contains('0xABC')) { throw 'Invalid or disclosing summary.' }
    if ((Get-FileHash -LiteralPath $record).Hash -ne $hash -or
        (Get-FileHash -LiteralPath $sentinel).Hash -ne $sentinelHash -or
        @(Get-ChildItem -LiteralPath $docs -Force).Count -ne 3) { throw 'Unexpected changes to source or output directory.' }
    $writtenHash=(Get-FileHash -LiteralPath $out).Hash
    if ($writtenHash -cne '8F6660B9C623C67730139B331D296A3C04E4AF6E768BEDA8933D0C37D5A54B3E') {
        throw 'Installed report did not match the reviewed release-mode text bytes.'
    }
    if ($env:GITHUB_REF -ceq 'refs/heads/rust-installed-csv-format-help-wip') {
        $filter=[PickerProbe]::GetDlgItem($main,106)
        if (-not [PickerProbe]::Own($filter,[uint32]$p.Id) -or -not [PickerProbe]::SetVerify($filter,'42')) { throw 'Could not set the prior recording PID.' }
        Write-Output 'Canceling another Open while a PID is selected.'
        Click $main 103
        $cancelOpen=Dialog
        Click $cancelOpen 2
        [void](Await { -not [PickerProbe]::IsWindow($cancelOpen) -and (OwnedButton $main 116) } 'open cancellation')
        if ([PickerProbe]::ReadOwnedText($filter,[uint32]$p.Id) -cne '42') { throw 'Cancel changed the current PID.' }
        $second=Join-Path $docs 'Recording with a different process.csv'
        $report=Join-Path $docs 'Different process summary.txt'
        $data=[IO.File]::ReadAllText($record) -replace '(?m)^42,','84,'
        [IO.File]::WriteAllText($second,$data,[Text.UTF8Encoding]::new($false))
        $secondHash=(Get-FileHash -LiteralPath $second).Hash
        Write-Output 'Opening a second recording for a different PID.'
        Click $main 103
        Submit (Dialog) $second
        [void](Await { [PickerProbe]::ReadOwnedText($filter,[uint32]$p.Id) -ceq '' -and (OwnedButton $main 116) } 'new unfiltered recording')
        Click $main 116
        Submit (Dialog) $report -isSave
        [void](Await { Test-Path -LiteralPath $report -PathType Leaf } 'report for new recording')
        if ([IO.File]::ReadAllText($report) -notmatch '(?m)^Process ID: 84\r?$' -or
            (Get-FileHash -LiteralPath $second).Hash -cne $secondHash -or
            (Get-FileHash -LiteralPath $record).Hash -cne $hash -or
            (Get-FileHash -LiteralPath $out).Hash -cne $writtenHash) {
            throw 'The new recording inherited a stale PID or an existing file changed.'
        }
        Write-Output 'FRAMEPRESET_INSTALLED_CSV_PID_SCOPE_PASS old_pid=42 new_pid=84 cancel_keeps_recording=yes inputs_unchanged=yes'
        $mixed=Join-Path $docs 'Recording with two processes.csv'
        $filteredReport=Join-Path $docs 'Selected process summary.txt'
        $firstLines=[IO.File]::ReadAllLines($record)
        $nextLines=[IO.File]::ReadAllLines($second)
        [IO.File]::WriteAllLines($mixed,[string[]]($firstLines + $nextLines[1..($nextLines.Count-1)]),[Text.UTF8Encoding]::new($false))
        $mixedHash=(Get-FileHash -LiteralPath $mixed).Hash
        Write-Output 'Opening a recording with two processes.'
        Click $main 103
        Submit (Dialog) $mixed
        [void](Await {
            [PickerProbe]::ReadOwnedText($filter,[uint32]$p.Id) -ceq '' -and
            (OwnedButton $main 105) -and -not (OwnedButton $main 116)
        } 'ambiguous recording without an eligible report')
        if (-not [PickerProbe]::SetVerify($filter,'84')) { throw 'Could not enter the desired process.' }
        Click $main 105
        Click $main 116
        Submit (Dialog) $filteredReport -isSave
        [void](Await { Test-Path -LiteralPath $filteredReport -PathType Leaf } 'chosen process report')
        $filteredHash=(Get-FileHash -LiteralPath $filteredReport).Hash
        if ($filteredHash -cne (Get-FileHash -LiteralPath $report).Hash -or
            (Get-FileHash -LiteralPath $mixed).Hash -cne $mixedHash) {
            throw 'The mixed recording did not export the same result as its selected process alone.'
        }
        Write-Output 'FRAMEPRESET_INSTALLED_CSV_EXPLICIT_PID_PASS mixed_requires_selection=yes selected=84 report_exact=yes input_unchanged=yes'
    }
    if (-not [PickerProbe]::PostMessage($main,0x10,[IntPtr]::Zero,[IntPtr]::Zero) -or -not $p.WaitForExit(5000) -or $p.ExitCode -ne 0) { throw 'Dashboard failed to close normally.' }
} finally {
    if ($null -ne $p -and -not $p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) }
    try {
        $remove=@(Get-ChildItem -LiteralPath $dir -File -Filter 'unins*.exe' -ErrorAction SilentlyContinue)
        if ($remove.Count -ne 1) { throw 'Expected one installed uninstaller.' }
        Run-Quiet $remove[0].FullName '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
        if (Test-Path -LiteralPath (Join-Path $dir 'FramePreset.exe')) { throw 'App remained after uninstall.' }
    } finally {
        $env:LOCALAPPDATA=$original
        Remove-Item -LiteralPath $base -Recurse -Force -ErrorAction SilentlyContinue
    }
}
Write-Output "FRAMEPRESET_INSTALLED_CSV_NO_OVERWRITE_PASS installed_hash_checked=yes native_open=yes native_save=yes occupied_unchanged=yes uninstall=yes cancel=silent sources=unchanged sha256=$writtenHash"
