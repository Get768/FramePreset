# Building a self-contained Windows x64 candidate

The source distribution needs a regular 64-bit Windows installation of Python 3.11 or later with Tcl/Tk. To run without an installed Python interpreter, build and test a separate package. The source distribution does not include CPython binaries.

The optional script `tools/build_win64_bundle.py` works offline, requires no administrator privileges, and does not install software or execute anything from either input archive. It assembles **a ZIP containing a folder with its own interpreter**. It does not produce a single executable or replace testing on Windows.

## Inputs

1. A reviewed FramePreset source ZIP. Get its SHA-256 from the release information or from your own trusted build. Keep the application files under one project root. Do not include screenshots, logs, dumps, personal configuration files, or third-party binaries.
2. The [official full CPython 3.15.3 x64 archive](https://www.python.org/ftp/python/3.15.3/python-3.15.3-amd64.zip), 35,843,172 bytes. The [PSF release manifest](https://www.python.org/ftp/python/3.15.3/windows-3.15.3.json) gives its SHA-256 as `dbc2e800084e725942726e67cc8d9e65574b3c8287f3f09bb89429a8ac284307`. Do not use the [embeddable package](https://docs.python.org/3/using/windows.html#the-embeddable-package); it lacks Tcl/Tk. If verification fails, do not bypass it. A different Python release needs a new pin and review.
3. Python 3.11 or later on the build machine, and an output path that does not already exist. Replace `SOURCE_SHA256` with the reviewed source archive's digest:

```text
python tools/build_win64_bundle.py python-3.15.3-amd64.zip FramePreset-source.zip FramePreset-x64-candidate.zip --source-sha256 SOURCE_SHA256
```

The script verifies both input digests, the expected runtime layout, the presence of `tkinter` and the Tcl/Tk DLLs, x64 PE headers, safe paths and path collisions. It copies runtime files without changing their contents. Keep `runtime/LICENSE.txt`, copyright notices and third-party notices. The [PSF licensing documentation](https://docs.python.org/3.15/license.html) describes the Python Software Foundation License Version 2 and separately licensed components. Review the notices in the actual bundle before publishing it. FramePreset's MIT license does not apply to the bundled runtime.

## Native smoke test

Test on a separate Windows x64 system that has no Python installation, using a standard user account. Extract to a path containing spaces and non-ASCII characters. Run `Verify-Tk.cmd`, then `FramePreset.cmd`. Open the application pages and exit without starting capture or changing game settings. Test edits and rollback only on selected test files. Use `FramePreset-console.cmd` to see startup errors. After a successful run, publish the **final** ZIP digest and state which Windows version you tested.

The assembler has passed tests with synthetic input archives. A complete Windows bundle using the official runtime has not been verified.
