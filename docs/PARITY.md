# Parity and resource measurements

The Rust preview has a working dashboard and system-only external overlay. Do not replace FramePreset 0.9.3 with it until these gates close:

| Gate | Native Rust preview | Acceptance before release |
| --- | --- | --- |
| Desktop UX and HUD | Dashboard, startup motion, one button, live foreground and system data | Native clean Windows launch, focus/click-through tests across two ordinary apps, secondary monitors and common DPI settings; keyboard-only and reduced motion |
| Frame data | Read-only native CSV import, a historical frame-time chart and explicit no-overwrite text summary export. Live HUD is system-only. | Verify the native Open and Save dialogs, local-drive validation, file-lock behavior, encodings and multi-PID selection on Windows. Port and verify optional pinned live capture separately |
| Profiles and backups | Explicit read-only Frostpunk 2 Steam preview with exact proposed scalar values; no Apply or Restore action | Preserve existing verification, port other game adapters only after review, verify immutable backup validation, conflict detection and restartable rollback before enabling any writes |
| Localization | Ten catalogs for dashboard, HUD and recording controls; runtime switch with a separate saved locale | Localize future tools and verify wide/CJK layouts on Windows |
| Inventory and discovery | CPU/RAM plus an opt-in, read-only Steam inventory | Verify Steam client/library discovery on Windows; additional launchers, config inspectors and verified sensors remain separate |
| Packaging | Hosted Windows native build, per-user install and removal verified for a test commit | Repeat on an initialized standard Windows account; do not overwrite existing user backups or state |

## What the hosted result proves

The [native CSV qualification run](https://github.com/Get768/FramePreset/actions/runs/52425799232) built and tested exact commit `d7010cf933335a08215d2156d2dffd356c1c034d`. On the hosted x64 runner it passed 87 tests (two ignored), installed and removed the preview, and exercised three fixtures in the installed app: valid BOM-less UTF-16BE, a truncated copy, and a recording containing only zero swap-chain addresses. Only the valid file loaded, and the inputs stayed unchanged. The run did not publish an installer, exercise the modal picker in this check, or measure live FPS. It is not evidence that setup works on an initialized standard Windows account.

Use the [native acceptance checklist](NATIVE-ACCEPTANCE.md) with the actual candidate, initialized account and supported game.

## Remaining release acceptance

1. **Standard account.** On a separate initialized Windows x64 account that is not in the local Administrators group, use the exact candidate installer and record its hash. Confirm there is no elevation request, the application and shortcut work for that account, and uninstall removes only the candidate. Verify pre-existing preference and backup canaries are unchanged. A medium-integrity token under an admin account is not a substitute. In an already prepared, independently confirmed test account, run `python tools/windows/preflight-standard-account.py` from its normal desktop session before setup. This read-only guard uses [the Windows whoami command](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/whoami), rejects the Administrators SID even when disabled, checks for a loaded user hive and Local AppData, and does not print names, SIDs or paths. It is not proof of account provisioning or installer behavior; do not make a restricted token to turn a failed check into a pass.
2. **Real game profile.** Use a disposable copy of a supported non-Frostpunk game and a documented, game-owned graphics configuration. Preview the changes, record the starting hash, apply only the approved settings, launch normally and check that the game actually consumed them. Close the game, restore and verify the original bytes. Also verify that an unrelated game or a foreign edit between apply and restore is preserved, rather than overwritten. Synthetic files and detection-only checks do not qualify this gate.
3. **Live overlay and capture.** If the release offers live game frame data, test with a supported capture provider and the approved game's foreground process. Confirm that game changes, closing the game and stale capture do not leave old FPS visible. Distinguish Present intervals from displayed-frame metrics. If only system metrics are supported, label the HUD accordingly. Do not infer a frame-rate improvement from the installer, synthetic recording, or HUD presence.

## Byte guards for a future settings transaction

The preview shares a pure decision function with the proposed Apply/Restore
flow. It compares complete bounded snapshots and distinguishes an exact
match, an already-completed transition and a foreign edit. Equivalent parsed
values with different raw bytes do not pass validation. The function neither
opens nor writes a file and cannot check where the snapshots came from.

Before enabling writes, persist a verified backup and intent for an approved
adapter, revalidate the file identity and current bytes at replacement time,
and check the result after replacement. A stale selection, missing backup,
foreign edit, occupied destination or uncertain result is not permission to
overwrite. Restartable recovery, exact byte restoration, file replacement
and a real game's behavior still need separate tests.

The recovery model distinguishes pending apply, applied, pending restore,
and restored. Only pending work can propose a replacement. A restarted
completed operation never reasserts its change, and an explicit restore
requires persisting a new phase before any replacement. This model does not
write files or persist journal records. A bounded internal record codec now
round-trips both exact snapshots, the phase and the approved-slot binding.
It rejects malformed, truncated or accidentally damaged records; its checksum
is not authentication. Opening and durably replacing a journal file, verifying
its owner and target, and recovering in the installed application are still
separate requirements. The Unix test harness interrupts subprocesses before
and after replacement of disposable files. This is not a Windows or power
loss qualification.

## Apples-to-apples benchmark

Use the same interactive Windows machine, user, DPI, power scheme, OS build and foreground workload, ideally without other active applications. Configure neither build to capture frames: both runs must be dashboard idle or only the system HUD. Launch installed **release** builds, not development Python vs optimized Rust. The harness changes the child process's `LOCALAPPDATA` to a new temporary directory so the prior app's existing configuration isn't used. It does not start a game or configure a collector.

```powershell
./tools/compare-windows.ps1 -BaselineExe C:\Bench\Python\FramePreset.exe -RustExe C:\Bench\Rust\FramePreset.exe -Mode Dashboard -Repeats 3 -Report dashboard.json
./tools/compare-windows.ps1 -BaselineExe C:\Bench\Python\FramePreset.exe -RustExe C:\Bench\Rust\FramePreset.exe -Mode Hud -Repeats 3 -Report hud.json
```

Each run records time to a visible main window and a message-idle process, five seconds of settling, then six private-working-set samples over about 30 seconds and the process CPU-time delta. It also records private bytes and the executable hashes, not percentages of memory reduction. Launch order alternates. For the HUD trial, the harness invokes each build's own Start control through Windows UI Automation and verifies the Stop control. If either build does not expose that control or was supplied with a bundled collector, it refuses the HUD comparison instead of comparing different workloads. It does not claim cold disk-cache startup, power draw, total system overhead or game FPS. Compare the median run, variability and shared host details; keep any numbers separate from static executable size.

Sources: [Rust Windows target support](https://doc.rust-lang.org/rustc/platform-support/windows-msvc.html), [Win32 window styles](https://learn.microsoft.com/windows/win32/winmsg/extended-window-styles), [Win32 system times](https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getsystemtimes), and [physical memory status](https://learn.microsoft.com/windows/win32/api/sysinfoapi/nf-sysinfoapi-globalmemorystatusex).
