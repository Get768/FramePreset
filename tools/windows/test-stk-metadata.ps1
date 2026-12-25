# Native MSVC fixture, never works on an installed game or a supplied path.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/stk-metadata-ntfs-wip' -or -not $env:RUNNER_TEMP) { throw 'Incorrect fixture lane.' }
$reviewed='222d07a4005351946f719f616a70e84d2ba511d2'
git merge-base --is-ancestor $reviewed HEAD
if ($LASTEXITCODE -ne 0 -or (git rev-parse HEAD) -cne $env:GITHUB_SHA) { throw 'Unexpected checkout.' }
$paths = @(git diff --name-only $reviewed HEAD | Sort-Object -CaseSensitive)
$allowed=@('.github/workflows/test-stk-metadata.yml','src/fixture_metadata.rs','tools/windows/test-stk-metadata.ps1')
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
    $output = @(cargo "+$pin" test --locked --lib typed_xml_metadata_ -- --test-threads=1)
    if ($LASTEXITCODE -ne 0) { $output | Write-Output; throw 'Native typed XML tests did not pass.' }
    $output | Write-Output
    $testLines=@($output | Where-Object { $_ -match '^test preset_planner::fixture_transaction::fixture_metadata::native::typed_xml_metadata_[a-z0-9_]+ \.\.\. ok$' })
    $plain=@($testLines | Where-Object { $_ -match '::typed_xml_metadata_plain_roundtrip_preserves_supported_stream_shape ' })
    $named=@($testLines | Where-Object { $_ -match '::typed_xml_metadata_declines_named_stream_before_any_replacement ' })
    if ($testLines.Count -ne 2 -or $plain.Count -ne 1 -or $named.Count -ne 1 -or
        -not ($output -match '^test result: ok\. 2 passed; 0 failed; 0 ignored;')) { throw 'Expected both exact named stream tests.' }
    if (@(Get-ChildItem -LiteralPath $root -Force).Count -ne 0) { throw 'Fixture temp residue.' }
    $principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    [ordered]@{
        status='passed'; revision=$env:GITHUB_SHA; filesystem='NTFS'; rustToolchain=$pin; namedTests=$testLines.Count
        syntheticOnly=$true; realGameFilesTested=$false; productWritePathTested=$false; powerLossTested=$false
        inheritedAdminRole=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $env:RUNNER_TEMP 'framepreset-typed-xml-stream-receipt.json') -Encoding utf8
} finally {
    $env:TEMP=$oldTemp; $env:TMP=$oldTmp
    Remove-Item -LiteralPath $root -Recurse -Force
}
