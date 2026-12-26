# Implementation roadmap

Each milestone is one branch that builds for both targets, carries its own
tests, and updates [FEATURE_MATRIX.md](FEATURE_MATRIX.md).

| # | Milestone | Contents | Accepted when |
| --- | --- | --- | --- |
| 1 | Stabilise | D1, D3 to D14, D16, D17; architecture check script; native ARM64 CI job | real-filesystem tests pass on ARM64 Windows |
| 2 | Link operations | file identity, hard link enumeration, reparse reader, inspect, copy and validate links and junctions | links are read back and compared, not only created |
| 3 | Clones | after approval of the background worker: folder walk with progress, cancellation and report; helper commands; Hardlink Clone; Symbolic Link Clone | cycle, cancellation and cross-volume tests pass |
| 4 | Smart Copy and Smart Move | identity map, inner link retargeting, crop/unroll/splice policy, validated move | hard link groups in the copy match the source |
| 5 | Mountpoints and replacement | volume APIs, replace with backup and rollback | an interrupted replacement leaves the original usable |
| 6 | Explorer | grouped submenus, new commands, overlay DLL | menu checked by hand on ARM64 Explorer |
| 7 | Settings and installer | egui app, English and Indonesian, diagnostics, silent install (D2) | silent install, upgrade and uninstall checked |
| 8 | Validation | full test pass and hardware record | definition of done reviewed item by item |

## Order and dependencies

- The engine in milestone 3 comes before Smart Copy because both walk trees and
  need the same cancellation and reporting.
- Replacement (5) reuses the reparse reader from 2.
- D2 waits for milestone 7. Fixing it changes installer sequencing and needs
  install and uninstall testing on a real machine.

## Risks

| Risk | Response |
| --- | --- |
| Following a junction out of the tree during a recursive operation | default is never to follow; tests cover junction cycles |
| Data loss in Smart Move | copy, validate, then delete; same-volume moves use a rename |
| ReFS uses 128-bit file IDs | use `FILE_ID_INFO`, not the older 64-bit index |
| Symbolic link tests need privilege | they report a skip locally, and CI fails if they would be skipped |
| Overlay slots already taken | detect it and say so in the settings app |
