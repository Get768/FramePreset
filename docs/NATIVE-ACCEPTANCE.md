# Native release acceptance

Use this checklist on a separately provisioned, initialized Windows x64
standard-user desktop and a disposable copy of a supported non-Frostpunk
game. Use the same candidate throughout. A hosted runner, synthetic CSV,
installer-only run or supported-engine detection cannot close the game gate.
Do not start if the build has only a read-only preset preview.

## 1. Identify and install the candidate

- Record the source commit, download location and expected installer SHA-256
  from the build receipt. In the actual test account, hash the candidate with
  `Get-FileHash -LiteralPath 'C:\path\to\FramePreset-Setup.exe' -Algorithm SHA256`.
  Stop on a mismatch. Do not copy the candidate over a previous installer.
- From the account's normal signed-in desktop, run
  `python tools/windows/preflight-standard-account.py`. A refusal is a stop,
  not a request to change UAC, membership, permissions or machine policy.
- Record whether setup requests elevation, whether the installed shortcut
  opens the expected version, and whether the app closes normally. Reject an
  unexpected elevation request. Use only disposable pre-existing data
  canaries in the test account; do not overwrite someone else's data.

## 2. Verify a real settings round trip

- Choose an explicitly supported game and configuration file. Verify the
  published adapter scope before touching anything. Close the game and let it
  finish writing settings. Record the initial SHA-256 of that file.
- Review the visible preview before applying. Record only the approved keys
  and before/after values, not the full configuration or account paths.
  Apply via the normal UI, hash the result, and verify that no unrelated keys
  changed. Launch the game normally and independently observe that it uses
  the new setting (for example, in its options screen).
- Close the game before restoring. Use the normal restore action, then hash
  the file. The restored hash must equal the initial hash. A successful UI
  notification alone is not proof.
- On a separate disposable run, introduce an unrelated edit after Apply.
  Restore must refuse to overwrite those bytes. Keep that conflict run
  separate from the successful restore result.

## 3. Verify the HUD and uninstall

Use the approved game in the foreground. Record what the HUD actually shows,
whether it steals input, and what happens after the game closes. If the build
only displays system metrics, record `live_frame_capture=not_supported`.
Offline replay and Present-call rates are not proof of displayed FPS.
Uninstall via the normal per-user route. Confirm the shortcut and installed
app are gone, and the original settings and disposable canaries are unchanged.

Record the result without usernames, SIDs, full paths or game settings files:

```text
source_commit:
installer_sha256:
setup_elevation: requested | not_requested | unobserved
standard_account_preflight: pass | fail | not_run
installed_shortcut: pass | fail | not_run
game_and_version:
adapter_and_approved_keys:
config_before_sha256:
config_applied_sha256:
game_observation:
config_restored_sha256:
foreign_edit_preserved: pass | fail | not_run
hud_observation:
live_frame_capture: pass | fail | not_run | not_supported
uninstall_and_canaries: pass | fail | not_run
```

Record missing observations as `not_run`, not as a pass. A receipt records
observations; it cannot substitute for them. The
[PowerShell Get-FileHash documentation](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/get-filehash)
describes the hash command.
