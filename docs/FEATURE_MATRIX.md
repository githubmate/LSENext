# Link Shell Extension parity checklist

Compares the original Link Shell Extension (LSE), as described on
[its page](https://schinagl.priv.at/nt/hardlinkshellext/hardlinkshellext.html),
with this version of LSENext. No LSE source code was consulted.

## When a box may be ticked

A feature is complete (`[x]`) only when all of it has passed an actual test on
Windows ARM64. For a menu command that means both the operation and the command
used by hand in Explorer. Code that exists, compiles, or passes on another
platform does not count, and neither does a skipped test.

- **Operation**: automated test on real NTFS files. `pass` names where it ran:
  `PC` is the Snapdragon PC, `CI` is GitHub's `windows-11-arm`.
- **Explorer**: used by hand from the Windows 11 menu on ARM64.
- `-` means it does not apply; `none` means not implemented.

Runs are recorded in [ARM64_COMPATIBILITY.md](ARM64_COMPATIBILITY.md).

## Links

| Done | LSE feature | LSENext | Operation | Explorer |
| --- | --- | --- | --- | --- |
| [ ] | Pick Link Source | implemented | partial: only the state file is tested | not tested |
| [ ] | Cancel Link Creation | implemented as Clear Link Source | not tested | not tested |
| [ ] | Drop hard link | implemented | pass, PC and CI | not tested |
| [ ] | Drop several hard links | implemented | pass, PC and CI | not tested |
| [ ] | Drop junction | implemented | pass, PC and CI | not tested |
| [ ] | Drop symbolic link, absolute | implemented | pass for files, CI only | not tested |
| [ ] | Drop symbolic link, relative | implemented | pass, CI only | not tested |
| [ ] | Administrator prompt for symbolic links | implemented | not tested; only argument quoting is | not tested |
| [ ] | Drag-and-drop menu | none | | |
| [ ] | Volume mountpoints | none | | |
| [ ] | Copy an existing link as a link | none | | |
| [ ] | Replace the target of a link | none | | |
| [ ] | Show link count, sibling names and target | none | | |

## Behaviour of link creation

| Done | Behaviour | LSENext | Operation |
| --- | --- | --- | --- |
| [x] | Automatic rename, never overwriting | `name (1)`; LSE uses its own wording | pass, PC and CI |
| [x] | Paths of about 400 characters, hard links and junctions | works | pass, PC and CI |
| [ ] | Paths up to 32,767 characters | not tested; a junction target is limited to roughly 4,000 | not tested |
| [x] | Unicode file names, hard links | works | pass, PC and CI |
| [x] | Removing a junction keeps the target's contents | works | pass, PC and CI |
| [x] | A deleted source is reported and the rest continue | works | pass, PC and CI |
| [ ] | Hard link to another volume is refused clearly | implemented | only the message is tested; needs a second volume |

## Folder operations

| Done | LSE feature | LSENext |
| --- | --- | --- |
| [ ] | Hardlink Clone | none |
| [ ] | Symbolic Link Clone | none |
| [ ] | Smart Copy | none |
| [ ] | Outer links: crop, unroll, splice | none |
| [ ] | Smart Move | none |
| [ ] | Smart Mirror | none; not in the requested scope |
| [ ] | DeLorean Copy | none; not in the requested scope |
| [ ] | Backup mode (permissions, streams, sparse files) | none; not in the requested scope |

## Integration

| Done | Feature | LSENext | Tested |
| --- | --- | --- | --- |
| [ ] | Context menu | Windows 11 first-level menu; LSE uses the classic menu | not tested |
| [ ] | Overlay icons | none | |
| [ ] | Property sheet tab | none; not in the requested scope | |
| [ ] | Settings application | none | |
| [ ] | Languages | English only; the translation files are unused | |
| [ ] | Installer | MSI for ARM64 and x64 | not tested; silent install registers no menu (D2) |
| [x] | Native ARM64 binaries | the LSE page does not mention ARM64 | pass: PE check, PC and CI |

## Limits set by Windows

- NTFS has no directory hard links, and hard links cannot cross volumes.
- A file can have a limited number of hard links (LSE documents 1023 extra names).
- Smart Move on an ordinary Explorer move would need a hook inside Explorer. An
  explicit command is the safe alternative.
- Windows honours only a limited number of overlay handlers, shared with
  OneDrive and others.

## Top five missing features, in build order

1. Background worker with progress and cancellation; items 2 and 3 need it.
2. Hardlink Clone and Symbolic Link Clone.
3. Smart Copy, the highest-value gap.
4. Inspecting, copying and replacing existing links.
5. Volume mountpoints.
