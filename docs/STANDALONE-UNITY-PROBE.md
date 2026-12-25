# Standalone Unity detection probe

`FramePreset --standalone-unity-check EXE` is a development check, not a game
library UI. It inspects only the explicitly selected local x64 Windows
executable, its adjacent x64 `UnityPlayer.dll`, and the existence and size of
`<exe stem>_Data/boot.config`. It reports a structural Unity hint with monitoring
only; it does not scan sibling games, read config values, authorize edits,
verify signatures or anti-cheat status, or launch any executable.

A manual archive-layout check used the unmodified Windows release of
[Simple (ODJ 10.08.) by CRA Games](https://cookiera.itch.io/simple).
The diagnostic recognized the game files in an offline inspected copy.
The game was not started for this check, no settings were applied, and no
game binaries are included or fetched by CI. The test job uses a tiny
synthetic header fixture for native Windows regression testing.
