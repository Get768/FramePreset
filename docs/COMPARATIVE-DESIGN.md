# Design notes from other Windows performance tools

These are product references, not bundled dependencies. The goal is to make it easy to answer one question: did this setting make this game run better on this PC?

| Reference | Useful pattern | FramePreset decision |
| --- | --- | --- |
| [NVIDIA App](https://www.nvidia.com/en-gb/geforce/news/nvidia-app-download-and-features/) | Start from the game and offer a quick graphics recommendation. | Put the preset and launch action on the game card. Show the exact proposed changes before applying a preset. Back up the verified installation's settings and offer a separate Restore action. Skip tuning for unknown or protected games. |
| [AMD Software: Adrenalin Edition](https://www.amd.com/en/resources/support-articles/faqs/DH3-038.html) | Let the player choose which overlay metrics to see and log data separately. | Keep the external HUD compact and optional. Start with a few useful metrics, say when a value is unavailable, and make recording an explicit action. Do not copy driver controls or require a vendor account. |
| [CapFrameX](https://www.capframex.com/features) | Show frame pacing over time and compare runs in context. | Start with two local recordings and show duration, sample count, rate and p95 frame interval together. A future benchmark workflow should record the selected preset and prompt for the same scene and workload. Do not infer a preset caused a change just because two CSVs differ. |
| [Intel PresentMon](https://github.com/GameTechDev/PresentMon/blob/main/README-CaptureApplication.md) | Define capture metrics and preserve per-frame data for diagnosis. | Keep capture definitions next to each metric. Present-call rate is not the displayed frame rate, and neither is input latency. Leave unmeasured values blank rather than substituting a similar-looking number. |

## Order of work

1. **Compare.** The current comparison prototype is described in [Compare recordings](COMPARE.md). Keep source recordings untouched; verify ambiguous streams, unequal durations, insufficient samples and alias paths. For a useful preset benchmark, repeat both configurations in alternating order and report variation, not just the best run.
2. **Preview, apply, restore.** Start with one verified game and test the complete round trip from the native UI on Windows. The ordinary-user test must include two installations of the same title, different settings in each, and a conflicting external edit before restore. An interrupted write or an unknown game version must not silently overwrite the user's files.
3. **Launch and monitor.** Expose Play separately from Apply. Use a verified installed launcher entry. An external HUD must not steal focus or hook the game. Explain when exclusive fullscreen prevents it from appearing rather than changing the game's display mode.
4. **Package and verify.** Test install, update and uninstall on clean Windows and on a profile with an existing FramePreset install. Verify the real Open/Save dialogs, keyboard and reduced-motion behavior, and long/CJK labels. Compare idle and HUD resource use under identical conditions before claiming a Rust improvement. See the [parity gates](PARITY.md).

No registry-wide tweaks, process killing, driver injection or blanket FPS promises. A faster result in one test is evidence for that configuration, not for every PC or game.
