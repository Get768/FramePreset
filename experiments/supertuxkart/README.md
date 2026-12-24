# SuperTuxKart 1.5 profile experiment

Test-only reference. It proposes a byte-preserving change to the existing
render-target scale in a version 8 XML config, and only when advanced
rendering is enabled. It never writes a file or increases scale. Nothing
discovers or launches the game, and nothing is imported by FramePreset.

Run `python -B -m unittest -v` from this directory. The test data is
synthetic. This is not a Windows compatibility or FPS result.

For future native acceptance, use the free
[Windows portable archive](https://supertuxkart.itch.io/supertuxkart)
and a new writable scratch config directory with the per-process
[SUPERTUXKART_SAVEDIR setting](https://github.com/supertuxkart/stk-code/blob/1.5/src/io/file_manager.cpp#L974-L978).
The game can fall back to its normal directory when the override is not
usable, so prove the isolated directory exists and is writable before any
launch; abort if the intended config is not generated. Do not copy or
open the user's normal config. Test offline without an account.

Upstream references: the [config writer and version](https://github.com/supertuxkart/stk-code/blob/1.5/src/config/user_config.cpp)
and [Video settings](https://github.com/supertuxkart/stk-code/blob/1.5/src/config/user_config.hpp).
No upstream code or game assets are bundled.

The separate read-only archive checker pins the portable ZIP's size and digest
from the [upstream GitHub release](https://github.com/supertuxkart/stk-code/releases/tag/1.5).
It does not download, extract or launch anything. Use it only with an open,
private archive that no other process can modify; this is not a general
safe extractor. Tests use synthetic ZIPs, not the full game archive.

The separate [Rust preview crate](preview-rust/) implements the same
lower-only rule with a narrower XML profile. It is not linked into the app.
