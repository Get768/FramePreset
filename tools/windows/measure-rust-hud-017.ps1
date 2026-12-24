[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$ArtifactDirectory)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-hud-validation-wip' -or $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'X64' -or
    [Environment]::OSVersion.Version.Build -lt 26100 -or [IntPtr]::Size -ne 8 -or
    [Threading.Thread]::CurrentThread.ApartmentState -ne 'STA') { throw 'Use the reviewed standard hosted Win64 STA test lane.' }
$zipName='FramePreset-0.1.7-RustPreview-Windows-x64-Portable.zip'
$zipSha='b74dfca7ea5b87f4a8fc271bd62ec5496b8567a9efbab6bbfacb56e1ee8d3c9e'
$exeSha='806583955c4b0714d1f30f417ef84bb89f8570f643ac983c6ce484a618bf44d2'
$receiptSha='cee770dd478227b22e43817acbdb4ed225cb6d2ea6ffc2999616a75cf6cdc968'
$commit='7cfc34e0c2f389cffbcd8a25c6bd3037140cdae2'
$artifactId=17744858894L; $artifactRun=51532324171L
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$resultDir=Join-Path $repo 'dist\rust-hud-017-qualification'
if (Test-Path -LiteralPath $resultDir) { throw 'Refusing to overwrite an existing report.' }
[void][IO.Directory]::CreateDirectory($resultDir)
$result=Join-Path $resultDir 'rust-hud-receipt.json'
$work=$null
$stage='INPUT_CONTRACT'
$record=[ordered]@{
  schema=1; protocol='framepreset-rust-017-background-system-hud'; status='unavailable'; code='UNAVAILABLE'
  package=[ordered]@{commit=$commit; artifact_run=$artifactRun; artifact_id=$artifactId; portable_sha256=$zipSha; exe_sha256=$exeSha}
  runner=[ordered]@{run_id=0L; image='unavailable'; os_build=[Environment]::OSVersion.Version.Build;
      logical_cpus=[Environment]::ProcessorCount; kind='windows-2025-github-hosted'}
  guards=[ordered]@{exact_archive=$false; no_provider=$false; same_fixture=$false; known_preferences_absent=$false;
      no_capture=$true; no_global_input=$true; no_elevation_requested=$true; no_game=$true}
  trials=@()
}
function ConfirmLocal([string]$Path) {
    $item=Get-Item -LiteralPath $Path
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Redirected path is unavailable.' }
}
function Sha([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
try {
    if ($env:GITHUB_RUN_ID -notmatch '^[1-9][0-9]{0,14}$' -or $env:ImageVersion -notmatch '^[0-9]{8}(?:\.[0-9]{1,6}){1,3}$') {
        throw 'Missing known runner metadata.'
    }
    $record.runner.run_id=[long]$env:GITHUB_RUN_ID; $record.runner.image=$env:ImageVersion
    $runnerTemp=(Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path
    $source=(Resolve-Path -LiteralPath $ArtifactDirectory).Path
    if ($source -cne (Join-Path $runnerTemp 'exact-rust-017-hud-input')) { throw 'Unexpected artifact root.' }
    ConfirmLocal $runnerTemp; ConfirmLocal $source
    # The pinned action may nest a download selected by immutable ID one level.
    $candidates=@(foreach($dir in @($source,(Join-Path $source 'FramePreset-RustPreview-Windows-x64'))) {
      if(Test-Path -LiteralPath (Join-Path $dir $zipName) -PathType Leaf) { $dir }
    })
    if ($candidates.Count -ne 1) { throw 'Missing or ambiguous pinned portable artifact.' }
    $inputRoot=$candidates[0]; ConfirmLocal $inputRoot
    $zip=Join-Path $inputRoot $zipName; $build=Join-Path $inputRoot 'build-receipt.json'
    ConfirmLocal $zip; ConfirmLocal $build
    $stage='PACKAGE_HASH'
    if ((Get-Item -LiteralPath $zip).Length -ne 352637 -or (Sha $zip) -cne $zipSha -or
        (Get-Item -LiteralPath $build).Length -gt 30000 -or (Sha $build) -cne $receiptSha) { throw 'Artifact bytes diverged.' }
    $native=Get-Content -LiteralPath $build -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($native.version -cne '0.1.7' -or $native.sourceCommit -cne $commit -or
        $native.appExeSha256 -cne $exeSha -or $native.portable.status -cne 'passed' -or
        $native.portable.nativeHud -cne 'system-only' -or $native.nativeForegroundTargetSwitching.status -cne 'passed' -or
        $native.thirdPartyExecutablePresentMonIncluded -ne $false -or $native.liveCaptureTested -ne $false) {
        throw 'Wrong packaging or scope receipt.'
    }
    $stage='EXACT_ARCHIVE'
    $work=Join-Path $runnerTemp ('FramePreset017-hud-'+[guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($work)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $allowed=@(
      'FramePreset Rust Preview/FramePreset.exe',
      'FramePreset Rust Preview/LICENSE.txt',
      'FramePreset Rust Preview/Third-party notices/Inno-Setup-6.7.4-license.txt',
      'FramePreset Rust Preview/Third-party notices/Rust-1.85.1-COPYRIGHT.txt',
      'FramePreset Rust Preview/Third-party notices/Rust-1.85.1-LICENSE-APACHE.txt',
      'FramePreset Rust Preview/Third-party notices/Rust-1.85.1-LICENSE-MIT.txt')
    $archive=[IO.Compression.ZipFile]::OpenRead($zip)
    try{
       $actual=@($archive.Entries | ForEach-Object {$_.FullName})
       if($actual.Count -ne $allowed.Count -or (($actual | Sort-Object) -join '|') -cne (($allowed | Sort-Object) -join '|')) {
           throw 'Unexpected portable archive inventory.'
       }
    }finally{$archive.Dispose()}
    [IO.Compression.ZipFile]::ExtractToDirectory($zip,$work)
    $exe=Join-Path $work 'FramePreset Rust Preview\FramePreset.exe'
    ConfirmLocal (Split-Path -Parent $exe); ConfirmLocal $exe
    if((Sha $exe) -cne $exeSha){throw 'Wrong executable.'}
    $record.guards.exact_archive=$true; $record.guards.no_provider=$true
    $stage='HARNESS_BIND'
    Add-Type -ReferencedAssemblies 'System.dll','System.Windows.Forms.dll','System.Drawing.dll' -Path (Join-Path $PSScriptRoot 'hud-overlay-017-probe.cs')
    $stage='NATIVE_OBSERVATION'
    [object[]]$trials=@([FramePresetOwnedHud]::Run($exe,$work))
    if($trials.Count -ne 6){throw 'Incomplete qualification.'}
    $record.trials=$trials; $record.guards.same_fixture=$true; $record.guards.known_preferences_absent=$true
    $record.code='OK'; $record.status='complete'
} catch {
    $reason=$_.Exception
    for($i=0; $i -lt 5 -and $reason.InnerException; $i++){ $reason=$reason.InnerException }
    if ($reason.GetType().FullName -ceq 'FramePresetOwnedHud+ProbeException' -and $reason.Code -cmatch '^[A-Z_]{1,40}$'){
        $stage=$reason.Code
    }
    $record.trials=@()
    $record.code=$stage
    $record.status='unavailable'
} finally {
    # The disposable runner owns this scratch path. Do not recurse into
    # a failed observation or remove files whose identity was never checked.
    $output=$record | ConvertTo-Json -Depth 7 -Compress
    [IO.File]::WriteAllText($result,$output+[Environment]::NewLine,[Text.UTF8Encoding]::new($false))
}
if($record.status -cne 'complete') {
    Write-Output ("Rust HUD qualification unavailable: "+$record.code)
    exit 2
}
