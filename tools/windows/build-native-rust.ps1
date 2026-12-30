[CmdletBinding()]
param([switch]$RequireForegroundAcceptance)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or -not $env:RUNNER_TEMP) {
    throw 'Use the disposable standard GitHub-hosted Windows x64 runner, not a workstation.'
}
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$output = Join-Path $repo 'dist\rust-windows-x64'
if (Test-Path -LiteralPath $output) { throw 'Refusing to overwrite an existing artifact.' }
if (-not (Test-Path -LiteralPath (Join-Path $repo 'LICENSE') -PathType Leaf)) { throw 'The verified FramePreset project LICENSE is required.' }

function Invoke-Checked([string]$File, [string[]]$Arguments) {
    & $File @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$([IO.Path]::GetFileName($File)) exited $LASTEXITCODE." }
}
function Start-Bounded([string]$File, [string[]]$Arguments, [string]$Directory, [int]$Seconds, [int[]]$Allowed = @(0), [switch]$CaptureStdout,
    [Collections.IDictionary]$ChildEnvironment) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $File; $start.WorkingDirectory = $Directory; $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $CaptureStdout.IsPresent
    foreach ($arg in $Arguments) { [void]$start.ArgumentList.Add($arg) }
    if ($null -ne $ChildEnvironment) {
        foreach ($key in $ChildEnvironment.Keys) { $start.Environment[$key] = [string]$ChildEnvironment[$key] }
    }
    $process = [Diagnostics.Process]::Start($start)
    try {
        if ($CaptureStdout) { $stdout=$process.StandardOutput.ReadToEndAsync() }
        if (-not $process.WaitForExit($Seconds * 1000)) {
            try { $process.Kill($true); [void]$process.WaitForExit(3000) } catch { }
            throw "$([IO.Path]::GetFileName($File)) timed out after $Seconds seconds."
        }
        if ($process.ExitCode -notin $Allowed) { throw "$([IO.Path]::GetFileName($File)) exited $($process.ExitCode)." }
        if ($CaptureStdout) { return $stdout.GetAwaiter().GetResult() }
        return $process.ExitCode
    } finally { $process.Dispose() }
}
function Read-Sha([string]$File) { return (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant() }
function Get-U16([byte[]]$Bytes, [long]$Offset) {
    if ($Offset -lt 0 -or $Offset + 2 -gt $Bytes.Length) { throw 'Invalid PE offset.' }
    return [BitConverter]::ToUInt16($Bytes, [int]$Offset)
}
function Get-U32([byte[]]$Bytes, [long]$Offset) {
    if ($Offset -lt 0 -or $Offset + 4 -gt $Bytes.Length) { throw 'Invalid PE offset.' }
    return [BitConverter]::ToUInt32($Bytes, [int]$Offset)
}
function Find-Raw([Collections.IDictionary[]]$Sections, [long]$Rva, [int]$Size, [int]$Length) {
    foreach ($section in $Sections) {
        $delta = $Rva - $section.vaddr; $offset = $section.raw + $delta
        if ($delta -ge 0 -and $delta+$Size -le $section.size -and $offset -ge 0 -and $offset+$Size -le $Length) { return $offset }
    }
    throw 'Could not map PE import data to a file section.'
}
function Read-DesktopPE([string]$File, [switch]$Installer) {
    $length = (Get-Item -LiteralPath $File).Length
    if ($length -lt 1024 -or $length -gt 12000000) { throw 'PE size is outside preview bounds.' }
    $bytes = [IO.File]::ReadAllBytes($File)
    if ((Get-U16 $bytes 0) -ne 0x5a4d) { throw 'Missing MZ header.' }
    $pe = [long](Get-U32 $bytes 0x3c); $opt = $pe+24
    if ((Get-U32 $bytes $pe) -ne 0x4550) { throw 'Missing PE header.' }
    $machine = Get-U16 $bytes ($pe+4); $count = Get-U16 $bytes ($pe+6)
    $headerSize = Get-U16 $bytes ($pe+20); $magic = Get-U16 $bytes $opt
    if ((Get-U16 $bytes ($opt+68)) -ne 2) { throw 'Expected a no-console Windows GUI PE.' }
    $x64 = ($machine -eq 0x8664 -and $magic -eq 0x20b)
    if ($Installer) {
        if (-not ($x64 -or ($machine -eq 0x14c -and $magic -eq 0x10b))) { throw 'Unexpected installer PE architecture.' }
        return
    }
    if (-not $x64 -or $count -lt 1 -or $count -gt 64 -or $headerSize -lt 128) { throw 'Unexpected x64 PE application layout.' }
    $dirs = Get-U32 $bytes ($opt+108)
    if ($dirs -lt 2 -or ($dirs -gt 13 -and ($headerSize -lt 224 -or (Get-U32 $bytes ($opt+216)) -ne 0))) {
        throw 'Missing import records or unreviewed delay-loaded DLLs.'
    }
    $sections = @(for ($n=0; $n -lt $count; $n++) {
        $s=$opt+$headerSize+40*$n
        @{vaddr=[long](Get-U32 $bytes ($s+12)); size=[long](Get-U32 $bytes ($s+16)); raw=[long](Get-U32 $bytes ($s+20))}
    })
    $table = [long](Get-U32 $bytes ($opt+120)); $size = Get-U32 $bytes ($opt+124)
    if ($table -eq 0 -or $size -lt 20) { throw 'Missing normal import table.' }
    $allow = @('advapi32.dll','bcrypt.dll','bcryptprimitives.dll','comctl32.dll','comdlg32.dll','crypt32.dll','dwmapi.dll','gdi32.dll',
        'imm32.dll','kernel32.dll','kernelbase.dll','ntdll.dll','ole32.dll','oleaut32.dll','psapi.dll','rpcrt4.dll','sechost.dll',
        'shell32.dll','shlwapi.dll','user32.dll','userenv.dll','uxtheme.dll','version.dll','winmm.dll','ws2_32.dll')
    $terminated = $false
    $imports = for ($n=0; $n -lt [Math]::Min(96,[Math]::Floor($size/20)); $n++) {
        $entry = Find-Raw $sections ($table+20*$n) 20 $bytes.Length
        $nameRva = Get-U32 $bytes ($entry+12)
        if ($nameRva -eq 0) { $terminated=$true; break }
        $start = Find-Raw $sections $nameRva 1 $bytes.Length
        $end = [Array]::IndexOf($bytes,[byte]0,[int]$start,[int][Math]::Min(128,$bytes.Length-$start))
        if ($end -lt 0) { throw 'Invalid PE DLL name.' }
        $name = [Text.Encoding]::ASCII.GetString($bytes,[int]$start,[int]($end-$start)).ToLowerInvariant()
        if ($name -notin $allow -and $name -notmatch '^api-ms-win-core-[a-z0-9-]+-l[0-9]+-[0-9]+-[0-9]+\.dll$') {
            throw "Unexpected imported DLL: $name. Check runtime-dependency assumptions before publishing."
        }
        $name
    }
    if (-not $terminated -or @($imports).Count -lt 3 -or $imports -notcontains 'kernel32.dll' -or $imports -notcontains 'user32.dll') {
        throw 'Incomplete Windows desktop import proof.'
    }
    return @($imports | Sort-Object -Unique)
}
function Test-Smoke([string]$App,[version]$ReleaseVersion) {
    $imports = @(Read-DesktopPE $App)
    [void](Start-Bounded $App @('--self-test') $work 15)
    [void](Start-Bounded $App @('--gui-smoke') $work 40)
    $languages = @()
    if ($RequireForegroundAcceptance) {
        $languages = if ($ReleaseVersion -ge [version]'0.1.3') {
            @('en-US','ru','es','pt-BR','de','fr','zh-Hans','ja','tr','pl')
        } else { @('en-US','ru') }
        foreach ($language in $languages) {
            [void](Start-Bounded $App @('--gui-smoke','--language',$language) $work 40)
        }
    }
    return [ordered]@{status='passed'; nativeWindow=$true; nativeHud='system-only'; selfTestPassed=$true; dllImports=$imports; explicitLanguageSmokes=$languages}
}

function New-ReviewedCsvSmokeFixture([string]$Source, [string]$Directory) {
    $expected='737055cd9c5384453fc675ebde7530c94bf7342f6726631e9bfdf6b8228dde32'
    $file=Get-Item -LiteralPath $Source
    if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $file.Length -lt 324 -or $file.Length -gt 335) { throw 'Unexpected synthetic CSV fixture type or size.' }
    # Git on Windows can expand LF to CRLF. Normalize only that checkout conversion, then pin exact input bytes.
    $utf8=[Text.UTF8Encoding]::new($false,$true)
    $bytes=$utf8.GetBytes($utf8.GetString([IO.File]::ReadAllBytes($Source)).Replace("`r`n","`n"))
    $sha=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
    if ($bytes.Length -ne 324 -or $sha -ne $expected) { throw 'The reviewed synthetic CSV SHA-256 did not match.' }
    $folder=Join-Path $Directory 'Offline CSV acceptance'
    [void][IO.Directory]::CreateDirectory($folder)
    $path=Join-Path $folder 'Synthetic frame intervals.csv'
    if (Test-Path -LiteralPath $path) { throw 'Refusing to overwrite an existing CSV test input.' }
    [IO.File]::WriteAllBytes($path,$bytes)
    $missing=Join-Path $folder 'Missing fixture negative control.csv'
    return [ordered]@{path=$path; sha256=$expected; bytes=$bytes.Length; missing=$missing}
}
function Invoke-OfflineCsvSmoke([string]$App, $Proof, $Fixture, [string]$Directory, [switch]$CheckMissing) {
    if ($Proof.dllImports -notcontains 'comdlg32.dll') { throw 'Native app is missing its expected Windows CSV picker import.' }
    if ((Read-Sha $Fixture.path) -ne $Fixture.sha256) { throw 'The staged CSV fixture unexpectedly changed.' }
    [void](Start-Bounded $App @('--csv-gui-smoke',$Fixture.path) $Directory 30)
    if ((Read-Sha $Fixture.path) -ne $Fixture.sha256) { throw 'The CSV import modified its read-only fixture.' }
    if ($CheckMissing) {
        if (Test-Path -LiteralPath $Fixture.missing) { throw 'The CSV negative-control path must not exist.' }
        [void](Start-Bounded $App @('--csv-gui-smoke',$Fixture.missing) $Directory 30 @(3))
        if (Test-Path -LiteralPath $Fixture.missing) { throw 'The CSV import unexpectedly created the missing fixture.' }
    }
    return [ordered]@{status='passed'; nativeRecordedDataRoute=$true; missingFileCheck=$(if ($CheckMissing) {'passed'} else {'not-run'})}
}

function Invoke-InstalledCsvEncodingSmoke([string]$App, $Fixture, [string]$Directory) {
    if ((Read-Sha $Fixture.path) -ne $Fixture.sha256) { throw 'The reviewed CSV fixture unexpectedly changed.' }
    $utf8=[Text.UTF8Encoding]::new($false,$true)
    $bigEndian=[Text.UnicodeEncoding]::new($true,$false,$true)
    $inputText=$utf8.GetString([IO.File]::ReadAllBytes($Fixture.path))
    [byte[]]$valid=$bigEndian.GetBytes($inputText)
    [byte[]]$invalid=$valid + [byte]0x20
    if ([regex]::Matches($inputText,',0xABC,').Count -ne 10) { throw 'Unexpected reviewed swap-chain fixture shape.' }
    [byte[]]$zeroAddress=$utf8.GetBytes($inputText.Replace(',0xABC,',',0x0,'))
    $folder=Split-Path -LiteralPath $Fixture.path
    $passes=[ordered]@{}
    foreach ($case in @(
        @{name='bomlessUtf16Be'; bytes=$valid; exitCode=0},
        @{name='truncatedUtf16Be'; bytes=$invalid; exitCode=3},
        @{name='zeroSwapChainOnly'; bytes=$zeroAddress; exitCode=3}
    )) {
        $path=Join-Path $folder ($case.name + '.csv')
        $file=[IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try { $file.Write($case.bytes,0,$case.bytes.Length) } finally { $file.Dispose() }
        $expected=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($case.bytes)).ToLowerInvariant()
        if ((Read-Sha $path) -cne $expected) { throw 'Encoding fixture differs from reviewed bytes.' }
        $rc=Start-Bounded $App @('--csv-gui-smoke',$path) $Directory 30 @($case.exitCode)
        if ($rc -ne $case.exitCode -or (Read-Sha $path) -cne $expected) { throw 'Unexpected CSV encoding smoke outcome.' }
        $passes[$case.name]=[ordered]@{exitCode=$rc; fixtureSha256=$expected}
    }
    if ((Read-Sha $Fixture.path) -ne $Fixture.sha256) { throw 'The CSV import modified its reviewed fixture.' }
    return $passes
}

function Confirm-ReviewedCsvExportSources([string]$Repository) {
    $expected = [ordered]@{
        'src/main.rs'='cf4c951b5ff3160fa22413e78ec8124e354bfc1843506893fbe8444f8d0a6e3f'
        'src/windows_abi.rs'='1cc439a5205a9650fe08f27d052a20c90442768aec494a6cfab19142cc70781f'
        'src/csv_model.rs'='f29e08a89d6ad78da58aa89f55203268cd6e47794a740e235ef92ecdcc86e16f'
        'src/native/csv_file.rs'='11cdd3212ac61c867cd62e4a643276dd457eb9088e9bd17774a1a12554bbb9a3'
        'src/native/csv_ui.rs'='5662282ed2f54a1647263ca39a7a74083a73df42d2ff82be46474582f359ced3'
        'src/native/mod.rs'='2ebae3e6939ea9e285887375a0a3251c2f054482809231bff3f7b1e3dff48e62'
    }
    $utf8=[Text.UTF8Encoding]::new($false,$true)
    foreach ($relative in $expected.Keys) {
        $file = Get-Item -LiteralPath (Join-Path $Repository $relative)
        if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $file.Length -lt 1 -or $file.Length -gt 65536) { throw 'Unexpected CSV export acceptance source type or size.' }
        $bytes=$utf8.GetBytes($utf8.GetString([IO.File]::ReadAllBytes($file.FullName)).Replace("`r`n","`n"))
        $sha=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
        if ($sha -cne $expected[$relative]) { throw "Changed reviewed CSV export source: $relative." }
    }
    return $expected
}

function Invoke-CsvExportSmoke([string]$App,[string]$Directory,[ValidateSet('en-US','ru')][string]$Language,[switch]$CheckUsage) {
    $sandbox=Join-Path $Directory ('Isolated summary smoke '+[Guid]::NewGuid().ToString('N'))
    $profile=Join-Path $sandbox 'LocalAppData'; $temp=Join-Path $sandbox 'Temp'
    [void][IO.Directory]::CreateDirectory($profile); [void][IO.Directory]::CreateDirectory($temp)
    $environment=@{LOCALAPPDATA=$profile; TMP=$temp; TEMP=$temp}
    [void](Start-Bounded $App @('--csv-export-self-test') $sandbox 15 -ChildEnvironment $environment)
    [void](Start-Bounded $App @('--csv-export-gui-smoke','--language',$Language) $sandbox 30 -ChildEnvironment $environment)
    if ($CheckUsage) {
        [void](Start-Bounded $App @('--csv-export-gui-smoke','--unexpected-smoke-argument') $sandbox 15 @(2) -ChildEnvironment $environment)
    }
    if (@(Get-ChildItem -LiteralPath $profile -Force).Count -ne 0 -or @(Get-ChildItem -LiteralPath $temp -Force).Count -ne 0) {
        throw 'CSV export smoke wrote outside its transient fixture or retained fixture files.'
    }
    return [ordered]@{
        status='passed'; language=$Language; nativeSaveButtonTested=$true; formatterSelfTestPassed=$true
        injectedChooserCancelPassed=$true; exactUnicodeOutputAndExistingSentinelPassed=$true
        inputUnchangedAndFixtureRemoved=$true; isolatedLocalAppDataStayedEmpty=$true
        unexpectedArgumentCheck=$(if ($CheckUsage) {'passed'} else {'not-run'})
    }
}

function New-ReviewedSteamSmokeFixture([string]$Source, [string]$Directory) {
    $graph=[ordered]@{
        '.'=@('steamapps')
        'steamapps'=@('appmanifest_989898901.acf','common')
        'steamapps\common'=@('Synthetic Inventory Fixture')
        'steamapps\common\Synthetic Inventory Fixture'=@('README.txt')
    }
    $manifest=[ordered]@{
        'steamapps\appmanifest_989898901.acf'=@{bytes=160; sha256='3c16a1780986d8c5b668ff3b03510c84d91d11ae056fbe23fbe30e7a9e5fd716'}
        'steamapps\common\Synthetic Inventory Fixture\README.txt'=@{bytes=67; sha256='285d84e1cd53e84883653a32ca0382459b6ff7ad48b218ac6aad895fabefa1a0'}
    }
    Assert-SteamSmokeTree $Source $graph $manifest -Checkout
    $root=Join-Path $Directory 'Synthetic Steam acceptance library'
    $empty=Join-Path $Directory 'Empty Steam negative library'
    if ((Test-Path -LiteralPath $root) -or (Test-Path -LiteralPath $empty)) { throw 'Refusing to overwrite an existing Steam smoke fixture.' }
    [void][IO.Directory]::CreateDirectory((Join-Path $empty 'steamapps\common'))
    $utf8=[Text.UTF8Encoding]::new($false,$true)
    foreach ($name in $manifest.Keys) {
        $path=Join-Path $root $name
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $path))
        $data=$utf8.GetBytes($utf8.GetString([IO.File]::ReadAllBytes((Join-Path $Source $name))).Replace("`r`n","`n"))
        [IO.File]::WriteAllBytes($path,$data)
        $flags=[IO.File]::GetAttributes($path)
        [IO.File]::SetAttributes($path,($flags -bor [IO.FileAttributes]::ReadOnly))
    }
    Assert-SteamSmokeTree $root $graph $manifest
    return [ordered]@{root=$root; empty=$empty; graph=$graph; manifest=$manifest}
}
function Assert-SteamSmokeTree([string]$Root, $Graph, $Manifest, [switch]$Checkout) {
    # Inspect only the exact expected directory graph. Do not follow links or read any unexpected file.
    foreach ($relative in $Graph.Keys) {
        $path=if ($relative -eq '.') { $Root } else { Join-Path $Root $relative }
        $item=Get-Item -LiteralPath $path -Force
        if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Unexpected directory type in the Steam smoke fixture.'
        }
        $names=@(Get-ChildItem -LiteralPath $path -Force | ForEach-Object Name)
        if ($names.Count -ne $Graph[$relative].Count -or @($names | Where-Object { $_ -cnotin $Graph[$relative] }).Count -ne 0) {
            throw 'The Steam smoke fixture directory inventory did not match.'
        }
    }
    $utf8=[Text.UTF8Encoding]::new($false,$true)
    foreach ($relative in $Manifest.Keys) {
        $path=Join-Path $Root $relative
        $item=Get-Item -LiteralPath $path -Force
        $pin=$Manifest[$relative]
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $item.Length -lt $pin.bytes -or $item.Length -gt ($pin.bytes+16)) { throw 'Unexpected file type or size in the Steam smoke fixture.' }
        if ($Checkout) {
            # Git may expand LF to CRLF on Windows. The staged resource is always hashed as the exact reviewed LF bytes.
            $bytes=$utf8.GetBytes($utf8.GetString([IO.File]::ReadAllBytes($path)).Replace("`r`n","`n"))
            $sha=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
            $length=$bytes.Length
        } else {
            if (-not ($item.Attributes -band [IO.FileAttributes]::ReadOnly)) { throw 'The staged Steam smoke fixture is no longer read-only.' }
            $sha=Read-Sha $path; $length=$item.Length
        }
        if ($length -ne $pin.bytes -or $sha -ne $pin.sha256) { throw 'Steam smoke fixture SHA-256 did not match the reviewed manifest.' }
    }
}
function Invoke-SteamInventorySmoke([string]$App, $Proof, $Fixture, [string]$Directory, [switch]$CheckEmpty) {
    foreach ($name in @('shell32.dll','advapi32.dll','ole32.dll')) {
        if ($Proof.dllImports -notcontains $name) { throw "Expected Windows import missing for Steam inventory: $name" }
    }
    Assert-SteamSmokeTree $Fixture.root $Fixture.graph $Fixture.manifest
    [void](Start-Bounded $App @('--steam-gui-smoke',$Fixture.root) $Directory 25)
    Assert-SteamSmokeTree $Fixture.root $Fixture.graph $Fixture.manifest
    if ($CheckEmpty) {
        $emptyGraph=[ordered]@{'.'=@('steamapps'); steamapps=@('common'); 'steamapps\common'=@()}
        Assert-SteamSmokeTree $Fixture.empty $emptyGraph @{}
        [void](Start-Bounded $App @('--steam-gui-smoke',$Fixture.empty) $Directory 25 @(3))
        Assert-SteamSmokeTree $Fixture.empty $emptyGraph @{}
    }
    return [ordered]@{status='passed'; nativeInventoryRoute=$true; emptyLibraryCheck=$(if ($CheckEmpty) {'passed'} else {'not-run'})}
}

function Confirm-ReviewedPresetSmokeSource([string]$Source) {
    $expected='59d28497708b32273b572fcdd79e1c247b15a4ee4449f0c30ff0c218ab1d44a0'
    $item=Get-Item -LiteralPath $Source
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $item.Length -lt 12916 -or $item.Length -gt 13201) { throw 'Unexpected fixture-bearing preset source type or size.' }
    # Windows checkout may expand LF to CRLF. Pin the canonical exact source bytes containing the in-memory fixture.
    $utf8=[Text.UTF8Encoding]::new($false,$true)
    $bytes=$utf8.GetBytes($utf8.GetString([IO.File]::ReadAllBytes($Source)).Replace("`r`n","`n"))
    $sha=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
    if ($bytes.Length -ne 12916 -or $sha -ne $expected) { throw 'The preset renderer source or fixed synthetic fixture changed.' }
    return $sha
}
function Invoke-PresetPreviewSmoke([string]$App,[string]$Directory,[ValidateSet('en-US','ru')][string]$Language,[switch]$CheckUsage) {
    $profile=Join-Path $Directory ('Fresh preset smoke LocalAppData '+[Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($profile)
    $saved=$env:LOCALAPPDATA
    try {
        $env:LOCALAPPDATA=$profile
        # No path or user configuration is passed to the preset view. The built-in fixture is fixed in memory.
        [void](Start-Bounded $App @('--preset-gui-smoke','--language',$Language) $Directory 20)
        if ($CheckUsage) {
            [void](Start-Bounded $App @('--preset-gui-smoke','--unexpected-smoke-argument') $Directory 20 @(2))
        }
        if (@(Get-ChildItem -LiteralPath $profile -Force).Count -ne 0) { throw 'The synthetic preset smoke wrote to its isolated profile.' }
    } finally { $env:LOCALAPPDATA=$saved }
    return [ordered]@{
        status='passed'; language=$Language; nativeSyntheticRowsPainted=5; firstBefore='+003'; firstAfter='1'
        readOnlyFieldsVerified=$true; isolatedLocalAppDataStayedEmpty=$true
        unexpectedArgumentCheck=$(if ($CheckUsage) {'passed'} else {'not-run'})
    }
}

function Confirm-ReviewedPreferenceTestSource([string]$Source) {
    $expected='e2ba07e1de507207491e0a320813cfa7fe6a49d95ae85cd0f24fe76a6ed2f7ef'
    $item=Get-Item -LiteralPath $Source
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $item.Length -lt 15134 -or $item.Length -gt 15444) { throw 'Unexpected preference test source type or size.' }
    $utf8=[Text.UTF8Encoding]::new($false,$true)
    $bytes=$utf8.GetBytes($utf8.GetString([IO.File]::ReadAllBytes($Source)).Replace("`r`n","`n"))
    $sha=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
    if ($bytes.Length -ne 15134 -or $sha -ne $expected) { throw 'The reviewed native preference fixture changed.' }
    return $sha
}
function Assert-PreferenceTestProof([string]$Stdout,[string]$TestName) {
    $text=$Stdout.Replace("`r`n","`n")
    $parent=[regex]::Escape($TestName)
    $child=[regex]::Escape('native::preferences::tests::preference_child')
    $summary='test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+(\.[0-9]+)?s'
    $start=[regex]::Matches($text,('(?m)^test '+$parent+' \.\.\.[ \t]*(ok)?[ \t]*$'))
    if ($start.Count -ne 1 -or [regex]::Matches($text,'(?m)^running 1 test[ \t]*$').Count -ne 4 -or
        [regex]::Matches($text,('(?m)^test '+$child+' \.\.\. ok[ \t]*$')).Count -ne 3 -or
        [regex]::Matches($text,('(?m)^'+$summary+'[ \t]*$')).Count -ne 4 -or
        $text -cnotmatch ('(?m)^'+$summary+'[ \t]*\s*\z') -or
        (-not $start[0].Groups[1].Success -and [regex]::Matches($text,'(?m)^ok[ \t]*$').Count -ne 1)) {
        throw 'Missing the native preference PASS for one parent and three isolated child runs.'
    }
}
function Invoke-PreferenceRestartAcceptance([string]$Rustup,[string]$Pin,[string]$Target,[string]$Repository,[string]$Work) {
    $testName='native::preferences::tests::restart_keeps_language'
    $profile=Join-Path $Work ('Isolated preference test LocalAppData '+[Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($profile)
    $saved=$env:LOCALAPPDATA
    try {
        # The Rust test constructs its own temp profile. Shield the normal Windows profiles independently.
        $env:LOCALAPPDATA=$profile
        $stdout=Start-Bounded $Rustup @('run',$Pin,'cargo','test','--target',$Target,'--locked','--offline','--jobs','2',
            '--bin','FramePreset',$testName,'--','--exact','--ignored','--nocapture','--test-threads=1') $Repository 120 -CaptureStdout
        Assert-PreferenceTestProof $stdout $testName
        if (@(Get-ChildItem -LiteralPath $profile -Force).Count -ne 0) { throw 'The native test touched its substitute normal profile.' }
    } finally { $env:LOCALAPPDATA=$saved }
    return [ordered]@{
        status='passed'; test=$testName; isolatedChildProcesses=3; nativePickerAndRestartVerified=$true
        corruptFallbackAndFutureVersionPreserved=$true; substituteLocalAppDataStayedEmpty=$true
        shippedExecutableRestartTested=$false; realUserProfilesTested=$false
    }
}

$target = 'x86_64-pc-windows-msvc'; $pin = '1.85.1-' + $target
$rustup = (Get-Command rustup.exe -CommandType Application).Source
$pwsh = (Get-Process -Id $PID).Path
$work = Join-Path $env:RUNNER_TEMP ('FramePreset Rust build ' + [Guid]::NewGuid().ToString('N'))
$staging = Join-Path $work 'FramePreset Rust Preview'; $deliverables = Join-Path $work 'deliverables'
$install = Join-Path $work 'Installed FramePreset Rust Preview'; $profile = Join-Path $work 'Isolated LocalAppData'
$innoHome = Join-Path $work 'Inno compiler'; $innoPackage = Join-Path $work 'innosetup-6.7.4.exe'
foreach ($path in @($staging,$deliverables,$profile)) { [void][IO.Directory]::CreateDirectory($path) }
$appId = '{1EEF16F5-A058-4A81-8315-7B7B31E57010}_is1'
$registry = @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall','HKCU:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall') |
    ForEach-Object { Join-Path $_ $appId }
function Test-Registered { return @($registry | Where-Object { Test-Path -LiteralPath $_ }).Count -gt 0 }
if (Test-Registered) { throw 'Preview is already installed on this runner.' }
$envNames = @('PATH','LOCALAPPDATA','RUSTUP_HOME','CARGO_HOME','CARGO_TARGET_DIR','CARGO_NET_OFFLINE','RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS',
    'RUSTUP_DIST_SERVER','RUSTUP_UPDATE_ROOT')
$original = @{}; foreach ($key in $envNames) { $original[$key] = [Environment]::GetEnvironmentVariable($key) }
$uninstalled = $false
Push-Location -LiteralPath $repo
try {
    $env:RUSTUP_HOME = Join-Path $work 'rustup'; $env:CARGO_HOME = Join-Path $work 'cargo'
    $env:CARGO_TARGET_DIR = Join-Path $work 'cargo output'
    $env:RUSTUP_DIST_SERVER = 'https://static.rust-lang.org'; $env:RUSTUP_UPDATE_ROOT = 'https://static.rust-lang.org/rustup'
    $env:RUSTFLAGS = '-C target-feature=+crt-static -Dclashing_extern_declarations'
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    Invoke-Checked $rustup @('toolchain','install',$pin,'--profile','minimal','--no-self-update')
    $ver = (Invoke-Checked $rustup @('run',$pin,'rustc','--version','--verbose')) -join "`n"
    if ($ver -notmatch '(?m)^release: 1\.85\.1$' -or $ver -notmatch '(?m)^host: x86_64-pc-windows-msvc$') { throw 'Rust pin was not satisfied.' }
    $lock = Join-Path $repo 'Cargo.lock'; $lockHash = Read-Sha $lock
    $metadata = (Invoke-Checked $rustup @('run',$pin,'cargo','metadata','--format-version','1','--no-deps','--frozen')) | ConvertFrom-Json
    if (@($metadata.packages).Count -ne 1 -or $metadata.packages[0].name -ne 'framepreset-rust' -or
        @($metadata.packages[0].dependencies).Count -ne 0 -or
        @($metadata.packages[0].targets | Where-Object { $_.name -eq 'FramePreset' -and $_.kind -contains 'bin' }).Count -ne 1) {
        throw 'The reviewed crate must be single and dependency-free.'
    }
    $version = $metadata.packages[0].version
    if ($version -notmatch '^\d{1,2}\.\d{1,2}\.\d{1,3}$') { throw 'Expected a three-part numeric version.' }
    $csvFixture=$null
    $csvProof=[ordered]@{status='not-applicable'; liveCaptureTested=$false; modalPickerTested=$false}
    if ([version]$version -ge [version]'0.1.2') {
        $csvFixture=New-ReviewedCsvSmokeFixture (Join-Path $repo 'examples\synthetic-frames.csv') $work
    }
    $csvExportSources=$null
    $csvExportProof=[ordered]@{status='not-applicable'; modalSaveDialogTested=$false}
    if ([version]$version -ge [version]'0.1.7') { $csvExportSources=Confirm-ReviewedCsvExportSources $repo }
    $steamFixture=$null
    $steamProof=[ordered]@{status='not-applicable'; registryDiscoveryTested=$false; realSteamFilesTested=$false; pickerModalTested=$false}
    if ([version]$version -ge [version]'0.1.4') {
        $steamFixture=New-ReviewedSteamSmokeFixture (Join-Path $repo 'examples\steam-fixture') $work
    }
    $presetSourceSha=$null
    $presetProof=[ordered]@{status='not-applicable'; realGameConfigsTested=$false; configWritesTested=$false}
    if ([version]$version -ge [version]'0.1.5') {
        $presetSourceSha=Confirm-ReviewedPresetSmokeSource (Join-Path $repo 'src\native\preset_ui.rs')
    }
    Invoke-Checked $rustup @('run',$pin,'cargo','fetch','--locked','--target',$target)
    $env:CARGO_NET_OFFLINE = 'true'
    Invoke-Checked $rustup @('run',$pin,'cargo','test','--target',$target,'--locked','--offline','--jobs','2')
    $preferenceProof=[ordered]@{status='not-applicable'; realUserProfilesTested=$false}
    if ([version]$version -ge [version]'0.1.6') {
        $prefsSourceSha=Confirm-ReviewedPreferenceTestSource (Join-Path $repo 'src\native\preferences.rs')
        $preferenceProof=Invoke-PreferenceRestartAcceptance $rustup $pin $target $repo $work
        $preferenceProof.testSourceSha256=$prefsSourceSha
    }
    Invoke-Checked $rustup @('run',$pin,'cargo','build','--release','--target',$target,'--locked','--offline','--jobs','2')
    if ((Read-Sha $lock) -ne $lockHash) { throw 'Cargo.lock unexpectedly changed.' }
    $app = Join-Path $staging 'FramePreset.exe'
    Copy-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR "$target\release\FramePreset.exe") -Destination $app
    $exeSize = (Get-Item -LiteralPath $app).Length; $exeHash = Read-Sha $app
    if ($exeSize -gt 5000000) { throw 'Standalone application exceeds the preview size cap.' }
    Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination (Join-Path $staging 'LICENSE.txt')
    $notices = Join-Path $staging 'Third-party notices'; [void][IO.Directory]::CreateDirectory($notices)
    $noticePins = [ordered]@{
        'Inno-Setup-6.7.4-license.txt'='2e5346868c2a18434489824e11d65c3031620f792fefc415d05f19cd441abf5c'
        'Rust-1.85.1-LICENSE-MIT.txt'='23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3'
        'Rust-1.85.1-LICENSE-APACHE.txt'='62c7a1e35f56406896d7aa7ca52d0cc0d272ac022b5d2796e7d6905db8a3636a'
        'Rust-1.85.1-COPYRIGHT.txt'='252b04f034f7383e09401dc700c8b933e3e38818eaa8b2f09dd247542be92292'
    }
    foreach ($name in $noticePins.Keys) {
        $file = Join-Path (Join-Path $PSScriptRoot 'notices') $name
        if ((Read-Sha $file) -ne $noticePins[$name]) { throw "Changed notice: $name" }
        Copy-Item -LiteralPath $file -Destination $notices
    }
    $payload = @('FramePreset.exe','LICENSE.txt') + @($noticePins.Keys | ForEach-Object { "Third-party notices\$_" })
    function Test-Payload([string]$Root) {
        foreach ($name in $payload) {
            if ((Read-Sha (Join-Path $Root $name)) -ne (Read-Sha (Join-Path $staging $name))) { throw "Changed payload: $name" }
        }
        $binaries = @(Get-ChildItem -LiteralPath $Root -File -Recurse |
            Where-Object { $_.Extension -in @('.dll','.pyd','.exe') -and $_.Name -notmatch '^unins[0-9]{3}\.exe$' })
        if ($binaries.Count -ne 1 -or $binaries[0].FullName -ne (Join-Path $Root 'FramePreset.exe')) { throw 'Only one app executable and no separate runtime are allowed.' }
    }
    $curl = Join-Path $env:SystemRoot 'System32\curl.exe'
    $innoUrl = 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/innosetup-6.7.4.exe'
    Invoke-Checked $curl @('--proto','=https','--proto-redir','=https','--location','--max-redirs','5','--silent','--show-error',
        '--fail','--connect-timeout','10','--max-time','90','--max-filesize','12000000','--output',$innoPackage,$innoUrl)
    if ((Read-Sha $innoPackage) -ne 'a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c') { throw 'Inno Setup hash does not match the official release.' }
    [void](Start-Bounded $innoPackage @('/CURRENTUSER','/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-','/NOICONS',"/DIR=$innoHome") $work 90)
    [void](Start-Bounded (Join-Path $innoHome 'ISCC.exe') @('/Qp',"/DAppBuildVersion=$version","/DAppPayload=$staging",
        "/DInstallerOutput=$deliverables",(Join-Path $PSScriptRoot 'FramePresetRustPreview.iss')) $work 120)
    $stem = "FramePreset-$version-RustPreview-Windows-x64"
    $setup = Join-Path $deliverables "$stem-Setup.exe"; Read-DesktopPE $setup -Installer
    $portable = Join-Path $deliverables "$stem-Portable.zip"
    Compress-Archive -LiteralPath $staging -DestinationPath $portable -CompressionLevel Optimal
    $extract = Join-Path $work 'Portable checkout'; Expand-Archive -LiteralPath $portable -DestinationPath $extract
    $portableRoot = Join-Path $extract ([IO.Path]::GetFileName($staging)); Test-Payload $portableRoot
    $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"; $env:LOCALAPPDATA = $profile
    $canaries = [ordered]@{}
    foreach ($folder in @('FramePreset','FramePreset Rust Preview')) {
        $file = Join-Path $profile (Join-Path $folder 'config-history\retain-on-uninstall.txt')
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $file))
        Set-Content -LiteralPath $file -Value "Keep $folder data" -Encoding utf8 -NoNewline
        $canaries[$file] = Read-Sha $file
    }
    $portableApp = Join-Path $portableRoot 'FramePreset.exe'; $portableProof = Test-Smoke $portableApp ([version]$version)
    $focus = [ordered]@{status='not-requested'; reason='The selected crate version has no reviewed foreground test hook.'}
    if ($RequireForegroundAcceptance) {
        $focusFile = Join-Path $work 'foreground-acceptance.json'
        $rc = Start-Bounded $pwsh @('-NoLogo','-NoProfile','-NonInteractive','-File',(Join-Path $PSScriptRoot 'foreground-acceptance.ps1'),
            '-App',$portableApp,'-Report',$focusFile) $work 60 @(0,77)
        $focus = Get-Content -LiteralPath $focusFile -Raw | ConvertFrom-Json
        if ($rc -eq 77) {
            if ($focus.status -ne 'skipped' -or -not $focus.reason) { throw 'Invalid foreground acceptance skip receipt.' }
            Write-Warning $focus.reason
        } elseif ($focus.status -ne 'passed' -or -not $focus.productionHudVerifiedByAppExit -or
            @($focus.observedSyntheticPids | Select-Object -Unique).Count -ne 2) { throw 'Incomplete two-window foreground proof.' }
    }
    $programs = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs)
    if (-not $programs) { throw 'The current-user Programs folder is unavailable.' }
    $shortcut = Join-Path $programs 'FramePreset Rust Preview.lnk'
    if (Test-Path -LiteralPath $shortcut) { throw 'A preview shortcut is already present.' }
    [void](Start-Bounded $setup @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-',"/DIR=$install","/LOG=$(Join-Path $work 'install.log')") $work 90)
    Test-Payload $install
    $installedApp = Join-Path $install 'FramePreset.exe'; $installedProof = Test-Smoke $installedApp ([version]$version)
    if ($null -ne $csvFixture) {
        $csvProof=[ordered]@{
            status='passed'; fixture='examples/synthetic-frames.csv'; fixtureBytes=$csvFixture.bytes; fixtureSha256=$csvFixture.sha256
            portable=Invoke-OfflineCsvSmoke $portableApp $portableProof $csvFixture $work -CheckMissing
            installed=Invoke-OfflineCsvSmoke $installedApp $installedProof $csvFixture $work
            liveCaptureTested=$false; modalPickerTested=$false
        }
    }
    if ($null -ne $csvFixture -and [version]$version -ge [version]'0.1.7') {
        $csvProof['installedEncodingControls']=Invoke-InstalledCsvEncodingSmoke $installedApp $csvFixture $work
    }
    if ($null -ne $csvExportSources) {
        $csvExportProof=[ordered]@{
            status='passed'; fixture='embedded synthetic recording'; fixtureSha256=$csvFixture.sha256
            reviewedSourceSha256=$csvExportSources; chooser='injected synthetic results'; modalSaveDialogTested=$false
            portable=Invoke-CsvExportSmoke $portableApp $work 'en-US' -CheckUsage
            installed=Invoke-CsvExportSmoke $installedApp $work 'ru'
        }
    }
    if ($null -ne $steamFixture) {
        $steamProof=[ordered]@{
            status='passed'; fixture='examples/steam-fixture'; fixtureManifest=$steamFixture.manifest; syntheticAppId=989898901
            portable=Invoke-SteamInventorySmoke $portableApp $portableProof $steamFixture $work -CheckEmpty
            installed=Invoke-SteamInventorySmoke $installedApp $installedProof $steamFixture $work
            registryDiscoveryTested=$false; realSteamFilesTested=$false; pickerModalTested=$false; gameLaunchTested=$false
        }
    }
    if ($null -ne $presetSourceSha) {
        $presetProof=[ordered]@{
            status='passed'; fixture='built-in, synthetic, no input path'; fixtureSource='src/native/preset_ui.rs'; fixtureSourceSha256=$presetSourceSha
            portable=Invoke-PresetPreviewSmoke $portableApp $work 'en-US' -CheckUsage
            installed=Invoke-PresetPreviewSmoke $installedApp $work 'ru'
            realGameConfigsTested=$false; configWritesTested=$false; liveCaptureTested=$false
        }
    }
    if (-not (Test-Path -LiteralPath $shortcut -PathType Leaf) -or -not (Test-Registered)) { throw 'Missing current-user shortcut or uninstall registration.' }
    $shell = New-Object -ComObject WScript.Shell
    if ($shell.CreateShortcut($shortcut).TargetPath -ne $installedApp) { throw 'The installed shortcut has an unexpected target.' }
    $remove = @(Get-ChildItem -LiteralPath $install -File -Filter 'unins*.exe')
    if ($remove.Count -ne 1) { throw 'Expected a single Inno uninstaller.' }
    [void](Start-Bounded $remove[0].FullName @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/LOG=$(Join-Path $work 'uninstall.log')") $work 60)
    $uninstalled = $true
    if ((Test-Path -LiteralPath $installedApp) -or (Test-Path -LiteralPath $shortcut) -or (Test-Registered)) { throw 'Uninstall left the app, shortcut, or registration behind.' }
    foreach ($file in $canaries.Keys) { if ((Read-Sha $file) -ne $canaries[$file]) { throw 'Uninstall modified protected data.' } }
    foreach ($file in @($setup,$portable)) { if ((Get-Item -LiteralPath $file).Length -gt 12000000) { throw 'Preview artifact exceeds the per-file size cap.' } }
    $receipt = [ordered]@{
        program='FramePreset Rust Preview'; version=$version; platform='Windows x64'; nativeHost=[Environment]::OSVersion.VersionString
        sourceCommit=[string]$env:GITHUB_SHA; runnerImage=[string]$env:ImageVersion; signed=$false; rustToolchain=$pin
        cargoLockSha256=$lockHash; cargoDependencyCount=0; offlineLockedWindowsTests='passed'; staticCrtRequested=$true
        appExeSha256=$exeHash; appExeBytes=$exeSize; thirdPartyExecutablePresentMonIncluded=$false; installer='Inno Setup 6.7.4'
        portable=$portableProof; installed=$installedProof; perUserRegistrationAndShortcut=$true
        uninstallRemovedApplication=$true; baselineAndPreviewAppDataCanariesPreserved=$true
        nativeForegroundTargetSwitching=$focus; liveCaptureTested=$false; realGameFilesTested=$false
        offlineCsvAcceptance=$csvProof
        offlineCsvExportAcceptance=$csvExportProof
        syntheticSteamInventoryAcceptance=$steamProof
        syntheticPresetPreviewAcceptance=$presetProof
        nativePreferenceRestartAcceptance=$preferenceProof
        baselinePerformanceComparison='not-run-by-this-build'; noClaimOfFeatureParity=$true
    }
    $receiptPath = Join-Path $deliverables 'build-receipt.json'; $sums = Join-Path $deliverables 'SHA256SUMS.txt'
    $receipt | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $receiptPath -Encoding utf8
    $lines = foreach ($file in @($setup,$portable,$receiptPath)) { "$(Read-Sha $file)  $([IO.Path]::GetFileName($file))" }
    $lines | Set-Content -LiteralPath $sums -Encoding ascii
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $output))
    [void](New-Item -Path $output -ItemType Directory -ErrorAction Stop)
    Copy-Item -LiteralPath @($setup,$portable,$receiptPath,$sums) -Destination $output
    $lines
} finally {
    foreach ($key in $envNames) { [Environment]::SetEnvironmentVariable($key, $original[$key]) }
    Pop-Location
    foreach ($dir in @($install,$innoHome)) {
        if (($dir -eq $install -and $uninstalled) -or -not (Test-Path -LiteralPath $dir -PathType Container)) { continue }
        $left = @(Get-ChildItem -LiteralPath $dir -File -Filter 'unins*.exe')
        try {
            if ($left.Count -eq 1) { [void](Start-Bounded $left[0].FullName @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART') $work 30) }
        } catch { Write-Warning 'Cleanup failed on the disposable runner.' }
    }
}
