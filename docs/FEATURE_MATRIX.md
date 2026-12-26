# Feature matrix

Status of v0.2.5 at audit time, compared with the behaviour described on the
[Link Shell Extension page](https://schinagl.priv.at/nt/hardlinkshellext/hardlinkshellext.html).
No LSE source code was consulted.

- **Full**: fully implemented, and exercised by a test that touches a real filesystem
- **Partial**: some of the required behaviour is missing
- **Untested**: implemented, but not tested on ARM64
- **None**: not implemented
- **Restricted**: limited by Windows

D-numbers refer to [AUDIT.md](AUDIT.md).

| Feature | Status | Notes |
| --- | --- | --- |
| Pick Link Source, several items | Untested | write is not atomic (D9) |
| Clear Link Source | Untested | the requested "Cancel Link Creation" |
| Drop hard link | Partial | D5, D6, D13; no test creates one |
| Drop symbolic link, absolute | Partial | D5, D6; needs Developer Mode or elevation |
| Drop symbolic link, relative | Partial | wrong across drives (D3) |
| Drop junction | Partial | one real test exists; long targets crash (D1) |
| Create links in a chosen folder | Untested | files only |
| Automatic rename on collision | Partial | D7, D12 |
| Elevated retry | Partial | D4 |
| Unicode paths | Partial | D11 |
| Long paths | Partial | `std::fs` handles them; D1 for junctions; no tests |
| Windows 11 first-level menu | Untested | sparse package |
| Detect and inspect hard links | None | |
| Inspect links, junctions, mountpoints | None | |
| Copy existing links | None | |
| Replace existing links | None | |
| Volume mountpoints | None | creation needs administrator rights |
| Hardlink Clone | None | one volume only; per-file link limit applies |
| Symbolic Link Clone | None | |
| Smart Copy | None | highest-priority gap |
| Smart Move | None | |
| Smart Mirror, DeLorean Copy | None | LSE has them; not in the requested scope |
| Crop, unroll, splice for outer links | None | needed by Smart Copy; LSE defaults to unroll |
| Backup mode: ACLs, streams, sparse | None | not in the requested scope |
| Worker process, progress, cancellation | None | needed before any recursive operation |
| Overlay icons | None / Restricted | Windows honours a limited number of handlers, shared with OneDrive and others |
| Property sheet tab | None | not in the requested scope |
| Drag-and-drop menu | None | not in the requested scope |
| Settings application | None | |
| Localisation | None | two unused JSON files (D15); Indonesian missing |
| MSI for ARM64 and x64 | Untested | interactive only in practice (D2) |
| Silent install | Partial | installs files but registers no menu (D2) |
| Directory hard links | Restricted | NTFS does not allow them |
| Hard links across volumes | Restricted | NTFS does not allow them |
| Smart Move triggered by an ordinary Explorer move | Restricted | would need a hook in Explorer; an explicit command is the safe alternative |

## Top five missing features

1. **Smart Copy** with hard link preservation.
2. **Worker process with progress and cancellation**, which items 1, 3 and 4 need.
3. **Hardlink Clone and Symbolic Link Clone.**
4. **Copying, replacing and inspecting existing links.**
5. **Volume mountpoints**, kept distinct from junctions.
