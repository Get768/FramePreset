[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-save-dialog-fixture' -or $env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$' -or -not $env:RUNNER_TEMP) { throw 'HOST_GUARD' }
$repository=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../..')).Path
$base='d5251eb4e59f2ea64076cfaa491e2c3e9bc16e6d'
$target='x86_64-pc-windows-msvc'; $pin="1.85.1-$target"
$patchPin='f351142b8130f67a68f66c0f8435c697d376e25ace9644f1e761232350ab6935'
$appTest='native::csv_file::native_dialog_tests::native_save_dialog_cancels_without_writes'
$reportDir=Join-Path $repository 'dist/save-dialog-control'
if (Test-Path -LiteralPath $reportDir) { throw 'RECEIPT_EXISTS' }
$utf8=[Text.UTF8Encoding]::new($false,$true)
$stage='checkout'
$receipt=[ordered]@{
    schema=1; sourceCommit=$env:GITHUB_SHA; productionReference=$base; runnerImage=[string]$env:ImageVersion
    rustToolchain=$pin; reviewedAppTestPatchSha256=$patchPin; status='failed'; stage=$stage; cases=@()
    noElevationRequested=$true; standardUserTokenClaimed=$false; cacheContentsRead=$false
    appTestUsesActualSaveDialogAndInternalFixture=$true; installedOrPortableBinaryExercised=$false
    actualFileSelectionTested=$false; userProfileFilesOrGameFilesTested=$false
}
function Read-Pin([string]$File,[string]$Sha,[int]$Max) {
    $item=Get-Item -LiteralPath $File
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $item.Length -lt 1 -or $item.Length -gt $Max) { throw 'SOURCE_NOT_PLAIN' }
    $bytes=$utf8.GetBytes(($utf8.GetString([IO.File]::ReadAllBytes($item.FullName)) -creplace '\r\n',[string][char]10))
    if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant() -cne $Sha) { throw 'SOURCE_PIN' }
    return ,$bytes
}
function Start-Checked([string]$File,[string[]]$Arguments,[string]$Directory,[int]$Seconds,[hashtable]$Environment) {
    $info=[Diagnostics.ProcessStartInfo]::new()
    $info.FileName=$File; $info.WorkingDirectory=$Directory; $info.UseShellExecute=$false
    $info.RedirectStandardOutput=$true; $info.RedirectStandardError=$true
    foreach ($arg in $Arguments) { [void]$info.ArgumentList.Add($arg) }
    foreach ($key in $Environment.Keys) { $info.Environment[$key]=[string]$Environment[$key] }
    $process=[Diagnostics.Process]::Start($info)
    try {
        $stdout=$process.StandardOutput.ReadToEndAsync(); $stderr=$process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit($Seconds*1000)) {
            try { $process.Kill($true); [void]$process.WaitForExit(3000) } catch { }
            throw 'OWN_PROCESS_TIMEOUT'
        }
        $text=$stdout.GetAwaiter().GetResult(); $discard=$stderr.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw 'OWN_PROCESS_NONZERO' }
        if ($text.Length -gt 16384) { throw 'OWN_PROCESS_OUTPUT_LIMIT' }
        return $text
    } finally { $process.Dispose() }
}
function Assert-PlainDirectory([string]$Path) {
    $item=Get-Item -LiteralPath $Path
    if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'UNSAFE_FIXTURE_DIRECTORY'
    }
}
function Read-CappedEntries([string]$Path,[int]$Max) {
    Assert-PlainDirectory $Path
    $entries=@(Get-ChildItem -LiteralPath $Path -Force | Select-Object -First ($Max+1))
    if ($entries.Count -gt $Max) { throw 'ISOLATED_ENTRY_LIMIT' }
    return $entries
}
function Get-CacheFootprint([string]$Path) {
    # Two allowed nesting prefixes and the fixed Caches leaf. Do not follow links
    # or recurse into Caches children. No names or file contents are returned.
    $directory=$Path; $depth=0; $other=0
    foreach ($wanted in @('Microsoft','Windows','Caches')) {
        $item=$null
        foreach ($node in @(Read-CappedEntries $directory 16)) {
            if ($node.Name -ieq $wanted -and $node.PSIsContainer -and
                -not ($node.Attributes -band [IO.FileAttributes]::ReparsePoint) -and $null -eq $item) {
                $item=$node
            } else { $other++ }
        }
        if ($null -eq $item) { break }
        $depth++
        $directory=$item.FullName
    }
    $leafMetadata=@()
    if ($depth -eq 3) {
        foreach ($leaf in @(Read-CappedEntries $directory 32)) {
            $kind=if ($leaf.Attributes -band [IO.FileAttributes]::ReparsePoint) {'reparse'}
                elseif ($leaf.PSIsContainer) {'directory'} else {'file'}
            $leafMetadata+=@([ordered]@{
                type=$kind; attributes=[int]$leaf.Attributes
                byteSize=$(if ($kind -eq 'file') {[long]$leaf.Length} else {$null})
            })
        }
    }
    # Even matching contents are not approved: only the empty leaf is recognized.
    return [ordered]@{prefixDepth=$depth; cachesPresent=($depth -eq 3); cachesEntries=$leafMetadata;
        unexpectedProfileEntries=$other; unclassifiedCachesEntries=$leafMetadata.Count}
}
function Assert-AppPassed([string]$Output) {
    $rows=@($Output -split '\r?\n' | ForEach-Object {$_.Trim()} | Where-Object {$_})
    if ($rows.Count -ne 3 -or $rows[0] -cne 'running 1 test' -or $rows[1] -cne "test $appTest ... ok" -or
        $rows[2] -cnotmatch '^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+(\.[0-9]+)?s$') {
        throw 'MISSING_EXACT_APP_CANCEL_PROOF'
    }
}
function Run-Case([string]$Mode,[int]$Number) {
    $case=Join-Path $scratch ('Case '+$Number)
    $temp=Join-Path $case 'Temp'; $profile=Join-Path $case 'LocalAppData'
    foreach ($dir in @($case,$temp,$profile)) {
        if (Test-Path -LiteralPath $dir) { throw 'FIXTURE_ALREADY_EXISTS' }
        [void][IO.Directory]::CreateDirectory($dir); Assert-PlainDirectory $dir
    }
    $control=Join-Path $temp 'Owned synthetic example'
    $example=Join-Path $control 'Existing summary.txt'
    $sentinel='This is an isolated synthetic control sentinel.'
    if ($Mode -eq 'stock-cancel') {
        [void][IO.Directory]::CreateDirectory($control)
        [IO.File]::WriteAllText($example,$sentinel,$utf8)
    }
    $environment=@{LOCALAPPDATA=$profile; TMP=$temp; TEMP=$temp}
    if ($Mode -eq 'app-cancel') {
        $out=Start-Checked $appExe @('--exact',$appTest,'--ignored','--nocapture','--test-threads=1') $case 30 $environment
        Assert-AppPassed $out
    } else {
        $arg=if ($Mode -eq 'no-dialog') {'--no-dialog'} else {'--cancel'}
        $marker=if ($Mode -eq 'no-dialog') {'CONTROL_NO_DIALOG'} else {'CONTROL_NATIVE_INIT_AND_CANCEL'}
        if ((Start-Checked $controlExe @($arg) $case 30 $environment).Trim() -cne $marker) { throw 'MISSING_EXACT_STOCK_PROOF' }
    }
    if ($Mode -eq 'stock-cancel') {
        $rootEntries=@(Read-CappedEntries $temp 4); $counted=@(Read-CappedEntries $control 4)
        if ($rootEntries.Count -ne 1 -or $rootEntries[0].Name -cne 'Owned synthetic example' -or
            $counted.Count -ne 1 -or $counted[0].Name -cne 'Existing summary.txt' -or
            $counted[0].PSIsContainer -or ($counted[0].Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $counted[0].Length -ne $utf8.GetByteCount($sentinel) -or [IO.File]::ReadAllText($example,$utf8) -cne $sentinel) {
            throw 'CONTROL_SENTINEL_CHANGED'
        }
        [IO.File]::Delete($example); [IO.Directory]::Delete($control,$false)
    }
    $tempEntries=@(Read-CappedEntries $temp 16)
    $caseEntries=@(Read-CappedEntries $case 8)
    if ($caseEntries.Count -ne 2 -or @($caseEntries | Where-Object {
        $_.Name -cnotin @('LocalAppData','Temp') -or -not $_.PSIsContainer -or
        ($_.Attributes -band [IO.FileAttributes]::ReparsePoint)
    }).Count -ne 0) { throw 'WORKING_DIRECTORY_EFFECT' }
    return [ordered]@{order=$Number; mode=$Mode; dialogCanceled=($Mode -ne 'no-dialog'); exactNoSummaryProof=$true;
        tempEntries=$tempEntries.Count; profile=(Get-CacheFootprint $profile)}
}
try {
    $git=(Get-Command git.exe -CommandType Application | Select-Object -First 1).Source
    if ((Start-Checked $git @('rev-parse','HEAD') $repository 10 @{}).Trim() -cne $env:GITHUB_SHA -or
        (Start-Checked $git @('rev-parse','HEAD^') $repository 10 @{}).Trim() -cne $base) { throw 'CHECKOUT_IDENTITY' }
    $paths=@((Start-Checked $git @('diff','--name-only',$base,'HEAD','--') $repository 15 @{}).Trim() -split '\r?\n')
    $allow=@('.github/workflows/test-save-dialog-control.yml','tools/windows/save-dialog-control/compare.ps1',
        'tools/windows/save-dialog-control/stock-cancel.rs','tools/windows/save-dialog-control/README.md')
    if ($paths.Count -ne $allow.Count -or @($paths | Where-Object {$_ -cnotin $allow}).Count -ne 0) { throw 'CHECKOUT_SCOPE' }
    $principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    $receipt.administratorRoleInInheritedRunnerToken=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    $receipt.userInteractive=[Environment]::UserInteractive
    if (-not $receipt.userInteractive) {
        $stage='host-prerequisite'; $receipt.status='skipped'; $receipt.reason='WINDOW_STATION_NOT_INTERACTIVE'
    } else {
        $stage='local-fixture'
        $tmpRoot=(Get-Item -LiteralPath $env:RUNNER_TEMP).FullName
        $disk=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($tmpRoot))
        if ($disk.DriveType -ne [IO.DriveType]::Fixed -or $disk.DriveFormat -cne 'NTFS') { throw 'LOCAL_NTFS_REQUIRED' }
        for ($dir=[IO.DirectoryInfo]::new($tmpRoot); $null -ne $dir; $dir=$dir.Parent) { Assert-PlainDirectory $dir.FullName }
        $scratch=Join-Path $tmpRoot ('Save dialog control '+[guid]::NewGuid().ToString('N'))
        if (Test-Path -LiteralPath $scratch) { throw 'FIXTURE_ALREADY_EXISTS' }
        [void][IO.Directory]::CreateDirectory($scratch)
        $copied=Join-Path $scratch 'Pinned application test source'
        [void][IO.Directory]::CreateDirectory($copied)
        foreach ($part in @('src','examples','fixtures')) { Copy-Item -LiteralPath (Join-Path $repository $part) -Destination $copied -Recurse }
        [void][IO.Directory]::CreateDirectory((Join-Path $copied 'docs'))
        $native='src/native/csv_file.rs'; $doc='docs/CSV.md'
        [IO.File]::WriteAllBytes((Join-Path $copied $native),(Read-Pin (Join-Path $repository $native) '3086914a33752daf154bb6f2bb22bf25edf1ba0049dafa2df1c3918954dcd4da' 16000))
        [IO.File]::WriteAllBytes((Join-Path $copied $doc),(Read-Pin (Join-Path $repository $doc) 'b7b139541ac1df88d27517e4463b9bb030ae461f27284112c3faa34b1ec4f13d' 4300))
        $patch=Join-Path $scratch 'pinned.patch'
        [IO.File]::WriteAllBytes($patch,(Read-Pin (Join-Path $repository 'tools/windows/native-save-dialog-test.patch') $patchPin 15000))
        [void](Start-Checked $git @('apply','--check',$patch) $copied 15 @{})
        [void](Start-Checked $git @('apply',$patch) $copied 15 @{})
        [void](Read-Pin (Join-Path $copied $native) '0295e3661089ac01709b6cb8d9ffae6c0c52e5a587906523a04c039e6c98fa0e' 23000)
        [void](Read-Pin (Join-Path $copied $doc) '2608271b0b18d68b714ee9bb9582767b8a8e90e73d37dd03705bb7e20c0dc40e' 5000)
        $stage='compiler'
        $rustup=(Get-Command rustup.exe -CommandType Application | Select-Object -First 1).Source
        $rustEnv=@{RUSTUP_HOME=(Join-Path $scratch 'rustup'); CARGO_HOME=(Join-Path $scratch 'cargo');
            RUSTUP_DIST_SERVER='https://static.rust-lang.org'; RUSTUP_UPDATE_ROOT='https://static.rust-lang.org/rustup'; CARGO_PKG_VERSION='0.1.7'}
        [void](Start-Checked $rustup @('toolchain','install',$pin,'--profile','minimal','--no-self-update') $scratch 110 $rustEnv)
        $identity=(Start-Checked $rustup @('run',$pin,'rustc','--version','--verbose') $scratch 10 $rustEnv) -creplace '\r\n',[string][char]10
        if ($identity -cnotmatch '(?m)^release: 1\.85\.1$' -or $identity -cnotmatch '(?m)^host: x86_64-pc-windows-msvc$') { throw 'COMPILER_PIN' }
        $appExe=Join-Path $scratch 'ApplicationCancelFixture.exe'; $controlExe=Join-Path $scratch 'StockCancelControl.exe'
        [void](Start-Checked $rustup @('run',$pin,'rustc','--edition=2021','--target',$target,'-C','target-feature=+crt-static',
            '--test','src/main.rs','-o',$appExe) $copied 45 $rustEnv)
        [void](Start-Checked $rustup @('run',$pin,'rustc','--edition=2021','--target',$target,'-C','target-feature=+crt-static',
            (Join-Path $PSScriptRoot 'stock-cancel.rs'),'-o',$controlExe) $scratch 45 $rustEnv)
        $modes=@('no-dialog','stock-cancel','app-cancel','app-cancel','stock-cancel')
        for ($i=0; $i -lt $modes.Count; $i++) {
            $stage=$modes[$i]+'-'+($i+1)
            $receipt.cases+=@(Run-Case $modes[$i] ($i+1))
        }
        $stage='comparison'
        $pre=$receipt.cases[0]
        if ($pre.profile.prefixDepth -ne 0 -or $pre.profile.unexpectedProfileEntries -ne 0) { throw 'NO_DIALOG_PROFILE_MODIFIED' }
        foreach ($case in $receipt.cases) {
            if ($case.tempEntries -ne 0 -or $case.profile.unexpectedProfileEntries -ne 0 -or
                $case.profile.unclassifiedCachesEntries -ne 0) { throw 'UNCLASSIFIED_ISOLATED_EFFECT' }
        }
        $dialog=@($receipt.cases | Where-Object {$_.dialogCanceled})
        $shapes=@($dialog | ForEach-Object {$_.profile.prefixDepth} | Select-Object -Unique)
        if ($shapes.Count -ne 1 -or $shapes[0] -notin @(0,3)) { throw 'STOCK_APP_PROFILE_MISMATCH' }
        $receipt.result=if ($shapes[0] -eq 3) {'empty-caches-reproduced-by-stock-control'} else {'no-isolated-profile-footprint-in-either-control'}
        $receipt.status='passed'; $stage='finished'
    }
} catch {
    $known=@('CHECKOUT_IDENTITY','CHECKOUT_SCOPE','OWN_PROCESS_TIMEOUT','OWN_PROCESS_NONZERO','OWN_PROCESS_OUTPUT_LIMIT',
        'LOCAL_NTFS_REQUIRED','SOURCE_PIN','SOURCE_NOT_PLAIN','UNSAFE_FIXTURE_DIRECTORY','ISOLATED_ENTRY_LIMIT',
        'FIXTURE_ALREADY_EXISTS','COMPILER_PIN','MISSING_EXACT_APP_CANCEL_PROOF','MISSING_EXACT_STOCK_PROOF',
        'CONTROL_SENTINEL_CHANGED','WORKING_DIRECTORY_EFFECT','NO_DIALOG_PROFILE_MODIFIED','UNCLASSIFIED_ISOLATED_EFFECT',
        'STOCK_APP_PROFILE_MISMATCH')
    $receipt.reason=if ($_.Exception.Message -cin $known) {$_.Exception.Message} else {'BOUNDED_CONTROL_ASSERTION_FAILED'}
    throw "Save dialog control failed in $stage : $($receipt.reason)."
} finally {
    $receipt.stage=$stage
    [void][IO.Directory]::CreateDirectory($reportDir)
    $receipt | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath (Join-Path $reportDir 'receipt.json') -Encoding utf8
}
