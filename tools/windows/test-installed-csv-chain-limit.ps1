# Test only: native release-mode candidate, synthetic CSV, owned HWNDs, no game.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-csv-chain-installed-qa-wip' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or -not $IsWindows -or -not $env:RUNNER_TEMP) {
    throw 'Incorrect qualification lane.'
}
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

$base=Join-Path $env:RUNNER_TEMP ('Chain limit '+[Guid]::NewGuid().ToString('N'))
$dir=Join-Path $base 'Install'
$docs=Join-Path $base ('Test '+[char]0x96ea)
$profile=Join-Path $base 'LocalAppData'
foreach ($folder in @($docs,$profile)) { [void][IO.Directory]::CreateDirectory($folder) }
$setup=@(Get-ChildItem 'dist/rust-windows-x64' -File -Filter '*-Setup.exe')
if ($setup.Count -ne 1) { throw 'Expected one integrated installer.' }
$record=Join-Path $docs ('32 chains '+[char]0x96ea+'.csv')
$overflow=Join-Path $docs ('33 chains '+[char]0x96ea+'.csv')
$header='ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents'
$rows=@($header,'42,0x1,0.016,16','42,0x1,0.032,16')
foreach ($i in 2..32) { $rows+=('42,0x{0:x},0.016,16' -f $i) }
$extra=@(1..10 | ForEach-Object { '42,0x21,{0},100' -f $_ })
$utf8=[Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllLines($record,[string[]]$rows,$utf8)
[IO.File]::WriteAllLines($overflow,[string[]]($rows+$extra),$utf8)
$hash=(Get-FileHash -LiteralPath $record).Hash
$badHash=(Get-FileHash -LiteralPath $overflow).Hash
$original=[string]$env:LOCALAPPDATA
$p=$null
try {
    $env:LOCALAPPDATA=$profile
    Run-Quiet $setup[0].FullName ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /DIR="'+$dir+'"')
    $exe=Join-Path $dir 'FramePreset.exe'
    $receipt=Get-Content 'dist/rust-windows-x64/build-receipt.json' -Raw | ConvertFrom-Json
    if ($receipt.sourceCommit -cne $env:GITHUB_SHA -or (Get-FileHash -LiteralPath $exe).Hash -ine $receipt.appExeSha256) {
        throw 'Installed binary differs from exact build receipt.'
    }
    # The boundary fixture contains two samples in the dominant chain;
    # the 33rd would dominate if the bounded parser silently discarded it.
    foreach ($locale in @('en-US','ru')) {
        foreach ($case in @(@{path=$record;exit=0},@{path=$overflow;exit=3})) {
            $child=Start-Process $exe -WorkingDirectory $docs -ArgumentList ('--language '+$locale+' --csv-gui-smoke "'+$case.path+'"') -PassThru
            try {
                if (-not $child.WaitForExit(20000) -or $child.ExitCode -ne $case.exit) { throw 'Unexpected installed chain-limit import outcome.' }
            } finally { if (-not $child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) } }
        }
        # Real modal file selection: admit, refuse the next selection, then
        # recover with the boundary. An old successful export cannot survive a failed load.
        $p=Start-Process $exe -WorkingDirectory $docs -ArgumentList @('--language',$locale) -PassThru
        $main=Await {
            foreach ($w in [PickerProbe]::Top([uint32]$p.Id)) { if (OwnedButton $w 103) { return $w } }
        } 'ordinary dashboard'
        Click $main 103
        Submit (Dialog) $record
        [void](Await { OwnedButton $main 116 } 'boundary enables export')
        Click $main 103
        Submit (Dialog) $overflow
        [void](Await {
            (OwnedButton $main 103) -and (OwnedButton $main 105) -and -not (OwnedButton $main 116)
        } 'overflow completes without stale export')
        $export=[PickerProbe]::GetDlgItem($main,116)
        if (-not [PickerProbe]::Own($export,[uint32]$p.Id) -or
            [PickerProbe]::IsWindowVisible($export) -or [PickerProbe]::IsWindowEnabled($export)) {
            throw 'Rejected recording left report export active.'
        }
        Click $main 103
        Submit (Dialog) $record
        [void](Await { OwnedButton $main 116 } 'boundary recovers after refusal')
        if (-not [PickerProbe]::PostMessage($main,0x10,[IntPtr]::Zero,[IntPtr]::Zero) -or
            -not $p.WaitForExit(5000) -or $p.ExitCode -ne 0) { throw 'Dashboard failed to close normally.' }
        $p=$null
    }
    if ((Get-FileHash -LiteralPath $record).Hash -cne $hash -or
        (Get-FileHash -LiteralPath $overflow).Hash -cne $badHash -or
        @(Get-ChildItem -LiteralPath $docs -Force).Count -ne 2) {
        throw 'CSV chain test changed its input or created an unexpected report.'
    }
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
Write-Output 'FRAMEPRESET_INSTALLED_CSV_CHAIN_LIMIT_PASS boundary32=accepted overflow33=refused old_export=disabled recovered=yes inputs=unchanged locales=en-US,ru uninstall=passed live=not_tested'
