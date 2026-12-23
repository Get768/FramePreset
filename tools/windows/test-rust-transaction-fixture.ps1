[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or -not $env:RUNNER_TEMP -or
    $env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or $env:GITHUB_REF -cne 'refs/heads/rust-transaction-fixture') {
    throw 'Only the disposable standard hosted Windows x64 transaction-fixture branch is supported.'
}
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$receiptPath=Join-Path $env:RUNNER_TEMP 'framepreset-transaction-receipt.json'
if (Test-Path -LiteralPath $receiptPath) { throw 'Refusing to overwrite an existing fixture receipt.' }
$target='x86_64-pc-windows-msvc'; $pin='1.85.1-'+$target
$named='preset_planner::fixture_transaction::tests::actual_windows_locked_node_refuses_apply_and_undo_without_unlock_retry'
$metadataCase='preset_planner::fixture_transaction::fixture_metadata::native::plain_ntfs_stream_and_full_file_id_follow_owned_fixture_replacement'
$metadataEvidence='fixture evidence: NTFS, one unnamed nonempty stream, unchanged plain attribute word, staged full ID and exact bytes verified for apply/undo'
$metadataLimits='not verified: owner/DACL/label, timestamps, complete metadata, handle-relative production publication, crash durability'
$utf8=[Text.UTF8Encoding]::new($false,$true)
$sourcePins=[ordered]@{
    'LICENSE'='6a00aaa3d4cc8fb7b87f259a896c62182ff061d7e7747ca6d7c81558f518a0a6'
    'fixtures/python-093.txt'='326eeaf76e5cbd7832479517815e39cfee18f7ef1fe4b777b5b0bc64d1a5bfe0'
    'src/fixture_metadata.rs'='236e6a0c78d424d83736e0cd73ba11da79fedd89862cb6fc3966fb88e4f81f3d'
    'src/fixture_transaction.rs'='1461c8429193b4520290dcb2064cd4a285e0e5d36f3a8bac27a74ca0af800f5a'
    'src/lib.rs'='fcb086a0ba8a84642f1c562cfd3de60bef9459672ebae8986d613a486c6e7eb8'
    'src/preset_planner.rs'='fa92591488eea6f41ea5ae71f4f7fe4bf2821db995028b388e58bc5cc756da9e'
    'src/preset_planner_tests.rs'='90734d7f2bc926824c0b6a52df6f9ecc18c6cec302f6373ad59d5bc449d3bfd4'
    'src/steam_discovery.rs'='5a7e976b1b686f497f692ecde12eaab0a36c75116e1ccc41ac98dd3a5c7935e1'
}
$allowed=@($sourcePins.Keys)+@('.gitattributes','.github/workflows/test-rust-transaction-fixture.yml','tools/windows/test-rust-transaction-fixture.ps1')
$receipt=[ordered]@{
    status='failed'; diagnosticCode='STARTING'; test=$named; executedNamedTest=$false; sourceAudited=$false
    sourceCommit=[string]$env:GITHUB_SHA; reviewedSourceArchiveSha256='e5e9196380f96704de8731b96b0196d773e01ebf8b1092337c578e777c661cb5'
    runnerImage=[string]$env:ImageVersion; metadataProbe=[ordered]@{test=$metadataCase; status='not-run'; executedNamedTest=$false}
    target=$target; rustToolchain=$pin; nativeDefaultTemp='not-checked'; syntheticOnly=$true
    noElevationRequested=$true; standardUserTokenClaimed=$false; realGameFilesTested=$false; productWritePathTested=$false
}
function Save-Receipt {
    [IO.File]::WriteAllText($receiptPath,($receipt | ConvertTo-Json -Depth 4),$utf8)
}
function Invoke-Bounded([string]$Program,[string[]]$Arguments,[string]$Directory,[int]$Seconds,$ChildEnvironment=@{}) {
    $start=[Diagnostics.ProcessStartInfo]::new(); $start.FileName=$Program; $start.WorkingDirectory=$Directory
    $start.UseShellExecute=$false; $start.CreateNoWindow=$true
    $start.RedirectStandardOutput=$true; $start.RedirectStandardError=$true
    foreach ($arg in $Arguments) { [void]$start.ArgumentList.Add($arg) }
    foreach ($key in $ChildEnvironment.Keys) { $start.Environment[$key]=$ChildEnvironment[$key] }
    $process=[Diagnostics.Process]::Start($start)
    try {
        $out=$process.StandardOutput.ReadToEndAsync(); $err=$process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit($Seconds*1000)) {
            try { $process.Kill($true); [void]$process.WaitForExit(3000) } catch { }
            throw 'The owned fixture tool exceeded its timeout.'
        }
        return @{code=$process.ExitCode; stdout=$out.GetAwaiter().GetResult(); stderr=$err.GetAwaiter().GetResult()}
    } finally { $process.Dispose() }
}
function Get-FirstApplicationPath([string]$Name) {
    # PowerShell can return several Application matches when Git/Rustup appear twice on the runner PATH.
    $resolved=Get-Command -Name $Name -CommandType Application -ErrorAction Stop | Select-Object -First 1
    if ($null -eq $resolved -or -not $resolved.Path -or -not (Test-Path -LiteralPath $resolved.Path -PathType Leaf)) {
        throw 'A required hosted application could not be resolved.'
    }
    return [string]$resolved.Path
}
function Assert-ReviewedGitCheckout([string]$Repository,[string]$ExpectedCommit,[string[]]$Allowed,
    [Collections.IDictionary]$Result,[string]$GitApplication='git.exe') {
    $Result.diagnosticCode='CHECKOUT_GIT_LOOKUP'
    $git=Get-FirstApplicationPath $GitApplication
    $Result.diagnosticCode='CHECKOUT_EXPECTED_COMMIT'
    if ($ExpectedCommit -cnotmatch '^[a-f0-9]{40}$') { throw 'No exact expected Git commit supplied.' }
    $Result.diagnosticCode='CHECKOUT_HEAD_COMMAND'
    $head=Invoke-Bounded $git @('--no-pager','--no-optional-locks','rev-parse','--verify','HEAD') $Repository 15
    if ($head.code -ne 0) { $Result.checkoutGitExitCode=$head.code; throw 'Could not verify the checkout HEAD.' }
    $Result.diagnosticCode='CHECKOUT_HEAD_MISMATCH'
    if ($head.stdout.Trim() -cne $ExpectedCommit) { throw 'Checkout HEAD does not match the selected commit.' }
    $Result.diagnosticCode='CHECKOUT_INDEX_COMMAND'
    $tracked=Invoke-Bounded $git @('--no-pager','--no-optional-locks','ls-files','--stage','--') $Repository 15
    if ($tracked.code -ne 0) { $Result.checkoutGitExitCode=$tracked.code; throw 'Could not inspect the test-only Git index.' }
    $Result.diagnosticCode='CHECKOUT_INDEX_COUNT'
    $files=@($tracked.stdout.TrimEnd("`r","`n") -split '\r?\n')
    $Result.checkoutIndexEntries=$files.Count
    if ($files.Count -ne $Allowed.Count) { throw 'The test-only branch contains an unexpected number of tracked paths.' }
    $Result.diagnosticCode='CHECKOUT_INDEX_PATH_OR_MODE'
    $seen=[Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($row in $files) {
        if ($row -cnotmatch '^100644 [a-f0-9]{40} 0\t([^\r\n]+)$') { throw 'Expected a stage-zero regular text file.' }
        $path=$Matches[1]
        if ($path -cnotin $Allowed -or -not $seen.Add($path)) { throw 'Unexpected or repeated path in the test-only Git index.' }
    }
}
function Assert-ExactRustTestResult([string]$Stdout,[string]$TestName) {
    $text=$Stdout.Replace("`r`n","`n")
    $escaped=[regex]::Escape($TestName)
    if ([regex]::Matches($text,'(?m)^running 1 test[ \t]*$').Count -ne 1 -or
        [regex]::Matches($text,('(?m)^test '+$escaped+' \.\.\. ok[ \t]*$')).Count -ne 1 -or
        [regex]::Matches($text,'(?m)^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+(\.[0-9]+)?s[ \t]*$').Count -ne 1) {
        throw 'Missing the native one-test PASS proof.'
    }
}
function Assert-NtfsMetadataTestResult([string]$Stdout,[string]$TestName,[string]$Evidence,[string]$Limits) {
    $text=$Stdout.Replace("`r`n","`n")
    $prefix='(?:test '+[regex]::Escape($TestName)+' \.\.\. )?'
    $evidenceRow=[regex]::Matches($text,('(?m)^'+$prefix+[regex]::Escape($Evidence)+'$'))
    $limitsRow=[regex]::Matches($text,('(?m)^'+[regex]::Escape($Limits)+'$'))
    if ($evidenceRow.Count -ne 1 -or $limitsRow.Count -ne 1 -or $limitsRow[0].Index -lt $evidenceRow[0].Index) {
        throw 'Missing the native metadata evidence and its limits.'
    }
    # With one test thread, libtest may print its case prefix before the first println.
    $withoutEvidence=$text.Replace($Evidence+"`n",'').Replace($Limits+"`n",'')
    Assert-ExactRustTestResult $withoutEvidence $TestName
}
function Get-RunnerAdministratorRole {
    $identity=$null
    try {
        $identity=[Security.Principal.WindowsIdentity]::GetCurrent()
        $principal=[Security.Principal.WindowsPrincipal]::new($identity)
        if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { return 'enabled' }
        return 'not-enabled'
    } catch { return 'unavailable' }
    finally { if ($identity) { $identity.Dispose() } }
}
function Get-SafeMetadataStage([string]$Stderr) {
    $match=[regex]::Match($Stderr,'(?m)^(before|apply stage|after apply|undo stage|after undo): (?:Synthetic fixture scope or regular-file check failed|(?:GetVolumeInformationByHandleW|FileIdInfo|FileAttributeTagInfo|FileStreamInfo|open owned synthetic leaf|read fixture length|recheck fixture length) failed|Fixed local NTFS with stream enumeration was not established|Unexpected file attribute word or reparse tag|A stable nonzero handle identifier was not established|Exactly one unnamed data stream was not proven)')
    if ($match.Success) { return $match.Groups[1].Value.Replace(' ','-') }
    return 'native-assertion'
}
function Get-RustNativeTemp {
    # Rust 1.85.1 uses this same Win32 call; no TEMP/TMP override and no alternate volume.
    Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
using System.Text;
public static class FramePresetNativeTempPath {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    public static extern uint GetTempPath2W(uint capacity, StringBuilder path);
}
'@
    $buffer=[Text.StringBuilder]::new(261)
    $length=[FramePresetNativeTempPath]::GetTempPath2W([uint32]$buffer.Capacity,$buffer)
    if ($length -eq 0 -or $length -ge $buffer.Capacity) { throw 'Native temporary location could not be enumerated.' }
    return $buffer.ToString()
}
function Test-ExistingLocalNtfsTemp([string]$Path) {
    if (-not $Path -or $Path -cnotmatch '^[A-Za-z]:[\\/]' -or $Path.Length -gt 160) { return $false }
    $full=[IO.Path]::GetFullPath($Path)
    $root=[IO.Path]::GetPathRoot($full)
    $volume=[IO.DriveInfo]::new($root)
    if (-not $volume.IsReady -or $volume.DriveType -ne [IO.DriveType]::Fixed -or $volume.DriveFormat -cne 'NTFS') { return $false }
    for ($cursor=[IO.DirectoryInfo]::new($full); $null -ne $cursor; $cursor=$cursor.Parent) {
        if (-not $cursor.Exists -or ($cursor.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return $false }
    }
    $probe=Join-Path $full ('framepreset-ntfs-fixture-probe-'+[Guid]::NewGuid().ToString('N'))
    $owned=$false
    try {
        if (Test-Path -LiteralPath $probe) { return $false }
        [void][IO.Directory]::CreateDirectory($probe); $owned=$true
        $file=Join-Path $probe 'synthetic.txt'
        $handle=[IO.File]::Open($file,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try { $handle.WriteByte(0) } finally { $handle.Dispose() }
        return $true
    } finally {
        if ($owned) { Remove-Item -LiteralPath $probe -Recurse -Force -ErrorAction Stop }
    }
}

$work=$null; $exit=1
try {
    Assert-ReviewedGitCheckout $repo $env:GITHUB_SHA $allowed $receipt
    $receipt.diagnosticCode='SOURCE_PINS'
    foreach ($name in $sourcePins.Keys) {
        $path=Join-Path $repo $name
        $item=Get-Item -LiteralPath $path
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -cne $sourcePins[$name]) {
            throw 'The source does not match the sealed fixture.'
        }
    }
    $receipt.sourceAudited=$true
    $receipt.administratorRoleInRunnerToken=Get-RunnerAdministratorRole
    $receipt.diagnosticCode='NATIVE_TEMP_PREREQUISITE'
    try {
        # Read the existing temporary location. Do not set TEMP/TMP or redirect the fixture.
        if (-not (Test-ExistingLocalNtfsTemp (Get-RustNativeTemp))) { throw 'Fixed NTFS temporary storage is unavailable.' }
        $receipt.nativeDefaultTemp='fixed-local-NTFS-no-reparse'
    } catch {
        $receipt.status='skipped'; $receipt.nativeDefaultTemp='prerequisite-unavailable'; $exit=77
        throw 'The existing native temporary location cannot safely host the fixture.'
    }
    $receipt.diagnosticCode='TOOLCHAIN'
    $work=Join-Path $env:RUNNER_TEMP ('FramePreset transaction fixture build '+[Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($work)
    $buildEnv=@{
        RUSTUP_HOME=(Join-Path $work 'rustup'); CARGO_HOME=(Join-Path $work 'cargo')
        RUSTUP_DIST_SERVER='https://static.rust-lang.org'; RUSTUP_UPDATE_ROOT='https://static.rust-lang.org/rustup'
    }
    $rustup=Get-FirstApplicationPath 'rustup.exe'
    $install=Invoke-Bounded $rustup @('toolchain','install',$pin,'--profile','minimal','--no-self-update') $work 240 $buildEnv
    if ($install.code -ne 0) { throw 'Pinned Rust toolchain installation failed.' }
    $version=Invoke-Bounded $rustup @('run',$pin,'rustc','--version','--verbose') $work 20 $buildEnv
    if ($version.code -ne 0 -or $version.stdout -cnotmatch '(?m)^release: 1\.85\.1\r?$' -or
        $version.stdout -cnotmatch '(?m)^host: x86_64-pc-windows-msvc\r?$') { throw 'Unexpected Rust compiler or host.' }
    $receipt.diagnosticCode='COMPILE_ISOLATED_TEST'
    $exe=Join-Path $work 'fixture-transaction-tests.exe'
    $compile=Invoke-Bounded $rustup @('run',$pin,'rustc','--edition','2021','--crate-name','framepreset_fixture_only','--test',
        '--target',$target,(Join-Path $repo 'src\lib.rs'),'-o',$exe) $work 90 $buildEnv
    if ($compile.code -ne 0 -or -not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Test-only compilation failed.' }
    $receipt.diagnosticCode='NATIVE_TEST_EXIT'
    $test=Invoke-Bounded $exe @('--exact',$named,'--nocapture','--test-threads=1') $work 25
    if ($test.code -ne 0) { $receipt.nativeTestExitCode=$test.code; throw 'Named fixture did not exit successfully.' }
    $receipt.diagnosticCode='NATIVE_NAMED_PASS'
    Assert-ExactRustTestResult $test.stdout $named
    $receipt.executedNamedTest=$true; $receipt.testsPassed=1
    Write-Output "PASS: $named"
    $receipt.diagnosticCode='NTFS_METADATA_TEST_EXIT'; $receipt.metadataProbe.status='started'
    $metadata=Invoke-Bounded $exe @('--exact',$metadataCase,'--nocapture','--test-threads=1') $work 30
    if ($metadata.code -ne 0) {
        $receipt.metadataProbe.status='failed'; $receipt.metadataProbe.nativeTestExitCode=$metadata.code
        $receipt.metadataProbe.failurePoint=Get-SafeMetadataStage $metadata.stderr
        throw 'The named synthetic NTFS metadata fixture did not exit successfully.'
    }
    $receipt.diagnosticCode='NTFS_METADATA_NAMED_PASS'; $receipt.metadataProbe.status='unqualified'
    Assert-NtfsMetadataTestResult $metadata.stdout $metadataCase $metadataEvidence $metadataLimits
    $receipt.metadataProbe.status='passed'; $receipt.metadataProbe.executedNamedTest=$true
    $receipt.metadataProbe.evidence=$metadataEvidence; $receipt.metadataProbe.limits=$metadataLimits
    $receipt.status='passed'; $receipt.testsPassed=2; $receipt.diagnosticCode='PASS'; $exit=0
    Write-Output "PASS: $metadataCase"
    Write-Output $metadataEvidence
    Write-Output $metadataLimits
} catch {
    Write-Warning "Fixture result: $($receipt.status), stage $($receipt.diagnosticCode)."
} finally {
    Save-Receipt
    try { if ($work -and (Test-Path -LiteralPath $work)) { Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction Stop } }
    catch { Write-Warning 'Disposable compiler scratch cleanup did not complete.' }
}
exit $exit
