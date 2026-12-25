# Staged portable executable check

The Windows-only Rust experiment can validate the bytes of an explicitly
selected executable from the [upstream portable release][upstream]. It
accepts the exact AMD64 release member suffix and exact byte length,
checks the PE32+/AMD64 header, and uses [Windows CNG SHA-256][cng] to
compare against the previously measured executable digest. The read-only
handle excludes writers and delete sharing and rejects a final
reparse-point object.

This confirms only the bytes read through that handle. It does not
authenticate the surrounding archive, ancestor directories, assets, a
running process, the profile path, or the renderer. It does not start
the game, edit files, scan Steam, or enable Apply. No dependency or
installer changes are included. The hosted check uses a synthetic PE
header with a separate digest, not a downloaded or running game and
not a standard-user compatibility result.

[upstream]: https://github.com/supertuxkart/stk-code/releases/tag/1.5
[cng]: https://learn.microsoft.com/windows/win32/api/bcrypt/nf-bcrypt-bcrypthash
