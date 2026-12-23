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
$utf8=[Text.UTF8Encoding]::new($false,$true)
$sourcePins=[ordered]@{
    'LICENSE'='6a00aaa3d4cc8fb7b87f259a896c62182ff061d7e7747ca6d7c81558f518a0a6'
    'fixtures/python-093.txt'='326eeaf76e5cbd7832479517815e39cfee18f7ef1fe4b777b5b0bc64d1a5bfe0'
    'src/fixture_transaction.rs'='14fc0fd9acbbcdd6a29da96a646655d472d15a1cf41ac7c595987136e2293aaa'
    'src/lib.rs'='fcb086a0ba8a84642f1c562cfd3de60bef9459672ebae8986d613a486c6e7eb8'
    'src/preset_planner.rs'='fa92591488eea6f41ea5ae71f4f7fe4bf2821db995028b388e58bc5cc756da9e'
    'src/preset_planner_tests.rs'='90734d7f2bc926824c0b6a52df6f9ecc18c6cec302f6373ad59d5bc449d3bfd4'
    'src/steam_discovery.rs'='5a7e976b1b686f497f692ecde12eaab0a36c75116e1ccc41ac98dd3a5c7935e1'
}
$allowed=@($sourcePins.Keys)+@('.gitattributes','.github/workflows/test-rust-transaction-fixture.yml','tools/windows/test-rust-transaction-fixture.ps1')
$receipt=[ordered]@{
    status='failed'; diagnosticCode='STARTING'; test=$named; executedNamedTest=$false; sourceAudited=$false
    sourceCommit=[string]$env:GITHUB_SHA; reviewedSourceArchiveSha256='53dfc021660b2e6db11a73c6efa36fdc9a5f401b81bface1c918fce1a688eb61'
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
        [void]$err.GetAwaiter().GetResult()
        return @{code=$process.ExitCode; stdout=$out.GetAwaiter().GetResult()}
    } finally { $process.Dispose() }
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
    $receipt.diagnosticCode='CHECKOUT'
    $git=(Get-Command git.exe -CommandType Application).Source
    $head=Invoke-Bounded $git @('rev-parse','HEAD') $repo 15
    if ($head.code -ne 0 -or $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$' -or $head.stdout.Trim() -cne $env:GITHUB_SHA) {
        throw 'Checkout does not match the selected commit.'
    }
    $tracked=Invoke-Bounded $git @('ls-files','--') $repo 15
    $files=@($tracked.stdout.Trim() -split '\r?\n')
    if ($tracked.code -ne 0 -or $files.Count -ne $allowed.Count -or @($files | Where-Object { $_ -cnotin $allowed }).Count -ne 0) {
        throw 'The test-only branch contents did not match the reviewed allowlist.'
    }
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
    $rustup=(Get-Command rustup.exe -CommandType Application).Source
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
    $receipt.status='passed'; $receipt.executedNamedTest=$true; $receipt.testsPassed=1; $receipt.diagnosticCode='PASS'; $exit=0
    Write-Output "PASS: $named"
} catch {
    Write-Warning "Fixture result: $($receipt.status), stage $($receipt.diagnosticCode)."
} finally {
    Save-Receipt
    try { if ($work -and (Test-Path -LiteralPath $work)) { Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction Stop } }
    catch { Write-Warning 'Disposable compiler scratch cleanup did not complete.' }
}
exit $exit
