# Native modal and button regression for a verified installed image only.
param([Parameter(Mandatory)][string]$Installed,[Parameter(Mandatory)][string]$Scratch,
    [ValidateSet('en-US','ru','es','pt-BR','de','fr','zh-Hans','ja','tr','pl')][string]$Locale='en-US')
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or [IO.Path]::GetFileName($Installed) -cne 'FramePreset.exe' -or
    -not $Installed.StartsWith($Scratch + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -or
    -not (Test-Path -LiteralPath $Installed -PathType Leaf)) { throw 'Incorrect restricted fixture.' }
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
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access,bool inherit,uint pid);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr process,uint access,out IntPtr token);
    [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr token,uint kind,out uint value,uint length,out uint used);
    public static bool IsNonElevated(uint pid) {
        var process=OpenProcess(0x1000,false,pid);
        if(process==IntPtr.Zero)return false;
        try {
            IntPtr token;
            if(!OpenProcessToken(process,8,out token))return false;
            try { uint value,used; return GetTokenInformation(token,20,out value,4,out used) && value==0; }
            finally { CloseHandle(token); }
        } finally { CloseHandle(process); }
    }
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
    public static string ControlKinds(IntPtr dialog,uint pid) {
        var rows=new List<string>();
        EnumChildWindows(dialog,(w,_)=>{
            if(Own(w,pid)&&rows.Count<48)rows.Add(Kind(w)+":"+GetDlgCtrlID(w)+":"+IsWindowVisible(w));
            return rows.Count<48;
        },IntPtr.Zero);
        return String.Join(",",rows);
    }
    [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW")]
    static extern IntPtr SendScalar(IntPtr w,uint m,IntPtr p,IntPtr l,uint flags,uint ms,out IntPtr result);
    public static bool Drain(IntPtr w) {
        IntPtr result;
        return SendScalar(w,0,IntPtr.Zero,IntPtr.Zero,2,3000,out result)!=IntPtr.Zero;
    }
    public static bool EditSaveName(IntPtr w,string text) {
        IntPtr result;
        if(Kind(w)!="Edit" || text.Length<2 || text.Length>260 || text[text.Length-1]!='t')return false;
        // Set the Unicode prefix as one string; type the ASCII suffix using the
        // filename edit's normal path so the shell commits a changed value.
        string prefix=text.Substring(0,text.Length-1);
        if(!SetVerify(w,prefix))return false;
        var end=new IntPtr(prefix.Length);
        if(SendScalar(w,0xB1,end,end,2,1000,out result)==IntPtr.Zero)return false;
        if(SendScalar(w,0x102,new IntPtr('t'),new IntPtr(1),2,1000,out result)==IntPtr.Zero)return false;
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
    # The shell can populate autocomplete asynchronously after the modal
    # becomes visible. Retry only text entry on the same owned dialog,
    # never the acceptance action or the export itself.
    $attempt=0
    for ($attempt=1; $attempt -le 6 -and -not $matched; $attempt++) {
        if (-not [PickerProbe]::IsWindow($dialog) -or [PickerProbe]::GetWindow($dialog,4) -ne $main) {
            throw 'The verified file dialog stopped being owned by the dashboard.'
        }
        foreach ($target in $candidates) {
            if (-not [PickerProbe]::Own($target,[uint32]$p.Id)) { continue }
            $wasTyped=if ($isSave) { [PickerProbe]::EditSaveName($target,$path) } else { [PickerProbe]::SetVerify($target,$path) }
            if ($wasTyped) { $matched=$true;break }
        }
        if (-not $matched) { Start-Sleep -Milliseconds 100 }
    }
    if (-not $matched) { throw "Filename did not round-trip through the owned dialog; locale=$Locale save=$isSave." }
    Write-Output "FRAMEPRESET_DIALOG_FILENAME locale=$Locale save=$isSave attempt=$($attempt-1)"
    if ($isSave) {
        $accept=Await { OwnedButton $dialog 1 } 'owned Save button'
        if (-not [PickerProbe]::PostMessage($accept,0xF5,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'Could not click own Save button.' }
    } else { Click $dialog 1 }
    [void](Await { -not [PickerProbe]::IsWindow($dialog) } 'closed file dialog')
    if (-not [PickerProbe]::Drain($main)) { throw 'Dashboard did not resume after the native dialog.' }
}
$docs=Join-Path $Scratch ('Test '+$Locale+' '+[char]0x96ea)
[void][IO.Directory]::CreateDirectory($docs)
$record=Join-Path $docs ('Recording '+[char]0x96ea+'.csv')
$out=Join-Path $docs ('Summary '+[char]0x96ea+'.txt')
$sentinel=Join-Path $docs 'Unrelated.txt'
Copy-Item (Join-Path $PSScriptRoot '../../examples/synthetic-frames.csv') -Destination $record
[IO.File]::WriteAllText($sentinel,'untouched')
$hash=(Get-FileHash -LiteralPath $record).Hash
$sentinelHash=(Get-FileHash -LiteralPath $sentinel).Hash
$sentinelTime=(Get-Item -LiteralPath $sentinel).LastWriteTimeUtc.Ticks
function Assert-NoWorkingReport([string]$stage) {
    $reports = @(Get-ChildItem -LiteralPath $working -Force -File | Where-Object { $_.Extension -ieq '.txt' })
    if ($reports.Count -ne 0) { throw "Unexpected report in the dialog working directory: $stage." }
}
function Probe-Scratch([string]$stage) {
    $entries = @(Get-ChildItem -LiteralPath $docs -Force)
    $known = @([IO.Path]::GetFileName($record),[IO.Path]::GetFileName($sentinel),[IO.Path]::GetFileName($out))
    $unknown = @($entries | Where-Object { $_.Name -notin $known })
    $metadata = @($unknown | Where-Object { $_.Name -ieq 'desktop.ini' }).Count
    $directories = @($unknown | Where-Object { $_.PSIsContainer }).Count
    $defaultName = @($unknown | Where-Object { $_.Name -ieq 'FramePreset summary.txt' }).Count
    Write-Output "FRAMEPRESET_DIALOG_SCRATCH stage=$stage entries=$($entries.Count) unknown=$($unknown.Count) desktop_ini=$metadata directories=$directories default_report=$defaultName"
}
# A common-file dialog can resolve shell-relative paths against the process
# working directory. Keep that directory separate from the CSV/report canaries.
$working = Join-Path $Scratch ('Dialog Working Directory '+$Locale)
[void][IO.Directory]::CreateDirectory($working)
$p=$null
$writtenHash=$null
try {
    Probe-Scratch "before-open"
    $p=Start-Process $Installed -WorkingDirectory $working -ArgumentList @('--language',$Locale) -PassThru
    if (-not [PickerProbe]::IsNonElevated([uint32]$p.Id)) { throw 'Actual dashboard token is not verified non-elevated.' }
    $main=Await {
        foreach ($w in [PickerProbe]::Top([uint32]$p.Id)) {
            if (OwnedButton $w 103) { return $w }
        }
    } 'ordinary dashboard'
    Probe-Scratch "after-launch"
    Click $main 103
    $open=Dialog
    Probe-Scratch "open-visible"
    Write-Output "Opening synthetic CSV."
    Submit $open $record
    Probe-Scratch "after-open"
    $workEntries = @(Get-ChildItem -LiteralPath $working -Force)
    $knownWork = @($workEntries | Where-Object { $_.PSIsContainer -and $_.Name -in @('Recent','Microsoft','FramePresetRustPreview','AppData') }).Count
    Write-Output "FRAMEPRESET_DIALOG_WORKING stage=after-open entries=$($workEntries.Count) known_dirs=$knownWork"
    if (@(Get-ChildItem -LiteralPath $docs -Force).Count -ne 2) { throw 'Opening the CSV created unexpected entries in its directory.' }
    Click $main 116
    $cancel=Dialog
    Click $cancel 2
    [void](Await { -not [PickerProbe]::IsWindow($cancel) } 'save cancellation')
    Probe-Scratch "after-cancel"
    Assert-NoWorkingReport "after-cancel"
    if (@(Get-ChildItem -LiteralPath $docs -Force).Count -ne 2) { throw 'Cancellation created unexpected entries.' }
    Click $main 116
    $occupied=Dialog
    Submit $occupied $sentinel -isSave
    Assert-NoWorkingReport "occupied"
    Probe-Scratch "after-occupied"
    $occupiedHashOk=(Get-FileHash -LiteralPath $sentinel).Hash -ceq $sentinelHash
    $occupiedTimeOk=(Get-Item -LiteralPath $sentinel).LastWriteTimeUtc.Ticks -eq $sentinelTime
    $occupiedEntries=@(Get-ChildItem -LiteralPath $docs -Force)
    $doubled=@($occupiedEntries | Where-Object { $_.Name -ceq 'Unrelated.txt.txt' }).Count
    $staging=@($occupiedEntries | Where-Object { $_.Name -like '.framepreset-summary-*.tmp' }).Count
    Write-Output "FRAMEPRESET_DIALOG_OCCUPIED hash_ok=$occupiedHashOk timestamp_ok=$occupiedTimeOk entries=$($occupiedEntries.Count) doubled=$doubled staging=$staging"
    if (-not $occupiedHashOk -or -not $occupiedTimeOk -or $occupiedEntries.Count -ne 2) { throw 'Occupied report path was modified.' }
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
    Assert-NoWorkingReport "after-save"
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
    if (-not [PickerProbe]::PostMessage($main,0x10,[IntPtr]::Zero,[IntPtr]::Zero) -or -not $p.WaitForExit(5000) -or $p.ExitCode -ne 0) { throw 'Dashboard failed to close normally.' }
} finally {
    if ($null -ne $p -and -not $p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) }
}
Write-Output "FRAMEPRESET_RESTRICTED_NATIVE_DIALOG_PASS locale=$Locale actual_process_token=yes native_open=yes native_save=yes occupied_unchanged=yes cancel=silent sources=unchanged sha256=$writtenHash"
