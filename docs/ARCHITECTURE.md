# Architecture

## Current design

```
Explorer
  | COM, out of process
dllhost.exe (surrogate) -- lsenext-shell.dll (IExplorerCommand)
  |                              |
  |                              +-- lsenext-core: state, links, elevation
  | ShellExecuteEx "runas", only when a link needs administrator rights
lsenext-helper.exe -- lsenext-core
```

- The shell DLL holds menu logic only. Filesystem work lives in `lsenext-core`.
- `lsenext-helper.exe` is the only process that ever runs elevated.
- Picked sources are stored in `%LOCALAPPDATA%\LSENext\state.json`.
- Registration is by sparse package identity, not by writing CLSIDs to the registry.

## Rules for new code

1. Nothing recursive runs inside `GetState`, `GetTitle`, `EnumSubCommands` or
   `Invoke`. `Invoke` may create a handful of links; everything else is handed
   to a worker process.
2. Filesystem operations go into `lsenext-core` as library functions that
   report progress through a callback and check a cancellation flag. They never
   show user interface.
3. `unsafe` blocks state the invariant that makes them sound.
4. A reparse point is never followed unless the caller asked for that.
5. Nothing is deleted before its replacement has been validated.

## Proposed additions

Nothing in the "needs approval" rows is built before the owner approves it. On
2026-12-26 the owner chose small link features first, so the background worker
is **on hold**.

| Part | Where it goes | New dependency | Approval |
| --- | --- | --- | --- |
| File identity, inspect, copy and replace links | built: `existing.rs`, extending `reparse.rs`, `links.rs` and `operations.rs` | none | not needed, no structural change |
| Volume mountpoints | extends the same modules | none | not needed, no structural change |
| Clone, Smart Copy, Smart Move | one new module in `lsenext-core` that walks a folder tree | none | not needed once the worker is approved |
| **Background worker** | the existing `lsenext-helper.exe`, with new commands | none | **needed** |
| Overlay icons | separate small DLL | none | needed, milestone 6 |
| Settings application | new crate | egui, a large dependency tree | needed, milestone 7 |

### Background worker

Problem: menu commands run inside the menu's host process. A recursive copy
there would block it for minutes, with no progress and no way to cancel.

Proposal: the menu starts `lsenext-helper.exe` with a command and returns at
once. The helper reads the picked sources from the existing `state.json`, does
the work through `lsenext-core`, and shows the standard Windows progress dialog
(`IProgressDialog`), which already has a Cancel button. At the end it writes a
report file and shows a summary.

- No new process, service, job queue or message protocol. The helper is already
  installed beside the DLL and already creates links when elevated.
- The `windows` crate is already in the workspace for the shell DLL.
- `lsenext-core` only calls a progress callback that can answer "stop". It has
  no user interface and can be tested without Explorer.
- If the helper crashes, Explorer and the menu are unaffected. Originals are
  safe because nothing is deleted before its copy has been checked.

This replaces an earlier idea with job files and separate progress files, which
was more complicated than needed.

### Overlay icons

`IShellIconOverlayIdentifier` handlers are registered machine-wide and loaded
into Explorer itself and into other programs that show file dialogs. They cannot
use the surrogate process that isolates the menu, so they need their own DLL.

### Settings application

egui was the recommended toolkit, but it would be the largest dependency in the
project. A decision between egui and a plain Windows dialog is due at milestone 7.
