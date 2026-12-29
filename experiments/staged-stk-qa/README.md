# Staged SuperTuxKart preview contract

This is a test-only join of two development branches, not an installed
adapter. It exercises the current staged-reader policy against the exact
read-only XML adapter from FramePreset commit
[`abe8d7a`](https://github.com/Get768/FramePreset/commit/abe8d7aa44fec937899c0c87fbbf25ae1f0b4479).
The observations are synthetic. Nothing opens the game, modifies XML on disk,
grants approval, or proves the correct profile is consumed at runtime.

To reproduce, build that commit's `experiments/supertuxkart/preview-rust`
library using its locked dependencies. Copy your current FramePreset source
tree into disposable scratch, append the following to
`src/preset_transaction/leaf.rs`, and compile `src/main.rs` with
`CARGO_PKG_VERSION=0.1.7 rustc --edition 2021 --test`. Supply
`--extern framepreset_stk_preview_experiment=<rlib>` and
`-L dependency=<adapter build dependency directory>`.

```rust
#[cfg(test)]
#[path = "../../experiments/staged-stk-qa/staged_preview.rs"]
mod staged_preview;
```

Run the test binary with filter `approved_staged_bytes_alone_reach_xml_preview`.
Do not add this scratch-only module to the Windows application.

On Windows, the same test module also supplies
`native_staged_xml_preview_uses_held_handles_without_writing`.
Run it on a disposable fixed local NTFS workspace. It creates its own
Unicode test profile and uses real Windows handles to read the versioned
configuration, checks the exact in-memory proposal, refuses a root fallback,
and preserves an intervening fixture edit. It does not open a real game,
install the application, validate live FPS, or perform a settings transaction.
