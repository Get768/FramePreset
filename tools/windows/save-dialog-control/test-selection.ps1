[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-save-selection-fixture' -or $env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$' -or -not $env:RUNNER_TEMP) { throw 'HOST_GUARD' }
$repository=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../..')).Path
$base='1f0fccf19d573639a92f27ede533a3a8599436ca'
$priorSelection='8ae77887523f82461f4e5d8cbab16564737b40a3'
$pin='1.85.1-x86_64-pc-windows-msvc'; $target='x86_64-pc-windows-msvc'
$cancelPin='f351142b8130f67a68f66c0f8435c697d376e25ace9644f1e761232350ab6935'
$selectionPin='e19b69dfc55f10e5690bd0873b91af44502d4b51c4bb0731e52aa4d68f14009e'
$appTest='native::csv_file::native_dialog_tests::native_save_dialog_selects_owned_unicode_output'
$reportDir=Join-Path $repository 'dist/save-selection-fixture'
if (Test-Path -LiteralPath $reportDir) { throw 'RECEIPT_EXISTS' }
$utf8=[Text.UTF8Encoding]::new($false,$true)
$stage='checkout'
$receipt=[ordered]@{
    schema=1; sourceCommit=$env:GITHUB_SHA; productionReference='d5251eb4e59f2ea64076cfaa491e2c3e9bc16e6d'
    stockControlReference=$base; runnerImage=[string]$env:ImageVersion; rustToolchain=$pin
    selectionPatchSha256=$selectionPin; cancelPatchSha256=$cancelPin; status='failed'; stage=$stage
    exactNamedTest=$appTest; newUnicodeOutputVerified=$false; seededInputAndSentinelUnchanged=$false
    existingFilenameThroughRealDialogTested=$false
    noElevationRequested=$true; standardUserTokenClaimed=$false; userProfileFilesOrGameFilesTested=$false
    installedOrPortableBinaryExercised=$false; nativeApplicationImporterFormatterAndWriterExercised=$false
}
function Run-Selection([string]$File,[string]$Directory,[hashtable]$Environment) {
    $info=[Diagnostics.ProcessStartInfo]::new()
    $info.FileName=$File; $info.WorkingDirectory=$Directory; $info.UseShellExecute=$false
    $info.RedirectStandardOutput=$true; $info.RedirectStandardError=$true
    foreach ($arg in @('--exact',$appTest,'--ignored','--nocapture','--test-threads=1')) { [void]$info.ArgumentList.Add($arg) }
    foreach ($key in $Environment.Keys) { $info.Environment[$key]=[string]$Environment[$key] }
    $process=[Diagnostics.Process]::Start($info)
    try {
        $stdout=$process.StandardOutput.ReadToEndAsync(); $stderr=$process.StandardError.ReadToEndAsync()
        $timedOut=-not $process.WaitForExit(30000)
        if ($timedOut) {
            try { $process.Kill($true); [void]$process.WaitForExit(3000) } catch { }
        }
        if (-not [Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($stdout,$stderr),3000)) {
            throw 'OWN_SELECTION_OUTPUT_DID_NOT_DRAIN'
        }
        $out=$stdout.GetAwaiter().GetResult(); $err=$stderr.GetAwaiter().GetResult()
        if ($out.Length -gt 16384 -or $err.Length -gt 16384) { throw 'OWN_PROCESS_OUTPUT_LIMIT' }
        $positive=@('BEFORE_ACTUAL_DIALOG','OWN_DIALOG_INITDONE','OWN_FOLDER_AND_FILENAME_VERIFIED',
            'OWN_SAVE_BUTTON_CLICK_QUEUED','OWN_DIALOG_FILEOK','ACTUAL_DIALOG_RETURNED',
            'ACTUAL_SELECTION_PATH_VERIFIED','NATIVE_WRITER_BYTES_VERIFIED','OWNED_FIXTURE_TORN_DOWN')
        $negative=@('FILENAME_READBACK_FAILED','OWN_FOLDER_READBACK_FAILED','OWN_SAVE_BUTTON_NOT_ENABLED',
            'OWN_SAVE_BUTTON_QUEUE_FAILED','OWN_MODAL_TIMER_FAILED','OWN_UI_READY_QUEUE_FAILED','OWN_DIALOG_TIMER_CANCEL')
        $phaseMatches=[regex]::Matches($err,'(?m)^FRAMEPRESET_SELECTION_PHASE=([A-Z_]{1,52})\r?$')
        $phases=@($phaseMatches | ForEach-Object {$_.Groups[1].Value})
        if ($phases.Count -gt 16 -or @($phases | Where-Object {$_ -cnotin ($positive+$negative)}).Count -ne 0) {
            throw 'OWN_SELECTION_TRACE_INVALID'
        }
        $receipt.nativePhases=$phases
        $receipt.nativeLastPhase=if ($phases.Count) {$phases[-1]} else {'NO_NATIVE_PHASE'}
        if ($timedOut) { throw 'OWN_SELECTION_TIMEOUT' }
        if ($process.ExitCode -ne 0) { throw 'OWN_SELECTION_NONZERO' }
        if (($phases -join ',') -cne ($positive -join ',')) { throw 'OWN_SELECTION_TRACE_INVALID' }
        Assert-AppPassed $out
    } finally { $process.Dispose() }
}
try {
    # Reuse selected functions only from the offline-reviewed, pinned stock-control source.
    # Its workflow and top-level script are not executed.
    $helper=Join-Path $PSScriptRoot 'compare.ps1'
    $helperBytes=(Get-Item -LiteralPath $helper).Length
    if ($helperBytes -gt 17000 -or $helperBytes -lt 14847) { throw 'HELPER_SCOPE' }
    $normalized=[regex]::Replace($utf8.GetString([IO.File]::ReadAllBytes($helper)),'\r\n',[string][char]10)
    if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($utf8.GetBytes($normalized))).ToLowerInvariant() -cne
        'aeeb693d2492d795c4514d2c0348cc607f91424a4f2f87d660e6dff97486fb8e') { throw 'HELPER_SCOPE' }
    $tokens=$null; $errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseInput($normalized,[ref]$tokens,[ref]$errors)
    if ($errors.Count -ne 0) { throw 'HELPER_SCOPE' }
    foreach ($name in @('Read-Pin','Start-Checked','Assert-PlainDirectory','Read-CappedEntries','Get-CacheFootprint','Assert-AppPassed')) {
        $def=$ast.Find({param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -ceq $name},$false).Extent.Text
        . ([scriptblock]::Create($def))
    }
    $git=(Get-Command git.exe -CommandType Application | Select-Object -First 1).Source
    if ((Start-Checked $git @('rev-parse','HEAD') $repository 10 @{}).Trim() -cne $env:GITHUB_SHA -or
        (Start-Checked $git @('rev-parse','HEAD^') $repository 10 @{}).Trim() -cne $priorSelection) { throw 'CHECKOUT_IDENTITY' }
    $paths=@((Start-Checked $git @('diff','--name-only',$base,'HEAD','--') $repository 15 @{}).Trim() -split '\r?\n')
    $allow=@('.github/workflows/test-save-selection.yml','tools/windows/save-dialog-control/test-selection.ps1','tools/windows/save-dialog-control/actual-selection.patch')
    if ($paths.Count -ne $allow.Count -or @($paths | Where-Object {$_ -cnotin $allow}).Count -ne 0) { throw 'CHECKOUT_SCOPE' }
    $currentPaths=@((Start-Checked $git @('diff','--name-only',$priorSelection,'HEAD','--') $repository 15 @{}).Trim() -split '\r?\n')
    if ($currentPaths.Count -ne 3 -or @($currentPaths | Where-Object {$_ -cnotin $allow}).Count -ne 0) { throw 'CHECKOUT_SCOPE' }
    $principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    $receipt.administratorRoleInInheritedRunnerToken=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if (-not [Environment]::UserInteractive) {
        $stage='host-prerequisite'; $receipt.status='skipped'; $receipt.reason='WINDOW_STATION_NOT_INTERACTIVE'
    } else {
        $stage='isolated-source'
        $tmpRoot=(Get-Item -LiteralPath $env:RUNNER_TEMP).FullName
        $disk=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($tmpRoot))
        if ($disk.DriveType -ne [IO.DriveType]::Fixed -or $disk.DriveFormat -cne 'NTFS') { throw 'LOCAL_NTFS_REQUIRED' }
        for ($dir=[IO.DirectoryInfo]::new($tmpRoot); $null -ne $dir; $dir=$dir.Parent) { Assert-PlainDirectory $dir.FullName }
        $scratch=Join-Path $tmpRoot ('Save selection control '+[guid]::NewGuid().ToString('N'))
        $copied=Join-Path $scratch 'Pinned application source'
        $case=Join-Path $scratch 'Run'
        $profile=Join-Path $case 'LocalAppData'; $temp=Join-Path $case 'Temp'
        if (Test-Path -LiteralPath $scratch) { throw 'FIXTURE_ALREADY_EXISTS' }
        foreach ($dir in @($scratch,$copied,(Join-Path $copied 'docs'),$case,$profile,$temp)) { [void][IO.Directory]::CreateDirectory($dir) }
        foreach ($part in @('src','examples','fixtures')) { Copy-Item -LiteralPath (Join-Path $repository $part) -Destination $copied -Recurse }
        $native='src/native/csv_file.rs'; $doc='docs/CSV.md'
        [IO.File]::WriteAllBytes((Join-Path $copied $native),(Read-Pin (Join-Path $repository $native) '3086914a33752daf154bb6f2bb22bf25edf1ba0049dafa2df1c3918954dcd4da' 16000))
        [IO.File]::WriteAllBytes((Join-Path $copied $doc),(Read-Pin (Join-Path $repository $doc) 'b7b139541ac1df88d27517e4463b9bb030ae461f27284112c3faa34b1ec4f13d' 4300))
        $patch=Join-Path $scratch 'cancel.patch'; $selection=Join-Path $scratch 'selection.patch'
        [IO.File]::WriteAllBytes($patch,(Read-Pin (Join-Path $repository 'tools/windows/native-save-dialog-test.patch') $cancelPin 15000))
        [IO.File]::WriteAllBytes($selection,(Read-Pin (Join-Path $PSScriptRoot 'actual-selection.patch') $selectionPin 12500))
        [void](Start-Checked $git @('apply','--check',$patch) $copied 15 @{})
        [void](Start-Checked $git @('apply',$patch) $copied 15 @{})
        [void](Read-Pin (Join-Path $copied $native) '0295e3661089ac01709b6cb8d9ffae6c0c52e5a587906523a04c039e6c98fa0e' 23000)
        [void](Start-Checked $git @('apply','--check',$selection) $copied 15 @{})
        [void](Start-Checked $git @('apply',$selection) $copied 15 @{})
        [void](Read-Pin (Join-Path $copied $native) '6bb0ddad492ae7a9aa411e364f5672f8f9d6a838d8ae912df5b661db601a4fee' 34000)
        [void](Read-Pin (Join-Path $copied $doc) '2608271b0b18d68b714ee9bb9582767b8a8e90e73d37dd03705bb7e20c0dc40e' 5000)
        $stage='compiler'
        $rustup=(Get-Command rustup.exe -CommandType Application | Select-Object -First 1).Source
        $rustEnv=@{RUSTUP_HOME=(Join-Path $scratch 'rustup'); CARGO_HOME=(Join-Path $scratch 'cargo');
            RUSTUP_DIST_SERVER='https://static.rust-lang.org'; RUSTUP_UPDATE_ROOT='https://static.rust-lang.org/rustup'; CARGO_PKG_VERSION='0.1.7'}
        [void](Start-Checked $rustup @('toolchain','install',$pin,'--profile','minimal','--no-self-update') $scratch 110 $rustEnv)
        $identity=(Start-Checked $rustup @('run',$pin,'rustc','--version','--verbose') $scratch 10 $rustEnv) -creplace '\r\n',[string][char]10
        if ($identity -cnotmatch '(?m)^release: 1\.85\.1$' -or $identity -cnotmatch '(?m)^host: x86_64-pc-windows-msvc$') { throw 'COMPILER_PIN' }
        $appExe=Join-Path $scratch 'SelectionFixture.exe'
        [void](Start-Checked $rustup @('run',$pin,'rustc','--edition=2021','--target',$target,'-C','target-feature=+crt-static',
            '--test','src/main.rs','-o',$appExe) $copied 45 $rustEnv)
        $stage='actual-selection'
        Run-Selection $appExe $case @{LOCALAPPDATA=$profile; TMP=$temp; TEMP=$temp}
        $receipt.newUnicodeOutputVerified=$true
        $receipt.seededInputAndSentinelUnchanged=$true
        $receipt.nativeApplicationImporterFormatterAndWriterExercised=$true
        $stage='isolated-footprint'
        $receipt.tempEntries=@(Read-CappedEntries $temp 16).Count
        $receipt.profile=Get-CacheFootprint $profile
        $runChildren=@(Read-CappedEntries $case 8)
        if ($receipt.tempEntries -ne 0 -or $receipt.profile.prefixDepth -notin @(0,3) -or
            $receipt.profile.unexpectedProfileEntries -ne 0 -or $receipt.profile.unclassifiedCachesEntries -ne 0 -or
            $runChildren.Count -ne 2 -or @($runChildren | Where-Object { -not $_.PSIsContainer -or
                $_.Name -cnotin @('LocalAppData','Temp') -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint)
            }).Count -ne 0) { throw 'UNCLASSIFIED_ISOLATED_EFFECT' }
        $receipt.status='passed'; $stage='finished'
    }
} catch {
    $known=@('HELPER_SCOPE','CHECKOUT_IDENTITY','CHECKOUT_SCOPE','OWN_PROCESS_TIMEOUT','OWN_PROCESS_NONZERO',
        'OWN_PROCESS_OUTPUT_LIMIT','LOCAL_NTFS_REQUIRED','SOURCE_PIN','SOURCE_NOT_PLAIN','UNSAFE_FIXTURE_DIRECTORY',
        'ISOLATED_ENTRY_LIMIT','FIXTURE_ALREADY_EXISTS','COMPILER_PIN','MISSING_EXACT_APP_CANCEL_PROOF',
        'UNCLASSIFIED_ISOLATED_EFFECT','OWN_SELECTION_TIMEOUT','OWN_SELECTION_NONZERO',
        'OWN_SELECTION_OUTPUT_DID_NOT_DRAIN','OWN_SELECTION_TRACE_INVALID')
    $receipt.reason=if ($_.Exception.Message -cin $known) {$_.Exception.Message} else {'BOUNDED_SELECTION_ASSERTION_FAILED'}
    throw "Save selection fixture failed in $stage : $($receipt.reason)."
} finally {
    $receipt.stage=$stage
    [void][IO.Directory]::CreateDirectory($reportDir)
    $receipt | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath (Join-Path $reportDir 'receipt.json') -Encoding utf8
}
