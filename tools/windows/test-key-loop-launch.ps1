# Hosted-only bounded Unity startup probe; never changes game settings.
param([Parameter(Mandatory=$true)][string]$Game)
$ErrorActionPreference='Stop'
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-key-loop-launch-qa-wip' -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows') {
    throw 'Hosted qualification only'
}
$expected=Join-Path $env:RUNNER_TEMP 'fp-key-loop/Key Loop/Key Loop.exe'
if ([IO.Path]::GetFullPath($Game) -ine [IO.Path]::GetFullPath($expected)) { throw 'Unexpected game path' }
$log=Join-Path $env:RUNNER_TEMP ('fp-key-loop-'+[Guid]::NewGuid().ToString('N')+'.log')
$p=$null
try {
    $p=Start-Process -FilePath $Game -ArgumentList @('-batchmode','-nographics','-quit','-logFile',('"' + $log + '"')) -WorkingDirectory (Split-Path $Game) -PassThru
    if (-not $p.WaitForExit(30000)) {
        $p.Kill(); [void]$p.WaitForExit(5000)
        Write-Output 'FRAMEPRESET_KEY_LOOP_STARTUP_BLOCKED reason=timeout graphics=not_tested'
        return
    }
    $size=if (Test-Path -LiteralPath $log) { (Get-Item -LiteralPath $log).Length } else { 0 }
    $engine=$false
    if ($size -gt 0 -and $size -le 1048576) {
        $engine=(Get-Content -LiteralPath $log -Raw).Contains('Initialize engine version')
    }
    if ($p.ExitCode -eq 0 -and $engine) {
        Write-Output 'FRAMEPRESET_KEY_LOOP_STARTUP_PASS engine=yes batch=yes graphics=not_tested fps=not_tested'
    } else {
        Write-Output 'FRAMEPRESET_KEY_LOOP_STARTUP_BLOCKED reason=engine_or_exit graphics=not_tested'
    }
} finally {
    if ($null -ne $p) {
        if (-not $p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) }
        $p.Dispose()
    }
    if (Test-Path -LiteralPath $log) { Remove-Item -LiteralPath $log -Force }
}
