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
$patchHash='bffa37f966d7daac4835972f5aa738aee77968960fd74fac98e7bfe7f7c1ab83'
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
function Start-Fixture([string]$File,[string[]]$Arguments,[string]$Working,[int]$Seconds,[hashtable]$Environment) {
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
        $text=$stdout.GetAwaiter().GetResult(); $discard=$stderr.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw 'DIALOG_FIXTURE_PROCESS_NONZERO' }
        if ($text.Length -gt 16384) { throw 'Unexpected dialog fixture stdout length.' }
        return $text
    } finally { $process.Dispose() }
}
function Assert-DialogProof([string]$Text,[string]$Name) {
    $pattern='(?m)^running 1 test\s*\n^test '+[regex]::Escape($Name)+' \.\.\. ok\r?\n\s*^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+(\.[0-9]+)?s\s*\z'
    if ($Text -cnotmatch $pattern) { throw 'Missing an exact named native Save dialog PASS.' }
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
    $bytes=Confirm-Canonical (Join-Path $PSScriptRoot 'native-save-dialog-test.patch') $patchHash 6554
    if ($bytes.Length -ne 6201) { throw 'Unexpected dialog fixture patch length.' }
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
            $files[1] -cnotmatch '^65\t0\tsrc/native/csv_file\.rs$') { throw 'Unexpected patch scope.' }
        [void](Start-Fixture $git @('apply','--check',$patch) $tree 10 @{})
        [void](Start-Fixture $git @('apply',$patch) $tree 10 @{})
        [void](Confirm-Canonical (Join-Path $tree $source) '2db86fe73996c8e7216d2e4eb12303d1ec659a4368fc05f19f2b2a3994d500d0' 17000)
        [void](Confirm-Canonical (Join-Path $tree $doc) 'a59752d612bac3b024d1d74c2a1f3e5d74de6edd6b95fcb855b996bdb72b8d31' 5000)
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
        }
        Assert-DialogProof $result $name
        if (@(Get-ChildItem -LiteralPath $profile -Force).Count -ne 0 -or @(Get-ChildItem -LiteralPath $temp -Force).Count -ne 0) {
            throw 'Dialog fixture left data in its isolated temp or profile.'
        }
        $proof.status='passed'; $proof.stage='finished'; $proof.nativeSaveDialogCancelVerified=$true
    }
} catch {
    $proof.reason=if ($_.Exception.Message -in @('DIALOG_FIXTURE_PROCESS_TIMEOUT','DIALOG_FIXTURE_PROCESS_NONZERO')) {
        $_.Exception.Message
    } else {'DIALOG_FIXTURE_ASSERTION_FAILED'}
    throw "Native Save dialog verification failed at $($proof.stage): $($proof.reason)."
} finally {
    [void][IO.Directory]::CreateDirectory($receiptDir)
    $proof | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $receiptDir 'native-save-dialog-receipt.json') -Encoding utf8
}
