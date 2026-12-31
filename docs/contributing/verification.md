# Verification

Run these commands from the repository root with Rust 1.100 or newer.
PowerShell 7.0 (`pwsh`) or newer on `PATH` is required for smoke scenarios and the golden-saves launcher.

## Command cheatsheet

```sh
cargo fmt --check                                                   # Rust formatting (`cargo fmt` applies it)
cargo clippy --locked --workspace --all-targets --all-features      # Workspace lints (all features)
cargo clippy --locked --workspace --all-targets                     # Workspace lints (default features)
cargo check --locked --features smoke --lib --bins                  # Smoke and capture code without test-only helpers
cargo check --locked --features headless --lib --bins               # Headless binaries without test-only helpers
cargo test --locked                                                 # Unit and headless integration tests
cargo test --locked -p plutonian-game                               # Gameplay crate unit tests only
cargo test --locked -p plutonian-ui --features diagnostics --lib settings # Diagnostics overlay tests
cargo run --locked -p plutonian-validate                            # Gameplay catalog validation
python3 scripts/catalog/check_dependency_graph.py                   # Content and validator stay engine-free
cargo test --locked -p plutonian-content                            # Content tests without the game or engine
cargo test --locked -p plutonian-validate                           # Validator tests without the game or engine
python3 -m unittest discover -s scripts/catalog -p 'test_*.py'      # Dependency graph check tests
cargo run --locked -p plutonian-save -- schema                      # Save schema check
cargo run --locked -p plutonian-assets                              # GLB, rig, and asset contract validation
cargo run --locked --features headless --bin plutonian-navmesh -- build  # Generate prebuilt .nav files under assets/navmesh/
cargo run --locked --features headless --bin plutonian-navmesh -- verify # Verify prebuilt .nav files load with zero generation
cargo run --locked --bin plutonian-sim                              # Headless combat/travel balance report (`--help` for flags)
ruff check scripts/                                                 # Python lint, including Blender scripts
ruff format --check scripts/                                        # Python formatting, including Blender scripts
python3 -m unittest discover -s scripts/release -p 'test_*.py'      # Release policy and preparation tests
python3 -m unittest discover -s scripts -p 'test_residency_bench.py' # Residency replay tests
pyright                                                             # Non-Blender Python type check (needs jsonschema)
pwsh -NoProfile -Command '$files = @(git ls-files -- "scripts/*.ps1"); $f = @(foreach ($p in $files) { Invoke-ScriptAnalyzer -Path $p -Settings ./PSScriptAnalyzerSettings.psd1 }); if ($f.Count -gt 0) { $f | Format-List ScriptName, Line, RuleName, Severity, Message; exit 1 }'
```

**Before pushing Python changes**, including edits under `scripts/blender/`,
run both Ruff commands above.
To match [CI](../../.github/workflows/ci.yml), install Ruff with `python3 -m pip install ruff==0.17.7`.
If the formatting check fails, run `ruff format <changed-file.py>` and rerun both checks.

Desktop smoke scenarios (see [desktop smoke setups](#desktop-smoke-setups)):

```sh
pwsh scripts/smoke.ps1 test
pwsh scripts/smoke.ps1 world
pwsh scripts/smoke.ps1 nemi
pwsh scripts/smoke.ps1 quest-tracking
pwsh scripts/smoke.ps1 drill
pwsh scripts/smoke.ps1 statuses
pwsh scripts/smoke.ps1 audio
pwsh scripts/smoke.ps1 console
```

CI builds and tests Ubuntu and Windows in parallel for non-Markdown changes.
On Ubuntu, build/test, formatting/Clippy, catalog validation, asset/save validation, and script checks
(Ruff, release-policy and dependency-graph tests, PSScriptAnalyzer, Pyright) run as separate parallel jobs,
so each reports its own failures without waiting on the others.
The catalog job installs no desktop dependencies and builds only `plutonian-content` and `plutonian-validate`
(see [isolated validation](content_authoring.md#isolated-validation-in-ci)).
Markdown-only changes run only the Markdown link check.
Windows GPU smoke scenarios run manually.
See [coding standards](coding-standards.md) for testing principles,
[agent review](agent_review.md) for on-demand PR review,
and [profiling](profiling.md) for Tracy, Chrome traces, and `--smoke-bench` baselines.

## Coverage

Install `cargo-llvm-cov` and `rustup component add llvm-tools-preview`,
then use a separate target directory to keep instrumented builds out of `target/`:

```sh
CARGO_TARGET_DIR=/tmp/plutonian-coverage cargo llvm-cov --workspace --html
```

The Coverage workflow runs on pushes to `master` and manual dispatch, publishing an informational report with no threshold gate.

## Headless checks and schedule shuffling

Write new scenario checks headless-first using `src/headless_harness.rs` (20 ms fixed steps, shipped GLBs and Avian colliders on CPU, no renderer or audio).
Reserve desktop smoke scenarios for pixels, real picking, layout, or window/focus behavior.
Run smoke-harness unit tests with `cargo test --locked --features smoke`.

**`InputPlugin` gotcha**: the headless app runs `bevy::input::InputPlugin`, which clears `just_pressed` and `just_released` in `PreUpdate`,
so `ButtonInput::press` issued before `app.update()` is cleared before `Update` reads it.
Synthesize input through `KeyboardInput` / `bevy::input` messages instead (see `tap_key` in `src/headless_harness.rs`).

**Seeded schedule shuffling**: the opt-in `schedule-shuffle` feature enables Bevy's `ScheduleBuildSettings::shuffle_seed` and ambiguity diagnostics without affecting default runs:

```sh
cargo test --locked --features schedule-shuffle headless::schedule_shuffle -- --nocapture
cargo test --locked --features schedule-shuffle headless_harness::schedule_debug::isolated_schedule_reports_ambiguity_shuffles_and_preserves_dependency -- --nocapture
```

Replay a single scenario deterministically with `PLUTONIAN_SHUFFLE_SEED=<seed>` and `PLUTONIAN_SCHEDULE_SINGLE_THREADED=1` (since Bevy's multi-threaded executor can still interleave parallel systems across wall-clock runs).

The full seeded suite runs nightly and on manual dispatch via the `Schedule shuffle` workflow (`.github/workflows/schedule-shuffle.yml`), using a single-threaded executor for reproducible ordering:

```sh
PLUTONIAN_SCHEDULE_SINGLE_THREADED=1 cargo test --locked -p plutonian-rpg --lib --features schedule-shuffle headless::schedule_shuffle:: -- --nocapture
```

The wrapper iterates all configured seeds for every scenario, so a failure prints the scenario, seed, executor mode, and a copyable replay command on its failure line (look for `mode=single-threaded: FAIL` in the job log).
To replay one underlying scenario for a single seed locally, run the scenario named in that failure line with the seed it reports:

```sh
PLUTONIAN_SHUFFLE_SEED=42 PLUTONIAN_SCHEDULE_SINGLE_THREADED=1 cargo test --locked -p plutonian-rpg --lib --features schedule-shuffle headless::relay::old_relay_hatch_gate_and_log_follow_quest_progression -- --exact --nocapture
```

The multi-threaded (default executor) opt-in instructions above remain available for local runs.

## Desktop smoke setups

Smoke scenarios use isolated temporary save/config directories, advance virtual time in 20 ms steps (except `--smoke-bench`, which uses the real-time clock), ignore physical input, leave the cursor ungrabbed, and save `plutonian-*.png` in the system temp directory unless `--no-screenshots` is passed.

### Native desktop

Run one scenario at a time from the repository root (pass `--windowed` on a shared desktop and `--no-screenshots` to skip captures):

```sh
pwsh scripts/smoke.ps1 world --windowed --no-screenshots
```

Run outside the agent sandbox: on Linux the wrapper checks `/dev/dri` before launching,
so a sandbox that hides GPU devices reports a missing GPU even on a working host.

### Xvfb with software Vulkan

When no native desktop is available or hardware Vulkan cannot present under Xvfb, use Mesa's software driver (`lavapipe`; Ubuntu packages `xvfb`, `xauth`, `mesa-vulkan-drivers`, `vulkan-tools`):

```sh
lavapipe_icd=/usr/share/vulkan/icd.d/lvp_icd.json
env -u WAYLAND_DISPLAY VK_DRIVER_FILES="$lavapipe_icd" WGPU_BACKEND=vulkan \
  xvfb-run -a -s '-screen 0 1280x800x24' \
  pwsh scripts/smoke.ps1 test --windowed --no-screenshots
```

Confirm `llvmpipe` in the adapter log and look for `SMOKE PASS` on completion.

### GitHub Actions fallback

Push your branch and dispatch the **Smoke** workflow (runs all scenarios under Xvfb + lavapipe with `--windowed --no-screenshots`):

```sh
gh workflow run smoke.yml --ref "$(git branch --show-current)"
```

## Documentation screenshots and recognition review

`plutonian-shots` captures scripted 1280×800 documentation and review screenshots using isolated save/config directories.
Run `--help` for all suite flags (`--map`, `--cast`, `--bombs`, `--crafting`, `--creation`, `--sleep-allocation`, `--orbit`, `--dialogue`, `--settings`, `--worm-nest`, `--inn-cellar`, `--clara-abbey`, `--trapper-ridge`, `--relay`, `--power-cavern`, `--quest-hud`, `--roster`, `--outfits`, `--swatches`) and repeatable `--view` syntax:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --help
cargo run --locked --bin plutonian-shots --features smoke -- --out docs/images
```

### Outward Power review

After changing an outward Power's model, burst, or lighting, capture them all:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --cast --out /tmp/plutonian-cast-shots
```

This casts Crystal Bolt in lamplit Nivalis, then every outward Power on the unlit Flats as `cast-dim-<power>.png`.
Check that each reads clearly against the dark and that no two could be confused.

### Arbitrary views

`--view` captures one Nivalis Basin spot per flag, from a new game unless `--save` names a fixture.
A view takes `file`, `spot`, and one of `look` or `bearing`, plus optional `pitch`, `distance`, `probe_y`, `settle`,
and `player=<shown|hidden>`.
`hidden` removes the player and everything they wear or carry from that view only,
so a `look` target behind them is unobstructed.

`--save` takes a JSON fixture in the format of `plutonian-save inspect --json`, applies it to every view in the run,
and never modifies it.
Export a bed save (or copy one from `golden-saves/`), edit it, and capture from it.
For example, to view a repaired waystone,
change `"waystones": {}` in the export to `"waystones": {"waystone_west_bend": "Lit"}`:

```sh
cargo run --locked --bin plutonian-save -- inspect my.save --json > /tmp/bed.json
$EDITOR /tmp/bed.json
cargo run --locked --bin plutonian-shots --features smoke -- --save /tmp/bed.json \
  --view "file=waystone.png;spot=-101,295;look=-101,299.7;player=hidden" --out /tmp/plutonian-views
```

### Recognition review

After changing or adding a named Plutonian in `data/npcs/catalog.npc.ron`, capture the full roster:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --roster --out /tmp/plutonian-roster-shots
```

This stages every catalogued NPC in lamplit Nivalis and unlit Listening Flats, writing front/rear lineups (`roster-lineup-*.png`), shuffled single-person views (`roster-view-*.png`, with and without helmets), and `roster-key.csv`.
Have a reviewer name every numbered view before opening the key;
if two people are confused, adjust one profile against [plutonian-appearance.md](../design/plutonian-appearance.md) and repeat.

### Clan outfit comparison

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --outfits --out /tmp/plutonian-outfits
```

Each body build gets front and rear views in lamplit Nivalis and on the unlit Listening Flats.
From left to right the stand-ins wear Order robes, Clan Caster robes, Clan Hunter armor, common clothes and Gelida guard armor.
Only body gear varies within a row.
Compare the neutral build in [lamplight](../images/outfits-neutral-lit-front.png)
and [darkness](../images/outfits-neutral-dark-front.png).

### Character creation layout

After changing the character creation screen, capture it at the usual size and two other window shapes:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --creation --out /tmp/plutonian-creation-shots
```

This dresses the preview in one fixed look and writes `character-creation.png` (1280×800),
`character-creation-ultrawide.png`, and `character-creation-narrow.png`.
Check that every row, swatch, and button stays readable and inside its panel,
and that the whole character stays in frame.

### Swatch review

After changing a player swatch or a tintable material, capture every swatch:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --swatches --out /tmp/plutonian-swatch-shots
```

This stages one lineup per surface role in the same two places, front and rear, as `swatches-<role>-<light>-<facing>.png`.
Eyes and nacre repeat for every skin,
with the skin key after the role in the filename.
Check the eyes at gameplay distance in both lighting conditions.
Swatches stand left to right in registry order, starting with the authored colour.
Check that each one is distinct from its neighbours and readable against the terrain in every view.

To stitch multi-panel review sheets (such as cave or overlook sequences), combine PNGs with ImageMagick (`magick <inputs...> -append -quality 90 <out.jpg>`).

## Portable game archives

Requires a full Git LFS checkout, Python 3.12+, FFmpeg with `libvorbis`, native x86_64 Rust (MSVC on Windows, GNU on Linux), and a graphical desktop:

```sh
python scripts/test_package_game.py
python scripts/package_game.py
python scripts/package_game.py --verify-only
```

`package_game.py` builds the release game and `plutonian-navmesh` binaries,
generates prebuilt navigation meshes for every Area under `target/navmesh/`
and verifies they load with zero generation,
packages tracked runtime assets, generated music, and `assets/navmesh/*.nav`
into a versioned archive plus `.sha256` under `target/dist/`,
verifies checksums, files, and extracted `assets/navmesh/` with an empty isolated player cache,
and launches the extracted binary from an unrelated temp directory until title readiness (90 s timeout).
Packaging fails if any Area's navigation mesh is missing, stale, or corrupt.
Use `--verify-only` to re-verify without rebuilding.
For releasing and sharing those archives, see [releasing.md](releasing.md) and [playtest-builds.md](../guide/playtest-builds.md).
