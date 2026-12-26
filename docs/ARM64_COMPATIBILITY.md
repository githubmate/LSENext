# ARM64 compatibility

## Terms

| Term | Meaning | Usable here |
| --- | --- | --- |
| ARM64 native | PE machine `0xAA64`, ARM64 code throughout | yes, this is what we ship |
| ARM64EC | ARM64 code that follows the x64 calling rules so it can mix with x64 code in one process; PE machine reads as x64 | no: a native ARM64 `dllhost.exe` cannot load it |
| x64 emulation | x64 programs translated by Windows on ARM | fine for stand-alone programs, not for a shell extension DLL |
| ARM64-compatible installer | an installer that runs on ARM64, possibly emulated, and says nothing about the files inside | not enough by itself |

The host process decides. A shell extension DLL must match the process that
loads it, and on ARM64 Windows that process is native ARM64.

## Hardware record

Machine: Snapdragon X Plus X1P42100, Windows 11 Home 26H2 build 26300.10253,
rustc 1.100.1 with host `aarch64-pc-windows-msvc`, MSVC 14.52.37025 with native
ARM64 `link.exe`. Standard user, one NTFS volume. Developer
Mode was off until the symbolic link tests that
require it.

| Date | Revision | Check | Result |
| --- | --- | --- | --- |
| 2026-12-26 | upstream `eb2b0d7` | `cargo test --workspace` | 21 passed, 0 failed |
| 2026-12-26 | upstream `eb2b0d7` | release build for `aarch64-pc-windows-msvc` | succeeded |
| 2026-12-26 | upstream `eb2b0d7` | PE machine of the DLL and three executables | all `0xAA64` |
| 2026-12-26 | fork `7c9a4b2` | `cargo test --workspace` | 30 passed, 0 failed, 1 skipped (symbolic links; cargo counts it as passed) |
| 2026-12-26 | fork `7c9a4b2` | release build and `verify-arm64.ps1` | 4 files, all `0xAA64`; the same files are rejected as x64 |
| 2026-12-26 | fork `a67e4a8` | `cargo test --workspace` | 40 passed, 0 failed, 2 skipped (symbolic links) |
| 2026-12-26 | fork `a67e4a8` | release build and `verify-arm64.ps1` | 4 files, all `0xAA64` |
| 2026-12-26 | fork `a67e4a8` | the 2 symbolic link tests, `LSENEXT_REQUIRE_SYMLINKS=1` | 2 passed, 0 failed |
| 2026-12-26 | fork `a67e4a8` | register the package unpacked; load the DLL in `dllhost.exe` | succeeded, in a native ARM64 process |
| 2026-12-26 | fork `a67e4a8` | menu used by hand in Arke 0.15.1, links checked on disk | 7 of 7 links correct; details in [FEATURE_MATRIX.md](FEATURE_MATRIX.md) |
| 2026-12-26 | fork `52958a2` | `cargo test --workspace`, `LSENEXT_REQUIRE_SYMLINKS=1` | 44 passed, 0 failed, 0 skipped |
| 2026-12-26 | fork `52958a2` | release build; `verify-arm64.ps1` on the 2 trial files | all `0xAA64` |
| 2026-12-26 | fork `52958a2` | both menu fixes used by hand in Arke, new link checked on disk | pass |

GitHub's `windows-11-arm` machine, same day, nothing skipped, so symbolic links
are included: 31 passed at `7c9a4b2` and 42 passed at `a67e4a8`. That is a
virtual machine, not this PC.

**Not yet tested on ARM64 hardware:** the menu in Windows Explorer, the
installer, elevated retry, and anything needing a second NTFS volume.

## How the architecture is checked

`scripts/verify-arm64.ps1` reads the PE header of every `.exe` and `.dll` it is
given and fails on a mismatch, an unreadable file, or an empty folder.
`package.ps1` runs it on the files to be packaged, and CI runs it on each build.

CI tests natively on GitHub's `windows-11-arm` machines as well as on x64. A CI
pass shows that the code runs on ARM64 Windows. It does not test Explorer.

## Risks specific to ARM64

| Risk | State |
| --- | --- |
| x64 DLL packaged by mistake | caught by the check script |
| The identity package is marked `neutral`, so Windows does not reject a package holding the wrong architecture | open; the script is the safeguard |
| Installer custom action from WiX must match the package architecture | selected by `$(sys.BUILDARCHSHORT)`; not yet run on hardware |
| The packaging script prefers x64 SDK tools, which run emulated | works by design of Windows; native tools are an optional improvement |
| Overlay handlers load directly into Explorer | design rule: separate ARM64 DLL |
