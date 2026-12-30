# Test only: native installed app, synthetic headers, owned HWNDs, no game.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cnotin @('refs/heads/rust-godot-installed-picker-wip', 'refs/heads/rust-godot-embedded-installed-wip', 'refs/heads/rust-shared-win32-abi-wip', 'refs/heads/rust-unreal-installed-picker-qa-wip') -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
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
    static string TextOf(IntPtr w) {
        IntPtr result;
        var actual=new StringBuilder(2048);
        return ReadText(w,13,new IntPtr(actual.Capacity),actual,2,2000,out result)!=IntPtr.Zero ? actual.ToString() : null;
    }
    public static bool HasExactText(IntPtr dialog,uint pid,string text) {
        bool found=false;
        EnumChildWindows(dialog,(w,_)=>{
            if(Own(w,pid)&&IsWindowVisible(w)&&Kind(w)=="Static"&&TextOf(w)==text)found=true;
            return !found;
        },IntPtr.Zero);
        return found;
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
            if ([PickerProbe]::Kind($w) -ceq '#32770' -and [PickerProbe]::GetWindow($w,4) -eq $main -and (OwnedButton $w 1)) { return $w }
        }
    } 'owned common file dialog'
}
function Submit([IntPtr]$dialog,[string]$path) {
    Write-Output ("Owned file dialog controls: "+[PickerProbe]::ControlKinds($dialog,[uint32]$p.Id))
    $candidates=@(Await {
        
        $targets=@([PickerProbe]::NameEdits($dialog,[uint32]$p.Id))
        if ($targets.Count -gt 0) { return $targets }
    } 'filename edit field or its named combo')
    $matched=$false
    foreach ($target in $candidates) {
        if (-not [PickerProbe]::Own($target,[uint32]$p.Id)) { continue }
        $wasTyped=[PickerProbe]::TypeVerify($target,$path)
        if ($wasTyped) { $matched=$true;break }
    }
    if (-not $matched) { throw 'Filename did not round-trip via a named native control.' }
    $accept=Await { OwnedButton $dialog 1 } 'owned Open button'
    if (-not [PickerProbe]::PostMessage($accept,0xF5,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'Could not click own Open button.' }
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
function Write-Header([string]$path,[bool]$dll) {
    $b=[byte[]]::new(90)
    $b[0]=77; $b[1]=90; $b[60]=64; $b[64]=80; $b[65]=69
    $b[68]=100; $b[69]=134; $b[86]=2
    if ($dll) { $b[87]=32 }
    $b[88]=11; $b[89]=2
    [IO.File]::WriteAllBytes($path,$b)
}
function Find-Result([string]$expected = '') {
    foreach ($w in [PickerProbe]::Top([uint32]$p.Id)) {
        if ([PickerProbe]::Kind($w) -cne '#32770' -or [PickerProbe]::GetWindow($w,4) -ne $main) { continue }
        $ok = OwnedButton $w 1
        $cancelId = OwnedButton $w 2
        # The single visible MessageBox button can use IDCANCEL.
        if ([bool]$ok -eq [bool]$cancelId) { continue }
        if ($expected -ceq '' -or [PickerProbe]::HasExactText($w,[uint32]$p.Id,$expected)) { return $w }
    }
}
$unreal=Join-Path $docs 'Unreal 雪.exe'
$unrealPakFolder=Join-Path $docs 'Unreal 雪/Content/Paks'
$unrealMixed=Join-Path $docs 'Mixed Unreal 東京.exe'
$unrealMixedPakFolder=Join-Path $docs 'Mixed Unreal 東京/Content/Paks'
$unrealPak=Join-Path $unrealPakFolder 'Unreal.pak'
$unrealMixedPak=Join-Path $unrealMixedPakFolder 'Mixed.pak'
foreach ($folder in @($unrealPakFolder,$unrealMixedPakFolder)) { [void][IO.Directory]::CreateDirectory($folder) }
Write-Header $unreal $false
[IO.File]::WriteAllText($unrealPak,'opaque staged layout fixture')
[IO.File]::WriteAllText($unrealMixedPak,'opaque staged layout fixture')
$game=Join-Path $docs 'Игра 雪.exe'
$player=Join-Path $docs 'UnityPlayer.dll'
$wrong=Join-Path $docs 'Другой EXE.exe'
$godot=Join-Path $docs 'Годот 東京.exe'
$pck=Join-Path $docs 'Годот 東京.pck'
$embedded=Join-Path $docs 'Один файл 京都.exe'
$broken=Join-Path $docs 'Неверный пакет 京都.exe'
$mixed=Join-Path $docs 'Два движка 京都.exe'
$mixedData=Join-Path $docs 'Два движка 京都_Data'
[void][IO.Directory]::CreateDirectory($mixedData)
$mixedBoot=Join-Path $mixedData 'boot.config'
$data=Join-Path $docs 'Игра 雪_Data'
[void][IO.Directory]::CreateDirectory($data)
$boot=Join-Path $data 'boot.config'
Write-Header $game $false
Write-Header $wrong $false
Write-Header $godot $false
$payload=[byte[]]::new(100)
[Array]::Copy([byte[]](71,68,80,67,2,0,0,0,4,0,0,0),$payload,12)
[IO.File]::WriteAllBytes($pck,$payload)
foreach ($fixture in @(@{path=$embedded;length=100},@{path=$broken;length=4096})) {
    Write-Header $fixture.path $false
    $prefix=[IO.File]::ReadAllBytes($fixture.path)
    $length=[BitConverter]::GetBytes([uint64]$fixture.length)
    $footer=[byte[]](71,68,80,67)
    [IO.File]::WriteAllBytes($fixture.path,[byte[]]($prefix+$payload+$length+$footer))
}
Write-Header $player $true
[IO.File]::WriteAllText($boot,'gc-max-time-slice=3')
[IO.File]::WriteAllText($mixedBoot,'gc-max-time-slice=3')
[IO.File]::Copy($embedded,$mixed)
[IO.File]::Copy($embedded,$unrealMixed)
$hashes=@(@($game,$wrong,$player,$boot,$godot,$pck,$embedded,$broken,$mixed,$mixedBoot,$unreal,$unrealPak,$unrealMixed,$unrealMixedPak) | ForEach-Object { (Get-FileHash -LiteralPath $_).Hash })
$original=[string]$env:LOCALAPPDATA
$p=$null
try {
    $env:LOCALAPPDATA=$profile
    Run-Quiet $setup[0].FullName ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /DIR="'+$dir+'"')
    $exe=Join-Path $dir 'FramePreset.exe'
    $pack=Get-Content 'dist/rust-windows-x64/build-receipt.json' -Raw | ConvertFrom-Json
    if ($pack.sourceCommit -cne $env:GITHUB_SHA -or (Get-FileHash -LiteralPath $exe).Hash -ine $pack.appExeSha256) { throw 'Installed binary differs from receipt.' }
    $p=Start-Process $exe -WorkingDirectory $docs -ArgumentList @('--language','en-US') -PassThru
    $main=Await {
        foreach ($w in [PickerProbe]::Top([uint32]$p.Id)) { if (OwnedButton $w 107) { return $w } }
    } 'ordinary dashboard'
    Click $main 107
    Click $main 126
    $open=Dialog
    Click $open 2
    [void](Await { -not [PickerProbe]::IsWindow($open) -and (OwnedButton $main 126) } 'silent cancellation')
    if (Find-Result) { throw 'Cancel produced a result incorrectly.' }
    foreach ($case in @(
        @{path=$game;text='Standalone Unity game. Monitoring only; no settings can be changed.'},
        @{path=$godot;text='Standalone Godot export detected. No game settings are changed.'},
        @{path=$embedded;text='Standalone Godot export detected. No game settings are changed.'},
        @{path=$broken;text='This file did not match a recognized standalone game layout.'},
        @{path=$mixed;text='Conflicting Unity and Godot markers. No game settings are changed.'},
        @{path=$unreal;text='Possible packaged Unreal game. Monitoring only; no settings changed.'},
        @{path=$unrealMixed;text='Conflicting engine layout markers. No game settings are changed.'},
        @{path=$wrong;text='This file did not match a recognized standalone game layout.'}
    )) {
        Click $main 126
        $open=Dialog
        Submit $open $case.path
        try {
            $result=Await { Find-Result $case.text } 'classification result with exact text'
        } catch {
            foreach ($w in [PickerProbe]::Top([uint32]$p.Id)) {
                Write-Output ("Same-process window: class="+[PickerProbe]::Kind($w)+
                    "; owner_is_dashboard="+([PickerProbe]::GetWindow($w,4) -eq $main)+
                    "; controls="+[PickerProbe]::ControlKinds($w,[uint32]$p.Id))
            }
            throw
        }
        if (-not [PickerProbe]::HasExactText($result,[uint32]$p.Id,$case.text)) { throw 'Incorrect classification message.' }
        if (OwnedButton $result 1) { Click $result 1 } else { Click $result 2 }
        [void](Await { -not [PickerProbe]::IsWindow($result) } 'dismissed classification')
    }
    $after=@(@($game,$wrong,$player,$boot,$godot,$pck,$embedded,$broken,$mixed,$mixedBoot,$unreal,$unrealPak,$unrealMixed,$unrealMixedPak) | ForEach-Object { (Get-FileHash -LiteralPath $_).Hash })
    if (($hashes -join ':') -cne ($after -join ':') -or @(Get-ChildItem -LiteralPath $docs -Recurse -File -Force).Count -ne 14) {
        throw 'Selected files or directory changed.'
    }
    if (-not [PickerProbe]::PostMessage($main,0x10,[IntPtr]::Zero,[IntPtr]::Zero) -or -not $p.WaitForExit(5000) -or $p.ExitCode -ne 0) { throw 'App did not close normally.' }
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
Write-Output 'FRAMEPRESET_GODOT_CONFLICT_INSTALLED_PASS uninstall=yes embedded=hint invalid_footer=refused conflicting=reported sidecar=hint unity=hint cancel=silent inputs=unchanged unreal=hint mixed_unreal=reported'
