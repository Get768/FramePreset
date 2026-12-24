[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-comparison-wip' -or $env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$' -or -not $env:RUNNER_TEMP) { throw 'HOST_GUARD' }
$repository=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../..')).Path
$base='7cfc34e0c2f389cffbcd8a25c6bd3037140cdae2'
$target='x86_64-pc-windows-msvc'; $pin="1.85.1-$target"
$watchdog=30
$utf8=[Text.UTF8Encoding]::new($false,$true)
$stage='checkout'
$receipt=[ordered]@{
    schema=1; sourceCommit=$env:GITHUB_SHA; reviewedBase=$base; runnerImage=[string]$env:ImageVersion
    originalReviewedSourceArchiveSha256='cf61aefd42bbdfb5a2a1e37a86a9109c73d011099d2ff25bda3f71cf73a08e23'
    rustToolchain=$pin; status='failed'; stage=$stage; noElevationRequested=$true
    externalArtifactsUploaded=$false; noPackageOrInstallerQualification=$true
    realFilesOrGamesTested=$false; liveCaptureTested=$false; nativePickersTested=$false; priorSaveDialogTestReexecuted=$false
}
$sourcePins=[ordered]@{
    'README.md'='847b9207e823ded40a6a182d7be15a8e6e0ba77fd985d7873dbf27b210298f27'
    'docs/COMPARE.md'='e9bd2c46d95c2647c3125981500505fd0d61b235ba4d10025eb85bc80fc7f41c'
    'docs/CSV.md'='1df8d1da449260849c01005524366fb40faed566c5d7ca4fe22b7caf66764fbb'
    'examples/synthetic-compare-after.csv'='23388bd287b73bf25c1268b9b2b044b117a92c863b37548fea41a99db2605231'
    'examples/synthetic-compare-before.csv'='c5703b22c0da084fb1965bc00fc41301bbb3740d36f6bc2724a4ab52d616d3e2'
    'src/compare_copy.rs'='c53e52a59eb45b7ea88b24c0332de8e0ae6b3d73bc45d9e04003af96e678a3a2'
    'src/frame_analysis.rs'='fbeb3e898f59baa49161c784a34cefb9969cf33187e5f951193cf9bca2383b09'
    'src/frame_analysis/compare.rs'='0811380f7797bc1c20fe0b2bad6f9a68a5e21e2c5fd301743454e26fc4ebd40e'
    'src/main.rs'='6af4a98ec73d10d30a48b2093727530e099ca1abeef68b2721ea89d079aa78e3'
    'src/native/compare_ui.rs'='fb1b5b02f199cc14d198abf444a4ab50a924b02f2e34588d4d712b1790ef00be'
    'src/native/csv_file.rs'='3e2718c3bac24b960ac2ad39c4344d40f676595e4967ae881b0e6efa58a10cec'
    'src/native/csv_ui.rs'='b10e9fb42bad1e98bed48b6693b5b85912430f383fbfb1a48ae3a4c210c48e86'
    'src/native/mod.rs'='9d59e4b9d6bb39123b9c36ffe8d849d0cadf9c91527740882461df29f6b6ac39'
    'src/native/steam_ui.rs'='8905ab4d6e8e4f0cdabe8030ed020dda7c2b80fa1fc5f1554074fb1e8f7058a7'
}
function Hash-Bytes([byte[]]$B) { [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($B)).ToLowerInvariant() }
function Read-Pin([string]$File,[string]$Sha) {
    $fileInfo=Get-Item -LiteralPath $File
    if ($fileInfo.PSIsContainer -or ($fileInfo.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $fileInfo.Length -lt 1 -or $fileInfo.Length -gt 65536) { throw 'SOURCE_NOT_PLAIN' }
    $bytes=$utf8.GetBytes(($utf8.GetString([IO.File]::ReadAllBytes($fileInfo.FullName)) -creplace '\r\n',[string][char]10))
    if ((Hash-Bytes $bytes) -cne $Sha) { throw 'SOURCE_PIN' }
    return ,$bytes
}
function Start-Checked([string]$File,[string[]]$Arguments,[string]$Directory,[int]$Seconds,[hashtable]$Environment,[int]$Expected=0) {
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
        if (-not [Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($stdout,$stderr),3000)) { throw 'OWN_PROCESS_OUTPUT_LIMIT' }
        $out=$stdout.GetAwaiter().GetResult(); $discard=$stderr.GetAwaiter().GetResult()
        if ($process.ExitCode -ne $Expected) {
            $receipt.actualExitCode=$process.ExitCode; $receipt.expectedExitCode=$Expected
            throw 'OWN_PROCESS_UNEXPECTED_EXIT'
        }
        if ($out.Length -gt 16384) { throw 'OWN_PROCESS_OUTPUT_LIMIT' }
        return $out
    } finally { $process.Dispose() }
}
function Assert-PlainDirectory([string]$Path) {
    $item=Get-Item -LiteralPath $Path
    if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'UNSAFE_FIXTURE_DIRECTORY'
    }
}
function New-OwnDirectory([string]$Path) {
    if (Test-Path -LiteralPath $Path) { throw 'FIXTURE_ALREADY_EXISTS' }
    [void][IO.Directory]::CreateDirectory($Path)
    Assert-PlainDirectory $Path
}
function New-Case([string]$Child) {
    $run=Join-Path $scratch $Child
    $temp=Join-Path $run 'Temp'; $profile=Join-Path $run 'LocalAppData'
    foreach ($dir in @($run,$temp,$profile)) { New-OwnDirectory $dir }
    return [ordered]@{path=$run; temp=$temp; profile=$profile; environment=@{LOCALAPPDATA=$profile; TMP=$temp; TEMP=$temp}}
}
function Assert-CaseUnchanged($Case) {
    foreach ($dir in @($Case.temp,$Case.profile)) {
        Assert-PlainDirectory $dir
        if (@(Get-ChildItem -LiteralPath $dir -Force | Select-Object -First 1).Count) { throw 'ISOLATED_CASE_WROTE_FILES' }
    }
    $roots=@(Get-ChildItem -LiteralPath $Case.path -Force | Select-Object -First 3)
    if ($roots.Count -ne 2 -or @($roots | Where-Object { $_.Name -cnotin @('LocalAppData','Temp') -or
        -not $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) }).Count) { throw 'ISOLATED_CASE_WROTE_FILES' }
}
function Assert-Fixtures($Stage) {
    $entries=@(Get-ChildItem -LiteralPath $Stage -Force | Select-Object -First 3)
    if ($entries.Count -ne 2) { throw 'FIXTURE_GRAPH_CHANGED' }
    foreach ($one in $fixtureFiles.Keys) {
        $item=Get-Item -LiteralPath $one
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $item.Length -ne $fixtureFiles[$one].length -or (Hash-Bytes ([IO.File]::ReadAllBytes($one))) -cne $fixtureFiles[$one].sha) {
            throw 'FIXTURE_BYTES_CHANGED'
        }
    }
}
try {
    $git=(Get-Command git.exe -CommandType Application | Select-Object -First 1).Source
    if ((Start-Checked $git @('rev-parse','HEAD') $repository 10 @{}).Trim() -cne $env:GITHUB_SHA -or
        (Start-Checked $git @('rev-parse','HEAD^') $repository 10 @{}).Trim() -cne '4640887088e9000ec04e7bd0f2e0559eb841a7a9') { throw 'CHECKOUT_IDENTITY' }
    $paths=@((Start-Checked $git @('diff','--name-only',$base,'HEAD','--') $repository 10 @{}).Trim() -split '\r?\n')
    $allow=@($sourcePins.Keys)+@('.github/workflows/test-comparison-wip.yml','tools/windows/comparison-wip/test.ps1','tools/windows/comparison-wip/identity-fixture.rs','docs/COMPARATIVE-DESIGN.md')
    if ($paths.Count -ne $allow.Count -or @($paths | Where-Object {$_ -cnotin $allow}).Count) { throw 'CHECKOUT_SCOPE' }
    $canonical=@{}
    foreach ($relative in $sourcePins.Keys) { $canonical[$relative]=Read-Pin (Join-Path $repository $relative) $sourcePins[$relative] }
    $receipt.applicationPathsVerified=$sourcePins.Count
    $principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    $receipt.administratorRoleInInheritedRunnerToken=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if (-not [Environment]::UserInteractive) {
        $stage='host-prerequisite'; $receipt.status='skipped'; $receipt.reason='WINDOW_STATION_NOT_INTERACTIVE'
    } else {
        $stage='fixtures'
        $tmpRoot=(Get-Item -LiteralPath $env:RUNNER_TEMP).FullName
        $disk=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($tmpRoot))
        if ($disk.DriveType -ne [IO.DriveType]::Fixed -or $disk.DriveFormat -cne 'NTFS') { throw 'LOCAL_NTFS_REQUIRED' }
        for ($dir=[IO.DirectoryInfo]::new($tmpRoot); $null -ne $dir; $dir=$dir.Parent) { Assert-PlainDirectory $dir.FullName }
        $scratch=Join-Path $tmpRoot ('FramePreset comparison '+[guid]::NewGuid().ToString('N'))
        $copied=Join-Path $scratch 'Pinned application'; $fixtureRoot=Join-Path $scratch 'Immutable fixtures'
        foreach ($dir in @($scratch,$copied,$fixtureRoot)) { New-OwnDirectory $dir }
        foreach ($part in @('src','examples','fixtures')) { Copy-Item -LiteralPath (Join-Path $repository $part) -Destination $copied -Recurse }
        foreach ($part in $sourcePins.Keys) {
            if ($part.StartsWith('src/') -or $part.StartsWith('examples/')) {
                [IO.File]::WriteAllBytes((Join-Path $copied $part),[byte[]]$canonical[$part])
            }
        }
        $before=Join-Path $fixtureRoot 'До изменения.csv'; $after=Join-Path $fixtureRoot 'После изменения.csv'
        $beforeRel='examples/synthetic-compare-before.csv'; $afterRel='examples/synthetic-compare-after.csv'
        [IO.File]::WriteAllBytes($before,[byte[]]$canonical[$beforeRel]); [IO.File]::WriteAllBytes($after,[byte[]]$canonical[$afterRel])
        $fixtureFiles=[ordered]@{}; $fixtureFiles[$before]=@{length=2399;sha=$sourcePins[$beforeRel]}; $fixtureFiles[$after]=@{length=5023;sha=$sourcePins[$afterRel]}
        Assert-Fixtures $fixtureRoot
        $stage='compiler'
        $rustup=(Get-Command rustup.exe -CommandType Application | Select-Object -First 1).Source
        $rustEnv=@{RUSTUP_HOME=(Join-Path $scratch 'rustup'); CARGO_HOME=(Join-Path $scratch 'cargo');
            RUSTUP_DIST_SERVER='https://static.rust-lang.org'; RUSTUP_UPDATE_ROOT='https://static.rust-lang.org/rustup'; CARGO_PKG_VERSION='0.1.7'}
        [void](Start-Checked $rustup @('toolchain','install',$pin,'--profile','minimal','--no-self-update') $scratch 110 $rustEnv)
        $identity=(Start-Checked $rustup @('run',$pin,'rustc','--version','--verbose') $scratch 10 $rustEnv) -creplace '\r\n',[string][char]10
        if ($identity -cnotmatch '(?m)^release: 1\.85\.1$' -or $identity -cnotmatch '(?m)^host: x86_64-pc-windows-msvc$') { throw 'COMPILER_PIN' }
        $exe=Join-Path $scratch 'FramePreset.exe'
        [void](Start-Checked $rustup @('run',$pin,'rustc','--edition=2021','--target',$target,'-C','opt-level=2','-C','target-feature=+crt-static',
            'src/main.rs','-o',$exe) $copied 75 $rustEnv)
        $stage='gui-fixtures'
        $checks=@([ordered]@{name='portable-self-test';args=@('--compare-self-test');expected=0},
            [ordered]@{name='normal-comparison-en';args=@('--compare-gui-smoke',$before,$after,'--language','en-US');expected=0},
            [ordered]@{name='normal-comparison-ru';args=@('--compare-gui-smoke',$before,$after,'--language','ru');expected=0},
            [ordered]@{name='same-path-gui-negative';args=@('--compare-gui-smoke',$before,$before);expected=3})
        $receipt.entryPointChecks=@()
        foreach ($test in $checks) {
            $stage=$test.name; $case=New-Case $test.name
            [void](Start-Checked $exe $test.args $case.path $watchdog $case.environment $test.expected)
            Assert-CaseUnchanged $case; Assert-Fixtures $fixtureRoot
            $receipt.entryPointChecks+=@([ordered]@{case=$test.name; exit=$test.expected; isolatedFixtureUnchanged=$true})
        }
        $stage='native-explicit-same-identity'
        # Append only in the scratch test copy, after the exact unmodified GUI build.
        $file=Join-Path $copied 'src/native/csv_file.rs'
        $overlay=Read-Pin (Join-Path $PSScriptRoot 'identity-fixture.rs') '96e0103d6c4afb870695db8eba682bbb4e56fedf67dbbb5cd81276f22bbbdfe3'
        [IO.File]::AppendAllText($file,[string][char]10+$utf8.GetString($overlay),$utf8)
        $testExe=Join-Path $scratch 'NativeCompareIdentityFixture.exe'
        [void](Start-Checked $rustup @('run',$pin,'rustc','--edition=2021','--target',$target,'--test',
            '-C','target-feature=+crt-static','src/main.rs','-o',$testExe) $copied 70 $rustEnv)
        $name='native::csv_file::hosted_compare_identity::same_identity_refused_equal_bytes_on_distinct_files_compare'
        $case=New-Case 'native identity case'
        $out=Start-Checked $testExe @('--exact',$name,'--ignored','--test-threads=1') $case.path $watchdog $case.environment
        $lines=@($out -split '\r?\n' | ForEach-Object {$_.Trim()} | Where-Object {$_})
        if ($lines.Count -ne 3 -or $lines[0] -cne 'running 1 test' -or $lines[1] -cne "test $name ... ok" -or
            $lines[2] -cnotmatch '^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+(\.[0-9]+)?s$') {
            throw 'MISSING_EXACT_IDENTITY_PROOF'
        }
        Assert-CaseUnchanged $case; Assert-Fixtures $fixtureRoot
        $receipt.identityProof=[ordered]@{test=$name;samePathRejectedAsSameFile=$true;hardLinkRejectedAsSameFile=$true;
            distinctEqualBytesAccepted=$true;inputBytesUnchanged=$true;isolatedTempAndProfileEmpty=$true}
        $receipt.fixtureMetrics=[ordered]@{samples=@(50,100);presentCallsPerSecond=@(10,20);p95Milliseconds=@(100,50);
            applicationAndRuntimeMetadataMatched=$true;displayFpsClaimed=$false}
        $receipt.status='passed'; $stage='finished'
    }
} catch {
    $known=@('CHECKOUT_IDENTITY','CHECKOUT_SCOPE','OWN_PROCESS_TIMEOUT','OWN_PROCESS_UNEXPECTED_EXIT','OWN_PROCESS_OUTPUT_LIMIT',
        'LOCAL_NTFS_REQUIRED','SOURCE_PIN','SOURCE_NOT_PLAIN','UNSAFE_FIXTURE_DIRECTORY','ISOLATED_CASE_WROTE_FILES',
        'FIXTURE_ALREADY_EXISTS','COMPILER_PIN','FIXTURE_GRAPH_CHANGED','FIXTURE_BYTES_CHANGED','MISSING_EXACT_IDENTITY_PROOF')
    $receipt.reason=if ($_.Exception.Message -cin $known) {$_.Exception.Message} else {'BOUNDED_COMPARISON_ASSERTION_FAILED'}
    throw "Comparison WIP test failed at $stage : $($receipt.reason)."
} finally {
    $receipt.stage=$stage
    $json=$receipt | ConvertTo-Json -Compress -Depth 7
    Write-Output "FRAMEPRESET_COMPARISON_WIP_RECEIPT $json"
}
