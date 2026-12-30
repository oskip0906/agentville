# Build desktop packages

Run the scripts from the repository root on a matching build host with stable Rust and Python 3.9+ on PATH. Use a clean checkout, the default native Cargo target and the committed lockfile. The scripts stage new package contents in temporary folders and write archives to `dist/`. Build tools and Python are unnecessary on the destination machine.

## Dependencies and verification

The build downloads only the required [OpenAI Codex app-server release assets](https://github.com/openai/codex/releases/tag/rust-v0.180.0) and upstream [LICENSE](https://github.com/openai/codex/blob/rust-v0.180.0/LICENSE) and [NOTICE](https://github.com/openai/codex/blob/rust-v0.180.0/NOTICE) for the helper. Cargo may fetch locked dependencies separately. No helper or WebView runtime is downloaded at app startup.

For offline builds, prefetch Cargo dependencies for each target, set `CARGO_NET_OFFLINE=true` and set `AGENTVILLE_VENDOR_DIR` to an absolute directory containing the original `LICENSE`, `NOTICE` and the following unmodified archives as needed.

| Host | Archive |
| --- | --- |
| Linux | `codex-app-server-x86_64-unknown-linux-musl.tar.gz` |
| Windows, either toolchain | `codex-app-server-x86_64-pc-windows-msvc.exe.tar.gz` |
| macOS, both required | `codex-app-server-aarch64-apple-darwin.tar.gz` and `codex-app-server-x86_64-apple-darwin.tar.gz` |

[The staging script](vendor.py) checks SHA-256 before opening each archive and again before installing the named executable. Missing offline inputs or mismatches stop the build. When updating the pin, review upstream release digests, executable digests, notices and the runtime verifier together. Never modify, combine or re-sign the helpers. Packages contain the upstream files in `OpenAI-Codex/` and a separate `THIRD-PARTY-NOTICES.txt`. macOS stores these in `Contents/Resources`.

## Linux x86-64

Use a Debian or Ubuntu build host. Build on the oldest glibc baseline you intend to support.

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libxkbcommon-x11-0 libxcb-xkb1
./packaging/linux.sh
./packaging/test-linux.sh dist/AgentVille-6.1.0-linux-x86_64.tar.gz
```

The Linux script produces a portable tarball. AppImage and Debian packages require separate packaging steps. The tarball includes the default and `--no-default-features` builds plus two X11 keyboard libraries and their copyright files. Set `AGENTVILLE_USR` to a compatible Debian sysroot's `usr` directory to source those libraries instead of using `/usr`. The launcher tests the 3D binary with `--version` before passing it any user arguments. Missing GTK or WebKit selects 2D. An actual task is never retried by the launcher.

## Windows x64

Install Visual Studio C++ Build Tools and the Windows SDK for MSVC. From PowerShell run `./packaging/windows.ps1`. The script enables the static C runtime for MSVC. With an installed MinGW toolchain and Rust target, run `./packaging/windows.ps1 -Target x86_64-pc-windows-gnu`. GNU builds include the pinned x64 `WebView2Loader.dll` from the locked `webview2-com-sys` crate. MSVC links the loader statically. The ZIP contains the EXE, helper and notices. The script checks that the packaged EXE starts with `--version`.

If NSIS 3 is on PATH, the same script also creates `AgentVille-6.1.0-windows-x86_64-setup.exe`. This installs under `%LOCALAPPDATA%\Programs\AgentVille` for the current user, adds a Start shortcut and registers an uninstaller without requesting elevation. Uninstall removes the named package files and leaves project data and other files alone.

To compile setup separately on Linux with NSIS, put the verified, extracted ZIP contents directly in `win/` and run the following from the repository root.

```sh
makensis "-DPAYLOAD=$PWD/win" "-DOUTPUT=$PWD/AgentVille-6.1.0-windows-x86_64-setup.exe" -DVERSION=6.1.0 packaging/windows.nsi
```

Use absolute paths. The template includes `AgentVille.exe`, `codex-app-server-x86_64-pc-windows-msvc.exe`, `THIRD-PARTY-NOTICES.txt`, the GNU loader when present and the `OpenAI-Codex` notices. A flat payload must include the full upstream LICENSE and NOTICE in the combined notices file.

## macOS universal

Install Xcode Command Line Tools, then run the following.

```sh
rustup target add x86_64-apple-darwin aarch64-apple-darwin
./packaging/macos.sh
```

Only AgentVille is combined with `lipo`. Both original helper executables stay in `Contents/MacOS`. The script checks both architectures, verifies the ad hoc app signature and helper hashes, then creates and verifies the DMG. Developer ID signing and notarization are separate distribution steps.

## Verification scope

[The CI template](../ci/test.yml) covers native tests and package builds. On Linux it also exercises the GTK-free build, launcher selection, argument forwarding and rejection of tampered inputs.

The Windows and macOS packages for [6.1.0](https://github.com/oskip0906/agentville/releases/tag/v6.1.0) were cross-compiled on Linux. The scripts above run on their respective target systems. The Windows installer is unsigned and the macOS app is ad hoc signed without notarization. OS policy may block either package. Inspecting the files on Linux cannot verify native installation or launch.

Test each archive on a clean target desktop before distribution. Check 2D startup, optional 3D and offline workflows without credentials. Live provider trials require separate authorization.
