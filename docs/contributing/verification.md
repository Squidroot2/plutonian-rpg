# Verification

These commands can be run from the repository root with Rust 1.100 or newer.

```sh
cargo run --locked` # launches the game. The default build excludes the desktop smoke scenarios; they are behind the `smoke` Cargo feature.
cargo build --locked # builds the executable. 
cargo fmt --check # checks formatting. `cargo fmt` applies it.
cargo check --locked # checks compilation without linking.
cargo test --locked # runs Rust tests.
cargo clippy --locked --all-targets # runs lint checks.
cargo test --locked
cargo run --locked --bin plutonian-sim > /tmp/plutonian-sim.md
scripts/smoke.sh test
scripts/smoke.sh world
scripts/smoke.sh nemi
scripts/smoke.sh cave
scripts/smoke.sh crossing
cargo run --locked -p plutonian-assets # validates the checked-in GLBs and their gameplay contracts.
```

Clippy enforces a 150-line function limit, including smoke drivers.
GitHub Actions builds, tests, and runs Clippy for pushes and pull requests to `master`
when any non-Markdown file changes;
Markdown-only changes run only the Markdown link check.
For desktop smoke, choose one of the [setups below](#desktop-smoke-setups).
See the [coding standards](coding-standards.md) for development and verification standards, 
including how to write good tests

## Coverage

Install `cargo-llvm-cov` with `cargo install cargo-llvm-cov`
and add the required Rust component with `rustup component add llvm-tools-preview`.
Use a separate target directory to keep instrumented artifacts out of the everyday `target/`:

```sh
export CARGO_TARGET_DIR=/tmp/plutonian-coverage
cargo llvm-cov --workspace
cargo llvm-cov --workspace --html
```

The first command prints a per-file summary;
the second generates a browsable report at `/tmp/plutonian-coverage/llvm-cov/html/index.html`.
On pushes to `master`,
The Coverage workflow runs on pushes to `master` or by manual dispatch.
It publishes the line coverage and per-file report in the run summary
and uploads LCOV and HTML reports as the `coverage-report` artifact.
Coverage is informational and has no threshold gate.

## Headless and desktop checks

Write new scenario logic checks headless-first in the crate's test modules.
Use `src/headless.rs` to boot the needed game plugins without a window or renderer,
and advance the app with its fixed 20 ms step and bounded condition helper.
The harness loads shipped GLB world assets and builds Avian colliders on the CPU.
It omits audio playback and does not exercise rendering or real window input.
Reserve desktop and CI smoke scenarios for checks that need pixels,
such as rendered geometry, real picking, and window or focus behavior.
For changes to the smoke harness itself,
run its headless tests with `cargo test --locked --features smoke`.

Run the asset checker from the repository root.
It validates model references, Blender source coverage, embedded resources, collision companions,
pickup dimensions, and the animated rigs without starting the game.
Enemy clips and durations come from the runtime model registry.
New area collision companions pair by the `_collision.glb` suffix.
Declare bodies that must exist in both halves of a pair in `src/asset_check/expectations.rs`.

### Desktop smoke setups

#### Native desktop

Use this setup when an X11 or Wayland desktop is available,
especially when you need screenshots.
Run one scenario at a time from the repository root:

```sh
scripts/smoke.sh world
scripts/smoke.sh world --windowed --no-screenshots
```

The wrapper forwards game arguments after the scenario name.
Use `--windowed` to run in a window
and `--no-screenshots` to skip PNG captures and their wait gates.
Without these flags the game uses its default window mode and saves screenshots.

Smoke scenarios ignore physical keyboard and mouse input
and leave the OS cursor ungrabbed.
The window manager can still give the smoke window focus,
so use `--windowed` on a shared desktop.
You can switch away from the window or close it through the window manager.

Run the wrapper outside the agent sandbox.
It checks for `/dev/dri` before launching, even for a software Vulkan run.
Sandboxes that hide those devices can cause a missing-GPU error on a working host;
rerun outside the sandbox before diagnosing the host.

#### Xvfb with software Vulkan

Use this setup when no native desktop is available
or when `/dev/dri` is visible but hardware Vulkan cannot present under Xvfb.
In that case the game may log `No DRI3 support detected - required for presentation`
and Bevy may panic with `Fallback system failed to choose present mode`.
Select Mesa's software Vulkan driver, lavapipe, to present to Xvfb.

Install Xvfb, `xauth`, Mesa's software Vulkan driver, and `vulkaninfo`
(on Ubuntu: `xvfb`, `xauth`, `mesa-vulkan-drivers`, and `vulkan-tools`).
Locate the installed `lvp_icd*.json` manifest under `/usr/share/vulkan/icd.d/`
and substitute its absolute path below:

```sh
lavapipe_icd=/usr/share/vulkan/icd.d/lvp_icd.json
VK_DRIVER_FILES="$lavapipe_icd" vulkaninfo --summary
env -u WAYLAND_DISPLAY VK_DRIVER_FILES="$lavapipe_icd" WGPU_BACKEND=vulkan \
  xvfb-run -a -s '-screen 0 1280x800x24' \
  scripts/smoke.sh test --windowed --no-screenshots
```

`vulkaninfo` and the game's adapter log should identify `llvmpipe`.
`SMOKE TIMING` confirms the scenario is advancing;
look for the scenario's `SMOKE PASS` line to confirm completion.
Software rendering is slower than a native desktop,
especially for World, Cave, and Crossing.

#### GitHub Actions fallback

If the local display is unreliable or software rendering takes too long,
push your branch and dispatch the **Smoke** workflow on that branch:

```sh
gh workflow run smoke.yml --ref "$(git branch --show-current)"
```

You can also choose the branch under **Actions → Smoke → Run workflow**.
The workflow runs nightly at 07:00 UTC and on release as well.
It builds once and runs all five scenarios sequentially under Xvfb with lavapipe,
with `--windowed` and `--no-screenshots`.
Read the run summary for each scenario's result.

### Scenario behavior

Each scenario uses a temporary save slot.
Smoke scenarios advance virtual time in 20 ms steps so input and waits use the same pacing on desktop and in CI.
The virtual time budget counts these steps.
The wall clock watchdog defaults to 10 minutes.
CI sets `PLUTONIAN_SMOKE_WALL_TIMEOUT_SECS` to give world, cave, and crossing 30, 40, and 60 minutes respectively for software rendering.
Their workflow steps allow five extra minutes so the watchdog can report the current phase before GitHub cancels the step.
A launch without a smoke scenario flag uses the real-time clock.
Reaction checks in smoke drivers must be tick-based: arm the check when triggering the action,
then evaluate it on a later tick after the responsible system can react.
Plain waits for elapsed time remain appropriate when no reaction deadline is asserted.

- `--smoke-test` starts a standalone arena with nearby materials, equipment, a practice dummy, and the keeper and core.
  It checks tab switching, live physics while the menu is open, inventory quantities, equipped rows, the drop prompt, both polearms' hits and misses, and shortsword attachment and hits, including simultaneous strikes.
  It also checks a worm pursuit, dodge, bite, and defeat, the Character tab's XP total, armor swaps and attachment during movement, the 640×704 player-menu layout, wall collision, pause/resume, and fall recovery.
  After the equipment checks, it verifies that the unarmed player faces the direction of travel
  when sprinting right or toward the camera with Shift held.
  After corpse looting, it checks that an ineligible equip shows a dismissible Strength warning and leaves the gear in the bag.
  The short beacon interaction verifies that the core is protected in the bag, consumed on turn-in, and lights the beacon.
  With screenshots enabled, it captures the level-up banner and sparks after the beacon turn-in in `/tmp/plutonian-level-up.png`.
  The run prints `SMOKE PASS` and its duration, or reports the current phase if it reaches 60 virtual seconds.
- `--smoke-world` loads the shipped outpost, checks transfers in all three tent chests, and walks out of and back into the tent to verify stored contents.
  It also checks the Barracks weapon rack: non-weapon and full-rack refusals, two displayed weapons, withdrawal removing the model, and bed-save restoration of the racked weapons.
  It checks grounded worm spawns, traversable routes, and pillar collision from four directions.
  It sweeps the perimeter with the player capsule,
  then sprints and jumps into the sealed gate to verify the player stays on the shelf.
  It also checks hatch unlocking, the relay encounters, roach loot and XP, archive discovery, return and reentry, fall recovery, and combat defeat with and without a bed save.
  In the archive it checks projectile cover, reads the log with the Hushcap alive, and uses a spear to defeat and loot it.
  It verifies journal reward text, completion XP for The Last Light and Old Relay, and restoration of saved XP after combat defeat.
  After leaving Old Relay it also reports the archive Hushcap to Nemi and checks the new quest's journal counters.
  It saves at the cot, provokes the guards with a spear hit on Nemi, and verifies that defeat restores the checkpoint.
  It prints `WORLD SMOKE PASS` on success.
- `--smoke-nemi` isolates Nemi from the guards and checks spear damage, fleeing and returning, the failed quest entry, Nemi’s collapse and XP reward, and XP for opening the relay by completing Relight the Beacon.
  It prints `NEMI SMOKE PASS` on success.
- `--smoke-cave` walks from the starting tent to Hushcap Caverns and back to the outpost.
  It probes the hidden entrance, both middle-chamber passages, encounter grounding, and projectile cover.
  It also observes Hushcap spit and collects Mycelium through the corpse loot panel.
  It prints `CAVE SMOKE PASS` on success.
- `--smoke-crossing` checks the Listening Flats perimeter, fifth-kill gate trigger, caravan arrival, Tovan’s dialogue, the outer trail loop, and bed-save rollback.
  It prints `CROSSING SMOKE PASS` on success.

The checks save screenshots in `/tmp/plutonian-*.png`, including the arena, outpost, inventory, beacon, and weapon and armor poses.

### Documentation screenshots

Regenerate documentation and README screenshots with `plutonian-shots` rather than capturing them by hand:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --out docs/images
```

It runs on a desktop with GPU access at a fixed 1280×800 windowed resolution,
uses isolated temporary save and config directories so player files are untouched,
and writes the scripted PNGs (`title.png`, `tent-bed.png`, `nivalis-courtyard.png`, `nemi-dialogue.png`, `character-menu.png`, and `hushcap-caverns.png`) to the `--out` directory.

For Map tab work, capture only the map views:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --map --out /tmp/plutonian-map-shots
```

This writes `map-fresh.png` (Nivalis only),
`map-partly-explored.png` (South Basin and the latest-discovery label),
and `map-relay-loaded.png` (the interior pin after loading the golden Relay checkpoint).
Use the PNGs to review layout and compare changes.

For Crystal Bolt work, capture a Mystic casting in Nivalis with the normal follow camera:

```sh
cargo run --locked --features smoke --bin plutonian-shots -- --cast --out /tmp/plutonian-cast-shots
```

`cast-before-release.png` shows the end of the windup,
`cast-release.png` shows the bolt just clear of the caster,
and `cast-in-flight.png` shows the same bolt farther downrange.
The two flight frames are timed from projectile spawn.
The run ignores desktop keyboard, mouse, and scroll input,
leaves the cursor ungrabbed,
and can run while another window has focus.

For crafting and cooking, capture the station menus from the shipped world:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --crafting --out /tmp/plutonian-crafting
```

The capture run checks both station kinds in the starting tent and Tovan's workshop.
It captures the empty recipe list, cooking-pot filtering, and ingredient and backpack counts
before crafting, after a pointer-driven **Craft one**, and after a keyboard-driven **Craft as many**.
The run learns the pouch recipe and a capture-only cooking recipe after the empty-list shot.

Manual acceptance: walk and sprint, jump and land, traverse the trail rise, push against habitat/cavern walls, orbit the camera near obstructions, try interacting out of range or through a wall, read/dismiss each dialogue, collect the core once, return to Nemi, confirm the lit beacon, pause/resume using keys and buttons, fall off the ice shelf, pick up materials on the trail and in the cavern, use the inventory quantity field and buttons, drop and recollect stacks near slopes and walls, equip and swap both gear sets, unequip/drop/recollect gear, inspect its fit during animation, and choose **Start Game** after relaunching to confirm fresh quest, inventory, and equipment state.
Automated checks cannot establish how comfortable the movement or composition feels.

## On-demand agent review

The `agent-review` workflow posts one advisory OpenCode review
to an open PR's Conversation tab.
The review never approves, requests changes, or gates merging.

### Prerequisites

Set the Actions variable `REVIEW_MODEL`
to the model the reviewer runs with,
in `provider/model` or `provider/model#variant` form
(Settings → Secrets and variables → Actions → Variables).
Store the API key for that provider
in the Actions secret `OPENCODE_API_KEY`
(Settings → Secrets and variables → Actions → Secrets).
The secret reaches only the review step;
the publishing step posts with the built-in `GITHUB_TOKEN`.
Changing the model needs no workflow edit:
update `REVIEW_MODEL` and, when the provider changes,
the matching `OPENCODE_API_KEY` value.

### Manual dispatch

Dispatch from the trusted `master` ref only:

```sh
gh workflow run agent-review.yml --ref master -f pr_number=<N>
```

or run it from the Actions tab
with the workflow on `master`
and the open PR number.
The target must be an open PR in this repository.
The run records the PR head SHA,
collects the diff, the full changed text files,
the linked issue, and the repository guidance from `master`,
runs the pinned OpenCode V2 CLI
with the read-only `pr-review` agent,
and saves the answer as `review.md`
with the reviewed SHA and model recorded alongside it.
PR content is treated as input data:
the run never executes PR code
and never loads OpenCode configuration from the PR.

### Results and failure modes

A second successful run updates the same bot comment,
found by bot authorship
plus the hidden `<!-- plutonian-agent-review -->` marker,
instead of posting a new one;
unrelated comments are never touched.
The publish step re-checks the PR head first:
a run for an older SHA never replaces the comment
after a newer head is observed.
A missing `REVIEW_MODEL` or `OPENCODE_API_KEY`,
or a failed model run,
fails the Actions run visibly
and leaves the existing comment in place.
Runs for the same PR share a concurrency group,
so a newer dispatch supersedes an older one.

### Checking review quality offline

Replay a known diff without posting to the closed PR:

```sh
gh pr diff 176 > /tmp/pr-176.patch
```

then review that patch with the same `pr-review` agent
and compare the findings against issue #357,
which documents the release-only weapon-rack regression
that diff introduced.
Sample a known-clean diff the same way
to confirm the reviewer returns no findings
instead of inventing any.
