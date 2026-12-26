# AGENTS.md

This repository is LSENext, a Windows 11-oriented Link Shell Extension successor.

## Project layout

- `crates/lsenext-core`: shared state and link-creation logic
- `crates/lsenext-helper`: small CLI used by Explorer and packaging
- `crates/lsenext-shell`: Explorer shell extension DLL
- `scripts/package.ps1`: builds and packages x64 or arm64 artifacts
- `.github/workflows`: CI and release automation

## Working rules

- Read `REQUIREMENTS.md`, `README.md`, and the relevant crate before changing behavior.
- Keep edits narrow and aligned with the existing Rust + Windows patterns in the repo.
- Do not revert unrelated user changes.
- Prefer ASCII unless a file already uses another encoding or language intentionally.

## Fork rules

This fork stays close to upstream (`SunnyYYLin/LSENext`). For every new feature:

- Look for an existing module to extend before adding one.
- Reuse the existing Windows API wrappers and keep one copy of filesystem logic, in `lsenext-core`.
- Add a dependency only when the workspace has nothing that does the job, and say why in the commit.
- Keep upstream names, layout and formatting; do not reformat or move code that the change does not need.
- One concern per commit, so that upstream changes merge easily and a fix can be offered upstream by itself.
- Get the owner's approval before a large architectural change (new crate, process, DLL or dependency tree).
- Tick a feature in `docs/FEATURE_MATRIX.md` only after an actual test has passed on ARM64 Windows.

## Fork rules

This fork stays close to upstream (`SunnyYYLin/LSENext`). For every new feature:

- Look for an existing module to extend before adding one.
- Reuse the existing Windows API wrappers and keep one copy of filesystem logic, in `lsenext-core`.
- Add a dependency only when the workspace has nothing that does the job, and say why in the commit.
- Keep upstream names, layout and formatting; do not reformat or move code that the change does not need.
- One concern per commit, so that upstream changes merge easily and a fix can be offered upstream by itself.
- Get the owner's approval before a large architectural change (new crate, process, DLL or dependency tree).
- Tick a feature in `docs/FEATURE_MATRIX.md` only after an actual test has passed on ARM64 Windows.

## Command rules

- Use `cargo test --workspace` for validation unless a narrower test is enough.
- For packaging, use GitHub Actions workflows instead of local packaging.

## Release workflow

### Alpha pre-release (automatic)

- Push to `main` triggers `.github/workflows/alpha.yml`.
- Alpha tag is computed as `v<version>-alpha.<next>` where `<version>` is the `$version` variable in `alpha.yml`.
- After publishing a stable release, bump `$version` in `alpha.yml` to the next minor/patch version.

### Beta pre-release

1. Create and push a tag: `git tag vX.Y.Z-beta.N && git push origin vX.Y.Z-beta.N`.
2. `.github/workflows/release.yml` triggers automatically: builds and publishes a GitHub pre-release without deleting previous pre-releases.

### Stable release

1. Bump `version` in workspace `Cargo.toml`.
2. Update `$version` in `.github/workflows/alpha.yml` to the next development version.
3. Commit and push to `main`.
4. Create and push a tag: `git tag vX.Y.Z && git push origin vX.Y.Z`.
5. `.github/workflows/release.yml` triggers automatically: builds, deletes all pre-releases, and creates the stable release.

### Version bump checklist

- `Cargo.toml` → `workspace.package.version`
- `.github/workflows/alpha.yml` → `$version` (next dev version)
- `.github/workflows/release.yml` → uses `${{ github.ref_name }}` dynamically (no change needed)
- `crates/lsenext-shell/src/lib.rs` → automatically uses `env!("CARGO_PKG_VERSION")`
- `crates/lsenext-helper/src/main.rs` → automatically uses `env!("CARGO_PKG_VERSION")`

## Build targets

- Windows x64: `x86_64-pc-windows-msvc`
- Windows arm64: `aarch64-pc-windows-msvc`

## Product scope

- Explorer context-menu commands for picking link sources and creating symbolic links or junctions.
- Persist picked sources in `%LOCALAPPDATA%\LSENext\state.json`.
- Keep the helper, shell DLL, and packaging outputs consistent across architectures.
