# FramePreset Rust preview on Windows

The preview builds a native x64 `FramePreset.exe`, a portable ZIP and an installer. The portable ZIP contains the single EXE, the project’s MIT license, and third-party notices. Setup installs the same EXE for the current user, adds a Start menu entry and an uninstaller, and does not install a service, driver, runtime, PresentMon, or updater. No elevation is requested by the installer.

This is not an update to FramePreset 0.9.3. The preview has its own application identity, installation folder, and shortcut so both builds can coexist. It does not import, replace, or delete existing settings or backups. The files are unsigned, so Windows can show a reputation warning. Verify the SHA-256 files against the official run or release before you decide whether to run them.

## Build and verification

A reviewed push changing build inputs on `Get768/FramePreset:rust-preview` runs one standard GitHub-hosted `windows-2025` job. This does not change the stable project or publish a release. The job checks out its exact commit using read-only permissions, does not persist credentials or read secrets, and uploads a seven-day Actions artifact. Review its build receipt before any later release.

The job uses the official [Rust 1.85.1](https://blog.rust-lang.org/2025/03/18/Rust-1.85.1/) `x86_64-pc-windows-msvc` toolchain from `static.rust-lang.org`; its [Rustup](https://rust-lang.github.io/rustup/installation/index.html) and Cargo settings are isolated in temporary storage. This preview has no Cargo dependencies. After [`cargo fetch --locked`](https://doc.rust-lang.org/cargo/commands/cargo-fetch.html), native tests and release compilation use both `--locked` and `--offline`. The build requests a [static C runtime](https://doc.rust-lang.org/reference/linkage.html) and checks the executable’s x64 GUI header and direct system-DLL imports. The package does not include Visual C++ Redistributable files, Python, Tcl/Tk, or any separate application DLL.

The builder downloads [Inno Setup 6.7.4](https://github.com/jrsoftware/issrc/releases/expanded_assets/is-6_7_4) over HTTPS, verifies its published SHA-256, and uses it only on the disposable runner. It checks the system-only HUD in English and Russian from the extracted portable ZIP and from the installed executable, then verifies uninstall registration, shortcut removal, and the survival of both baseline and preview app-data canaries. With this branch’s required foreground acceptance, Windows must observe two owned test windows in sequence and the preview must also see and record that sequence by returning success. If the runner cannot legitimately change focus, that check is reported as skipped, never passed. These checks do not prove live game capture, actual game performance, Windows 10 hardware compatibility, or feature parity with 0.9.3.

The outputs are `FramePreset-<version>-RustPreview-Windows-x64-Setup.exe`, `FramePreset-<version>-RustPreview-Windows-x64-Portable.zip`, `build-receipt.json`, and `SHA256SUMS.txt`. See [GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) and [downloading workflow artifacts](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts).

## Performance comparison

Use the separate `tools/compare-windows.ps1` protocol against the official no-provider 0.9.3 portable build and this preview on the same host. Verify the 0.9.3 archive first: SHA-256 `82de04b94a5041ffa21b349eaeddfd5ee3b1b596d7a3f4216d293088a72720b0`; the extracted baseline `FramePreset/FramePreset.exe` SHA-256 is `3ea8f33193574bab14b8b9f0d995cf495de9e1382ffb19745fbf7060290bab2e`. Compare Dashboard and system-only HUD separately, with fresh app data and no capture provider. An unavailable UI control or a failed mode transition is an unmeasured mode, not a result. Package bytes, latency, memory, CPU usage, and actual in-game FPS are separate claims.

## Third-party projects and documentation

- [Rust source tag 1.85.1](https://github.com/rust-lang/rust/tree/1.85.1): MIT and Apache 2.0 plus the full upstream copyright file are shipped.
- [Inno Setup 6.7.4](https://github.com/jrsoftware/issrc/tree/is-6_7_4), [per-user install documentation](https://jrsoftware.org/inno-setup/documentation/topic_setup_privilegesrequired.htm), and [license](https://github.com/jrsoftware/issrc/blob/is-6_7_4/license.txt). The notice is shipped; the compiler is not.
- [Microsoft C++ deployment and static linking](https://learn.microsoft.com/en-us/cpp/windows/deployment-in-visual-cpp). Building and distributing with the Microsoft tools remains subject to their licensing terms.
- [GitHub Checkout](https://github.com/actions/checkout) and [GitHub Upload Artifact](https://github.com/actions/upload-artifact) run only in CI.
