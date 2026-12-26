# Continuation notes

## Milestone 1: stabilise

Branch `milestone-1-stabilize`, based on upstream `eb2b0d7`.

**Status:** tests pass on the ARM64 PC and in CI on ARM64, x64 and Linux. The
Explorer menu, administrator prompt and installer have not been tried.

**Fixed** (numbers from [AUDIT.md](AUDIT.md)): D1, D3 to D14, D16, D17.
**Open:** D2 (silent install registers no menu) and D15 (unused translations),
both planned for milestone 7.

**Architecture changes**

- `operations.rs` holds the whole "create links, then retry as administrator"
  action. The shell and the helper each had copies of it.
- `reparse.rs` builds the junction buffer without `unsafe` and without Windows
  calls, so its layout is tested on every platform.
- The shell crate is empty on other systems, so `cargo test --workspace` works
  on Linux as the README says.

**Behaviour that differs from v0.2.5**

- A batch continues after a failure and lists what failed.
- Drop is disabled when several folders are selected. It used only the first.
- Relative links across drives are refused. They silently became absolute.
- Junctions to network paths are refused. Windows cannot follow them.
- A folder `v1.2` that collides becomes `v1.2 (1)`. It became `v1 (1).2`.
- If every picked source has been deleted, the pick is cleared.

**Which fixes a test exercises:** D3 to D5, D7, D9 and the detection part of D6
are tested directly. D1 is tested on the buffer it builds. D10, D11, D12, D16,
D17, the clearing of deleted picks and the disabled multi-folder Drop (D8) are
checked by reading and compiling only. D13 is tested on the message, not across
two volumes. D14 is shown by the Linux job.

**Tests:** symbolic link tests print `SKIPPED` without Developer Mode or
administrator rights, and fail instead when `LSENEXT_REQUIRE_SYMLINKS=1`.

**Known limits:** a relative link is computed from the path as shown, so it can
be wrong when the destination folder is itself reached through a link. Mapped
network drives are often not visible to the elevated helper. A file name that
is not valid Unicode cannot be picked, but can be linked directly.

## Milestone 2: existing links

Branch `milestone-2-existing-links`, on top of milestone 1. No new dependency,
crate or process.

**Added**

- *Inspect Link*: names of a hard link, or the target of a symbolic link,
  junction or volume mountpoint.
- *Drop Copy of Link*: pick links, then copy them as links. A relative symbolic
  link gets a new relative target so that it leads to the same place.
- *Replace Link Target...*: pick the new target, then choose this on the link.
  It asks first.

The commands appear only where they apply. The only new file is `existing.rs`;
`reparse.rs`, `links.rs`, `operations.rs`, the helper and the shell are extended.

**How a replacement stays safe:** the new link is created beside the old one,
the two are swapped by renaming, the result is checked, and only then is the old
link removed. A failure puts the old link back. A file with a single name is
never replaced, because that would lose its content.

**Known limits**

- Volume mountpoints can be inspected but not created, copied or replaced.
- A replaced link gets default permissions and dates, not those of the old link.
- If the process is killed during a swap, the old link may remain beside its
  place as `lsenext-<number>-<number>.tmp`.
- Replacing needs 128-bit file IDs, which NTFS and ReFS provide. Elsewhere it
  fails before changing anything.

**Tried by hand** in Arke 0.15.1 on the ARM64 PC (2026-12-26, code `a67e4a8`,
registered unpacked with Developer Mode on): Pick, the four Drop commands, Drop
Copy, Replace and Inspect on a symbolic link, and Clear. All seven links made
were correct on disk, the originals were unchanged and no temporary file was
left. Two flaws seen there were fixed in `52958a2`
and the fixes tried by hand in Arke:

- With nothing picked, LSENext on a folder's background was an empty submenu.
  The entry now hides itself. Arke may show it greyed out once, because it
  remembers the previous menu.
- The folder picker of the *Create ... Links...* commands opened in Documents.
  It now starts in the folder of the selected item. *Create Symbolic Links...*
  was used through to a correct link.

**Open question, for the installer work:** removing the package while its
`dllhost.exe` was running took 99 seconds, and Windows closed that process as
not responding. The process had been open for 47 minutes. Other packaged menus
(Notepad, VS Code, OneDrive) stay open just as long on that PC, and it had no
window left open when checked later, so no leak is known. Not yet compared:
removal with the process closed, or removal of another app's package.

## Next

The owner chose small link features first and has **not** approved long folder
operations in the helper. Do not start clones, Smart Copy or Smart Move before
that approval. The design is in [ARCHITECTURE.md](ARCHITECTURE.md).

Ready to do without it: creating, copying and replacing volume mountpoints, and
trying the menu in Explorer on ARM64, which most checklist boxes wait for.
