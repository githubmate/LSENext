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
- **Arke**: used by hand from the menu of Arke 0.15.1, a third-party file
  manager, on the PC, with the result then checked on disk. It does not tick a
  box, because Explorer builds its menu differently.
- `-` means it does not apply; `none` means not implemented.

Runs are recorded in [ARM64_COMPATIBILITY.md](ARM64_COMPATIBILITY.md).

## Links

| Done | LSE feature | LSENext | Operation | Explorer | Arke |
| --- | --- | --- | --- | --- | --- |
| [ ] | Pick Link Source | implemented | partial: only the state file is tested | not tested | pass: file, folder, link, two files |
| [ ] | Cancel Link Creation | implemented as Clear Link Source | not tested | not tested | pass |
| [ ] | Drop hard link | implemented | pass, PC and CI | not tested | pass |
| [ ] | Drop several hard links | implemented | pass, PC and CI | not tested | pass: two files, one with a Unicode name |
| [ ] | Drop junction | implemented | pass, PC and CI | not tested | pass |
| [ ] | Drop symbolic link, absolute | implemented | pass for files, PC and CI | not tested | pass |
| [ ] | Drop symbolic link, relative | implemented | pass, PC and CI | not tested | pass |
| [ ] | Create links from the selection, choosing the folder | implemented | pass, PC and CI (same code as Drop) | not tested | pass for symbolic links; relative and hard links, junctions not tested |
| [ ] | Administrator prompt for symbolic links | implemented | not tested; only argument quoting is | not tested | not tested |
| [ ] | Drag-and-drop menu | none | | | |
| [ ] | Create, copy or replace volume mountpoints | none | | | |
| [ ] | Copy a hard link or junction as a link | implemented | pass, PC and CI | not tested | not tested |
| [ ] | Copy a symbolic link as a link | implemented | pass, PC and CI | not tested | pass |
| [ ] | Replace the target of a hard link or junction | implemented | pass, PC and CI | not tested | not tested |
| [ ] | Replace the target of a symbolic link | implemented | pass, PC and CI | not tested | pass, including the question first |
| [ ] | Show hard link names or a junction's target | implemented | pass, PC and CI | not tested | not tested |
| [ ] | Show a symbolic link's target | implemented | pass, PC and CI | not tested | pass |
| [ ] | Show a mountpoint's volume | implemented | not tested on a real mountpoint | not tested | not tested |

## Behaviour of link creation

| Done | Behaviour | LSENext | Operation |
| --- | --- | --- | --- |
| [x] | Automatic rename, never overwriting | `name (1)`; LSE uses its own wording | pass, PC and CI |
| [x] | Paths of about 400 characters, hard links and junctions | works | pass, PC and CI |
| [ ] | Paths up to 32,767 characters | not tested; a junction target is limited to roughly 4,000 | not tested |
| [x] | Unicode file names, hard links | works | pass, PC and CI |
| [x] | Removing a junction keeps the target's contents | works | pass, PC and CI |
| [x] | A deleted source is reported and the rest continue | works | pass, PC and CI |
| [x] | A failed replacement leaves the original link | works for a junction held open by another program | pass, PC and CI |
| [x] | Replacing or copying refuses ordinary files and folders | works | pass, PC and CI |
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
| [ ] | Context menu | Windows 11 first-level menu; LSE uses the classic menu | Explorer not tested; works in Arke |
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

## Largest missing features

1. Smart Copy. On hold until the background worker is approved.
2. Hardlink Clone and Symbolic Link Clone. On hold for the same reason.
3. Volume mountpoints. No approval needed.
4. Overlay icons and the settings application, milestones 6 and 7.
