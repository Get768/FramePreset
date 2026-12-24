# Language preferences

FramePreset Rust Preview stores the language you choose in its own Windows local application data folder:

```text
%LOCALAPPDATA%\FramePresetRustPreview\preferences-v1.txt
```

It resolves the current user's local folder through Windows. It never uses the Python FramePreset profile or stores game settings. Opening the app only reads the known file if it exists. An explicit `--language` option changes that session without writing preferences. If there is no saved choice, or the file is malformed or unavailable, the app uses the first supported Windows display language and then English. A malformed file is not changed on launch. Picking a language explicitly can repair a malformed v1 file, but cannot overwrite an unsupported version.

The store accepts one exact language tag in a versioned file, at most 128 bytes. It refuses redirected paths, reparse directories, unsafe file types and multiply linked files. On explicit choice, it locks this app's own preference store, flushes a new sibling file, then renames that verified handle into place. Other FramePreset instances share the preference lock. This does not claim atomic compare-and-swap against unrelated hostile writers or durability across every Windows volume/power-loss scenario. If persistence fails, the language stays active for the session and the interface says it could not be saved.

## Native restart test

In an isolated interactive Windows runner, use the test build (the packaged app has no isolated-path override or test-profile command):

```powershell
cargo test --target x86_64-pc-windows-msvc --offline -- --exact native::preferences::tests::restart_keeps_language --ignored --nocapture
```

The test creates a disposable profile under the runner's temp directory, then spawns separate copies of the test executable. The first selects Russian through the actual native language control, the second checks that a new process loads the choice, and the third verifies English fallback from a malformed fixture without rewriting it. The parent also tests that a newer version is not overwritten, an unrelated sentinel remains unchanged, and no staging files remain. No game, Python profile or installed app preferences are touched. GPU/FPS, hardware settings and game configuration writes remain outside this checkpoint.
