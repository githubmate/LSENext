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

## Planned additions

| Part | Where | Why there |
| --- | --- | --- |
| File identity, reparse reading, mountpoints | modules in `lsenext-core` | shared by every operation |
| Clone, Smart Copy, Smart Move engine | module in `lsenext-core` | testable without Explorer |
| Worker process | new commands in `lsenext-helper` | the helper already exists beside the DLL and is already packaged, so no new executable is needed |
| Settings application | new crate `lsenext-settings` (egui) | keeps GUI dependencies out of the shell DLL |
| Overlay icons | new crate, separate DLL | see below |

The shell passes a job to the worker as a file under `%LOCALAPPDATA%\LSENext\jobs`
and starts the helper. The worker writes progress and its final report beside
it. If the worker crashes, the job file without a final report is the evidence,
and Explorer is unaffected because it was never waiting.

**Overlay icons need their own DLL.** `IShellIconOverlayIdentifier` handlers are
registered machine-wide and loaded into Explorer's own process, and into other
programs that show file dialogs. They cannot use the surrogate that isolates the
context menu. A separate, very small DLL keeps the crash risk away from the menu.
