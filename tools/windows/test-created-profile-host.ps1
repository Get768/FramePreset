# Hosted-only, disposable second-account smoke. Never run on a user PC.
param()
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_REPOSITORY -cne 'Get768/FramePreset' -or
    $env:GITHUB_REF -cne 'refs/heads/rust-created-profile-host-wip' -or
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
$createdPath=$null
$hostBlock=$null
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
    # Create the profile explicitly using the supported Userenv API before secondary logon.
    # https://learn.microsoft.com/windows/win32/api/userenv/nf-userenv-createprofile
    $profileKey="HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid"
    if (Test-Path -LiteralPath $profileKey) { throw 'Unexpected pre-existing profile registration.' }
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class FramePresetHostProfile {
    [DllImport("userenv.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    public static extern int CreateProfile(string sid, string name, StringBuilder path, uint cch);
}
"@
    $buffer=[Text.StringBuilder]::new(32768)
    $hr=[FramePresetHostProfile]::CreateProfile($sid,$name,$buffer,[uint32]$buffer.Capacity)
    if ($hr -ne 0) { throw ('PROFILE_CREATE_HRESULT_{0:X8}' -f $hr) }
    $createdPath=$buffer.ToString()
    $registered=Get-ItemPropertyValue -LiteralPath $profileKey -Name ProfileImagePath
    if (-not [IO.Path]::IsPathRooted($createdPath) -or
        -not [IO.Directory]::Exists($createdPath) -or
        -not [string]::Equals([IO.Path]::GetFullPath([Environment]::ExpandEnvironmentVariables($registered)).TrimEnd('\'),
                             [IO.Path]::GetFullPath($createdPath).TrimEnd('\'),[StringComparison]::OrdinalIgnoreCase)) {
        throw 'PROFILE_CREATE_REGISTRATION_MISMATCH'
    }
    Write-Output 'FRAMEPRESET_HOST_PROFILE_CREATED registration=yes directory=yes'
    $acl=Join-Path $env:SystemRoot 'System32/icacls.exe'
    $results=Join-Path $root 'results'
    [void][IO.Directory]::CreateDirectory($results)
    & $acl $root /grant:r "*${sid}:(OI)(CI)RX" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant read-only access to the staged test.' }
    & $acl $results /grant:r "*${sid}:(OI)(CI)M" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant write access to the result directory.' }
    $script=Join-Path $root 'standard-child.ps1'
    @'
param([string]$ExpectedSid)
$ErrorActionPreference='Stop'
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
    $stage='PROFILE_REGISTRATION_READ'
    # Secondary logon may load HKCU before the user's AppData directory exists.
    # DoNotVerify resolves known folders without creating them:
    # https://learn.microsoft.com/dotnet/api/system.environment.specialfolderoption
    $registered=Get-ItemPropertyValue -LiteralPath ("HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\"+$ExpectedSid) -Name ProfileImagePath
    $stage='PROFILE_HOME_RESOLVE'
    $option=[Environment+SpecialFolderOption]::DoNotVerify
    $home=[Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile,$option)
    $stage='PROFILE_HOME_MATCH'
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
    'FRAMEPRESET_STANDARD_ACCOUNT_CHILD_HOST_PASS token=medium non_admin=yes own_profile=yes' |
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
    $child=Start-Process -FilePath $shell -Credential $credential -LoadUserProfile -PassThru -WorkingDirectory $root `
        -RedirectStandardOutput $shellOut -RedirectStandardError $shellErr `
        -ArgumentList $arguments
    $budget=30000
    if (-not $child.WaitForExit($budget)) { throw 'Distinct-account test timed out.' }
    if ($child.ExitCode -ne 0) {
        $failure=Join-Path $root 'results/failure.txt'
        $stage = $null
        if ((Test-Path -LiteralPath $failure -PathType Leaf) -and (Get-Item -LiteralPath $failure).Length -le 80) {
            $stage=(Get-Content -LiteralPath $failure -TotalCount 1)
        }
        if ($stage -cin @('IDENTITY','TOKEN','PROFILE_REGISTRATION_READ','PROFILE_HOME_RESOLVE','PROFILE_HOME_MATCH','PROFILE_LOCAL_DATA')) {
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
    $expected='FRAMEPRESET_STANDARD_ACCOUNT_CHILD_HOST_PASS token=medium non_admin=yes own_profile=yes'
    if ($line.Count -ne 1 -or $line[0] -cne $expected) {
        throw 'Missing exact standard-account receipt.'
    }
} catch {
    $message=$_.Exception.Message
    if ($message -cmatch '^PROFILE_CREATE_(HRESULT_[0-9A-F]{8}|REGISTRATION_MISMATCH)$' -or
        $message -cmatch '^Distinct-account test failed at PROFILE_(REGISTRATION_READ|HOME_RESOLVE|HOME_MATCH|LOCAL_DATA) \(exit 1\)\.$') {
        $hostBlock=$message
    } else { throw }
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
                    if (@(Get-CimInstance Win32_UserProfile -Filter $filter).Count -or
                        (Test-Path -LiteralPath ("HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\"+$account.SID.Value)) -or
                        ($createdPath -and [IO.Directory]::Exists($createdPath))) {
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
if ($hostBlock) {
    Write-Output "FRAMEPRESET_DISTINCT_STANDARD_ACCOUNT_HOST_BLOCKED reason=$hostBlock cleanup=yes install=not_tested"
    exit 0
}
Write-Output 'FRAMEPRESET_DISTINCT_STANDARD_ACCOUNT_HOST_PASS token=medium non_admin=yes own_profile=yes cleanup=yes install=not_tested'
