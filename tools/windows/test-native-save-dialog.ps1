[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-preview' -or $env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$' -or -not $env:RUNNER_TEMP) {
    throw 'Use the authorized disposable GitHub-hosted Windows x64 preview runner.'
}
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$pin='1.85.1-x86_64-pc-windows-msvc'; $target='x86_64-pc-windows-msvc'
$name='native::csv_file::native_dialog_tests::native_save_dialog_cancels_without_writes'
$patchHash='f351142b8130f67a68f66c0f8435c697d376e25ace9644f1e761232350ab6935'
$receiptDir=Join-Path $repo 'dist/rust-save-dialog-fixture'
if (Test-Path -LiteralPath $receiptDir) { throw 'Refusing to overwrite an existing dialog test receipt.' }
$utf8=[Text.UTF8Encoding]::new($false,$true)
function Confirm-Canonical([string]$Path,[string]$Sha,[int]$Limit) {
    $item=Get-Item -LiteralPath $Path
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $item.Length -lt 1 -or $item.Length -gt $Limit) { throw 'Unexpected dialog fixture input.' }
    $bytes=$utf8.GetBytes($utf8.GetString([IO.File]::ReadAllBytes($item.FullName)).Replace("`r`n","`n"))
    if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant() -cne $Sha) {
        throw 'Dialog fixture inputs did not match their reviewed source pins.'
    }
    return ,$bytes
}
function Start-Fixture([string]$File,[string[]]$Arguments,[string]$Working,[int]$Seconds,[hashtable]$Environment,[Collections.IDictionary]$NativeTestProof) {
    $info=[Diagnostics.ProcessStartInfo]::new()
    $info.FileName=$File; $info.WorkingDirectory=$Working; $info.UseShellExecute=$false
    $info.RedirectStandardOutput=$true; $info.RedirectStandardError=$true
    foreach ($arg in $Arguments) { [void]$info.ArgumentList.Add($arg) }
    foreach ($key in $Environment.Keys) { $info.Environment[$key]=[string]$Environment[$key] }
    $process=[Diagnostics.Process]::Start($info)
    try {
        $stdout=$process.StandardOutput.ReadToEndAsync(); $stderr=$process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit($Seconds*1000)) {
            try { $process.Kill($true); [void]$process.WaitForExit(3000) } catch { }
            throw 'DIALOG_FIXTURE_PROCESS_TIMEOUT'
        }
        $text=$stdout.GetAwaiter().GetResult(); $errorText=$stderr.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) {
            if ($null -ne $NativeTestProof -and $errorText.Length -le 16384) {
                # Read only one explicitly permitted, path-free Rust cleanup line.
                $messages=[regex]::Matches($errorText,'(?m)^FRAMEPRESET_DIALOG_CLEANUP stage=(cwd-read|cwd-restore|input|sentinel|empty-directory|directory-identity|directory|verify-absence) win32=([0-9]{1,10})\r?$')
                if ($messages.Count -eq 1) {
                    $code=[long]$messages[0].Groups[2].Value
                    if ($code -le [int]::MaxValue) {
                        $NativeTestProof.nativeCleanupFailureStage=$messages[0].Groups[1].Value
                        $NativeTestProof.nativeCleanupWin32=$code
                    }
                }
            }
            throw 'DIALOG_FIXTURE_PROCESS_NONZERO'
        }
        if ($text.Length -gt 16384) { throw 'Unexpected dialog fixture stdout length.' }
        return $text
    } finally { $process.Dispose() }
}
function Assert-DialogProof([string]$Text,[string]$Name,$Proof) {
    $rows=@($Text -split '\r?\n' | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    $Proof.runningOneTestHeaders=@($rows | Where-Object { $_ -ceq 'running 1 test' }).Count
    $Proof.exactNamedTestPasses=@($rows | Where-Object { $_ -ceq "test $Name ... ok" }).Count
    $Proof.exactOnePassSummaries=@($rows | Where-Object {
        $_ -cmatch '^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+(\.[0-9]+)?s$'
    }).Count
    if ($rows.Count -ne 3 -or $rows[0] -cne 'running 1 test' -or
        $rows[1] -cne "test $Name ... ok" -or $Proof.exactOnePassSummaries -ne 1 -or
        $Proof.runningOneTestHeaders -ne 1 -or $Proof.exactNamedTestPasses -ne 1) {
        throw 'DIALOG_FIXTURE_NAMED_LIBTEST_PROOF_MISSING'
    }
}
function Get-ProfileEntryHint([string]$Parent,[string]$Entry,[bool]$Directory,[bool]$Reparse) {
    # Never emit a filename supplied by Windows. Emit only exact, preselected leaf
    # classifications inside this newly created throwaway profile.
    $scope=if (-not $Parent) {'profile-root'} elseif ($Parent -ieq 'Microsoft') {'microsoft'}
        elseif ($Parent -ieq 'Microsoft/Windows') {'windows'} elseif ($Parent -ieq 'Microsoft/Windows/Explorer') {'explorer'}
        else {throw 'DIALOG_FIXTURE_UNEXPECTED_FOOTPRINT'}
    $kind=if ($Reparse) {'reparse'} elseif ($Directory) {'directory'} else {'file'}
    $label='unrecognized'
    if ($scope -eq 'windows') {
        $hints=@{
            inetcache='windows-inet-cache'; inetcookies='windows-inet-cookies'
            history='windows-history'; recent='windows-recent'; caches='windows-caches'; shell='windows-shell'
            notifications='windows-notifications'; webcache='windows-web-cache'; 'Temporary Internet Files'='windows-temporary-internet-files'
        }
        if ($hints.ContainsKey($Entry)) { $label=$hints[$Entry] }
    } elseif ($scope -eq 'explorer' -and $Entry -ieq 'ExplorerStartupLog.etl') {
        $label='explorer-startup-log'
    } elseif ($scope -eq 'profile-root' -and $Entry -ieq 'IconCache.db') {
        $label='icon-cache-root'
    } elseif ($scope -eq 'microsoft' -and $Entry -ieq 'CLR_v4.0') {
        $label='microsoft-clr-cache'
    }
    return [ordered]@{location=$scope; type=$kind; knownLeafHint=$label}
}
function Read-FixtureTempHints([object[]]$Fixtures) {
    # A fixture name comes from the test's own fixed prefix and hexadecimal token.
    # Inspect entry names/types only, never contents or targets, and never recurse.
    $results=@()
    foreach ($fixture in @($Fixtures | Select-Object -First 4)) {
        $plain=$fixture.PSIsContainer -and -not ($fixture.Attributes -band [IO.FileAttributes]::ReparsePoint)
        $recognized=$fixture.Name -cmatch '^FramePreset-summary-test-[a-f0-9]+-[a-f0-9]+-[a-f0-9]+$'
        $hint=[ordered]@{ordinaryOwnedNameDirectory=($plain -and $recognized)}
        if ($plain -and $recognized) {
            $entries=@(Get-ChildItem -LiteralPath $fixture.FullName -Force | Select-Object -First 17)
            $hint.entryCountCapped=$entries.Count; $hint.truncated=$entries.Count -gt 16
            $hint.inputFiles=0; $hint.sentinelFiles=0; $hint.outputFiles=0; $hint.stagingFiles=0; $hint.otherEntries=0
            foreach ($entry in @($entries | Select-Object -First 16)) {
                if ($entry.PSIsContainer -or ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                    $hint.otherEntries++; continue
                }
                if ($entry.Name -ceq 'Synthetic frames.csv') {$hint.inputFiles++}
                elseif ($entry.Name -ceq 'Existing summary.txt') {$hint.sentinelFiles++}
                elseif ($entry.Name -ceq 'Сводка FramePreset.txt') {$hint.outputFiles++}
                elseif ($entry.Name -cmatch '^\.framepreset-summary-[a-f0-9]+-[a-f0-9]+-[a-f0-9]+\.tmp$') {$hint.stagingFiles++}
                else {$hint.otherEntries++}
            }
        }
        $results+=@($hint)
    }
    return $results
}
function Read-IsolatedProfileFootprint([string]$Profile) {
    # The independent stock control observed this exact empty path in all four
    # dialog cases, but not without a dialog. No link, sibling, or child is allowed.
    $prefix=''; $directory=$Profile; $depth=0; $other=0; $hints=@()
    foreach ($wanted in @('Microsoft','Windows','Caches')) {
        $node=$null
        $entries=@(Get-ChildItem -LiteralPath $directory -Force | Select-Object -First 17)
        if ($entries.Count -gt 16) { throw 'DIALOG_FIXTURE_UNEXPECTED_FOOTPRINT' }
        foreach ($candidate in $entries) {
            $reparse=[bool]($candidate.Attributes -band [IO.FileAttributes]::ReparsePoint)
            if ($candidate.Name -ieq $wanted -and $candidate.PSIsContainer -and -not $reparse -and $null -eq $node) {
                $node=$candidate
            } else {
                if ($hints.Count -lt 8) {$hints+=@(Get-ProfileEntryHint $prefix $candidate.Name $candidate.PSIsContainer $reparse)}
                $other++
            }
        }
        if ($null -eq $node) { break }
        $depth++
        $directory=$node.FullName
        $prefix=if ($prefix) {"$prefix/$wanted"} else {$wanted}
    }
    if ($depth -eq 3) {
        # Inspect presence only. Do not read contents, traverse children, or expose names.
        if (@(Get-ChildItem -LiteralPath $directory -Force | Select-Object -First 1).Count -ne 0) {
            $other++
            if ($hints.Count -lt 8) {$hints+=@([ordered]@{location='windows-caches';type='entry';knownLeafHint='unclassified'})}
        }
    } elseif ($depth -ne 0) {
        # A partial shell-profile tree is not the independently proven exact shape.
        $other++
    }
    return [ordered]@{shell=$(if ($depth -eq 3 -and $other -eq 0) {3} else {0}); unexpected=$other; unexpectedHints=$hints}
}
$proof=[ordered]@{
    schema=1; sourceCommit=$env:GITHUB_SHA; runnerImage=[string]$env:ImageVersion; status='failed'; stage='checkout'
    test=$name; rustToolchain=$pin; reviewedPatchSha256=$patchHash; nativeSaveDialogCancelVerified=$false
    testBinaryOnly=$true; packagedExecutableExercised=$false; selectedFilePathTested=$false; realUserFilesTested=$false
}
try {
    $git=(Get-Command git.exe -CommandType Application | Select-Object -First 1).Source
    $head=(Start-Fixture $git @('rev-parse','HEAD') $repo 10 @{}).Trim()
    if ($head -cne $env:GITHUB_SHA) { throw 'Unreviewed source commit.' }
    $proof.stage='audit-patch'
    $bytes=Confirm-Canonical (Join-Path $PSScriptRoot 'native-save-dialog-test.patch') $patchHash 15000
    if ($bytes.Length -ne 13035) { throw 'Unexpected dialog fixture patch length.' }
    # The package build uses the unpatched source. Only this test-only copy receives the verified patch.
    if (-not [Environment]::UserInteractive) {
        $proof.status='skipped'; $proof.stage='host-prerequisite'; $proof.reason='The runner window station is not interactive.'
    } else {
        $root=Join-Path $env:RUNNER_TEMP ('FramePreset Save Dialog Check '+[Guid]::NewGuid().ToString('N'))
        $tree=Join-Path $root 'Test source'; $profile=Join-Path $root 'LocalAppData'; $temp=Join-Path $root 'Temp'
        foreach ($dir in @($tree,$profile,$temp)) { [void][IO.Directory]::CreateDirectory($dir) }
        foreach ($part in @('src','examples','fixtures')) {
            Copy-Item -LiteralPath (Join-Path $repo $part) -Destination $tree -Recurse
        }
        [void][IO.Directory]::CreateDirectory((Join-Path $tree 'docs'))
        $source='src/native/csv_file.rs'; $doc='docs/CSV.md'
        [IO.File]::WriteAllBytes((Join-Path $tree $source),(Confirm-Canonical (Join-Path $repo $source) '3086914a33752daf154bb6f2bb22bf25edf1ba0049dafa2df1c3918954dcd4da' 16000))
        [IO.File]::WriteAllBytes((Join-Path $tree $doc),(Confirm-Canonical (Join-Path $repo $doc) 'b7b139541ac1df88d27517e4463b9bb030ae461f27284112c3faa34b1ec4f13d' 4300))
        $patch=Join-Path $root 'reviewed.patch'; [IO.File]::WriteAllBytes($patch,$bytes)
        $files=(Start-Fixture $git @('apply','--numstat',$patch) $tree 10 @{}).Trim() -split '\r?\n'
        if ($files.Count -ne 2 -or $files[0] -cnotmatch '^1\t0\tdocs/CSV\.md$' -or
            $files[1] -cnotmatch '^165\t2\tsrc/native/csv_file\.rs$') { throw 'Unexpected patch scope.' }
        [void](Start-Fixture $git @('apply','--check',$patch) $tree 10 @{})
        [void](Start-Fixture $git @('apply',$patch) $tree 10 @{})
        [void](Confirm-Canonical (Join-Path $tree $source) '0295e3661089ac01709b6cb8d9ffae6c0c52e5a587906523a04c039e6c98fa0e' 23000)
        [void](Confirm-Canonical (Join-Path $tree $doc) '2608271b0b18d68b714ee9bb9582767b8a8e90e73d37dd03705bb7e20c0dc40e' 5000)
        $proof.stage='pinned-toolchain'
        $rustup=(Get-Command rustup.exe -CommandType Application | Select-Object -First 1).Source
        # No compiler setup or secrets are shared with the package step.
        $rustEnv=@{RUSTUP_HOME=(Join-Path $root 'rustup'); CARGO_HOME=(Join-Path $root 'cargo');
            RUSTUP_DIST_SERVER='https://static.rust-lang.org'; RUSTUP_UPDATE_ROOT='https://static.rust-lang.org/rustup'; CARGO_PKG_VERSION='0.1.7'}
        [void](Start-Fixture $rustup @('toolchain','install',$pin,'--profile','minimal','--no-self-update') $tree 105 $rustEnv)
        $identity=(Start-Fixture $rustup @('run',$pin,'rustc','--version','--verbose') $tree 10 $rustEnv).Replace("`r`n","`n")
        if ($identity -cnotmatch '(?m)^release: 1\.85\.1$' -or $identity -cnotmatch '(?m)^host: x86_64-pc-windows-msvc$') {
            throw 'Unexpected dialog fixture compiler.'
        }
        $proof.stage='compile'
        $exe=Join-Path $root 'native-save-dialog-fixture-tests.exe'
        [void](Start-Fixture $rustup @('run',$pin,'rustc','--edition=2021','--target',$target,'-C','target-feature=+crt-static',
            '--test','src/main.rs','-o',$exe) $tree 45 $rustEnv)
        $proof.stage='actual-modal-cancel'
        $result=Start-Fixture $exe @('--exact',$name,'--ignored','--nocapture','--test-threads=1') $root 30 @{
            LOCALAPPDATA=$profile; TMP=$temp; TEMP=$temp
        } $proof
        $proof.stage='native-libtest-proof'
        $proof.nativeTestExitedZero=$true
        Assert-DialogProof $result $name $proof
        $proof.exactNativeTestPassed=$true
        $proof.ownProcessCdnInitDoneAndCancelQueued=$true
        $proof.ownedFixtureBytesAndExplicitTeardownVerified=$true
        $proof.stage='isolated-footprint'
        # The named Rust test checks unchanged owned fixture bytes before teardown.
        $profileEntries=@(Get-ChildItem -LiteralPath $profile -Force)
        $tempEntries=@(Get-ChildItem -LiteralPath $temp -Force)
        $appEntries=@($profileEntries | Where-Object { $_.Name -like 'FramePreset*' })
        $fixtureEntries=@($tempEntries | Where-Object { $_.Name -like 'FramePreset-summary-test-*' })
        $proof.appProfileEntries=$appEntries.Count; $proof.appTempFixturesRemaining=$fixtureEntries.Count
        $proof.otherIsolatedTempEntries=$tempEntries.Count-$fixtureEntries.Count
        $footprint=Read-IsolatedProfileFootprint $profile
        $proof.knownShellCacheEntries=$footprint.shell; $proof.unexpectedProfileEntries=$footprint.unexpected
        $proof.provenEmptyStockCachePath=($footprint.shell -eq 3)
        $proof.independentStockControlRunId=51530877536
        $proof.independentStockControlCommit='1f0fccf19d573639a92f27ede533a3a8599436ca'
        $proof.unexpectedProfileEntryHints=@($footprint.unexpectedHints)
        $proof.ownedTempFixtureHints=@(Read-FixtureTempHints $fixtureEntries)
        if ($appEntries.Count -ne 0 -or $fixtureEntries.Count -ne 0) { throw 'DIALOG_FIXTURE_APP_ARTIFACTS_REMAIN' }
        if ($footprint.unexpected -ne 0 -or $tempEntries.Count -ne 0) { throw 'DIALOG_FIXTURE_UNEXPECTED_FOOTPRINT' }
        $proof.status='passed'; $proof.stage='finished'; $proof.nativeSaveDialogCancelVerified=$true
    }
} catch {
    $proof.reason=if ($_.Exception.Message -in @('DIALOG_FIXTURE_PROCESS_TIMEOUT','DIALOG_FIXTURE_PROCESS_NONZERO','DIALOG_FIXTURE_APP_ARTIFACTS_REMAIN',
        'DIALOG_FIXTURE_UNEXPECTED_FOOTPRINT','DIALOG_FIXTURE_NAMED_LIBTEST_PROOF_MISSING')) {
        $_.Exception.Message
    } else {'DIALOG_FIXTURE_ASSERTION_FAILED'}
    throw "Native Save dialog verification failed at $($proof.stage): $($proof.reason)."
} finally {
    [void][IO.Directory]::CreateDirectory($receiptDir)
    $proof | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $receiptDir 'native-save-dialog-receipt.json') -Encoding utf8
}
