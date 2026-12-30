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

### Reopen an independently approved profile from its volume root

The staged read-only prototype can now take a separately approved fixed NTFS
volume GUID, exact volume-relative profile name and profile/parent identities.
The input name is not obtained from a decoded journal or by scanning drives.
It opens the ordinary volume-root directory, then walks at most 32 bounded
single UTF-16 components using existing-only directory-relative handles. Every
step requires an ordinary directory (not a device or reparse point), the same
volume, a distinct identity and an exact normalized path prefix. The final
profile identity must equal the independent approval before the two literal
settings children are opened. The chain stays held through the bounded read
and every name and identity is checked again afterward. No data or settings
are changed; no scan, fallback path, privilege, or write lease is provided.
The root GUID parser is separate from the existing non-root parser.

Native entry points use the documented
[CreateFileW directory flags](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew),
[GetFinalPathNameByHandleW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew)
and existing-only [NtCreateFile](https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntcreatefile)
with one validated name per step. A root or ancestor that cannot be observed
or opened with the ordinary user's rights is refused. This remains a
disposable-fixture read path, not installed-game discovery or production
Apply/Undo. The caller must establish consent and a trusted expected path and
identities independently; the existing native test opens only its own scratch
profile.

### Disposable no-replace transaction fixture (test-only)

A separate compiled-test-only experiment models three exact names: live
configuration, escrow and candidate. The independent approval supplies a
verified slot and two distinct file identities, exact bytes and observed
normal-file metadata. Journal phase determines direction. An occupied,
unverified, hard-linked, foreign or mismatched name never authorizes a
replacement. The gap after relocating the original is recognized only
when the exact old file is held in escrow and the exact durable candidate
is held at its approved name. A completed operation does not reassert itself.

The Windows test uses the documented
[existing-only NtCreateFile](https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntcreatefile)
and the documented user-mode [NtSetInformationFile/FileRenameInformation](https://learn.microsoft.com/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntsetinformationfile)
with [FILE_RENAME_INFORMATION](https://learn.microsoft.com/windows-hardware/drivers/ddi/ntifs/ns-ntifs-_file_rename_information),
one literal child name, a pinned ordinary parent handle, exclusive
source handles and ReplaceIfExists false. It creates and flushes its own
fixture files, records the pending direction in a new journal, and checks
the actual identities and bytes before and after each rename. It reopens
the intentional missing-leaf gap, deliberately interposes two owned collision
files, and requires their contents to remain unchanged. It then separately
requests an undo, restoring the original file identity and bytes, and retains
the candidate. Owner, primary group, DACL and attributes are observed and
must match before any move; this does not verify SACLs, alternate data
streams, all security semantics, durability after power loss, or independent
crash-process approval. The fixture's original and candidate are independently
created in its own directory. No production config writer, real game,
installation, privilege change, FPS or standard-account qualification follows.

A subsequent integration must establish explicit independently durable
slot/identity approval, exclusive held ancestry, durable phase and
identity-based restart across processes, full metadata/stream policy and
game consumption before enabling Apply/Undo. Never remove a foreign live
file to recover a gap; the test removes only its own deliberately created
collision fixtures.

### Bound restart qualification (test only)

The `FPJ2` envelope encodes the approved slot (profile and parent file IDs),
before/candidate file IDs, exact bytes, file attributes, link counts and
observed owner/group/DACL descriptor, plus phase and fixture binding. The
bounded parser checks a CRC32 for accidental corruption. A valid checksum is
not authentication: recovery must compare the entire decoded record to an
independent expected approval, not trust identities or paths supplied by the
journal. Equal bytes at a different file identity are not the original file.

On Windows the restart fixture creates its own isolated Unicode directory,
pins the exact local NTFS directory handles and uses existing-only,
no-share literal opens. It passes the independent expected record through
the child's inherited standard input. A separate worker compares the actual
slot and durable journal with that authority, moves the source to the
independently observed absent escrow name, and exits before publication.
A new process reopens the gap, refuses both a different equal-byte live
file and a valid re-encoded journal with a different binding, then resumes
the no-replace publication only after the parent restores the disposable
fixture. The same procedure covers explicit Undo. There is no production
game path or writer, no installer or ordinary-account qualification, and
no recovery from power loss, SACL or alternate-data-stream claim. The
test-parent authority channel is a fixture seam, not a production
authentication or storage design.

The fixture uses the documented
[FileRenameInformation](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/ns-ntifs-_file_rename_information)
and [NtCreateFile](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwcreatefile)
interfaces, with no alternate replacement or access-elevation path.
