[CmdletBinding()]
param([string]$OutputDirectory = (Join-Path $PWD 'dist\windows-x64'))

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'Build on an x64 Windows host with PowerShell 7 or later.'
}
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$appUninstallId = '{ACE78D58-7184-4B6D-B71B-B731D376FD99}_is1'
foreach ($location in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
        'HKCU:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')) {
    if (Test-Path -LiteralPath (Join-Path $location $appUninstallId)) {
        throw 'FramePreset is already installed on this build account. Use a disposable build host.'
    }
}
$output = [System.IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $output) { throw 'Choose a new output directory; an earlier build will not be overwritten.' }

function Invoke-Native([string]$File, [string[]]$Arguments) {
    & $File @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$([IO.Path]::GetFileName($File)) exited $LASTEXITCODE" }
}
function Start-Bounded([string]$File, [string[]]$Arguments, [string]$Directory, [int]$Seconds,
    [int[]]$AllowedExitCodes = @(0), [switch]$PassExitCode) {
    $psi = [Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $File
    $psi.WorkingDirectory = $Directory
    $psi.UseShellExecute = $false
    foreach ($arg in $Arguments) { [void]$psi.ArgumentList.Add($arg) }
    $process = [Diagnostics.Process]::Start($psi)
    try {
        if (-not $process.WaitForExit($Seconds * 1000)) {
            try { $process.Kill($true) } catch { }
            throw "$([IO.Path]::GetFileName($File)) did not finish in $Seconds seconds."
        }
        if ($process.ExitCode -notin $AllowedExitCodes) { throw "$([IO.Path]::GetFileName($File)) exited $($process.ExitCode)." }
        if ($PassExitCode) { return $process.ExitCode }
    } finally { $process.Dispose() }
}
function Invoke-NativeHudAcceptance([string]$Python, [string]$SourceRoot, [string]$Report, [string]$Directory) {
    $script = Join-Path $PSScriptRoot 'hud_acceptance.py'
    if (-not (Test-Path -LiteralPath $script -PathType Leaf)) { throw 'Required native HUD acceptance harness is missing.' }
    try {
        $exitCode = Start-Bounded -File $Python -Arguments @('-E','-s','-B',$script,'--source',$SourceRoot,'--report',$Report) `
            -Directory $Directory -Seconds 120 -AllowedExitCodes @(0,77) -PassExitCode
    } catch {
        if (Test-Path -LiteralPath $Report -PathType Leaf) {
            $diagnostic = (Get-Content -LiteralPath $Report -Raw).Replace($SourceRoot,'<source>').Replace($Directory,'<build>')
            Write-Host $diagnostic.Substring(0,[Math]::Min(4000,$diagnostic.Length))
        }
        throw
    }
    $data = Get-Content -LiteralPath $Report -Raw | ConvertFrom-Json
    if ($exitCode -eq 77) {
        if ($data.status -ne 'skipped' -or -not $data.reason) { throw 'Native HUD acceptance skip had no valid reason.' }
        Write-Warning ("Native foreground acceptance skipped: " + $data.reason)
    } elseif ($data.status -ne 'passed' -or -not $data.stopped_cleanly -or -not $data.started_without_game_or_provider -or
        $data.presentmon_launched -or @($data.observed_synthetic_pids | Select-Object -Unique).Count -ne 2) {
        throw 'Native HUD acceptance did not record two distinct real foreground targets and a clean stop.'
    }
    return $data
}
function Get-VerifiedDownload([string]$Url, [string]$Path, [string]$Sha, [long]$Maximum, [long]$ExpectedLength = 0) {
    # GitHub's HTTPS release download redirects to its asset service.
    $curl = Join-Path $env:SystemRoot 'System32\curl.exe'
    Invoke-Native $curl @('--proto','=https','--proto-redir','=https','--location','--max-redirs','5',
        '--silent','--show-error','--fail','--connect-timeout','10','--max-time','90',
        '--max-filesize',([string]$Maximum),'--output',$Path,$Url)
    $length = (Get-Item -LiteralPath $Path).Length
    if ($length -lt 1 -or $length -gt $Maximum -or ($ExpectedLength -and $length -ne $ExpectedLength)) {
        throw 'Download length does not match the release pin.'
    }
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $Sha) {
        throw 'Download SHA-256 does not match the release pin.'
    }
}
function Read-PE([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.BaseStream.Length -lt 256 -or $reader.ReadUInt16() -ne 0x5a4d) { throw 'Missing MZ header.' }
        $reader.BaseStream.Position = 0x3c
        $pe = $reader.ReadUInt32()
        if ($pe -gt $reader.BaseStream.Length - 96) { throw 'Invalid PE offset.' }
        $reader.BaseStream.Position = $pe
        if ($reader.ReadUInt32() -ne 0x4550) { throw 'Missing PE header.' }
        $machine = $reader.ReadUInt16()
        $reader.BaseStream.Position = $pe+24
        $magic = $reader.ReadUInt16()
        $reader.BaseStream.Position = $pe+24+68
        return @{machine=$machine; magic=$magic; subsystem=$reader.ReadUInt16()}
    } finally { $reader.Dispose() }
}
function Test-DesktopPE([string]$Path, [switch]$Setup) {
    $p = Read-PE $Path
    if ($p.subsystem -ne 2) { throw 'Expected a Windows GUI PE.' }
    if ($Setup) {
        if (-not (($p.machine -eq 0x8664 -and $p.magic -eq 0x20b) -or ($p.machine -eq 0x14c -and $p.magic -eq 0x10b))) {
            throw 'Unexpected Setup PE architecture.'
        }
    } elseif ($p.machine -ne 0x8664 -or $p.magic -ne 0x20b) { throw 'Expected an x64 GUI application.' }
}
function Invoke-GuiSmoke([string]$Program, [string]$Report, [string]$ExpectedVersion, [int]$ExpectedLocales) {
    Test-DesktopPE $Program
    try {
        Start-Bounded $Program @('--native-smoke',$Report) $work 30
    } catch {
        if (Test-Path -LiteralPath $Report -PathType Leaf) {
            $diagnostic = (Get-Content -LiteralPath $Report -Raw).Replace($repo,'<source>').Replace($work,'<build>')
            Write-Output $diagnostic.Substring(0,[Math]::Min(4000,$diagnostic.Length))
        }
        throw
    }
    $data = Get-Content -LiteralPath $Report -Raw | ConvertFrom-Json
    if ($data.program -ne 'FramePreset' -or $data.version -ne $ExpectedVersion -or $data.platform -ne 'win32' -or
        $data.status -ne 'passed' -or -not $data.frozen -or -not $data.native_window -or
        -not $data.sample_preview_unchanged -or @($data.pages).Count -ne 7) { throw 'Frozen GUI smoke did not qualify.' }
    if ($ExpectedLocales -gt 0) {
        if (@($data.bundled_locale_files).Count -ne $ExpectedLocales) { throw 'Frozen locale data is incomplete.' }
        # The application tests the real native Tcl/Tk pages in every shipped language.
        Start-Bounded $Program @('--gui-smoke') $work 60
    }
    return $data
}

$base = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$work = Join-Path $base ('FramePreset build ' + [Guid]::NewGuid().ToString('N'))
[void](New-Item -Path $work -ItemType Directory -ErrorAction Stop)
$runtimeZip = Join-Path $work 'python-3.15.3-amd64.zip'
$innoInstaller = Join-Path $work 'innosetup-6.7.4.exe'
$runtime = Join-Path $work 'CPython'
$inno = Join-Path $work 'Inno'
$venv = Join-Path $work 'build-python'
$stage = Join-Path $work 'staging'
$artifact = Join-Path $work 'deliverables'
$install = Join-Path $work 'Installed FramePreset'
$fakeProfile = Join-Path $work 'Isolated LocalAppData'
$envLocalBefore = $env:LOCALAPPDATA
$envPathBefore = $env:PATH
Push-Location -LiteralPath $repo
try {
    Get-VerifiedDownload 'https://www.python.org/ftp/python/3.15.3/python-3.15.3-amd64.zip' $runtimeZip 'dbc2e800084e725942726e67cc8d9e65574b3c8287f3f09bb89429a8ac284307' 36000000 35843172
    Get-VerifiedDownload 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/innosetup-6.7.4.exe' $innoInstaller 'a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c' 12000000
    Expand-Archive -LiteralPath $runtimeZip -DestinationPath $runtime
    $python = Join-Path $runtime 'python.exe'
    Invoke-Native $python @('-I','-c','import sys, struct, tkinter; assert sys.platform == "win32" and sys.version_info[:3] == (3,15,3) and struct.calcsize("P") == 8; r=tkinter.Tk();r.withdraw();r.update();r.destroy()')
    Invoke-Native $python @('-I','-m','venv',$venv)
    $buildPython = Join-Path $venv 'Scripts\python.exe'
    Invoke-Native $buildPython @('-I','-m','pip','--isolated','--disable-pip-version-check','install','--timeout','20','--retries','1','--no-cache-dir','--require-hashes','--only-binary=:all:','--index-url','https://pypi.org/simple','-r',(Join-Path $PSScriptRoot 'requirements-win-build.txt'))
    Invoke-Native $buildPython @('-I','-m','pip','--isolated','check')
    Invoke-Native $buildPython @('-B','-m','unittest','discover','-s','tests','-q')
    $nativeOverlay = Invoke-NativeHudAcceptance $buildPython $repo (Join-Path $work 'native-hud-acceptance.json') $work
    $version = [string](& $buildPython -B -c "from aethertune import __version__;print(__version__)")
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '^\d{1,2}\.\d{1,2}\.\d{1,3}$') { throw 'Expected a three-part numeric FramePreset version.' }

    $make = @('-I','-m','PyInstaller','--name','FramePreset','--onedir','--windowed','--noupx','--clean','--noconfirm',
        '--paths',$repo,'--distpath',$stage,'--workpath',(Join-Path $work 'pyi-work'),'--specpath',(Join-Path $work 'spec'),
        '--exclude-module','pip','--exclude-module','setuptools','--exclude-module','ensurepip')
    $sourceLocales = Join-Path $repo 'aethertune\locales'
    $localeCount = 0
    if (Test-Path -LiteralPath $sourceLocales -PathType Container) {
        $localeCount = @(Get-ChildItem -LiteralPath $sourceLocales -File -Filter '*.json').Count
        if ($localeCount -eq 0 -or $localeCount -gt 40) { throw 'Invalid source locale roster.' }
        $make += @('--add-data', "${sourceLocales}:aethertune/locales")
    }
    $icon = Join-Path $repo 'assets\framepreset.ico'
    if (Test-Path -LiteralPath $icon -PathType Leaf) {
        $make += @('--icon',$icon,'--add-data',"${icon}:assets")
    }
    $make += (Join-Path $PSScriptRoot 'desktop_entry.py')
    Invoke-Native $buildPython $make
    $bundle = Join-Path $stage 'FramePreset'
    $app = Join-Path $bundle 'FramePreset.exe'
    $internal = Join-Path $bundle '_internal'
    if (-not (Test-Path -LiteralPath $internal -PathType Container)) { throw 'Expected PyInstaller one-folder layout.' }
    $dllNames = @(Get-ChildItem -LiteralPath $internal -File -Recurse | ForEach-Object Name)
    if (-not ($dllNames -contains 'python315.dll') -or -not ($dllNames -match '^_tkinter(?:\..*)?\.pyd$') -or
        -not ($dllNames -match '^tcl90t?\.dll$') -or -not ($dllNames -match '^(tcl9)?tk90t?\.dll$')) { throw 'Frozen Python or Tcl/Tk is incomplete.' }
    $sourceLicense = Join-Path $repo 'LICENSE'
    Copy-Item -LiteralPath $sourceLicense -Destination (Join-Path $bundle 'LICENSE.txt')
    $notices = Join-Path $bundle 'Third-party notices'
    [void](New-Item -Path $notices -ItemType Directory)
    Copy-Item -LiteralPath (Join-Path $runtime 'LICENSE.txt') -Destination (Join-Path $notices 'CPython-3.15.3-LICENSE.txt')
    foreach ($name in @('Tcl-9.0.5-license.txt','Tk-9.0.5-license.txt','PyInstaller-6.22.3-COPYING.txt','Inno-Setup-6.7.4-license.txt')) {
        Copy-Item -LiteralPath (Join-Path (Join-Path $PSScriptRoot 'notices') $name) -Destination (Join-Path $notices $name)
    }
    $tree = @(Get-ChildItem -LiteralPath $bundle -File -Recurse)
    $treeLength = ($tree | Measure-Object -Property Length -Sum).Sum
    if ($tree.Count -lt 20 -or $tree.Count -gt 10000 -or $treeLength -gt 180000000) { throw 'Bundle size is outside release bounds.' }
    if ($tree.Name -match '(?i)^presentmon.*\.(exe|dll)$') { throw 'PresentMon must remain a separate optional dependency.' }

    # The compiler install is for this disposable build host, not the delivered application.
    Start-Bounded $innoInstaller @('/CURRENTUSER','/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-','/NOICONS',"/DIR=$inno") $work 90
    $iscc = Join-Path $inno 'ISCC.exe'
    if (-not (Test-Path -LiteralPath $iscc -PathType Leaf)) { throw 'Inno Setup compiler was not installed into the scratch directory.' }
    [void](New-Item -Path $artifact -ItemType Directory)
    $isccArgs = @('/Qp',"/DAppBuildVersion=$version","/DAppPayload=$bundle","/DInstallerOutput=$artifact")
    if (Test-Path -LiteralPath $icon -PathType Leaf) { $isccArgs += "/DAppSetupIcon=$icon" }
    $isccArgs += (Join-Path $PSScriptRoot 'FramePreset.iss')
    Start-Bounded $iscc $isccArgs $work 120
    $setup = Join-Path $artifact "FramePreset-$version-Windows-x64-Setup.exe"
    Test-DesktopPE $setup -Setup

    # Tests do not depend on a PATH Python, mutable app state, game files, or a watchdog service.
    $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
    $env:LOCALAPPDATA = $fakeProfile
    $sentinel = Join-Path $fakeProfile 'FramePreset\config-history\retain-on-uninstall.txt'
    [void](New-Item -Path (Split-Path -Parent $sentinel) -ItemType Directory -Force)
    Set-Content -LiteralPath $sentinel -Value 'Preserve user backups' -Encoding utf8 -NoNewline
    $marker = (Get-FileHash -LiteralPath $sentinel -Algorithm SHA256).Hash
    $portable = Join-Path $artifact "FramePreset-$version-Windows-x64-Portable.zip"
    Compress-Archive -LiteralPath $bundle -DestinationPath $portable -CompressionLevel Optimal
    $portableRoot = Join-Path $work 'Portable checkout'
    Expand-Archive -LiteralPath $portable -DestinationPath $portableRoot
    $portableApp = Join-Path $portableRoot 'FramePreset\FramePreset.exe'
    $portableProof = Invoke-GuiSmoke $portableApp (Join-Path $work 'portable-smoke.json') $version $localeCount
    if ((Get-FileHash -LiteralPath $app -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $portableApp -Algorithm SHA256).Hash) {
        throw 'Portable archive did not preserve the checked application executable.'
    }
    $installLog = Join-Path $work 'install.log'
    Start-Bounded $setup @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-',"/DIR=$install","/LOG=$installLog") $work 90
    $installedApp = Join-Path $install 'FramePreset.exe'
    $receiptProof = Invoke-GuiSmoke $installedApp (Join-Path $work 'installed-smoke.json') $version $localeCount
    if ((Get-FileHash -LiteralPath $app -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $installedApp -Algorithm SHA256).Hash) {
        throw 'Installer did not preserve the checked application executable.'
    }
    $uninstaller = @(Get-ChildItem -LiteralPath $install -File -Filter 'unins*.exe')
    if ($uninstaller.Count -ne 1) { throw 'Expected a single Inno uninstaller.' }
    $uninstallLog = Join-Path $work 'uninstall.log'
    Start-Bounded $uninstaller[0].FullName @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/LOG=$uninstallLog") $work 60
    if (Test-Path -LiteralPath $installedApp) { throw 'Installed app remained after uninstall.' }
    if ((Get-FileHash -LiteralPath $sentinel -Algorithm SHA256).Hash -ne $marker) { throw 'Uninstall modified the retained settings-file sentinel.' }
    $env:PATH = $envPathBefore
    $env:LOCALAPPDATA = $envLocalBefore

    foreach ($file in @($setup,$portable)) {
        $n = (Get-Item -LiteralPath $file).Length
        if ($n -lt 1000000 -or $n -gt 90000000) { throw 'Release artifact size is outside the expected range.' }
    }
    $receipt = @{
        program = 'FramePreset'; version = $version; platform = 'Windows x64'; nativeHost = [Environment]::OSVersion.VersionString;
        sourceCommit = [string]$env:GITHUB_SHA; signed = $false; thirdPartyExecutablePresentMonIncluded = $false
        runtime = 'CPython 3.15.3 x64'; bundler = 'PyInstaller 6.22.3'; installer = 'Inno Setup 6.7.4'
        portable = $portableProof; installed = $receiptProof; uninstallRemovedApplication = $true; userDataSentinelPreserved = $true
        nativeOverlay = $nativeOverlay
        liveCaptureTested = $false; realGameFilesTested = $false
    }
    $receiptPath = Join-Path $artifact 'build-receipt.json'
    $receipt | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $receiptPath -Encoding utf8
    $digestLines = foreach ($path in @($setup,$portable,$receiptPath)) {
        ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + [IO.Path]::GetFileName($path))
    }
    $digestLines | Set-Content -LiteralPath (Join-Path $artifact 'SHA256SUMS.txt') -Encoding ascii
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $output))
    [void](New-Item -Path $output -ItemType Directory -ErrorAction Stop)
    Copy-Item -LiteralPath @($setup,$portable,$receiptPath,(Join-Path $artifact 'SHA256SUMS.txt')) -Destination $output
    Write-Output "Verified Windows artifacts: $output"
    $digestLines
} finally {
    $env:PATH = $envPathBefore
    $env:LOCALAPPDATA = $envLocalBefore
    Pop-Location
    # The unique build directory ships no secrets and is left for build debugging.
    # A GitHub-hosted runner discards it automatically with the rest of the VM.
}
