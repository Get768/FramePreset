# Temporary game-process priority

**Game mode → Game process priority** is separate from the overlay and from [administrator approval for power plans](POWER-APPROVAL.md). FramePreset does not watch the foreground window to decide which process to change. Select a supported Steam installation from the library, choose its exact game executable, and enter the running game's PID from Task Manager. No installation file is written. The preview shows the verified game, full executable path, PID, and the change from **Normal** to **Above normal**. Confirm that specific preview within one minute to apply it.

## Scope

- A single verified same-user game process, starting at Normal priority. The supported installation identities are Frostpunk 2 and Hollow Knight from Steam. Unknown, protected, elevated, other-user, and system processes are ineligible. A filename by itself is not enough to establish eligibility.
- One priority class change, not a bulk optimizer. It does not set High or Realtime priority, affinity, CPU sets, GPU priority, I/O priority, memory limits, or process security. It neither requests administrator access nor retries a denied operation with elevated rights.
- The process can receive more scheduling preference when CPU work competes. FramePreset does not claim a frame-rate improvement. A higher priority may reduce resources available to other apps.

## Restore

FramePreset can restore **Normal** on the same live process while the owned receipt is available, or attempts it on normal exit. The process identity, start time, ownership and observed current priority are checked again. If another tool has changed the priority to a different class, FramePreset refuses to overwrite it. There is no atomic compare-and-swap with other process managers; avoid changing the same process at the same time. An identical priority setting from another tool cannot be distinguished from the app's own change.

The receipt is not persisted across a FramePreset crash. The adjustment disappears when that game process exits. If FramePreset cannot confirm a restore, check Windows Task Manager or close that particular game process yourself. No subsequent launch is optimized automatically.

## Verification

The default tests use synthetic installations and fake process handles, covering acceptance, foreign users and sessions, protected processes, manifest and path checks, PID reuse, errors, expiry, consent, and changes by an external tool. They do not operate on a real game process.

A separately opt-in Windows-native test only starts one disposable Python child owned by the current ordinary Windows user. It skips elevated, system-session, or app-container callers, verifies the exact created child, temporarily applies and restores its priority, and cleans up only its own child. It does not test the profile of an installed commercial game.

```powershell
$env:FRAMEPRESET_NATIVE_PRIORITY_TEST="1"
python -B -m unittest tests.test_priority_native -v
Remove-Item Env:FRAMEPRESET_NATIVE_PRIORITY_TEST
```

- [Microsoft: SetPriorityClass](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setpriorityclass).
- [Microsoft: Process security and access rights](https://learn.microsoft.com/en-us/windows/win32/procthread/process-security-and-access-rights).
