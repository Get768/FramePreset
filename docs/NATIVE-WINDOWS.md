# Windows application and installer

FramePreset ships two Windows x64 formats after the native build and smoke tests pass. Neither needs Python installed on the target machine.

- **Installer:** `FramePreset-<version>-Windows-x64-Setup.exe`. The wizard installs for the current user, normally under `%LOCALAPPDATA%\Programs\FramePreset`, adds a Start menu entry and registers an uninstaller. It does not request administrator privileges. Close FramePreset before updating or uninstalling. The uninstaller removes the installed application, not the separate `%LOCALAPPDATA%\FramePreset` preferences, backups or power-session record.
- **Portable ZIP:** `FramePreset-<version>-Windows-x64-Portable.zip`. Extract the entire folder and run **FramePreset.exe**. Keep the adjacent `_internal` folder. This is a standalone application folder, not a single-file executable or a launcher for installed Python.

Both contain the same GUI application. Neither bundles PresentMon, enables system acceleration, downloads anything during installation, or provides updates automatically. This build is unsigned. Verify the SHA-256 against the matching build before running it and follow your Windows or organization security policy.

## Build from a reviewed commit

In the public repository, open **Actions → Build Windows desktop → Run workflow** on the default branch. The workflow checks out the selected commit on a disposable [Windows x64 GitHub-hosted runner](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), then builds and tests the installer and portable app. It has read-only repository permission. A successful run offers the `FramePreset-Windows-x64` artifact for seven days; this does not create a [GitHub Release](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases).

A maintainer can run the same recipe on a disposable native x64 Windows build host with PowerShell 7 or later:

```powershell
./tools/windows/build-native.ps1 -OutputDirectory .\dist\windows-x64
```

The build downloads verified toolchain inputs and temporarily installs the Inno compiler on the build host. It refuses to overwrite an existing output folder. Do not run installer validation on a workstation where FramePreset is already installed. No build is run by cloning or opening the source project.

## What the receipt checks

The artifact contains `SHA256SUMS.txt` and `build-receipt.json`. The build:

1. Runs the source tests and freezes the app as an x64, windowed [PyInstaller one-folder](https://pyinstaller.org/en/v6.22.3/operating-mode.html#bundling-to-one-folder) program including Tcl/Tk, Python and the shipped locale catalogs.
2. Checks the PE headers and launches the frozen app to exercise an actual Tk window, pages, a read-only preview using a temporary example, and the localized GUI smoke test when catalogs are present.
3. Generates and runs the normal installer in a disposable location, then repeats the checks with the installed application. It runs the uninstaller and checks that the installed app is gone while a separate synthetic backup sentinel is unchanged.

This is not a test of real games, live ETW, sensors, power switching, or click-through behavior in a running game. The installer uses the standard Inno Setup 6 bootstrapper; the **installed application** is x64.

## Toolchain and third-party notices

- [CPython 3.15.3 for Windows](https://www.python.org/downloads/release/python-3153/): the [release manifest](https://www.python.org/ftp/python/3.15.3/windows-3.15.3.json) publishes the exact full x64 archive digest used by the build. The runtime's original `LICENSE.txt` and incorporated notices are copied into every binary package. [Tcl 9.0.5](https://github.com/tcltk/tcl/tree/a7588d4ee47426fd2720fd76f3da38f91114b75f) and [Tk 9.0.5](https://github.com/tcltk/tk/tree/f786c008833e5594ecdb6c7c6645315acadc84e3) license notices are retained unchanged.
- [PyInstaller 6.22.3](https://pypi.org/project/pyinstaller/6.22.3/) is a build tool, not a user dependency. The locked Windows wheel and its build-time dependencies are verified against their [PyPI](https://pypi.org/) file digests. The bundled bootloader retains the [PyInstaller license and exception](https://pyinstaller.org/en/v6.22.3/license.html); FramePreset code remains MIT.
- [Inno Setup 6.7.4](https://github.com/jrsoftware/issrc/releases/tag/is-6_7_4) builds the installer. The compiler download is verified against the [official release digest](https://github.com/jrsoftware/issrc/releases/expanded_assets/is-6_7_4). The compiler is not distributed with FramePreset. The installer and the third-party notice folder retain Inno Setup's original credits and [license](https://github.com/jrsoftware/issrc/blob/c2913c993858a781fcb455bac8b8949c1c366cb8/license.txt).
- The workflow uses the official [checkout](https://github.com/actions/checkout/tree/3d3c42e5aac5ba805825da76410c181273ba90b1) and [artifact upload](https://github.com/actions/upload-artifact/tree/cf430e030ddbb5b0abf93d22962f4752f3646cd9) actions pinned by commit.

The installer and portable ZIP carry the project MIT license separately from `Third-party notices`. FramePreset's MIT license does not relicense these components or optional external tools.
