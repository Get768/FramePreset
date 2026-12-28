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

## Installed preview: choose a game executable

In the Rust Windows preview, open the Steam library view and choose one local
game executable. This is manual identification, not auto-discovery or a request
to start recording FPS. A Godot hint recognizes a same-name adjacent PCK or an
EOF-embedded pack header, following the [Godot pack reader](https://github.com/godotengine/godot/blob/4.3-stable/core/io/file_access_pack.cpp).
It does not read the pack index or its assets. Section-only and post-signed
layouts without a recognized footer may be unknown. If Unity and Godot markers
both match, the picker reports conflicting markers rather than guessing.
None of these results enables edits, launches the game or verifies its identity.
