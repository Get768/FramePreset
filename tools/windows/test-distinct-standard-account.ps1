# Hosted-only, disposable second-account smoke. Never run on a user PC.
param([switch]$HostOnly)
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
if (-not $HostOnly) {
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
}
# Only fixed classifications leave the VM. Never publish raw shell streams.
function Get-ChildBootReason([string]$Text) {
    if ($Text -match 'PSSecurityException|AuthorizationManagerCheckFailed|running scripts is disabled|not digitally signed') {
        return 'CHILD_SCRIPT_POLICY'
    }
    if ($Text -match 'cannot be found|does not exist|not recognized|FileNotFound|CommandNotFound') {
        return 'CHILD_SCRIPT_PATH'
    }
    if ($Text -match 'Access is denied|UnauthorizedAccess') { return 'CHILD_ACCESS' }
    if ([string]::IsNullOrWhiteSpace($Text)) { return 'CHILD_NO_STDERR' }
    return 'CHILD_OTHER_STDERR'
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
    if (-not $HostOnly) {
        $staged=Join-Path $root 'FramePreset-Setup.exe'
        Copy-Item -LiteralPath $setup[0].FullName -Destination $staged
        if ((Get-FileHash -LiteralPath $staged).Hash -cne $hash) { throw 'Staged installer changed.' }
    }
    $script=Join-Path $root 'standard-child.ps1'
    @'
param([string]$ExpectedSid, [string]$ExpectedHash, [switch]$HostOnly)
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
$stage='IDENTITY'
try {
    $who=[Security.Principal.WindowsIdentity]::GetCurrent()
    if ($who.User.Value -cne $ExpectedSid -or $who.Groups.Value -contains 'S-1-5-32-544') {
        throw 'Child is not the expected non-administrator account.'
    }
    $stage='TOKEN'
    $subject=Join-Path $env:SystemRoot 'System32/whoami.exe'
    $groups=(& $subject /groups /fo csv /nh) -join "`n"
    if ($LASTEXITCODE -ne 0 -or $groups -cnotmatch '"S-1-16-8192"') {
        throw 'Child is not at medium integrity.'
    }
    $stage='PROFILE_REGISTRATION'
    # Secondary logon may load HKCU before the user's AppData directory exists.
    # DoNotVerify resolves known folders without creating them:
    # https://learn.microsoft.com/dotnet/api/system.environment.specialfolderoption
    $registered=Get-ItemPropertyValue -LiteralPath ("HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\"+$ExpectedSid) -Name ProfileImagePath
    $option=[Environment+SpecialFolderOption]::DoNotVerify
    $home=[Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile,$option)
    if (-not $registered -or -not $home -or
        -not [IO.Path]::IsPathRooted($home) -or -not [IO.Directory]::Exists($home) -or
        -not [string]::Equals([IO.Path]::GetFullPath([Environment]::ExpandEnvironmentVariables($registered)).TrimEnd('\'),
                             [IO.Path]::GetFullPath($home).TrimEnd('\'),[StringComparison]::OrdinalIgnoreCase)) {
        throw 'Expected the profile directory registered for the disposable SID.'
    }
    $stage='PROFILE_LOCAL_DATA'
    $local=[Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData,$option)
    $expectedLocal=Join-Path $home 'AppData\Local'
    if (-not $local -or -not [IO.Path]::IsPathRooted($local) -or
        -not [string]::Equals([IO.Path]::GetFullPath($local).TrimEnd('\'),
                             [IO.Path]::GetFullPath($expectedLocal).TrimEnd('\'),[StringComparison]::OrdinalIgnoreCase)) {
        throw 'LocalApplicationData did not resolve inside the disposable profile.'
    }
    if ($HostOnly) {
        'FRAMEPRESET_STANDARD_ACCOUNT_CHILD_HOST_PASS token=medium non_admin=yes own_profile=yes' |
            Set-Content -LiteralPath (Join-Path $PSScriptRoot 'results/result.txt') -Encoding ascii
        exit 0
    }
    $stage='PROFILE_LOCAL_CREATE'
    $created=[Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData,
                                           [Environment+SpecialFolderOption]::Create)
    if (-not $created -or
        -not [string]::Equals([IO.Path]::GetFullPath($created).TrimEnd('\'),
                             [IO.Path]::GetFullPath($local).TrimEnd('\'),[StringComparison]::OrdinalIgnoreCase) -or
        -not [IO.Directory]::Exists($created)) {
        throw 'LocalApplicationData initialization did not match the validated path.'
    }
    $stage='PREEXISTING_INSTALL'
    $install=Join-Path $local 'FramePreset-QA'
    $current=[Microsoft.Win32.RegistryHive]::CurrentUser
    $machine=[Microsoft.Win32.RegistryHive]::LocalMachine
    if ((Test-Path -LiteralPath $install) -or @(OwnRegistration $current).Count -or @(OwnRegistration $machine).Count) {
        throw 'Refusing to overwrite an existing installation.'
    }
    $flags='/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
    $stage='INSTALLER'
    Invoke-Bounded (Join-Path $PSScriptRoot 'FramePreset-Setup.exe') ($flags+' /SP- /DIR="'+$install+'"') 70
    $stage='INSTALL_RECEIPT'
    $image=Join-Path $install 'FramePreset.exe'
    if ((Get-FileHash -LiteralPath $image).Hash -ine $ExpectedHash -or @(OwnRegistration $machine).Count -or
        (@(OwnRegistration $current | Select-Object -Unique) -join ',') -ine $install) {
        throw 'Installed binary or per-user registration did not match.'
    }
    $stage='APP'
    Invoke-Bounded $image '--self-test' 15
    $stage='UNINSTALL'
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
    $stage | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'results/failure.txt') -Encoding ascii
    exit 1
}
'@ | Set-Content -LiteralPath $script -Encoding utf8
    $shell=Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $credential=[pscredential]::new("$env:COMPUTERNAME\$name",$password)
    $shellOut=Join-Path $root 'powershell.stdout'
    $shellErr=Join-Path $root 'powershell.stderr'
    $arguments='-NoLogo -NoProfile -NonInteractive -File "'+$script+'" -ExpectedSid '+$sid
    if ($HostOnly) { $arguments+=' -HostOnly' }
    else { $arguments+=' -ExpectedHash '+$receipt.appExeSha256 }
    $child=Start-Process -FilePath $shell -Credential $credential -LoadUserProfile -PassThru -WorkingDirectory $root `
        -RedirectStandardOutput $shellOut -RedirectStandardError $shellErr `
        -ArgumentList $arguments
    $budget=if ($HostOnly) { 30000 } else { 190000 }
    if (-not $child.WaitForExit($budget)) { throw 'Distinct-account test timed out.' }
    if ($child.ExitCode -ne 0) {
        $failure=Join-Path $root 'results/failure.txt'
        $stage = $null
        if ((Test-Path -LiteralPath $failure -PathType Leaf) -and (Get-Item -LiteralPath $failure).Length -le 80) {
            $stage=(Get-Content -LiteralPath $failure -TotalCount 1)
        }
        if ($stage -cin @('IDENTITY','TOKEN','PROFILE_REGISTRATION','PROFILE_LOCAL_DATA','PROFILE_LOCAL_CREATE','PREEXISTING_INSTALL','INSTALLER','INSTALL_RECEIPT','APP','UNINSTALL')) {
            throw "Distinct-account test failed at $stage (exit $($child.ExitCode))."
        }
        $detail=''
        if ((Test-Path -LiteralPath $shellErr -PathType Leaf) -and (Get-Item -LiteralPath $shellErr).Length -le 16384) {
            $detail=Get-Content -LiteralPath $shellErr -Raw
        }
        $class=Get-ChildBootReason $detail
        throw "Distinct-account test did not report a phase: $class (exit $($child.ExitCode))."
    }
    $line=@(Get-Content -LiteralPath (Join-Path $root 'results/result.txt'))
    $expected=if ($HostOnly) {
        'FRAMEPRESET_STANDARD_ACCOUNT_CHILD_HOST_PASS token=medium non_admin=yes own_profile=yes'
    } else {
        'FRAMEPRESET_STANDARD_ACCOUNT_CHILD_PASS token=medium non_admin=yes own_profile=yes install=yes hkcu_only=yes uninstall=yes'
    }
    if ($line.Count -ne 1 -or $line[0] -cne $expected) {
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
if ($HostOnly) {
    Write-Output 'FRAMEPRESET_DISTINCT_STANDARD_ACCOUNT_HOST_PASS token=medium non_admin=yes own_profile=yes cleanup=yes install=not_tested'
} else {
    Write-Output 'FRAMEPRESET_DISTINCT_STANDARD_ACCOUNT_PASS installed_hash=yes own_hkcu=yes app_self_test=yes uninstall=yes cleanup=yes fps=not_tested'
}
