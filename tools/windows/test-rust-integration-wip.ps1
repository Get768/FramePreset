# Combined native fixture only; this does not build, install or publish an installer.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-integration-wip' -or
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
$work = Join-Path $runTemp ('Rust integration verification ' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($work)
$report = Join-Path $work 'foreground-receipt.json'
$target = 'x86_64-pc-windows-msvc'
$pin = '1.85.1-' + $target
$appTree = 'd2d34eab0bb46d2138c8dcaefc3fee9c09699b14'
$base = '7cfc34e0c2f389cffbcd8a25c6bd3037140cdae2'
$baseTree = 'aa24a858ceb8234e67f204102f68871c2e35b56d'
$first = 'dfe16a8f77e754b3c821bb38e3be566f59ce1cba'
$firstTree = 'a6ff5f683d0427c8257058dde52c2c02cabb3992'
$rawFix = '85a43567324e3341371ca7271ed75e17d0169331'
$rawFixTree = '60ef90c9da260928d496f50db8ba962c818b5635'
$accepted = '62a114b623b16292fbfa0b5ecb1e143ae7501c31'
$acceptedTree = 'b5da6779556640f87172a35057aa64db46fc2b4d'
$baseDriverBlob = 'c3d5cd524606d8bdd1dc6241d43cbde4a84e7a8e'
$receipt = [ordered]@{
    schema = 1; status = 'failed'; code = 'PREPARE'; commit = $head; app_source_tree = $appTree
    driver_sha256 = $driverSha; target = $target; rust_release = '1.85.1'; app_sha256 = $null
    exact_app_tree_verified = $false; native_unit_suite_passed = $false; distinct_timer_test = $false
    real_foreground_exit = $null; normal_cleanup_verified = $false; fixture_a_handoff = $false
    fixture_b_moved = $false; fixture_b_closed_and_lost_foreground = $false
    minimized_hud_verified_by_app_exit = $false; all_owned_processes_exited = $false; fixture_scratch_removed = $false
    compare_before_sha256 = 'c5703b22c0da084fb1965bc00fc41301bbb3740d36f6bc2724a4ab52d616d3e2'
    compare_after_sha256 = '23388bd287b73bf25c1268b9b2b044b117a92c863b37548fea41a99db2605231'
    compare_inputs_immutable = $false; all_test_profiles_and_temp_empty = $false; cases = [ordered]@{}
    no_capture = $true; no_game = $true; no_installer = $true; no_modal = $true
    no_global_input = $true; no_elevation_requested = $true
}
function Confirm-ExactAppTree {
    $receipt.code = 'SOURCE_ANCESTRY'
    # The sealed app base is not the immediate parent after test-only fixes.
    foreach ($pair in @(@{commit=$base;expectedTree=$baseTree},@{commit=$first;expectedTree=$firstTree},
                        @{commit=$rawFix;expectedTree=$rawFixTree},@{commit=$accepted;expectedTree=$acceptedTree})) {
        $revisionTree = (git rev-parse "$($pair.commit)^{tree}").Trim()
        if ($LASTEXITCODE -ne 0 -or $revisionTree -cne $pair.expectedTree) {
            throw 'Unexpected pinned ancestry tree.'
        }
    }
    foreach ($edge in @(@{child=$head;parent=$accepted},@{child=$accepted;parent=$rawFix},@{child=$rawFix;parent=$first},
                        @{child=$first;parent=$base})) {
        $parents = (git show -s --format=%P $edge.child).Trim()
        if ($LASTEXITCODE -ne 0 -or $parents -cne $edge.parent) {
            throw 'Unexpected single-parent integration history.'
        }
    }
    $parentDriver = (git rev-parse "$($base):tools/windows/foreground-acceptance.ps1").Trim()
    if ($LASTEXITCODE -ne 0 -or $parentDriver -cne $baseDriverBlob -or (Test-Path Env:GIT_INDEX_FILE)) {
        throw 'Unexpected sealed base fixture or inherited index.'
    }

    $receipt.code = 'SOURCE_TEST_ONLY_SCOPE'
    $modified = 'M' + [char]9
    $rawFixChanges = @(git -c core.quotePath=false diff --no-renames --name-status $first $rawFix --)
    if ($LASTEXITCODE -ne 0 -or $rawFixChanges.Count -ne 1 -or
        $rawFixChanges[0] -cne ($modified + 'tools/windows/test-rust-integration-wip.ps1')) {
        throw 'The first accepted infrastructure change must only touch the test launcher.'
    }
    $ancestryFixChanges = @(git -c core.quotePath=false diff --no-renames --name-status $rawFix $accepted --)
    $known = @(($modified + '.github/workflows/test-rust-integration-wip.yml'),
               ($modified + 'tools/windows/test-rust-integration-wip.ps1'))
    if ($LASTEXITCODE -ne 0 -or $ancestryFixChanges.Count -ne $known.Count -or
        @($ancestryFixChanges | Where-Object { $_ -cnotin $known }).Count -ne 0) {
        throw 'Only the reviewed test workflow and launcher may change after the accepted correction.'
    }

    $comparisonChanges = @(git -c core.quotePath=false diff --no-renames --name-status $accepted $head --)
    $comparisonScope = $known + @($modified + 'src/frame_analysis/compare.rs')
    if ($LASTEXITCODE -ne 0 -or $comparisonChanges.Count -ne $comparisonScope.Count -or
        @($comparisonChanges | Where-Object { $_ -cnotin $comparisonScope }).Count -ne 0) {
        throw 'Only the reviewed comparison patch and test files may change.'
    }
    $receipt.code = 'SOURCE_APP_TREE'
    # Reconstruct the sealed app-only tree without modifying the checkout/index.
    $env:GIT_INDEX_FILE = Join-Path $work 'app-only.git-index'
    try {
        git read-tree $head
        if ($LASTEXITCODE -ne 0) { throw 'Cannot load the exact candidate tree.' }
        git update-index --force-remove -- .github/workflows/test-rust-integration-wip.yml tools/windows/test-rust-integration-wip.ps1
        if ($LASTEXITCODE -ne 0) { throw 'Cannot omit test-only workflow and launcher.' }
        git update-index --add --cacheinfo "100644,$baseDriverBlob,tools/windows/foreground-acceptance.ps1"
        if ($LASTEXITCODE -ne 0) { throw 'Cannot restore the sealed app-tree fixture entry.' }
        $actual = (git write-tree).Trim()
        if ($LASTEXITCODE -ne 0 -or $actual -cne $appTree) { throw 'Combined app source tree is not the reviewed seal.' }
    } finally { Remove-Item Env:GIT_INDEX_FILE }
    $receipt.code = 'SOURCE_RAW_BYTES'
    # Check the on-disk bytes against the exact stage-0 blobs. Checkout uses
    # LF regardless of the image defaults; a stat/auto-CRLF refresh is not proof.
    $entries = @(git -c core.quotePath=false ls-files --stage)
    if ($LASTEXITCODE -ne 0 -or $entries.Count -lt 1) { throw 'Could not enumerate the reviewed checkout.' }
    foreach ($entry in $entries) {
        if ($entry -cnotmatch '^100(?:644|755) ([0-9a-f]{40}) 0\t([^"\r\n\t]+)$') {
            throw 'Unexpected entry in the reviewed checkout.'
        }
        $expectedBlob = $Matches[1]; $trackedPath = $Matches[2]
        $actualBlob = (git hash-object --no-filters -- $trackedPath).Trim()
        if ($LASTEXITCODE -ne 0 -or $actualBlob -cne $expectedBlob) {
            throw 'Checkout file bytes differ from the index.'
        }
    }
}
function Sha([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Confirm-Trace([string]$Path,[int]$Size,[string]$Hash) {
    $item = Get-Item -LiteralPath $Path
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $item.Length -ne $Size -or (Sha $Path) -cne $Hash) { throw 'Invalid reviewed trace.' }
}
function Confirm-TracePair {
    $items = @(Get-ChildItem -LiteralPath $traceDir -Force)
    if ($items.Count -ne 2) { throw 'Trace directory changed.' }
    Confirm-Trace $before 2399 $receipt.compare_before_sha256
    Confirm-Trace $after 5023 $receipt.compare_after_sha256
}
function Check-Case([string]$Name,[string[]]$Arguments,[int]$Expected) {
    if ((Sha $app) -cne $receipt.app_sha256) { throw 'Build bytes changed between cases.' }
    Confirm-TracePair
    $slot = Join-Path $work $Name
    [void][IO.Directory]::CreateDirectory($slot)
    $temp = [IO.Directory]::CreateDirectory((Join-Path $slot 'temp')).FullName
    $profile = [IO.Directory]::CreateDirectory((Join-Path $slot 'profile')).FullName
    $exitCode = Invoke-Owned $app $Arguments $slot 30000 @{LOCALAPPDATA=$profile;APPDATA=$profile;TEMP=$temp;TMP=$temp}
    $receipt.cases[$Name] = $exitCode
    Confirm-TracePair
    if (@(Get-ChildItem -LiteralPath $temp -Force).Count -ne 0 -or
        @(Get-ChildItem -LiteralPath $profile -Force).Count -ne 0 -or
        @(Get-ChildItem -LiteralPath $slot -Force).Count -ne 2) { throw 'Unexpected isolated app output.' }
    if ($exitCode -ne $Expected) { throw 'Application entry point exited unexpectedly.' }
}
function Invoke-Owned([string]$Path, [string[]]$Arguments, [string]$Folder, [int]$TimeoutMs, [hashtable]$Overrides = @{}) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $Path
    $info.WorkingDirectory = $Folder
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    foreach ($arg in $Arguments) { [void]$info.ArgumentList.Add($arg) }
    foreach ($key in $Overrides.Keys) { $info.Environment[$key] = $Overrides[$key] }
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
    $receipt.code = 'SOURCE_TREE'
    Confirm-ExactAppTree
    $receipt.exact_app_tree_verified = $true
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
    $receipt.code = 'DISTINCT_TIMERS'
    $named = (& $rustup run $pin cargo test --target $target --locked --offline --jobs 2 -- --exact native::window_timer_routes_have_distinct_ids --nocapture) -join "`n"
    if ($LASTEXITCODE -ne 0 -or $named -notmatch '(?m)^running 1 test$' -or
        $named -notmatch '(?m)^test native::window_timer_routes_have_distinct_ids \.\.\. ok$') {
        throw 'Exact distinct timer route regression did not execute.'
    }
    $receipt.distinct_timer_test = $true
    $receipt.code = 'RUST_BUILD'
    & $rustup run $pin cargo build --release --target $target --locked --offline --jobs 2
    if ($LASTEXITCODE -ne 0) { throw 'Native build failed.' }
    $app = Join-Path $env:CARGO_TARGET_DIR "$target\release\FramePreset.exe"
    Assert-GuiPe $app
    $receipt.app_sha256 = (Get-FileHash -LiteralPath $app -Algorithm SHA256).Hash.ToLowerInvariant()
    $receipt.code = 'PIN_TRACES'
    $traceDir = [IO.Directory]::CreateDirectory((Join-Path $work 'Synthetic traces — до и после')).FullName
    if (([IO.DriveInfo]::new([IO.Path]::GetPathRoot($traceDir))).DriveType -ne [IO.DriveType]::Fixed -or
        ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($traceDir))).DriveFormat -cne 'NTFS') { throw 'Expected local fixed NTFS fixture volume.' }
    $before = Join-Path $traceDir 'До — before.csv'
    $after = Join-Path $traceDir 'После — after.csv'
    Copy-Item -LiteralPath (Join-Path $root 'examples\synthetic-compare-before.csv') -Destination $before
    Copy-Item -LiteralPath (Join-Path $root 'examples\synthetic-compare-after.csv') -Destination $after
    Confirm-TracePair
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
        $receipt.code = 'COMBINED_APPLICATION_CASES'
        $left = [IO.File]::Open($before,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
        try {
            $right = [IO.File]::Open($after,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
            try {
                Check-Case 'compare-self-test' @('--compare-self-test') 0
                Check-Case 'dashboard-en' @('--gui-smoke','--language','en-US') 0
                Check-Case 'dashboard-ru' @('--gui-smoke','--language','ru') 0
                Check-Case 'compare-en' @('--compare-gui-smoke',$before,$after,'--language','en-US') 0
                Check-Case 'compare-ru' @('--compare-gui-smoke',$before,$after,'--language','ru') 0
                Check-Case 'compare-hud-en' @('--compare-hud-gui-smoke',$before,$after,'--language','en-US') 0
                Check-Case 'compare-hud-ru' @('--compare-hud-gui-smoke',$before,$after,'--language','ru') 0
                Check-Case 'compare-same-file-negative' @('--compare-gui-smoke',$before,$before,'--language','en-US') 3
                Check-Case 'compare-hud-same-file-negative' @('--compare-hud-gui-smoke',$before,$before,'--language','en-US') 3
                Check-Case 'own-hud-minimize' @('--hud-minimize-smoke') 0
            } finally { $right.Dispose() }
        } finally { $left.Dispose() }
        Confirm-TracePair
        if ((Sha $app) -cne $receipt.app_sha256) { throw 'Build bytes changed after the fixture.' }
        $receipt.compare_inputs_immutable = $true
        $receipt.all_test_profiles_and_temp_empty = $true
        $receipt.status = 'passed'
        $receipt.code = 'OK'
    } else { throw 'Native foreground fixture failed or returned an inconsistent status.' }
} catch {
    # Never present a stack, path, title, process ID, or arbitrary shell text as native proof.
    Write-Output ('Rust comparison and HUD verification stopped at ' + $receipt.code + '.')
} finally {
    # The disposable runner retires the independent toolchain/build directory.
    # The foreground fixture proves deletion of its separate A/B scratch itself.
    Write-Output ('FRAMEPRESET_RUST_INTEGRATION_WIP_RECEIPT ' + ($receipt | ConvertTo-Json -Depth 3 -Compress))
}
if ($receipt.status -cne 'passed') { exit 1 }
