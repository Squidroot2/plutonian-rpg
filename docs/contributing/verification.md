# Verification

Run these commands from the repository root with Rust 1.100 or newer.
PowerShell 7.0 (`pwsh`) or newer on `PATH` is required for smoke scenarios and the golden-saves launcher.

## Command cheatsheet

```sh
cargo fmt --check                                                   # Rust formatting (`cargo fmt` applies it)
cargo clippy --locked --workspace --all-targets --all-features      # Workspace lints (all features)
cargo clippy --locked --workspace --all-targets                     # Workspace lints (default features)
cargo test --locked                                                 # Unit and headless integration tests
cargo test --locked -p plutonian-game                               # Gameplay crate unit tests only
cargo test --locked -p plutonian-ui --features diagnostics --lib settings # Diagnostics overlay tests
cargo run --locked -p plutonian-validate                            # Gameplay catalog validation
cargo run --locked -p plutonian-save -- schema                      # Save schema check
cargo run --locked -p plutonian-assets                              # GLB, rig, and asset contract validation
cargo run --locked --bin plutonian-sim                              # Headless combat/travel balance report (`--help` for flags)
ruff check scripts/                                                 # Python lint, including Blender scripts
ruff format --check scripts/                                        # Python formatting, including Blender scripts
python3 -m unittest discover -s scripts/release -p 'test_*.py'      # Release policy and preparation tests
python3 -m unittest discover -s scripts -p 'test_residency_bench.py' # Residency replay tests
python3 -m unittest discover -s scripts -p 'test_ci_timing.py'      # CI stage timing reporter tests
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

CI builds and tests Ubuntu and Windows in parallel for non-Markdown changes,
running formatting, Clippy, asset validation, Ruff, Pyright, and PSScriptAnalyzer on Ubuntu.
Markdown-only changes run only the Markdown link check.
Windows GPU smoke scenarios run manually.
See [coding standards](coding-standards.md) for testing principles,
[agent review](agent_review.md) for on-demand PR review,
and [profiling](profiling.md) for Tracy, Chrome traces, and `--smoke-bench` baselines.

## CI stage timing reports

Each platform job in the Rust CI workflow publishes a stage-timing table
to its step summary ([`.github/workflows/ci.yml`](../../.github/workflows/ci.yml),
recorded by [`scripts/ci_timing.py`](../../scripts/ci_timing.py)).
Ubuntu reports Setup, Cache restore, Validation and lint, Compilation,
Save validation, Test compilation, Test execution, and Clippy;
Windows reports Setup, Cache restore, Compilation, Test compilation,
and Test execution.
Test compilation is timed separately
(`cargo nextest run --no-run`),
because `cargo build` does not compile the test harnesses;
without its own stage that linking time would inflate Test execution.
Setup timing starts just after checkout,
because the recorder itself comes from the checkout.

Read the last table as the record;
earlier tables are progress snapshots published before long stages,
so a cancelled or timed-out run still shows which stage was in progress.
Statuses mean:

- `completed`: all of the stage's steps passed.
- `failed`: a step in the stage failed.
- `running`: the stage was still going when a snapshot was taken
  (in a final table this means the job ended during the stage).
- `incomplete`: the job was cancelled or timed out during the stage.
- `not reached`: the job ended before the stage started.

The Cache restore notes record only whether the exact cache key hit
(`exact-key hit: true` or `false`),
because that boolean is all the cache action exposes as an output.
A `false` alone does not prove a cold build:
a fallback restore-keys entry may still have restored dependencies.
Classify the restore itself from the cache step's log instead:

- `Restored from cache key "..." full match: true.` — exact hit.
- `Restored from cache key "..." full match: false.` — fallback restore:
  dependencies came back under a different key,
  and the target directory was pre-cleaned.
- `No cache found.` — confirmed miss (a cold build for that key).

Only the last of these is a valid cold baseline;
compare the Cache restore and Compilation durations as well,
because a fallback restore can still save most of the download time.

Tests run under [cargo-nextest](https://nexte.st) in CI
(libtest's `--report-time` flag is nightly-only),
with the `ci` profile from [`.config/nextest.toml`](../../.config/nextest.toml).
Its JUnit report feeds the "Slowest tests" table in the same summary:
the ten slowest tests by per-test time,
plus the count and sum of per-test times.
The sum is not wall-clock time because tests run in parallel.
If the report is missing,
the summary says so instead of guessing:
that means the test stage ended before nextest wrote it.
Nextest does not run doctests,
so CI keeps a separate `cargo test --doc` step.

To compare a warm and a cold run:

1. Pick two completed runs of the same workflow,
   ideally on nearby commits with the same lockfile and toolchain.
2. Classify each run's restore from its cache step log
   (the three cases above):
   warm means `full match: true`,
   cold means `No cache found.`,
   and anything else is a fallback restore to note separately.
   The summary's `exact-key hit` flag distinguishes exact hits
   from the other two but not those two from each other.
3. Compare the Compilation and Test execution rows,
   then each job's elapsed time on the run page.
4. Convert elapsed time to runner minutes by summing the billed
   minutes of every job
   (GitHub bills each job per minute, rounded up,
   so parallel jobs make the total exceed the run's elapsed time).

Baseline measured before stage reporting existed,
from job start and end timestamps in the Actions API:

| Run | Cache | Ubuntu job | Windows job | Runner minutes |
| --- | --- | --- | --- | --- |
| [52137628532](https://github.com/Squidroot2/plutonian-rpg/actions/runs/52137628532) | exact hit (both platforms) | 20m 00s | 25m 06s | ≈48 |
| [52134983699](https://github.com/Squidroot2/plutonian-rpg/actions/runs/52134983699) | Ubuntu confirmed miss, Windows exact hit | 35m 26s | 23m 47s | ≈62 |

Cache conditions above were verified in each run's restore log
(`full match: true`, and `No cache found.` for the Ubuntu miss),
not inferred from the summary flag.

### Interpreting the nextest switch

CI tests moved from `cargo test` to cargo-nextest
(process-per-test execution and scheduling),
so post-switch stage rows are not directly comparable
to pre-switch runs without separating compilation from execution.
That is what the Test compilation stage is for:
compare post-switch Test compilation + Test execution
against the pre-switch combined `cargo test` step,
with matching cache conditions on each platform.

Pre-switch combined test-step durations,
measured from step timestamps in the job logs
(harness compilation and execution together):

| Run | Cache | Ubuntu `cargo test` step | Windows `cargo test` step |
| --- | --- | --- | --- |
| [52137628532](https://github.com/Squidroot2/plutonian-rpg/actions/runs/52137628532) | exact hit (both) | 12m 24s | ≈19m |

Record the post-switch Test compilation and Test execution rows
from the first green runs on each platform here when comparing,
and expect the largest interpretation risk on Windows,
whose pre-switch test step was by far the longer of the two.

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
Run `--help` for all suite flags (`--map`, `--cast`, `--crafting`, `--creation`, `--sleep-allocation`, `--orbit`, `--dialogue`, `--settings`, `--worm-nest`, `--inn-cellar`, `--clara-abbey`, `--relay`, `--power-cavern`, `--quest-hud`, `--roster`, `--outfits`, `--swatches`) and repeatable `--view` syntax:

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

`--view` captures one Surface spot per flag, from a new game unless `--save` names a fixture.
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

`package_game.py` builds the release binary, packages tracked runtime assets and generated music into a versioned archive plus `.sha256` under `target/dist/`, verifies checksums and files, and launches the extracted binary from an unrelated temp directory until title readiness (90 s timeout).
Use `--verify-only` to re-verify without rebuilding.
For releasing and sharing those archives, see [releasing.md](releasing.md) and [playtest-builds.md](../guide/playtest-builds.md).
