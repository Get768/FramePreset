# Native MSVC fixture, never works on an installed game or a supplied path.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/stk-transaction-ntfs-wip' -or -not $env:RUNNER_TEMP) { throw 'Incorrect fixture lane.' }
$reviewed='183cf1a9371afb4bede794f45cbd46d17191c9ea'
git merge-base --is-ancestor $reviewed HEAD
if ($LASTEXITCODE -ne 0 -or (git rev-parse HEAD) -cne $env:GITHUB_SHA) { throw 'Unexpected checkout.' }
$paths = @(git diff --name-only $reviewed HEAD | Sort-Object -CaseSensitive)
$allowed=@('.github/workflows/test-stk-transaction.yml','Cargo.lock','Cargo.toml','preview-rust/Cargo.lock','preview-rust/Cargo.toml','preview-rust/README.md','preview-rust/src/lib.rs','STK-TRANSACTION.md','src/fixture_stk_tests.rs','src/fixture_transaction.rs','tools/windows/test-stk-transaction.ps1')
if (Compare-Object $allowed $paths -CaseSensitive) { throw 'Unexpected changed paths.' }
$volume=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($env:RUNNER_TEMP))
if ($volume.DriveType -ne [IO.DriveType]::Fixed -or $volume.DriveFormat -cne 'NTFS') { throw 'Need fixed NTFS fixture volume.' }
$root=Join-Path $env:RUNNER_TEMP ('FramePreset typed XML '+[Guid]::NewGuid().ToString('N'))
if (Test-Path -LiteralPath $root) { throw 'Fixture directory already exists.' }
[void][IO.Directory]::CreateDirectory($root)
$oldTemp=$env:TEMP; $oldTmp=$env:TMP
$pin='1.85.1-x86_64-pc-windows-msvc'
try {
    rustup toolchain install $pin --profile minimal
    if ($LASTEXITCODE -ne 0) { throw 'Pinned toolchain unavailable.' }
    $env:TEMP=$root; $env:TMP=$root
    $output = @(cargo "+$pin" test --locked --lib fixture_stk_tests -- --test-threads=1)
    if ($LASTEXITCODE -ne 0) { $output | Write-Output; throw 'Native typed XML tests did not pass.' }
    $output | Write-Output
    $testLines=@($output | Where-Object { $_ -match '^test preset_planner::fixture_transaction::fixture_stk_tests::stk_[a-z0-9_]+ \.\.\. ok$' })
    $lockLine=@($testLines | Where-Object { $_ -match '::stk_actual_held_handle_refuses_without_retry_and_preserves_owned_snapshots ' })
    if ($testLines.Count -ne 7 -or $lockLine.Count -ne 1 -or
        -not ($output -match '^test result: ok\. 7 passed; 0 failed; 0 ignored;')) { throw 'Expected exactly all seven named XML tests.' }
    if (@(Get-ChildItem -LiteralPath $root -Force).Count -ne 0) { throw 'Fixture temp residue.' }
    $principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    [ordered]@{
        status='passed'; revision=$env:GITHUB_SHA; filesystem='NTFS'; rustToolchain=$pin; namedTests=$testLines.Count
        syntheticOnly=$true; realGameFilesTested=$false; productWritePathTested=$false; powerLossTested=$false
        inheritedAdminRole=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $env:RUNNER_TEMP 'framepreset-typed-xml-receipt.json') -Encoding utf8
} finally {
    $env:TEMP=$oldTemp; $env:TMP=$oldTmp
    Remove-Item -LiteralPath $root -Recurse -Force
}
