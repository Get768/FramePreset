# Dedicated native fixture only; this does not build, install or publish a package.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-hud-lifetime-wip' -or
    $env:GITHUB_EVENT_NAME -cne 'push' -or $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'X64' -or
    [Environment]::OSVersion.Version.Build -lt 26100 -or [IntPtr]::Size -ne 8) {
    throw 'Only the reviewed standard hosted Win64 test lane can run this fixture.'
}
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
Set-Location -LiteralPath $root
$head = (git rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $head -cne $env:GITHUB_SHA) { throw 'Unexpected source commit.' }
# Keep checked source bytes identical to Git, regardless of image-level CRLF defaults.
git -c core.autocrlf=false checkout-index --force --all
if ($LASTEXITCODE -ne 0) { throw 'Could not materialize the reviewed source.' }
$driver = Join-Path $PSScriptRoot 'foreground-acceptance.ps1'
$driverSha = 'c433fc2c42d41fb7678bb635d6580e338c66b925477588d9a6a4e519f0b055ce'
if ((Get-FileHash -LiteralPath $driver -Algorithm SHA256).Hash.ToLowerInvariant() -cne $driverSha) {
    throw 'Incorrect reviewed foreground and cleanup fixture.'
}
$runTemp = (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path
if (((Get-Item -LiteralPath $runTemp).Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
    throw 'Unexpected redirected fixture scratch.'
}
$work = Join-Path $runTemp ('Rust HUD lifetime verification ' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($work)
$report = Join-Path $work 'foreground-receipt.json'
$target = 'x86_64-pc-windows-msvc'
$pin = '1.85.1-' + $target
$receipt = [ordered]@{
    schema = 1; status = 'failed'; code = 'PREPARE'; commit = $head; driver_sha256 = $driverSha
    target = $target; rust_release = '1.85.1'; app_sha256 = $null; native_unit_suite_passed = $false
    own_window_smoke_exit = $null; real_foreground_exit = $null; normal_cleanup_verified = $false
    fixture_a_handoff = $false; fixture_b_moved = $false; fixture_b_closed_and_lost_foreground = $false
    minimized_hud_verified_by_app_exit = $false; all_owned_processes_exited = $false; fixture_scratch_removed = $false
    no_capture = $true; no_game = $true; no_installer = $true; no_global_input = $true; no_elevation_requested = $true
}
function Invoke-Owned([string]$Path, [string[]]$Arguments, [string]$Folder, [int]$TimeoutMs) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $Path
    $info.WorkingDirectory = $Folder
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    foreach ($arg in $Arguments) { [void]$info.ArgumentList.Add($arg) }
    $child = [Diagnostics.Process]::Start($info)
    if ($null -eq $child) { throw 'No owned fixture process was created.' }
    try {
        if (-not $child.WaitForExit($TimeoutMs)) {
            if (-not $child.HasExited) { $child.Kill() }
            [void]$child.WaitForExit(2500)
            throw 'An owned fixture exceeded its deadline. No result can qualify.'
        }
        return $child.ExitCode
    } finally { $child.Dispose() }
}
function Assert-GuiPe([string]$Path) {
    $f = [IO.File]::OpenRead($Path)
    try {
        $reader = [IO.BinaryReader]::new($f)
        if ($f.Length -lt 160 -or $f.Length -gt 10000000 -or $reader.ReadUInt16() -ne 0x5a4d) {
            throw 'Missing bounded executable.'
        }
        $f.Position = 0x3c
        $pe = $reader.ReadUInt32()
        if ($pe -gt ($f.Length - 96)) { throw 'Invalid PE offset.' }
        $f.Position = $pe
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw 'Expected an x64 executable.'
        }
        $f.Position = $pe + 24
        if ($reader.ReadUInt16() -ne 0x20b) { throw 'Expected PE32+.' }
        $f.Position = $pe + 24 + 68
        if ($reader.ReadUInt16() -ne 2) { throw 'Expected the Windows GUI subsystem.' }
    } finally { $f.Dispose() }
}
try {
    $receipt.code = 'RUST_TOOLCHAIN'
    $rustup = (Get-Command rustup.exe -CommandType Application).Source
    $env:RUSTUP_HOME = Join-Path $work 'rustup'
    $env:CARGO_HOME = Join-Path $work 'cargo'
    $env:CARGO_TARGET_DIR = Join-Path $work 'target'
    $env:RUSTUP_DIST_SERVER = 'https://static.rust-lang.org'
    $env:RUSTUP_UPDATE_ROOT = 'https://static.rust-lang.org/rustup'
    $env:CARGO_NET_OFFLINE = 'true'
    foreach ($override in @('RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','RUSTUP_TOOLCHAIN')) {
        $entry = 'Env:' + $override
        if (Test-Path -LiteralPath $entry) { Remove-Item -LiteralPath $entry }
        if ([Environment]::GetEnvironmentVariables('Process').Contains($override)) {
            throw 'A conflicting compiler override is still present.'
        }
    }
    & $rustup toolchain install $pin --profile minimal --no-self-update
    if ($LASTEXITCODE -ne 0) { throw 'Pinned toolchain download failed.' }
    $version = (& $rustup run $pin rustc -vV) -join "`n"
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '(?m)^release: 1\.85\.1$' -or
        $version -notmatch '(?m)^host: x86_64-pc-windows-msvc$') { throw 'Pinned compiler not selected.' }
    $receipt.code = 'RUST_UNIT_TESTS'
    & $rustup run $pin cargo test --target $target --locked --offline --jobs 2
    if ($LASTEXITCODE -ne 0) { throw 'Native unit suite failed.' }
    $receipt.native_unit_suite_passed = $true
    $receipt.code = 'RUST_BUILD'
    & $rustup run $pin cargo build --release --target $target --locked --offline --jobs 2
    if ($LASTEXITCODE -ne 0) { throw 'Native build failed.' }
    $app = Join-Path $env:CARGO_TARGET_DIR "$target\release\FramePreset.exe"
    Assert-GuiPe $app
    $receipt.app_sha256 = (Get-FileHash -LiteralPath $app -Algorithm SHA256).Hash.ToLowerInvariant()
    $receipt.code = 'EXTERNAL_FOREGROUND'
    $pwsh = Join-Path $PSHOME 'pwsh.exe'
    $receipt.real_foreground_exit = Invoke-Owned $pwsh @('-NoLogo','-NoProfile','-NonInteractive',
        '-File',$driver,'-HudLifetime','-App',$app,'-Report',$report) $work 100000
    if (-not [IO.File]::Exists($report) -or (Get-Item -LiteralPath $report).Length -gt 8192) {
        throw 'Missing admissible native fixture receipt.'
    }
    $raw = Get-Content -LiteralPath $report -Raw -Encoding utf8 | ConvertFrom-Json
    if ($raw.protocol -cne 'owned native Win32 foreground windows' -or $raw.hudLifetimeFixture -isnot [bool] -or
        -not $raw.hudLifetimeFixture) { throw 'The receipt belongs to a different fixture.' }
    if ($receipt.real_foreground_exit -eq 77 -and $raw.status -cin @('skipped','unavailable')) {
        $receipt.status = 'unavailable'
        $receipt.code = if ($raw.status -ceq 'skipped') { 'HOST_DESKTOP_OR_FOCUS' } else { 'HANDOFF_OR_CLEANUP_UNCONFIRMED' }
    } elseif ($receipt.real_foreground_exit -eq 0 -and $raw.status -ceq 'passed') {
        $receipt.code = 'EXTERNAL_EVIDENCE'
        $required = @('productionHudVerifiedByAppExit','dashboardReady','fixtureAHandedOff',
            'fixtureBMovedWhileForeground','fixtureBClosedAndLostForeground','minimizedHudLifecycleVerifiedByAppExit',
            'hudProofExitedZero','fixtureAGracefulExit','allOwnedProcessesExited','hudScratchRemoved')
        foreach ($field in $required) {
            if ($raw.$field -isnot [bool] -or -not $raw.$field) { throw 'Missing required native evidence.' }
        }
        $pids = @($raw.observedSyntheticPids)
        if ($raw.cleanupUsedForcedStop -isnot [bool] -or $raw.cleanupUsedForcedStop -or
            $raw.firstStableMs -lt 1050 -or $raw.secondStableMs -lt 1050 -or
            $pids.Count -ne 2 -or $pids[0] -le 4 -or $pids[1] -le 4 -or $pids[0] -eq $pids[1]) {
            throw 'Invalid owned association or cleanup evidence.'
        }
        $receipt.fixture_a_handoff = $true
        $receipt.fixture_b_moved = $true
        $receipt.fixture_b_closed_and_lost_foreground = $true
        $receipt.minimized_hud_verified_by_app_exit = $true
        $receipt.all_owned_processes_exited = $true
        $receipt.fixture_scratch_removed = $true
        $receipt.normal_cleanup_verified = $true
        $receipt.code = 'OWN_WINDOW_SMOKE'
        $receipt.own_window_smoke_exit = Invoke-Owned $app @('--hud-minimize-smoke') $work 30000
        if ($receipt.own_window_smoke_exit -ne 0) { throw 'Own-window lifetime smoke did not pass.' }
        $receipt.status = 'passed'
        $receipt.code = 'OK'
    } else { throw 'Native foreground fixture failed or returned an inconsistent status.' }
} catch {
    # Never present a stack, path, title, process ID, or arbitrary shell text as native proof.
    Write-Output ('HUD lifetime verification stopped at ' + $receipt.code + '.')
} finally {
    # The disposable runner retires the independent toolchain/build directory.
    # The foreground fixture proves deletion of its separate A/B scratch itself.
    Write-Output ('FRAMEPRESET_HUD_LIFETIME_WIP_RECEIPT ' + ($receipt | ConvertTo-Json -Depth 3 -Compress))
}
if ($receipt.status -cne 'passed') { exit 1 }
