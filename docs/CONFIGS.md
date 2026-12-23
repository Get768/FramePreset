# Configurations and rollback: what FramePreset changes

The config module runs as your normal user. Scanning for games does not change any files. Close the game and its launcher settings, select the game and file, review the diff, then click **Apply**. The game or cloud synchronization can overwrite the file later. FramePreset does not prevent this or guarantee improved frame rates. Rollback refuses to proceed if it detects an intervening edit.

## Allowed profiles

| Game | File and identity checks | Available changes |
|---|---|---|
| Frostpunk 2 (Steam 1601580) | The installation must match appmanifest_1601580.acf and contain the game executable under Frostpunk2/Binaries/Win64. Only the existing %LOCALAPPDATA%/11bitstudios/Frostpunk2/Steam/Saved/Config/Windows/GameUserSettings.ini file is editable. | Exactly one [ScalabilityGroups] section is required. Only shadow, effects, post-processing, view-distance, and texture levels **already written by the game** can be changed. |
| Hollow Knight (Steam 367520) | The manifest must match the app ID and installation directory. The folder must contain hollow_knight.exe and UnityPlayer.dll. Only hollow_knight_Data/boot.config is editable. | Set or change Unity's documented job-worker-count limit manually. It can reduce performance; there is no automatic performance preset based on CPU count. |
| Demo scene | Only the sample explicitly created in the application's state directory. | Try preview, apply, and rollback without installing a game or accessing its files. |
| Other games, unexpected versions or paths, and detected protections | No eligible profile. | Monitoring only. A matching filename or engine name does not authorize changes. |

The installation check is an identity heuristic, not publisher authentication. It is not a guarantee of anti-cheat compatibility. The known protection list is not exhaustive. The profiles were checked against **synthetic** installations; no commercial version was run or benchmarked for these tests. The app does not change EAC, BattlEye, or other protections. It will not guess alternative paths if the edition, store, or installation layout differs.

The Unreal presets change these five groups in order: shadows, effects, post-processing, view distance, and textures. A missing setting is skipped. Level 0 corresponds to Low, and 3 to Epic.

| Preset ID | Levels |
|---|---|
| max_fps | 0 / 0 / 0 / 1 / 1 |
| balanced | 1 / 1 / 1 / 2 / 2 |
| potato | 0 / 0 / 0 / 0 / 0 |
| visual | 3 / 3 / 3 / 3 / 3 |

The potato preset does not push internal resolution below in-game limits or substitute textures. The visual preset does not promise hidden Ultra effects. This module cannot add unsupported DLSS, FSR, XeSS, frame generation, or Reflex. It does not write to the registry or drivers or disable protections.

## Editing and inspection

- Untouched text, mixed CRLF/LF/CR line endings, comments, indentation, key case, and the final newline are preserved. UTF-8 without a BOM and UTF-8/16/32 with a BOM are supported. Unknown encodings are rejected rather than guessed.
- Only allowlisted integer values and ordinary local files up to 512 KiB can be edited. Duplicate supported keys, multiple target sections, malformed values, redirects, links, and certain nonstandard paths block edits.
- Unity's job-worker-count accepts 1 through the smaller of the logical processor count and 64. This is the app's conservative boundary, not a guarantee that the engine will use the value. Roll back to remove a setting that was absent originally.
- The editor supports writes only for the two listed profiles. It does not offer general XML, JSON, YAML, or Engine.ini editing.
- **Inspect a file** supports read-only summaries of JSON, XML, INI, CFG, .config, and simple YAML mappings. Input is limited to 256 KiB and structural and output limits apply. Only recognized graphics keys and constrained numeric or enum values are shown. Paths, tokens, credentials, and unrecognized free text are not displayed. DTDs, entities, stylesheets, and XML includes are blocked. YAML is limited to scalar mappings, with no tags, aliases, lists, or multiline values. This summary is not a full syntax validator.

## Backups

Before replacement, FramePreset saves both versions and a timestamped record with SHA-256 digests under config-history/<random ID> in the application state directory. It verifies the backup before preparing a temporary file next to the target. On Windows, it requests atomic replacement through ReplaceFileW. If replacement is unsupported or access is denied, there is no less safe fallback. Do not elevate privileges just to edit game settings. The test branch on Linux uses os.replace.

Rollback compares the current target and backup bytes with the expected digests. If it detects an intervening edit, rollback stops. Close the game, launcher settings, and other editors before applying or restoring a file. The digest check and atomic replacement are separate operations and do not lock or synchronize external writers. An independent edit made between those steps may still be overwritten.

Before replacing the target, rollback records its intent. If recording completion fails after the original bytes have been restored, FramePreset reports that the bytes were restored and asks you to retry. With that pending intent, a retry verifies the original bytes and finishes the history entry without rewriting the file. If the file still contains the applied bytes, it retries the replacement. It refuses to certify unrelated bytes or to infer completion from an original-file match without a recorded intent.

Grouped rollback preflights all included files and reverts entries newest first. File replacement is atomic **per file**, not across several files. If a later replacement or history update fails, the app reports the number of entries whose bytes were restored during that attempt. Backups may contain personal game settings; keep them local and maintain your own independent backup. Digests detect corruption, not someone with write access to the entire history. These checks do not guarantee recovery after a power loss.


## Reproducing the tests

    python -B -m unittest discover -s tests -p test_configs.py -v

Tests use temporary directories only. They cover synthetic Steam layouts for both profiles, exact byte preservation, several encodings and line endings, edits between preview and apply, changes after apply, damaged backups, replacement failures, wrong paths, grouped rollback conflicts, and inspection privacy. Windows may skip the symbolic-link test if the testing account cannot create links. The tests do not launch commercial games.

## References

- [Epic: Unreal Engine scalability reference](https://dev.epicgames.com/documentation/en-us/unreal-engine/scalability-reference-for-unreal-engine).
- [Unity: job-worker-count and boot.config](https://docs.unity3d.com/2021.1/Documentation/Manual/CommandLineArguments.html).
- Publisher pages: [Frostpunk 2](https://store.steampowered.com/app/1601580/) and [Hollow Knight](https://store.steampowered.com/app/367520/). These identify the Steam titles and list their game modes; they do not confirm FramePreset compatibility with every game version.
