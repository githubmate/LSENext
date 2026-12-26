# LSENext repository audit

Audited revision: `eb2b0d7` (v0.2.5), before any change on this branch.
Method: every source, manifest, script and workflow file was read. Statements
about runtime behaviour are marked with how they were established:

- **read**: concluded from the source only
- **checked**: type-checked for the Windows targets with `cargo check`
- **run**: executed, with the machine named

Nothing here is claimed to work merely because code for it exists. Hardware
results are recorded in [ARM64_COMPATIBILITY.md](ARM64_COMPATIBILITY.md).

## 1. Workspace and dependencies

| Crate | Output | Role |
| --- | --- | --- |
| `lsenext-core` | rlib | link creation, picked-source state, elevation, message boxes, Developer Mode |
| `lsenext-helper` | `lsenext-helper.exe`, `lsenext-register.exe`, `lsenext-unregister.exe` (one source, chosen by exe name) | CLI, elevated retry, package registration |
| `lsenext-shell` | `lsenext_shell.dll` | `IExplorerCommand` COM server |

About 2,900 lines of Rust. Dependencies: `windows` 0.58 (shell only),
`windows-sys` 0.59, `serde`, `serde_json`, `thiserror`, `anyhow`, `pathdiff`.
All are pure Rust or bindings, so none blocks ARM64. Edition 2021, `Cargo.lock` committed.

## 2. Windows API and COM usage

- Links: symbolic and hard links go through `std::fs`, which calls
  `CreateSymbolicLinkW` (with the unprivileged-create flag) and
  `CreateHardLinkW`. Junctions write a mount-point reparse buffer with
  `FSCTL_SET_REPARSE_POINT`.
- COM: `IExplorerCommand`, `IEnumExplorerCommand`, `IClassFactory`, and
  `IFileOpenDialog` as a client. Three root CLSIDs are registered
  (file, directory, background); child commands are created directly.
- `DllRegisterServer` returns `E_NOTIMPL` on purpose: registration comes from
  the package manifest. `DllCanUnloadNow` always returns `S_FALSE`, so the DLL
  stays loaded until its host process ends.

## 3. Explorer integration

`packaging/AppxManifest.xml` is a sparse package with external content. It
declares `windows.fileExplorerContextMenus` for `*`, `Directory` and
`Directory\Background`, served by a `com:SurrogateServer`. The DLL is therefore
hosted by `dllhost.exe`, not loaded into `explorer.exe`.

There are no overlay handlers, property sheets, drag-and-drop handlers, or
classic-menu entries. Old classic-menu keys are actively deleted.

## 4. Existing operations

| Operation | Path through the code |
| --- | --- |
| Pick | shell `pick_sources` -> core `save_sources` -> `%LOCALAPPDATA%\LSENext\state.json` |
| Drop | shell `drop_links` -> `execute_batch` -> `create_link`, elevated retry through the helper |
| Create in chosen folder | shell `create_links_from_selection` with a folder picker |
| Clear | core `clear_state` |

All of this runs synchronously inside `Invoke`. That is acceptable for creating
a few links and is not acceptable for recursive work.

## 5. Defects found

| # | Severity | Defect | Location | Basis |
| --- | --- | --- | --- | --- |
| D1 | High | A junction whose target text is long overruns the fixed reparse buffer before the size check, which panics inside the COM host. The `u16` length sums can also overflow. | `links.rs`, `set_mount_point` | read |
| D2 | High | Silent installs leave the menu unregistered. Registration is attached only to the Finish button of the installer's exit dialog, which `msiexec /qn` never shows. | `packaging/LSENext.wxs` | read |
| D3 | High | "Relative" symbolic links across drives become absolute links without telling the user. `pathdiff` returns an absolute path here, so the intended `RelativePathFailed` error never fires. | `links.rs`, `create_platform_link` | read, including the `pathdiff` 0.2.3 source |
| D4 | High | Elevated retries break when a path ends in a backslash. A drive root becomes `"D:\"`, where the closing quote is escaped, so arguments merge. | `elevation.rs` | read |
| D17 | High | An elevated helper that is still refused access asks for elevation again. An elevated process gets no prompt, so helpers start each other without end. | helper `main.rs` | read |
| D5 | Medium | A batch stops at its first failure. Links already made stay, later items are not tried, and the message names only one item. | `links.rs`, `execute_batch` | read |
| D6 | Medium | Deleted sources are not detected. A symbolic link to a missing source is created dangling. | `links.rs`, `create_link` | read |
| D7 | Medium | Folder names containing a dot are renamed wrongly on collision: `v1.2` becomes `v1 (1).2`. | `links.rs` | read |
| D8 | Medium | With several folders selected, Drop silently uses only the first. | shell `drop_links` | read |
| D9 | Medium | `state.json` is overwritten in place, so an interrupted write leaves it corrupt. | `state.rs` | read |
| D10 | Medium | An inaccessible destination is reported as "does not exist", and elevation is not offered. | `links.rs` | read |
| D11 | Medium | Non-Unicode names: `env::args()` panics, and junction targets go through lossy conversion. | helper `main.rs`, `links.rs` | read |
| D12 | Low | Collision check and creation are separate steps, so a name taken in between fails the item. | `links.rs` | read |
| D13 | Low | Cross-volume hard links and the per-file link limit show only a raw OS error. | `links.rs` | read |
| D14 | Low | `cargo test --workspace` does not compile on Linux, although the README says it does. | shell crate | run, Linux: 38 compile errors |
| D15 | Low | `resources/strings/*.json` is installed but never read. Menu titles are hard-coded English. | whole repo | read |
| D16 | Low | A failure while deleting legacy menu keys makes Pick report an error although the pick was saved. | `state.rs` | read |

### Points for the maintainer rather than code defects

- **No `LICENSE` file.** The README links to one and `Cargo.toml` declares MIT.
  This fork keeps the declared licence and attribution. The file itself should
  come from upstream, because it has to name the copyright holder.
- **Root certificate.** The installer creates a self-signed certificate per
  build and trusts it in `LocalMachine\Root`. The private key is deleted after
  the build, but trusting it as a root is broader than required.
- **The alpha workflow publishes a pre-release on every push to `main`.** On a
  fork this would create releases, so work here stays on branches.

## 6. Existing tests

The baseline passes 21 of 21 on ARM64 Windows: 14 in `lsenext-core`, 7 in
`lsenext-shell`, none in the helper. They cover name and CLI conversions,
junction prefix text, menu composition and a state round trip. Only one touches
a real filesystem (`junction_links_to_directory_target`). There is **no** test
that creates a real hard link or symbolic link, and none for collisions,
Unicode, long paths, elevation arguments, or registration. The Developer Mode
test has an empty body on Windows.

`menu_subcommands` in `state.rs` is compiled only for tests. It tests a classic
menu that no longer exists, so those tests do not cover the shipped menu.

## 7. Reusable parts

Keep: the COM object model and CLSIDs, sparse-package registration, `LinkKind`,
`PickedSource`, `SelectionState`, the junction reparse writer after fixing D1,
Developer Mode detection, elevation through the helper, and the WiX project.
