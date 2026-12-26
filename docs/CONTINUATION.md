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

## Next: milestone 2

1. `identity.rs`: volume serial number and 128-bit file ID through
   `GetFileInformationByHandleEx(FileIdInfo)`, and names through
   `FindFirstFileNameW`.
2. Extend `reparse.rs` with a parser that tells symbolic links, junctions and
   volume mountpoints apart.
3. Inspect, copy and validate operations on top of these, each with a test that
   reads the result back.
