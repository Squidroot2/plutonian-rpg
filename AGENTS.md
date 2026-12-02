# Repository Guidelines

## Project Structure & Module Organization

This Linux desktop RPG uses Rust 2024, Bevy 0.20, and Avian 0.8.
  The root package is the game crate: `src/lib.rs` constructs the game and
  registers feature plugins, while `src/main.rs` parses process arguments.
  Tool crates live under `crates/`, including `crates/plutonian-save`.
  Unit tests live beside their systems, and `src/smoke/` holds desktop scenarios.
  Keep Blender sources in `art/`, runtime GLBs in `assets/models/`, and asset tooling in `scripts/`.

## Build, Test, and Development Commands

Install Git LFS (`git-lfs`) and run `git lfs install` before cloning so the checkout contains the binary assets.
  If an existing checkout contains only pointers in place of those assets,
  install Git LFS, run `git lfs install`, then run `git lfs pull` from the repository root.
  Set `lfs: true` on every GitHub Actions checkout.

Run these commands from the repository root with Rust 1.97.1 or newer.

- `cargo run --locked` launches the game. The default build excludes the desktop smoke scenarios; they are behind the `smoke` Cargo feature.
- `cargo build --locked` builds the executable. `cargo check --locked` checks compilation without linking.
- `cargo fmt --check` checks formatting. `cargo fmt` applies it.
- `cargo test --locked` runs Rust tests. `cargo clippy --locked --all-targets` runs lint checks.
- `cargo run --locked -p plutonian-assets` validates the checked-in GLBs and their gameplay contracts.
- `cargo run --locked --features smoke -- --smoke-test` exercises the gameplay arena.
- `cargo run --locked --features smoke -- --smoke-world` exercises the shipped map, tent storage, Old Relay, and bed-save rollback.
- `cargo run --locked --features smoke -- --smoke-nemi` exercises Nemi's combat reactions and the solo quest route.
- Agents run the smoke scenarios as `scripts/smoke.sh <scenario>`, unsandboxed: the agent sandbox hides the GPU devices, and a "could not detect a GPU" failure from inside it is an artifact, not a host property. See `docs/contributing/verification.md`.

Run `cargo test --locked` after every change.
  Before handing off Rust changes, run `cargo fmt --check` and `cargo clippy --locked --all-targets`.
  Fix any failures and rerun the relevant checks.
  Coverage collection is optional;
  run it only when coverage statistics are requested.
  See `docs/contributing/verification.md` for coverage commands.

## Coding Style & Naming Conventions

Use rustfmt, four-space indentation, `snake_case` functions and modules, and `PascalCase` types.
  Follow existing Python formatting, name assets descriptively, and keep `Cargo.lock` tracked.

- The crate's Clippy denies live in `[workspace.lints.clippy]` in the root `Cargo.toml`, with thresholds and banned methods in `clippy.toml`; every member crate inherits them.
  The ones that shape how code is written: no `as` casts and no `.az`/`.cast` (use `checked_as` with an `expect` justification, or a total variant), no `unwrap`, no function over 150 lines, and the `perf` group denied.
  Every `#[allow]` and `#[expect]` must carry a `reason` naming the reader or the invariant (`allow_attributes_without_reason` denied); suppress nothing the workspace already allows, such as `too_many_arguments`.
  Write to the denies from the start — meeting them at the clippy run means rewriting finished code.
  Split long functions at a responsibility boundary.
  Give smoke assertions and state transitions a named helper for the phase they exercise.
- Preserve gameplay behavior and tuning values during refactors, and preserve
  save-format behavior for the current save version only.
  Do not add save migrations or legacy save decoders without an explicit request.
  Preserve frame and schedule ordering when extracting systems or helpers.
- How code is written here — shared-state writes, ECS design, testable mechanics, tuning values, reuse, and comments — lives in `docs/contributing/coding-standards.md`.
  Read it before writing code.

## Documentation

Design documents are stored in `./docs/design`.
  What belongs in a design document — and what does not — is defined in `docs/contributing/design_docs.md`.
  Read it before writing or editing a design document.
How an issue is written — its structure, its labels, and its sequencing — is defined in `docs/contributing/creating_issues.md`.
  Read it before creating or editing an issue.
  Design documents should include the high level decisions, the reasoning behind those decisions, and how those features are implemented 

Documentation for players is put in Markdown files inside of `./docs/guide`

Instruction for developers is put in Markdown files inside of `./docs/contributing`

Make sure all documentation is kept up to date as changes are made.
For schedule dependencies and state transitions, see the [system schedules reference](docs/design/system-schedules.md).

Use semantic line breaks (one clause per line) when writing Markdown files

## Testing Guidelines

Use `#[test]` with descriptive behavior names.
  Cover quest progression, premature actions, and duplicates.
  Test gameplay systems without a renderer.

Run the relevant desktop smoke scenarios for movement, combat, UI, loading, and changes to the smoke drivers themselves.
  They require a desktop and save screenshots in `/tmp/plutonian-*.png`.
  For frame-driven checks, separate input, state assertions, and screenshot capture when they depend on different frames.
  Report which scenarios passed, which needed retries, and any that could not run.

## Blender Asset Workflow

Export edited `.blend` sources with the README's `--export` command.
  Running `scripts/assets.py` without `--export` overwrites source art.
  Align collision geometry separately and preserve animation names.
