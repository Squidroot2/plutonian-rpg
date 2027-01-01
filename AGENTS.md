# Repository Guidelines

## Project Structure & Module Organization

This open-world desktop RPG uses Rust 2024, Bevy 0.20, and Avian 0.8.
The workspace splits the game into three layers: `crates/plutonian-game` holds pure gameplay,
`crates/plutonian-ui` holds presentation, menus, HUD, and settings UI,
and the root package (`plutonian-rpg`) constructs the app (`src/lib.rs`), parses process arguments (`src/main.rs`), and houses test/capture drivers.
`crates/plutonian-content` holds the engine-free code that gameplay and tools share:
authored catalog types, how they are read and validated,
and the pure rules that play and validation must agree on.
It and `plutonian-validate` should stay free of the game and engine crates.
`crates/plutonian-asset-contracts` holds the engine-free asset contracts that gameplay and the asset checker share.
Declarations both sides must agree on (model paths, rig bones, clips, timing) belong there.
Checker-only expectations (authored solids, tolerances, and export requirements with no gameplay counterpart) belong in `crates/plutonian-assets`.
Gameplay behavior that loads, spawns, or plays an asset stays in `crates/plutonian-game`.
Tool crates also live under `crates/` (`plutonian-assets`, `plutonian-save`, `plutonian-validate`, `plutonian-art-preview`, and the opt-in `plutonian-sim`).
Unit tests live beside their systems, and `src/smoke/` holds desktop scenarios.
Keep Blender sources in `art/`, runtime GLBs in `assets/models/`, and asset tooling in `scripts/`.

This game is early in development.
Architect code to scale, and do not be afraid to break old saves or configs.
[Do not write fragile tests](docs/contributing/coding-standards.md#bad-tests-are-worse-than-no-tests).

## Build, Test, and Development Commands

Git LFS (`git-lfs`) is required for binary assets; set `lfs: true` on every GitHub Actions checkout (see `README.md` for clone/repair setup).
- See [verification.md](docs/contributing/verification.md) for all verification commands.
- Agents run smoke scenarios as `pwsh scripts/smoke.ps1 <scenario>`, unsandboxed: the agent sandbox hides GPU devices, so a missing-GPU failure inside it is a sandbox artifact, not a host property.
- Before committing, check `git branch --show-current`; never commit directly to `master`.
- Avoid creating new worktrees unless specifically asked for
    - Each worktree requires a full rebuild. 
    - Builds take a significant amount of time and storage space
    - Prefer simply switching branches so the same target directory can be reused

## Coding Style & Naming Conventions

Use `rustfmt`, four-space indentation, `snake_case` functions/modules, and `PascalCase` types.
Follow existing Python formatting, name assets descriptively, and keep `Cargo.lock` tracked.
The workspace Clippy denies and thresholds live in `[workspace.lints.clippy]` (root `Cargo.toml`) and `clippy.toml` — write to them from the start.
Read [coding-standards.md](docs/contributing/coding-standards.md) before writing code.

## Documentation

- Design docs live in `docs/design/`; read [design_docs.md](docs/contributing/design_docs.md) before writing or editing one.
- Issue specifications follow [creating_issues.md](docs/contributing/creating_issues.md).
- Player docs live in `docs/guide/`, and developer docs live in `docs/contributing/`.
- Keep documentation up to date with code changes, and use semantic line breaks (one clause per line) in Markdown files.

## Blender Asset Workflow

Read [art-style.md](docs/design/art-style.md) and [blender_workflow.md](docs/contributing/blender_workflow.md) before touching art.
Export edited `.blend` sources using the `--export` command in [blender_workflow.md](docs/contributing/blender_workflow.md).
After exporting, run `cargo run --locked -p plutonian-assets` from the repository root.
The shipped asset checker runs in the separate `Asset validation` CI job without desktop dependencies or a gameplay build,
but it still needs a full checkout because it reads the `art/` sources, the LFS GLBs under `assets/models/`, the `data/` catalogs, and the GLB literals under `crates/plutonian-asset-contracts/src`.
Gameplay catalog, golden-save, and save-schema checks stay in the `Content and save validation` CI job;
see [verification.md](docs/contributing/verification.md) for which job runs each check.
Running `scripts/blender/assets.py` with no script arguments prints usage; `-- --rebuild-all` overwrites source art by rebuilding every registered asset.
Align collision geometry separately and preserve animation names.
