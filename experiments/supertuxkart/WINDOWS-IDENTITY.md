# SuperTuxKart 1.5 portable Windows identity

The [upstream portable release](https://github.com/supertuxkart/stk-code/releases/tag/1.5)
contains separate x86, AMD64, ARM64 and ARMv7 executables. The experiment
accepts the exact AMD64 member at
`SuperTuxKart-1.5-win/stk-code/build-x86_64/bin/supertuxkart.exe`, not just
a matching filename. The upstream launcher's AMD64 branch uses that
directory as its working directory. The bundled
`stk-code/data/stk_config.xml` is a game asset, not the user's saved
graphics configuration.

The central directory and selected AMD64 executable were inspected using
bounded byte ranges from the official GitHub release. The image is AMD64
PE32+ and its exact digest is pinned in `portable_archive.py`. The rangewise
inspection did not download the full ZIP or verify its whole-file digest;
a later staged-archive check must still use the full size and SHA-256 pin.
Do not use the GitHub pins for a different mirror asset unless its complete
bytes match. Never treat a matching directory name, PE header, or archive
CRC as sufficient identity.

The image check is read-only and has no process or path-discovery API. It
does not verify a live program, the actual installed data, Windows account
behavior, any gameplay setting, or FPS.
