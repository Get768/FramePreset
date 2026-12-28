# Hosted-only, disposable second-account smoke. Never run on a user PC.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-distinct-standard-account-wip' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or -not $env:RUNNER_TEMP) {
    throw 'Distinct-account smoke requires its dedicated hosted runner.'
}
# Start-Process uses secondary logon with a loaded HKCU profile:
# https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-createprocesswithlogonw
$secondary=Get-CimInstance Win32_Service -Filter "Name='seclogon'"
if ($null -eq $secondary -or $secondary.StartMode -eq 'Disabled' -or
    -not ([Security.Principal.WindowsPrincipal]::new(
        [Security.Principal.WindowsIdentity]::GetCurrent()
    )).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'This hosted image cannot provision a disposable secondary account.'
}
$build=Join-Path $PWD 'dist/rust-windows-x64'
$receipt=Get-Content -LiteralPath (Join-Path $build 'build-receipt.json') -Raw | ConvertFrom-Json
$setup=@(Get-ChildItem -LiteralPath $build -File -Filter '*-Setup.exe')
if ($setup.Count -ne 1 -or $receipt.sourceCommit -cne $env:GITHUB_SHA -or
    $receipt.appExeSha256 -cnotmatch '^[a-f0-9]{64}$' -or
    ($setup[0].Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Expected one installer from the current source receipt.'
}
$hash=(Get-FileHash -LiteralPath $setup[0].FullName).Hash
$sums=Get-Content -LiteralPath (Join-Path $build 'SHA256SUMS.txt')
if (@($sums | Where-Object {$_ -ieq "$hash  $($setup[0].Name)"}).Count -ne 1) {
    throw 'Missing exact installer digest.'
}
$oldSid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$id=[Guid]::NewGuid().ToString('N')
$name='fpqa'+$id.Substring(0,12)
$root=Join-Path $env:RUNNER_TEMP ('FramePreset account '+$id)
if (Test-Path -LiteralPath $root) { throw 'Scratch path already exists.' }
[void][IO.Directory]::CreateDirectory($root)
$account=$null
$child=$null
try {
    $password=ConvertTo-SecureString (([Guid]::NewGuid().ToString('N'))+'+Z9x') -AsPlainText -Force
    $account=New-LocalUser -Name $name -Password $password -Description 'Disposable FramePreset installer QA'
    $sid=$account.SID.Value
    if ($sid -eq $oldSid -or $sid -notmatch '^S-1-5-21-(?:[0-9]+-){3}[0-9]+$') {
        throw 'Unexpected disposable local identity.'
    }
    $users=[Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
    if (-not (Get-LocalGroupMember -SID $users | Where-Object { $_.SID.Value -eq $sid })) {
        Add-LocalGroupMember -SID $users -Member $account
    }
    $admin=[Security.Principal.SecurityIdentifier]::new('S-1-5-32-544')
    if (Get-LocalGroupMember -SID $admin | Where-Object { $_.SID.Value -eq $sid }) {
        throw 'Test identity is in Administrators.'
    }
    $acl=Join-Path $env:SystemRoot 'System32/icacls.exe'
    $results=Join-Path $root 'results'
    [void][IO.Directory]::CreateDirectory($results)
    & $acl $root /grant:r "*${sid}:(OI)(CI)RX" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant read-only access to the staged test.' }
    & $acl $results /grant:r "*${sid}:(OI)(CI)M" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant write access to the result directory.' }
    $staged=Join-Path $root 'FramePreset-Setup.exe'
    Copy-Item -LiteralPath $setup[0].FullName -Destination $staged
    if ((Get-FileHash -LiteralPath $staged).Hash -cne $hash) { throw 'Staged installer changed.' }
    $script=Join-Path $root 'standard-child.ps1'
    @'
param([string]$ExpectedSid, [string]$ExpectedHash)
$ErrorActionPreference='Stop'
function Invoke-Bounded([string]$Exe,[string]$Arguments,[int]$Seconds) {
    $p=Start-Process -FilePath $Exe -ArgumentList $Arguments -WorkingDirectory $PSScriptRoot -PassThru
    try {
        if (-not $p.WaitForExit($Seconds*1000)) { throw 'Installer or application timed out.' }
        if ($p.ExitCode -ne 0) { throw "Child exit code $($p.ExitCode)." }
    } finally { if (-not $p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) } }
}
function OwnRegistration($hive) {
    $key='Software\Microsoft\Windows\CurrentVersion\Uninstall\{1EEF16F5-A058-4A81-8315-7B7B31E57010}_is1'
    foreach ($view in @([Microsoft.Win32.RegistryView]::Registry32,[Microsoft.Win32.RegistryView]::Registry64)) {
        $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey($hive,$view)
        try {
            $entry=$base.OpenSubKey($key)
            if ($null -ne $entry) {
                try { ([string]$entry.GetValue('InstallLocation')).TrimEnd('\','/') }
                finally { $entry.Dispose() }
            }
        } finally { $base.Dispose() }
    }
}
try {
    $who=[Security.Principal.WindowsIdentity]::GetCurrent()
    if ($who.User.Value -cne $ExpectedSid -or $who.Groups.Value -contains 'S-1-5-32-544') {
        throw 'Child is not the expected non-administrator account.'
    }
    $subject=Join-Path $env:SystemRoot 'System32/whoami.exe'
    $groups=(& $subject /groups /fo csv /nh) -join "`n"
    if ($LASTEXITCODE -ne 0 -or $groups -cnotmatch '"S-1-16-8192"') {
        throw 'Child is not at medium integrity.'
    }
    $local=[Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    $home=[Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
    if (-not $home -or -not $local.StartsWith($home.TrimEnd('\')+'\',[StringComparison]::OrdinalIgnoreCase) -or
        -not [IO.Directory]::Exists($local)) { throw 'Expected a loaded local account profile.' }
    $install=Join-Path $local 'FramePreset-QA'
    $current=[Microsoft.Win32.RegistryHive]::CurrentUser
    $machine=[Microsoft.Win32.RegistryHive]::LocalMachine
    if ((Test-Path -LiteralPath $install) -or @(OwnRegistration $current).Count -or @(OwnRegistration $machine).Count) {
        throw 'Refusing to overwrite an existing installation.'
    }
    $flags='/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
    Invoke-Bounded (Join-Path $PSScriptRoot 'FramePreset-Setup.exe') ($flags+' /SP- /DIR="'+$install+'"') 70
    $image=Join-Path $install 'FramePreset.exe'
    if ((Get-FileHash -LiteralPath $image).Hash -ine $ExpectedHash -or @(OwnRegistration $machine).Count -or
        (@(OwnRegistration $current | Select-Object -Unique) -join ',') -ine $install) {
        throw 'Installed binary or per-user registration did not match.'
    }
    Invoke-Bounded $image '--self-test' 15
    $uninstall=@(Get-ChildItem -LiteralPath $install -File -Filter 'unins*.exe')
    if ($uninstall.Count -ne 1 -or ($uninstall[0].Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected one owned uninstaller.'
    }
    Invoke-Bounded $uninstall[0].FullName $flags 70
    $until=[DateTime]::UtcNow.AddSeconds(12)
    while ((Test-Path -LiteralPath $image) -and [DateTime]::UtcNow -lt $until) { Start-Sleep -Milliseconds 100 }
    if ((Test-Path -LiteralPath $image) -or @(OwnRegistration $current).Count -or @(OwnRegistration $machine).Count) {
        throw 'Uninstall left the binary or registration.'
    }
    'FRAMEPRESET_STANDARD_ACCOUNT_CHILD_PASS token=medium non_admin=yes own_profile=yes install=yes hkcu_only=yes uninstall=yes' |
        Set-Content -LiteralPath (Join-Path $PSScriptRoot 'results/result.txt') -Encoding ascii
    exit 0
} catch {
    $_.Exception.Message | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'results/failure.txt') -Encoding utf8
    exit 1
}
'@ | Set-Content -LiteralPath $script -Encoding utf8
    $shell=Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $credential=[pscredential]::new("$env:COMPUTERNAME\$name",$password)
    $child=Start-Process -FilePath $shell -Credential $credential -LoadUserProfile -PassThru -WorkingDirectory $root `
        -ArgumentList ('-NoLogo -NoProfile -NonInteractive -File "'+$script+'" -ExpectedSid '+$sid+' -ExpectedHash '+$receipt.appExeSha256)
    if (-not $child.WaitForExit(190000)) { throw 'Distinct-account test timed out.' }
    if ($child.ExitCode -ne 0) {
        $failure=Join-Path $root 'results/failure.txt'
        if (Test-Path -LiteralPath $failure) { Write-Output (Get-Content -LiteralPath $failure -TotalCount 1) }
        throw 'Distinct-account test failed.'
    }
    $line=@(Get-Content -LiteralPath (Join-Path $root 'results/result.txt'))
    if ($line.Count -ne 1 -or $line[0] -cne 'FRAMEPRESET_STANDARD_ACCOUNT_CHILD_PASS token=medium non_admin=yes own_profile=yes install=yes hkcu_only=yes uninstall=yes') {
        throw 'Missing exact standard-account receipt.'
    }
} finally {
    try {
        try {
            if ($null -ne $child) {
                try {
                    if (-not $child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
                } finally { $child.Dispose() }
            }
        } finally {
            if ($null -ne $account) {
                try {
                    $filter="SID='$($account.SID.Value)'"
                    $deadline=[DateTime]::UtcNow.AddSeconds(12)
                    do {
                        $profiles=@(Get-CimInstance Win32_UserProfile -Filter $filter)
                        if (-not ($profiles | Where-Object Loaded)) { break }
                        Start-Sleep -Milliseconds 200
                    } while ([DateTime]::UtcNow -lt $deadline)
                    foreach ($profile in $profiles) {
                        if ($profile.Loaded -or $profile.Special -or $profile.SID -ne $account.SID.Value) {
                            throw 'Could not safely remove the temporary QA profile.'
                        }
                        Remove-CimInstance -InputObject $profile
                    }
                    if (@(Get-CimInstance Win32_UserProfile -Filter $filter).Count) {
                        throw 'The disposable profile still exists.'
                    }
                } finally {
                    Remove-LocalUser -SID $account.SID
                    if (Get-LocalUser | Where-Object { $_.SID.Value -eq $account.SID.Value }) {
                        throw 'The disposable account still exists.'
                    }
                }
            }
        }
    } finally { Remove-Item -LiteralPath $root -Recurse -Force }
}
Write-Output 'FRAMEPRESET_DISTINCT_STANDARD_ACCOUNT_PASS installed_hash=yes own_hkcu=yes app_self_test=yes uninstall=yes cleanup=yes fps=not_tested'
