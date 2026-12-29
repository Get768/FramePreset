# Frostpunk 2 preset preview

In **Steam**, scan your local Steam installation or choose one library. Select a verified **Frostpunk 2** row, open **Preset preview**, choose a preset and press **Preview changes**. Opening the preview page does not read the settings file. The second action reads one verified local configuration and shows changed scalars by original line number, with current and proposed values side by side. The value fields are read-only and keyboard-scrollable.

- Only the Steam edition of Frostpunk 2 (AppID 1601580) is supported. Presence of an expected installation signature is an on-disk check, not publisher authentication or proof that no protection is active. Known protection markers and inconsistent or incomplete verification block the preview.
- The planner resolves the current user's Windows Local AppData through the OS. It accepts no free-form config path, and only reads the expected `GameUserSettings.ini`. Opened metadata and content must satisfy local-file, link and size checks. Verification catches ordinary concurrent changes, not all hostile file races.
- The preview reports only the allowlisted current and proposed scalar values. It cannot apply or restore settings, change the Steam installation, launch the game, change process priorities, request elevation, or predict an FPS improvement. A read may update filesystem access metadata.
- Settings preserved but not changed are not listed. Missing supported settings are never created.

`--preset-gui-smoke` opens the real Windows view with fixed synthetic line/value rows. It verifies those rows and both read-only fields without reading a game or Local AppData. The reviewed planner has separate synthetic tests for exact preservation and rejections. Never test this feature against an actual game installation as part of packaging or CI.

See [Windows known-folder resolution](https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderpath) and [Unreal Engine scalability settings](https://dev.epicgames.com/documentation/en-us/unreal-engine/scalability-reference-for-unreal-engine).

The read-only preview refuses files containing embedded byte-order marks or
control characters other than normal tabs and CR/LF line endings. A single
leading encoding mark remains supported. No settings are written.
