# Administrator approval for a power-plan switch

FramePreset normally runs as a standard user. Try **Use temporarily** in **Game mode** first. When a standard switch is unavailable, the separate **Request administrator approval** command can request Windows approval for one power-plan switch. This does not grant FramePreset administrator access. The only elevated program is Windows' own **powercfg.exe**, for that one invocation. There is no request for process, file, driver, registry, or service permissions on behalf of the main app.

## What this can do

- Switch between two existing Windows stock plans: Balanced, High performance, or Power saver. Both plans must be installed and their IDs must match the fixed list. Windows may block the action or ask for an administrator's credentials. The app does not collect credentials.
- Review both full plan names and GUIDs before asking Windows. If the installed plan, active plan, or recovery record no longer matches the preview, the request stops. The Windows request is not an atomic lock on changes from other programs.
- After the command finishes, independently check the active GUID in the original app session. A successful process exit by itself is not evidence that the plan changed. Higher performance can increase heat and power consumption; switching plans is not a measured FPS improvement.

The Windows system directory comes from `GetSystemDirectoryW`. The app requests the `runas` verb only for the full OS-owned `powercfg.exe` path, sets its working directory to that system directory, and passes only `/setactive` and one allowlisted GUID. It never uses an administrator shell, caller-controlled executable, command string, elevation helper script, task/service installation, or permanent elevation. System policy is not changed.

## Restore the previous plan

The recovery journal records the previous and requested plan IDs before Windows can start the switch. Try **Restore plan** first. **Restore with administrator approval** is a separate preview and confirmation with the same constraints. FramePreset never requests elevation on startup or normal exit. If another program changed the plan after the switch, restore refuses instead of setting its preferred plan back. As with other apps, plan selection can change between checks; do not change plans elsewhere while the confirmation is open.

If Windows cancels the administrator request before starting the command, FramePreset preserves the prior recovery state. If execution times out, is interrupted, or cannot be verified, it keeps the journal and does not automatically retry, restore, or dismiss it. Wait for any administrator prompt and helper to finish, check the actual plan in Windows Settings or Power Options, restore manually if necessary, then explicitly discard the recovery entry. Discarding an entry only clears app history; it does not switch the plan.

## Test and review

```console
python -B -m unittest discover -s tests -p test_power_elevation.py -v
```

These tests stub the broker and never request administrator access or change a host plan. They exercise the exact built-in executable and fixed arguments, prompt approval and cancellation, plan revalidation, read-back, recovery journaling, timeout, and rollback. Real UAC presentation and plan changes require a separate Windows-native acceptance test.

On a **disposable Windows 10/11 VM only**, with two stock plans already present, sign in without elevating FramePreset. Record the original `powercfg /getactivescheme` output. Open the plan preview, cancel, and verify both that Windows was not invoked and that the plan is unchanged. Choose the same plan again, confirm the preview, decline the Windows request, and verify the unchanged plan again. Then independently approve the test switch and use Windows read-back to verify the exact target GUID. Use normal restore or the separate explicit administrator restore, then verify the exact original GUID. If any step is unverified, use Windows Power Options to restore the initial state. Never change host UAC settings to run this test.

- [Microsoft: powercfg command-line options](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options).
- [Microsoft: ShellExecuteExW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw) and [SHELLEXECUTEINFOW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-shellexecuteinfow).
