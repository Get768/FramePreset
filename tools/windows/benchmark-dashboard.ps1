[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or -not $env:RUNNER_TEMP) {
    throw 'The dashboard benchmark only runs on the disposable standard hosted Windows x64 runner.'
}
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$packageDir=Join-Path $repo 'dist\rust-windows-x64'
$out=Join-Path $repo 'dist\rust-dashboard-benchmark'
if (Test-Path -LiteralPath $out) { throw 'Refusing to overwrite an existing benchmark receipt.' }
[void][IO.Directory]::CreateDirectory($out)
$work=Join-Path $env:RUNNER_TEMP ('FramePreset dashboard benchmark '+[Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($work)
$baselineUrl='https://github.com/Get768/FramePreset/releases/download/v0.9.3/FramePreset-0.9.3-Windows-x64-Portable.zip'
$baselineZipSha='82de04b94a5041ffa21b349eaeddfd5ee3b1b596d7a3f4216d293088a72720b0'
$baselineExeSha='3ea8f33193574bab14b8b9f0d995cf495de9e1382ffb19745fbf7060290bab2e'
$compareSha='ed7788baaf3c5567122fbe88f7e91c4970be439a9609aeaefac26b286d2ac68c'
$receipt=[ordered]@{
    status='unavailable'; phase='verify-build'; mode='Dashboard'; testedHud=$false; testedLiveGamePerformance=$false
    runnerImage=[string]$env:ImageVersion; sourceCommit=[string]$env:GITHUB_SHA
    baselineRelease='v0.9.3'; baselinePortableSha256=$baselineZipSha; baselineAppSha256=$baselineExeSha
}
function Read-Sha([string]$Path) { return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function Get-Median([double[]]$Values) {
    if ($Values.Count -eq 0) { throw 'A benchmark metric was empty.' }
    $sorted=@($Values | Sort-Object); $index=[int][Math]::Floor($sorted.Count/2)
    if ($sorted.Count % 2 -eq 1) { return [double]$sorted[$index] }
    return ($sorted[$index-1]+$sorted[$index])/2.0
}
function Invoke-Compare([string]$Baseline,[string]$Preview,[string]$Output) {
    # Windows PowerShell provides the lead script's stock Windows UI Automation assemblies.
    $shell=Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $source=Join-Path $repo 'tools\compare-windows.ps1'
    $utf8=[Text.UTF8Encoding]::new($false,$true)
    $text=$utf8.GetString([IO.File]::ReadAllBytes($source)).Replace("`r`n","`n")
    $protocolHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($utf8.GetBytes($text))).ToLowerInvariant()
    if ($protocolHash -ne $compareSha) { throw 'The benchmark protocol differs from the reviewed script.' }
    # Windows PowerShell 5 reads UTF-8 reliably with a BOM. The canonical source hash above uses UTF-8/LF without a BOM.
    $script=Join-Path $work 'compare-windows-reviewed.ps1'
    [IO.File]::WriteAllText($script,$text,[Text.UTF8Encoding]::new($true,$true))
    $start=[Diagnostics.ProcessStartInfo]::new()
    $start.FileName=$shell; $start.WorkingDirectory=$work; $start.UseShellExecute=$false; $start.CreateNoWindow=$true
    $start.Environment['TEMP']=$work; $start.Environment['TMP']=$work
    foreach ($arg in @('-NoLogo','-NoProfile','-NonInteractive','-File',$script,'-BaselineExe',$Baseline,
        '-RustExe',$Preview,'-Mode','Dashboard','-Repeats','3','-Report',$Output)) { [void]$start.ArgumentList.Add($arg) }
    $process=[Diagnostics.Process]::Start($start)
    try {
        if (-not $process.WaitForExit(360000)) {
            try { $process.Kill($true); [void]$process.WaitForExit(3000) } catch { }
            throw 'The dashboard comparison timed out.'
        }
        if ($process.ExitCode -ne 0) { throw "The dashboard comparison exited $($process.ExitCode)." }
    } finally { $process.Dispose() }
}
try {
    $build=Get-Content -LiteralPath (Join-Path $packageDir 'build-receipt.json') -Raw | ConvertFrom-Json
    if ($build.sourceCommit -ne $env:GITHUB_SHA -or $build.portable.status -ne 'passed' -or
        $build.installed.status -ne 'passed' -or $build.thirdPartyExecutablePresentMonIncluded -or
        $build.appExeSha256 -notmatch '^[a-f0-9]{64}$') { throw 'No verified no-provider preview from this run.' }
    $version=[string]$build.version
    if ($version -notmatch '^\d{1,2}\.\d{1,2}\.\d{1,3}$') { throw 'The preview receipt version is invalid.' }
    $rustName="FramePreset-$version-RustPreview-Windows-x64-Portable.zip"
    $rustZip=Join-Path $packageDir $rustName
    $expected=@(Get-Content -LiteralPath (Join-Path $packageDir 'SHA256SUMS.txt') | Where-Object { $_ -match ('^[a-f0-9]{64}  '+[regex]::Escape($rustName)+'$') })
    if ($expected.Count -ne 1 -or (Read-Sha $rustZip) -ne $expected[0].Substring(0,64)) { throw 'The preview ZIP does not match the same-run checksum.' }
    $receipt.previewVersion=$version; $receipt.previewPortableSha256=Read-Sha $rustZip
    $receipt.previewAppSha256=$build.appExeSha256; $receipt.previewPortableBytes=(Get-Item -LiteralPath $rustZip).Length

    $receipt.phase='verify-baseline'
    $baselineZip=Join-Path $work 'Baseline portable.zip'
    $curl=Join-Path $env:SystemRoot 'System32\curl.exe'
    & $curl '--proto' '=https' '--proto-redir' '=https' '--location' '--max-redirs' '5' '--silent' '--show-error' '--fail' `
        '--connect-timeout' '10' '--max-time' '70' '--max-filesize' '16000000' '--output' $baselineZip $baselineUrl
    if ($LASTEXITCODE -ne 0 -or (Get-Item -LiteralPath $baselineZip).Length -ne 14966840 -or
        (Read-Sha $baselineZip) -ne $baselineZipSha) { throw 'The public baseline ZIP was unavailable or did not match the fixed release.' }
    $receipt.baselinePortableBytes=(Get-Item -LiteralPath $baselineZip).Length
    $baselineRoot=Join-Path $work 'Baseline'; $previewRoot=Join-Path $work 'Preview'
    Expand-Archive -LiteralPath $baselineZip -DestinationPath $baselineRoot
    Expand-Archive -LiteralPath $rustZip -DestinationPath $previewRoot
    $baseline=Join-Path $baselineRoot 'FramePreset\FramePreset.exe'
    $preview=Join-Path $previewRoot 'FramePreset Rust Preview\FramePreset.exe'
    if ((Read-Sha $baseline) -ne $baselineExeSha -or (Read-Sha $preview) -ne $build.appExeSha256) { throw 'An extracted executable did not match its pin.' }
    foreach ($dir in @($baselineRoot,$previewRoot)) {
        if (Get-ChildItem -LiteralPath $dir -File -Recurse -Filter 'PresentMon*.exe') { throw 'This dashboard comparison uses only no-provider builds.' }
    }
    $receipt.phase='measure-dashboard'
    $rawPath=Join-Path $work 'raw-dashboard.json'
    Invoke-Compare $baseline $preview $rawPath
    if ((Get-Item -LiteralPath $rawPath).Length -gt 100000) { throw 'Oversized dashboard receipt.' }
    $raw=Get-Content -LiteralPath $rawPath -Raw | ConvertFrom-Json
    if ($raw.mode -ne 'Dashboard' -or $raw.repeats -ne 3 -or @($raw.runs).Count -ne 6 -or
        $raw.baseline_sha256 -ne $baselineExeSha -or $raw.rust_sha256 -ne $build.appExeSha256) { throw 'Unexpected dashboard receipt.' }
    $receipt.metrics=[ordered]@{}
    foreach ($series in @('python','rust')) {
        $runs=@($raw.runs | Where-Object app -eq $series)
        $ids=($runs.repetition | Sort-Object) -join ','
        if ($ids -ne '1,2,3') { throw 'Incomplete matched dashboard samples.' }
        foreach ($run in $runs) {
            if ($run.mode -ne 'Dashboard' -or @($run.samples).Count -ne 6 -or $run.steady_wall_ms -lt 28000 -or
                $run.steady_process_cpu_ms -lt 0 -or $run.launch_to_visible_idle_ms -le 0 -or
                @($run.samples | Where-Object { $_.private_working_set_bytes -le 0 -or $_.private_bytes -le 0 }).Count -gt 0) {
                throw 'Missing or invalid data in a dashboard repetition.'
            }
        }
        $receipt.metrics[$series]=[ordered]@{
            launchToVisibleMessageIdleMedianMs=Get-Median $runs.launch_to_visible_idle_ms
            privateWorkingSetMedianBytes=Get-Median @($runs | ForEach-Object { Get-Median $_.samples.private_working_set_bytes })
            privateCommitMedianBytes=Get-Median @($runs | ForEach-Object { Get-Median $_.samples.private_bytes })
            oneLogicalCoreMedianPercent=Get-Median @($runs | ForEach-Object { [Math]::Round(100*$_.steady_process_cpu_ms/$_.steady_wall_ms,4) })
        }
    }
    $receipt.status='measured'; $receipt.phase='completed'; $receipt.repeatsPerApp=3
    $receipt.protocolSha256=$compareSha; $receipt.rawReceiptSha256=Read-Sha $rawPath
    Copy-Item -LiteralPath $rawPath -Destination (Join-Path $out 'raw-dashboard.json')
} catch {
    foreach ($key in @('metrics','repeatsPerApp','protocolSha256','rawReceiptSha256')) { $receipt.Remove($key) }
    $receipt.status='unavailable'; $receipt.reason = switch ($receipt.phase) {
        'verify-build' { 'The verified portable build and checksum from this run were unavailable.' }
        'verify-baseline' { 'The pinned provider-free 0.9.3 baseline was absent or failed integrity checks.' }
        default { 'The runner did not produce all matched dashboard measurements and counters.' }
    }
    Write-Warning $receipt.reason
} finally {
    $receipt | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath (Join-Path $out 'dashboard-benchmark-receipt.json') -Encoding utf8
    Remove-Item -LiteralPath $work -Recurse -Force
}
