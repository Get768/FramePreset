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

The staged settings reader also requires the same fixed local NTFS volume
for all three held handles (profile, versioned directory, leaf). It uses
the [volume GUID form of GetFinalPathNameByHandleW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew)
and [GetVolumeInformationByHandleW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationbyhandlew)
for each held handle, then checks [GetDriveTypeW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getdrivetypew)
on the bounded GUID root with its trailing separator. No drive-letter,
UNC or caller-supplied path fallback is used. All three roots must match
before the bounded read and again afterwards. This remains a read-only
check: a normalized final name does not prove that the original path was
opened without traversing a junction, symlink or other reparse point.
The caller must still independently establish that chain and the game identity.

The native unit test `held_directories_distinguish_sibling_slots_and_refuse_files`
requires a fixed local NTFS temporary directory. It now also asserts the
held profile, parent and leaf volume roots agree. Portable tests exercise
missing and malformed GUID results, non-fixed and non-NTFS facts, and
pre-read/post-read disagreement. The native test is not a real-game or
standard-account qualification.

The staged reader can now open the two literal child names relative to an
independently approved, already-held profile directory, using the
[existing-only user-mode NtCreateFile contract](https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntcreatefile).
It checks the profile identity before opening the versioned directory,
and the exact directory identity, name and volume before opening the leaf.
Each open uses read-only access, FILE_OPEN, and type-neutral
FILE_OPEN_REPARSE_POINT; type and reparse attributes are checked on the
returned handles. No fallback to a path string, creation, write or
elevation is used. It deliberately does not claim that the original
profile handle was acquired through a verified ancestry chain, that an
installed game consumes this configuration, or that a later replacement
is race-free.

The native held-directory test now also covers direct relative reads,
wrong approved profiles and parents, an absent leaf with a root fallback
(which must not be used or created), and a hard-linked leaf refusal.
The portable sequencing test ensures the parent is not opened after a
profile refusal, and the leaf is not opened after a parent refusal.
