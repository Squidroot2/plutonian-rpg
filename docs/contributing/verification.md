# Verification

These commands can be run from the repository root with Rust 1.100 or newer.
PowerShell 7.0 (`pwsh`) or newer on `PATH` is required for the smoke scenarios and the golden-saves launcher;
install PowerShell 7 for your platform if `pwsh` is not found.

```sh
cargo run --locked # launches the game. The default build excludes the desktop smoke scenarios; they are behind the `smoke` Cargo feature.
cargo build --locked # builds the executable. 
cargo build --locked --features diagnostics # includes frame-time, GPU-pass, entity-count, CPU, and memory metrics in the FPS overlay (debug and release).
cargo fmt --check # checks formatting. `cargo fmt` applies it.
cargo check --locked # checks compilation without linking.
cargo test --locked # runs Rust tests.
cargo test --locked --features smoke,diagnostics --lib ui::settings # runs the diagnostics overlay tests.
cargo build --locked --profile profiling --features trace-chrome # also `trace` and `trace-memory`; see profiling.md.
cargo clippy --locked --workspace --all-targets --all-features # runs lint checks.
cargo clippy --locked --workspace --all-targets # runs lint checks with default features.
ruff check scripts/ # lints the Python scripts with Ruff 0.17.7 (see below).
ruff format --check scripts/ # checks Python formatting with the same pinned Ruff (see below).
pyright # type-checks the non-Blender Python scripts with Pyright 1.1.414 (see below).
pwsh -NoProfile -Command '$files = @(git ls-files -- "scripts/*.ps1"); $f = @(foreach ($p in $files) { Invoke-ScriptAnalyzer -Path $p -Settings ./PSScriptAnalyzerSettings.psd1 }); if ($f.Count -gt 0) { $f | Format-List ScriptName, Line, RuleName, Severity, Message; exit 1 }' # lints the PowerShell scripts with PSScriptAnalyzer 1.25.0 (see below).
cargo run --locked --bin plutonian-sim > /tmp/plutonian-sim.md
cargo run --locked --bin plutonian-sim -- --travel-walk-speed-mps 2.5 --travel-run-speed-mps 5 --travel-sprint-speed-mps 7
cargo run --locked --bin plutonian-sim -- --travel-walk-speed-mps 2.5 --travel-run-speed-mps 5 --travel-sprint-speed-mps 7 --travel-stamina-base 90 --travel-stamina-per-rank 1 --travel-sprint-drain-per-second 16 --travel-sprint-drain-endurance-fraction 1 --travel-sprint-drain-exponent 3
pwsh scripts/smoke.ps1 test
pwsh scripts/smoke.ps1 world
pwsh scripts/smoke.ps1 nemi
pwsh scripts/smoke.ps1 quest-tracking
pwsh scripts/smoke.ps1 drill
pwsh scripts/smoke.ps1 statuses
pwsh scripts/smoke.ps1 audio
pwsh scripts/smoke.ps1 console
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/musket.ron drawn
cargo run --locked -p plutonian-validate
cargo run --locked -p plutonian-save -- schema
cargo run --locked -p plutonian-assets # validates the checked-in GLBs and their gameplay contracts.
```

To verify the [developer console](../guide/controls.md#developer-console),
run `cargo run --locked -- --windowed`.
During play, press **backtick** to pause and open the console.
Type `give scr`, press **Tab** to highlight a suggestion,
then **Enter** to accept it and **Enter** again to grant one item.
Use **Up** to recall a command.
Press **Escape** or **backtick** to resume and check the inventory.
Item grants follow the normal save rules.

For changes beyond Markdown, CI builds and tests the workspace in parallel
on Ubuntu and Windows with MSVC.
Ubuntu also runs formatting, Clippy, asset validation, Python checks, and PowerShell linting.
Windows GPU smoke scenarios run manually.

Clippy enforces a 150-line function limit, including smoke drivers.
Ruff 0.17.7 lints the Python under `scripts/` in CI,
configured by `pyproject.toml` at the repository root
with target Python 3.12,
the lowest Python runtime in use
(CI runs the saves scripts under Ubuntu 24.04's `python3`;
Blender 5.3 embeds a newer Python for the asset builders).
The same pinned Ruff also enforces formatting:
CI runs `ruff format --check scripts/`,
with style recorded in `pyproject.toml`
(line length 100 and single-quoted strings,
matching the bulk of the existing Blender scripts).
Reformatting is its own mechanical change;
do not fold format churn into lint or behaviour fixes.
Run the same pinned checks locally with
`uvx ruff@0.17.7 check scripts/` and
`uvx ruff@0.17.7 format scripts/`
(the latter applies formatting),
or by installing the pinned version
(`python3 -m pip install ruff==0.17.7`).
Pyright 1.1.414 in basic mode type-checks the non-Blender Python
(`scripts/package_game.py`, `scripts/test_package_game.py`,
`scripts/saves/`, `scripts/ui/`, and `scripts/trace_summary.py`)
in CI,
configured in the same `pyproject.toml`
under target Python 3.12.
The Blender builders in `scripts/blender/` are excluded
because they run inside Blender and import `bpy`/`mathutils`,
which have no standard type stubs;
Ruff linting still covers them.
The Pyright step runs after CI installs `jsonschema==4.26.0`,
so the `jsonschema` import resolves.
Run the same pinned check locally with
`uvx --from pyright==1.1.414 --with jsonschema==4.26.0 pyright`
from the repository root
(the bare `pyright` command reads `pyproject.toml`),
or install both pinned packages into the environment you run it from.
PSScriptAnalyzer 1.25.0 lints every tracked `.ps1` file under `scripts/` in CI,
configured by `PSScriptAnalyzerSettings.psd1` at the repository root
with the default rule set at `Error` and `Warning` severity
plus PowerShell `7.0` compatibility rules:
`PSUseCompatibleSyntax` (`TargetVersions = @('7.0')`),
`PSUseCompatibleCommands`, and `PSUseCompatibleTypes`
against the built-in Linux and Windows `7.0.0` profiles.
`PSUseCompatibleCmdlets` stays disabled because its newest built-in profile is `core-6.1.0`.
Formatting rules (off by default) also remain disabled for now,
and findings are printed directly to the CI log with the rule name, file, and line.
Any rule suppression,
in settings or inline,
must carry a reason naming the reader or invariant.
Install the pinned module version locally in PowerShell 7 with:

```powershell
Install-Module -Name PSScriptAnalyzer -RequiredVersion 1.25.0 -Scope CurrentUser -Force -Repository PSGallery
```

Then run the same check as CI from the repository root:

```powershell
$files = @(git ls-files -- 'scripts/*.ps1')
$findings = @(foreach ($file in $files) { Invoke-ScriptAnalyzer -Path $file -Settings ./PSScriptAnalyzerSettings.psd1 })
if ($findings.Count -gt 0) { $findings | Format-List ScriptName, Line, RuleName, Severity, Message; exit 1 }
```

Diagnostics overlay tests are gated behind the `diagnostics` Cargo feature.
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
Use `src/headless_harness.rs` to boot the needed game plugins without a window or renderer,
and advance the app with its fixed 20 ms step and bounded condition helper.
The harness loads shipped GLB world assets and builds Avian colliders on the CPU.
It omits audio playback and does not exercise rendering or real window input.
Reserve desktop and CI smoke scenarios for checks that need pixels,
such as rendered geometry, real picking, and window or focus behavior.

The headless app runs `bevy::input::InputPlugin`,
which clears `just_pressed` and `just_released` in `PreUpdate`.
A `ButtonInput::press` issued before `app.update()` is therefore gone
by the time an `Update` system reads it.
Synthesize key presses through `KeyboardInput` messages instead,
as `toggle_holster` in `src/headless/headless.rs` and `tap_key` in `src/headless_harness.rs` do,
or write the matching `bevy::input` events for mouse and keyboard.
For changes to the smoke harness itself,
run its headless tests with `cargo test --locked --features smoke`.

The Crossing scenario runs under `cargo test --locked`.
Run just that integration test with `cargo test --locked headless::crossing`.
It checks the gate, caravan arrival, village doorways, and Listening Flats collision,
drives the player along the Flats road,
and exercises Tovan's shop and bed-checkpoint recovery.

The Cave checks also run under `cargo test --locked`.
Run them on their own with `cargo test --locked headless::cave`.
They check the guide mushroom and concealed entrance, cavern and basin collision, and cover against Hushcap spit.
They drive the player from the tent to the first chamber,
observe a shot from the entrance Hushcap,
and climb back out through the mouth.
The headless Old Relay encounter tests cover Hushcap kill XP and Mycelium loot.
The same `headless::relay` module covers *Rest Before the Relay* and its contextual tip:
both Nemi hand-ins and the solo beacon route with a concurrent level-up banner,
timeout and Nivalis re-entry,
bed-menu cancellation,
failed writes,
banking every point via **Spend Later**,
checkpoint replacement and completed-quest non-replay,
and independence of **Tutorials** from quest tracking.

Run the sleep progression checks with `cargo test --locked headless::progression`.
It exercises the full loop across the read-only Character tab, starting tent bed, eligible Crossing Inn bed,
and *Rest Before the Relay* leveling rest (dismissal, failed save preserving the prior checkpoint,
spending every rest-earned attribute point, banking the rest-earned skill point through a skill-only allocation, and single reward/celebration),
checks fall recovery preserving the live plain **Sleep** morning,
compares **Load Game** disk reload against **Continue** after death for both **Sleep** and **Sleep and Save**,
and runs a multi-level no-spending challenge run with **Tutorials** on and off using the tracked golden-save fixtures.

Run the authored pickup approach checks with `cargo test --locked headless::pickup_reachability`.
The fixtures in `src/headless/pickup_reachability.rs` use horizontal offsets from a grounded pickup
or a nearby protected interaction,
and probe for walkable ground and player capsule clearance before pressing Interact.
The Heal and Crystal Bolt manuals must be collectible,
and the starting tent bed must still open the sleep menu with the Heal manual present.

The four workspace tools use the [shared runtime API](../../src/runtime.rs).
Keep command handling and reporting in the tool crates.
The game library owns the catalog rules, save format, model declarations,
and rendering systems those commands share with gameplay.

Run the asset checker from the repository root.
It validates model references, Blender source coverage, embedded resources, collision companions,
pickup dimensions, and the animated rigs without starting the game.
Enemy clips and durations come from the runtime model registry.
Area collision companions pair by the `_collision.glb` suffix.
Declare bodies that must exist in both halves of a pair in `crates/plutonian-assets/src/asset_check/expectations.rs`.

The `plutonian-sim` report ends with a sustained-travel comparison
that needs no window.
Its default run prints the shipped baseline
and the three reference trials from #187,
swept over every Endurance rank
with jumps and dodges per full bar
at the baseline Agility,
plus Agility varied independently
at the baseline pool
and a starting-backgrounds table.
Run `plutonian-sim --help` for every flag.
Any `--travel-*` flag adds a custom candidate
starting from the shipped values,
so one factor can be varied at a time
without recompiling.
For example, the speed-only reference trial changes only the gait speeds
to 2.5, 5, and 7 m/s:

```sh
cargo run --locked --bin plutonian-sim -- --travel-walk-speed-mps 2.5 --travel-run-speed-mps 5 --travel-sprint-speed-mps 7
```

The Endurance-efficiency trial additionally uses
a pool of `90 + Endurance`
and a drain of `16 × (1 − (Endurance / 100)³)` per second,
which is free at maximum Endurance:

```sh
cargo run --locked --bin plutonian-sim -- --travel-walk-speed-mps 2.5 --travel-run-speed-mps 5 --travel-sprint-speed-mps 7 --travel-stamina-base 90 --travel-stamina-per-rank 1 --travel-sprint-drain-per-second 16 --travel-sprint-drain-endurance-fraction 1 --travel-sprint-drain-exponent 3
```

Each printed case shows its effective inputs with units,
its crossover or tie,
and whether cycling wins from the outset or never wins.
Invalid candidate values are rejected with an error
instead of panicking.

### System-ordering diagnostics and seeded schedule shuffling

The opt-in `schedule-shuffle` Cargo feature enables `bevy/debug`
so Bevy's `ScheduleBuildSettings::shuffle_seed` is available in unit tests.
It keeps the default test path, desktop game, and golden-save captures unchanged,
and enabling `--all-features` alone does not shuffle ordinary test runs.

Run the selected headless scenarios across the fixed seed set (`[1, 7, 42, 1337, 9001]`)
with ambiguity diagnostics enabled on `PreUpdate`, `FixedUpdate`, and `Update`:

```sh
cargo test --locked --features schedule-shuffle headless::schedule_shuffle -- --nocapture
cargo test --locked --features schedule-shuffle headless_harness::schedule_debug::isolated_schedule_reports_ambiguity_shuffles_and_preserves_dependency -- --nocapture
```

The first command covers combat and quest progression (`headless::relay`),
Area transfer failure and recovery (`headless::area_instances`),
and checkpoint reload and death recovery (`headless::progression`).
The second command runs the isolated schedule test
`headless_harness::schedule_debug::isolated_schedule_reports_ambiguity_shuffles_and_preserves_dependency`,
whose path does not contain `headless::schedule_shuffle`,
so the first command's filter would otherwise skip it silently.
That test checks that an unordered conflicting pair is reported,
different seeds produce both valid orders,
and an explicit dependency holds across every seed
without being flagged as ambiguous.
Each seed prints its `PASS`/`FAIL` status and, on failure, the replay command.
Ambiguity diagnostics are reported once per schedule label so intentional ambiguities do not fail the suite.

Replay a single scenario with a chosen seed:

```sh
PLUTONIAN_SHUFFLE_SEED=42 cargo test --locked --features schedule-shuffle headless::relay::old_relay_hatch_gate_and_log_follow_quest_progression -- --exact --nocapture
```

Under Bevy's default multi-threaded executor,
replaying a seed reproduces the shuffled topological sort of the schedule graph,
not necessarily the exact wall-clock interleaving of parallel systems.
The multi-threaded executor can run systems out of graph order when an earlier system conflicts with a currently running system,
including orders that are not possible under single-threaded execution.
To investigate an order-sensitive failure deterministically,
add `PLUTONIAN_SCHEDULE_SINGLE_THREADED=1`:

```sh
PLUTONIAN_SHUFFLE_SEED=42 PLUTONIAN_SCHEDULE_SINGLE_THREADED=1 cargo test --locked --features schedule-shuffle headless::relay::old_relay_hatch_gate_and_log_follow_quest_progression -- --exact --nocapture
```

### Desktop smoke setups

#### Native desktop

Use this setup when an X11 or Wayland desktop is available,
especially when you need screenshots.
Run one scenario at a time from the repository root:

```sh
pwsh scripts/smoke.ps1 world
pwsh scripts/smoke.ps1 world --windowed --no-screenshots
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
On Linux it checks for `/dev/dri` before launching, even for a software Vulkan run.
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
  pwsh scripts/smoke.ps1 test --windowed --no-screenshots
```

`vulkaninfo` and the game's adapter log should identify `llvmpipe`.
`SMOKE TIMING` confirms the scenario is advancing;
look for the scenario's `SMOKE PASS` line to confirm completion.
Software rendering is slower than a native desktop.

#### GitHub Actions fallback

If the local display is unreliable or software rendering takes too long,
push your branch and dispatch the **Smoke** workflow on that branch:

```sh
gh workflow run smoke.yml --ref "$(git branch --show-current)"
```

You can also choose the branch under **Actions → Smoke → Run workflow**.
The workflow runs nightly at 07:00 UTC and on release as well.
Other workflows can call `.github/workflows/smoke.yml` through `workflow_call`
with a required `ref` input to test an exact commit;
it exposes `tested_sha` and `result` outputs.
It builds once and runs Arena, World, Nemi, Quest Tracking, Drill, Statuses, Console, and Audio sequentially under Xvfb with lavapipe,
with `--windowed` and `--no-screenshots`.
Read the run summary for the tested revision and each scenario's result.

### Scenario behavior

Each scenario uses a temporary save slot.
Smoke scenarios advance virtual time in 20 ms steps so input and waits use the same pacing on desktop and in CI.
The virtual time budget counts these steps;
World and Drill use a 240-second virtual budget:
World for its several sleep nights and death recoveries,
and Drill for driving the full route on foot twice through the training ground
with a mid-drill checkpoint restore;
Statuses uses a 180-second budget for its cooldown, slow-recovery, sleep, and transfer phases;
the other scenarios keep the 90-second budget.
The wall clock watchdog defaults to 15 minutes.
CI sets `PLUTONIAN_SMOKE_WALL_TIMEOUT_SECS` to give Arena 25 minutes,
World 50 minutes,
Nemi 20 minutes,
Quest Tracking 25 minutes,
Drill 120 minutes,
Statuses 35 minutes,
Console 25 minutes, and Audio 15 minutes for software rendering.
Their workflow steps allow five extra minutes
so the watchdog can report the current phase before GitHub cancels the step.
A launch without a smoke scenario flag uses the real-time clock.
Reaction checks in smoke drivers must be tick-based: arm the check when triggering the action,
then evaluate it on a later tick after the responsible system can react.
Plain waits for elapsed time remain appropriate when no reaction deadline is asserted.

The desktop scenarios start at the title screen.
After entering a name, they send window coordinates through UI picking
to highlight a profession illustration,
check that the gap previews the nearer card without accepting a click,
and highlight the Guard caption.
With screenshots enabled, they capture `plutonian-profession.png`
before clicking Guard to enter the game.

- `--smoke-test` starts a standalone arena with nearby materials, equipment, a practice dummy, and the keeper and core.
  It checks tab switching, live physics while the menu is open, inventory quantities, equipped rows, the drop prompt, both polearms' hits and misses, the Wide Sweep reach miss without the rank and hit with it from the same stand point beyond base spear reach, and shortsword attachment, hits including simultaneous strikes, and drops.
  It also opens the Battery's item popup, checks that it blocks inventory navigation and Drop,
  checks that the preview meshes are visible only to their own camera,
  captures `plutonian-inventory-item-popup.png`,
  and checks that dismissing the popup removes the preview camera.
  It opens the quest log, confirms The Last Light's tracking checkbox starts checked,
  clicks it off and back on through the real observer path
  while the selection stays on The Last Light
  (captures `plutonian-quest-log.png` and `plutonian-quest-log-untracked.png`).
  It also checks a worm pursuit, dodge, bite, and defeat, the Character tab's XP total, armor swaps and attachment during movement, the 640×704 player-menu layout, wall collision, pause/resume, and fall recovery.
  Before the arena screenshot, it equips the Heal Power, some healing potions, and Concentration rank one, and checks that both HUD icons flank the pool bars with the potion count on its icon.
  With the Heal icon still equipped, it opens the Powers tab, checks the Heal row displays the discounted effective cost, captures `plutonian-powers-cost.png`, restores Equipment as the last tab, closes the menu, and captures `plutonian-smoke-arena.png`.
  With the flank icons still visible, it requests a sprint-jump tutorial tip, checks binding order at normal width (`plutonian-tutorial-popup.png`) and at a constrained `640 px` row width (`plutonian-tutorial-popup-compact.png`), then removes the HUD icon setup, pauses to confirm the tip hides, resumes to confirm it returns during movement, and retires it before checking it stays hidden.
  After the equipment checks, it verifies that the unarmed player (fists holstered again) faces the direction of travel
  when sprinting right or toward the camera with Shift held.
  After corpse looting, it checks that an ineligible equip shows a dismissible Strength warning and leaves the gear in the bag.
  The short beacon interaction verifies that the carried core has a 3D preview,
  is protected in the bag, is consumed on turn-in, and lights the beacon.
  With screenshots enabled, it captures the level-up banner and sparks after the beacon turn-in as `plutonian-level-up.png`.
  The run prints `SMOKE PASS` and its duration, or reports the current phase if it reaches 90 virtual seconds.
- `--smoke-world` loads the shipped outpost as a Mystic and walks from the starting tent into the courtyard.
  It then grants the Gatherer rank the hatch inspection requires,
  walks to the Old Relay hatch,
  uses the inspection through the Interact key and captures the markings clue (`plutonian-hatch-markings.png`),
  dismisses it,
  and checks that the hatch's default interaction is offered again.
  It checks that the player collapse plays through the Game Over fade,
  then sends window-coordinate pointer input through Bevy picking to click **Continue** and return to the starting spawn.
  After recovery it records the shipped quest chain to a level-6 gain in Nivalis,
  verifies and captures the bed-directing banner (`plutonian-world-level-up.png`),
  and inspects the read-only Character tab with banked attribute and skill balances,
  switching to **Skills** and opening the skill tree by keyboard
  to inspect Gatherer (`plutonian-character-banked.png`),
  then checking that Escape closes the tree before the menu.
  From there it turns **Tutorials** off and exercises the tent bed across four nights,
  separating each input, its assertions, and screenshot capture across frames:
  a **Sleep and Save** rehearsal that previews and undoes a Vitality increase by keyboard,
  buys Concentration, Composure, and the Alchemist hybrid by mouse on the shipped graph,
  sees Composure's undo rejected for stranding Alchemist,
  then clears both tabs with **Reset All** and banks everything with **Spend Later**
  (`plutonian-sleep-allocation-focus.png`, `plutonian-sleep-allocation-preview.png`,
  `plutonian-sleep-allocation-no-spend.png`, `plutonian-sleep-allocation-joint-skills.png`,
  `plutonian-sleep-allocation-reset.png`);
  a cancelled plain-**Sleep** draft of the alternate Gatherer, Surveyor, and Alchemist route
  (`plutonian-sleep-allocation-cancel-draft.png`);
  the same route confirmed with plain **Sleep** after mouse-spending the Charm increase
  that enables Surveyor and seeing a Charm undo rejected below its minimum
  (`plutonian-sleep-allocation-joint-final.png`),
  a cast at Alchemist's discounted Power cost,
  and Nemi's Gelida Survey topic unlocked by the confirmed Surveyor rank
  (`plutonian-orbit-survey-topic.png`);
  death rolling that plain night back to the **Sleep and Save** checkpoint;
  and the same build confirmed with **Sleep and Save** and restored through a second death.
  Both balances are verified in the draft and after every wake, reload point, and recovery.
  Before clicking the Charm controls, the driver uses keyboard focus to scroll the row into view.
  On short windows, the clipped row's coordinates can overlap the Cancel button.
  To check keyboard focus during a resize,
  switch from 1280×800 to 840×850 while the first rehearsal previews Vitality.
  The attribute panes should stack,
  and Left should undo the Vitality increase even when another row moves under the pointer.
  Widen the window again to check that the panes return to two columns.
  To check compact Orbit picking, start the scenario in a narrow window such as 630×695.
  When the graph stacks above the skill details, it can replace the initial buttons.
  The driver checks that each allocation button receives the hover and press before releasing.
  Widening the window after the reset capture should still let **Spend Later** advance to the next day.
  The joint-skills and reset captures confirm the first rehearsal advanced past all three purchases.
  With screenshots enabled, it also captures the tent, outpost, and death screen.
  It prints `WORLD SMOKE PASS` on success and uses a 240-second virtual budget
  for its several nights and recoveries.
  Invalid draft writes, failed saves, and projected-rest errors stay in the focused
  headless tests (`cargo test --locked headless::progression`) instead of this driver;
  the full tent/inn bed sleep-save flows, shipped collision, chest and rack interactions, Old Relay progression and encounters,
  no-spending challenge runs, and checkpoint rollback also run in `cargo test --locked`.
- `--smoke-nemi` isolates Nemi from the guards and checks spear damage, fleeing and returning,
  dismisses Nemi's refusal by clicking the dialogue's **Continue** button
  through window-coordinate picking,
  clicks all three Quest log status tabs through window-coordinate picking and checks the filtered entries,
  then checks Nemi’s collapse and XP reward and the XP for opening the relay by completing Relight the Beacon.
  It prints `NEMI SMOKE PASS` on success.
- `--smoke-quest-tracking` runs on the shipped outpost with isolated temporary save and config directories
  to verify quest tracking end to end through real keyboard and window-coordinate pointer controls.
  It checks default startup tracking,
  advances The Last Light's objective through Nemi,
  opens **Settings** from the pause menu to turn **Auto-track new quests** off and confirm the isolated config file persists it without changing existing tracking (`plutonian-quest-tracking-settings.png`),
  activates Old Relay, The Worm Nest, and The Traveler on the Overlook while auto-tracking stays off,
  checks quests manually in the Quest Log to demonstrate oldest-first eviction at the three-quest cap while keeping the selected details unchanged (`plutonian-quest-tracking-log.png`),
  verifies newest-first Quest Log and HUD agreement in play (`plutonian-quest-tracking-hud.png`),
  saves a tent bed checkpoint via **Sleep and Save**,
  diverges live tracked choices,
  fails The Last Light by hitting Nemi and confirms failed-quest removal without backfilling or auto-tracking Relight the Beacon,
  clicks **Continue** on the death screen and checks that the checkpoint's exact non-catalog tracked order and preserved auto-tracking preference return (`plutonian-quest-tracking-restored.png`),
  retracks and completes The Last Light by returning the core to Nemi to verify completed-quest removal without backfilling while Old Relay advances (`plutonian-quest-tracking-terminal.png`),
  and switches to the Completed subtab to confirm completed rows carry no checkboxes (`plutonian-quest-tracking-completed-log.png`).
  It prints `QUEST TRACKING SMOKE PASS` on success.
- `--smoke-drill` runs on the shipped outpost with isolated temporary save and config directories
  and drives the full friendly *Find Your Footing* route through real dialogue choices and movement,
  with no injected journal credit and no teleport across an exercise under test.
  It takes Nemi's briefing, then accepts at the Barracks,
  checks the in-world Quest Log (`plutonian-drill-quest-log.png`)
  and untracks the drill there without affecting crediting,
  then turns **Tutorials** off and rebounds **Jump** in Settings
  (in the isolated config, capturing the settled Keybinds page as `plutonian-drill-keybinds.png`)
  before running to the beacon,
  sprinting to the dummy, and dodging beside it with hints disabled.
  A mid-drill tent-bed **Sleep and Save** checkpoint is restored through death and **Continue**,
  losing only the post-checkpoint narrow crossing before it is redone.
  It captures both marked crossings (`plutonian-drill-narrow-crossing.png`, `plutonian-drill-wide-crossing.png`),
  misses the wide jump at a run, walks the return slope and bypasses back,
  turns tutorials back on, and captures the rebound sprint-jump tip
  (`plutonian-drill-tutorial-popup.png`) plus its constrained 640 px row layout
  (`plutonian-drill-tutorial-popup-compact.png`)
  before sprint-jumping back across and reporting to Orren for the single reward
  (`plutonian-drill-completion.png`).
  A second bed checkpoint taken after completion is reloaded through death
  to confirm the completion and its XP survive,
  with no control text asserted in dialogue, tracked titles, or journal directions.
  Repeated logic cases stay in the headless drill tests;
  this driver keeps only the rendered route, picking, and captures.
  It prints `DRILL SMOKE PASS` on success and uses a 240-second virtual budget.
- `--smoke-statuses` loads the shipped outpost with isolated temporary save and config directories
  to verify the shared temporary status lifecycle and HUD end to end.
  Using catalog-backed scenario sources for `next_cast_discount`,
  it checks resource shortage before a grant,
  grant and refresh without spare uses or premature cooldown,
  discounted affordability on the Power HUD,
  cast start reservation,
  dodge cancellation releasing the charge,
  retry payment and `OnLastUse` cooldown,
  and return to ordinary pricing once the cooldown expires.
  It then checks that a real melee hit slows Nemi through the shared system
  and that her movement factor recovers after the slow expires,
  and verifies stale status indicators disappear after plain **Sleep**,
  checkpoint reload through death and **Continue**,
  and an Area transfer through the Old Relay hatch.
  With screenshots enabled, it captures `plutonian-statuses-granted.png`,
  `plutonian-statuses-reserved.png`,
  `plutonian-statuses-cooldown.png`,
  `plutonian-statuses-nemi-slowed.png`,
  and `plutonian-statuses-after-transfer.png`.
  It prints `STATUSES SMOKE PASS` on success and uses a 180-second virtual budget.
- `--smoke-audio` plays overlapping categorized test sources on the real audio output,
  including a spatial effects source,
  then changes the Effects and Music levels and mutes and restores Master
  while they are still playing,
  and starts additional sounds at the changed levels.
  It verifies each sink volume is its source gain times its category level times Master,
  applied exactly once with relative gains unchanged and no playback restart,
  and prints `AUDIO SMOKE PASS` on success.
  CI points ALSA's default PCM at a null output (`~/.asoundrc`, `type null`) because the hosted runner has no sound device and Bevy inserts no sinks without one;
  with no working output device the driver fails fast with that diagnosis instead of idling to the virtual budget.
- `--smoke-console` types into the developer console on the shipped outpost:
  `help`, a skill-point grant, **Tab** completion of a perk ID,
  rank changes checked by walking speed after resuming,
  each bypass alone and both together,
  then mastering and clearing the catalog.
  With screenshots enabled, it captures `plutonian-console-skill-help.png`
  and `plutonian-console-skills-mastered.png`.
- `--smoke-bench` runs an unattended walk and Area transfers across Nivalis and the Worm Nest
   on the real-time clock with VSync off, unlike the fixed-step scenarios above.
   Run it directly with `cargo run --locked --features smoke -- --smoke-bench`;
   it logs `BENCH PHASE` frame stats per phase and `SMOKE FRAME STATS` on exit,
   plus GPU pass lines under `diagnostics`.
   `BENCH TRANSFER` reports first entry, the Surface rebuild, and warm re-entry separately.
   It checks the full fade, the HUD and camera handoff, and grounding at the first playable frame.
  See [profiling](profiling.md) for the frame-time baseline workflow.

The checks save `plutonian-*.png` in the system temporary directory
(usually `/tmp` on Linux or `$env:TEMP` in Windows PowerShell),
including the arena, outpost, inventory, beacon, and weapon and armor poses.

### Documentation screenshots

Run the default `plutonian-shots` sequence for the README and general guide screenshots.
The [Nivalis home screenshots](#nivalis-home-screenshots) need two additional runs.

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --out docs/images
```

It runs on a desktop with GPU access at a fixed 1280×800 windowed resolution,
uses isolated temporary save and config directories so player files are untouched,
and writes the scripted PNGs to the `--out` directory.
The sequence captures `title.png`, `profession.png`, `tent-bed.png`, `nivalis-courtyard.png`, `nemi-dialogue.png`, `character-menu.png` and `hushcap-caverns.png`.
The remaining captures cover the overlook encounter, the north trail and the crossing inn.

- `charon-overlook.png` shows the moon above the distant rim.
- `second-light.png` shows the light across the valley between the cliff markers.
- `auditor.png` shows the camera turned toward the auditor with the opening choices below the speaker.
- `north-trail.png` shows the aurora and the separation between successive rows of waystones.
- `crossing-inn.png` shows the porch and amber windows from the road.
- `inn-common-room.png` looks across the hall toward the three bedroom doors.

The same run captures the Bat Cave from the road, threshold and chamber.
To refresh the cave image in the crossing design document, run

```sh
magick docs/images/bat-cave-{road,threshold,chamber}.png -append -quality 90 docs/design/images/bat-cave.jpg
```

The same run captures four views along the approach to the overlook.
To refresh the [crossing design image](../design/crossing.md),
combine those views in travel order with ImageMagick from the repository root.

```sh
magick docs/images/overlook-rim.png docs/images/overlook-fins.png \
  docs/images/overlook-spur.png docs/images/overlook-waystone.png \
  -append -quality 90 docs/design/images/overlook-approach.jpg
```

#### Nivalis home screenshots

After changing the settlement,
refresh the six views in the [player guide](../guide/guide.md#nivalis-and-the-beacon)
from the repository root.
The low ground probe keeps the first shot inside the tent.

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --out docs/images \
  --view 'file=nivalis-exit.png;spot=9.7,-2.72;bearing=270;pitch=12.6;distance=5.5;probe_y=0.5' \
  --view 'file=nivalis-barracks.png;spot=0,-5.35;bearing=270;pitch=6;distance=6.8' \
  --view 'file=nivalis-hearth.png;spot=3.8,5.5;look=10,13;pitch=3;distance=5' \
  --view 'file=nivalis-workshop.png;spot=-1,10;look=-10,6;pitch=0;distance=6' \
  --view 'file=nivalis-return.png;spot=0,-9;look=10,8;pitch=5;distance=6' \
  --view 'file=nivalis-home.png;spot=0.2,-1.7;look=10,3;pitch=5;distance=5.5'
```

For the seventh image,
run the quest HUD capture and copy only the **Rest Before the Relay** entry into the guide.

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --quest-hud --out /tmp/plutonian-quest-hud-shots
cp /tmp/plutonian-quest-hud-shots/nivalis-rest.png docs/images/
```

The `--quest-hud` run discovers the Worm Nest
and completes The Last Light to start Old Relay and Rest Before the Relay.
It checks the three tracked quest/objective pairs and the XP notice
before saving `tracked-quest-hud.png` with the FPS counter at the top right.
Once the reward overlays clear,
it selects Rest Before the Relay in the Quest Log and saves `nivalis-rest.png`.

#### Other capture modes

For Map tab work, capture only the map views:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --map --out /tmp/plutonian-map-shots
```

This writes `map-fresh.png` (Nivalis only, `Pluna · Day 1`),
`map-partly-explored.png` (Hushcap Caverns, the latest-discovery label, and `Kerros · Day 10`),
`map-partly-explored-compact.png` (the same surface view at `640×704`),
`map-relay-loaded.png` (the interior pin and restored `Pluna · Day 1` after loading the golden Relay checkpoint),
and `map-relay-loaded-compact.png` (the interior view at `640×704`).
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
It then learns Batch Work rank one at the camp pot,
captures the discounted one-meat need with no stock and a failed **Craft one** that consumes nothing,
and captures the retry succeeding on exactly that discounted cost.

For the sleep allocation screen (normal `1280×800` and compact `640×704` layouts,
long effect previews without hover, capped ranks, scrolling, and both sleep actions),
capture the staged layouts with:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --sleep-allocation --out /tmp/plutonian-sleep-allocation-shots
```

This writes `sleep-allocation-desktop.png`, `sleep-allocation-capped.png`,
`sleep-allocation-compact.png`, `sleep-allocation-compact-scrolled.png`,
`sleep-allocation-joint-attributes.png`, `sleep-allocation-joint-skills.png`,
and `sleep-allocation-joint-skills-compact.png`.

For the standalone Orbit skill-graph view (keyboard traversal around the hybrid ring,
real pointer picking across input-method switches,
read-only and draft states,
UI scales `1.25×` and `1.5×`,
and the compact `640×704` stacked layout),
verify and capture the staged views with:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --orbit --out /tmp/plutonian-orbit-shots
```

This writes `orbit-readonly-desktop.png`, `orbit-draft-desktop.png`,
`orbit-scaled-125.png`, `orbit-scaled-150.png`,
and `orbit-compact.png`.

For conversation framing and dialogue panel work,
capture the shipped conversations:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --dialogue --out /tmp/plutonian-dialogue-shots
```

This writes `dialogue-nemi-topics.png`, `dialogue-nemi-reply.png`,
`dialogue-after-leaving.png` (the player's own view again),
`dialogue-scaled-top.png` and `dialogue-scaled-last-row.png` (Nemi's topics at UI scale `1.75`,
before and after keyboard movement to **Goodbye**),
and `dialogue-innkeeper.png` (a speaker behind the inn counter).
The run opens, navigates and leaves conversations with key presses,
and waits for the camera to finish easing before each capture.
It fails naming the step when a conversation does not open
or a capture would not show what its name says,
including when the camera keeps the player's view instead of framing the speaker.

For Settings layout work,
capture every page at the normal `1280×800` size
and with the panel at the compact `640×704` size:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --settings --out /tmp/plutonian-settings-shots
```

This writes `settings-categories.png`, `settings-display.png`, `settings-gameplay.png`,
`settings-sound.png`, `settings-controls.png`, `settings-keybinds.png`,
`settings-keybinds-last-row.png` (the list scrolled to its focused last row),
and `settings-reset-confirm.png` (the Restore defaults confirmation prompt),
each with a `-compact.png` counterpart.
The run opens Settings from the title screen, so it loads no game world,
and it reaches each page through the menu's own buttons.
It fails naming the page when a page does not open
or the panel does not lay out at the compact size.
It uses an isolated config,
so the pages show default preferences and the player's `config.toml` is untouched.
The Display page reads **FPS counter** as off
because the run hides the counter to keep it out of the captures.

For Worm Nest interior and entrance art review,
capture the surface descent burrow, staged underground rooms, active quest entry, and escape route:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --worm-nest --out /tmp/plutonian-worm-nest-shots
```

This writes `worm-nest-surface-entrance.png`, `worm-nest-vestibule.png`, `worm-nest-gallery.png`,
`worm-nest-vaulted.png`, `worm-nest-brood-reveal.png`, `worm-nest-quest-log.png`,
and `worm-nest-escape-route.png`.

For Crossing Inn infestation and encounter-sequence review,
capture the storeroom roach and staged cellar rooms:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --inn-cellar --out /tmp/plutonian-inn-cellar-shots
```

This writes `inn-storeroom-roach.png`, `inn-cellar-entry.png`, `inn-cellar-charger-lane.png`,
`inn-cellar-fin-spitters.png`, and `inn-cellar-vault-mixed.png`.

For Old Relay interior lighting review,
capture the vestibule, maintenance wing, and archive:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --relay --out /tmp/plutonian-relay-shots
```

This writes `relay-vestibule.png`, `relay-maintenance.png`, and `relay-archive.png`.

For power-core cavern art review,
capture the south entrance approach and the plinth framing under game lighting:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --power-cavern --out /tmp/plutonian-cavern-shots
```

This writes `power-cavern-entrance.png` and `power-cavern-plinth.png`.

![Power-core cavern entrance](../design/images/power-cavern-entrance.jpg)
![Power-core cavern plinth](../design/images/power-cavern-plinth.jpg)

#### Recognition review

After changing a named Plutonian's look, or adding a person, capture the whole roster:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --roster --out /tmp/plutonian-roster-shots
```

Each person is staged from the NPC catalog in their usual kit,
in the lamplit Nivalis courtyard and on the unlit Listening Flats.
The run hides the player, the HUD and the real residents.
Walking views play the walk in place.

- `roster-lineup-*.png` shows everyone in catalog order, from the front and the rear.
  Study these first.
- `roster-view-*.png` shows one person at a time,
  shuffled anew on every run across light, direction and motion.
  Anyone who wears a helmet appears again without it.
- `roster-key.csv` holds the answers.

Have a reviewer name every numbered view before opening the key.
If they confuse two people, change one profile in `data/npcs/catalog.npc.ron`,
capture again and repeat until every view is named correctly.
The [appearance design](../design/plutonian-appearance.md) lists the cue each person relies on.

#### One-off views

For one ad-hoc Surface spot,
capture exactly the requested frames with a repeatable `--view` flag
instead of running a built-in suite:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --view "file=bat-cave-chamber.png;spot=-24,200;bearing=90;pitch=0" --out /tmp/plutonian-bat-cave-shots
```

This writes only `bat-cave-chamber.png` under `--out`,
framing the Bat Cave roosting colony from the chamber spot at `-24,200`
looking east (bearing 90) across the chamber.
Each `--view` specification is `;`-separated `key=value` fields:
required `file=<name.png>`
and `spot=<x,z>` for the ground-snapped player position,
plus exactly one of `look=<x,z>` or `bearing=<degrees>` for the camera direction.
Optional fields are `pitch=<degrees>` (default 6),
`distance=<metres>` (default 7.5),
`probe_y=<metres>` (default 3.0),
and `settle=<seconds>` (default the usual settled frames).
`probe_y` is the elevation the downward ground probe starts from:
use a low value such as `0.5` inside a roofed Surface interior
so the player grounds on the interior floor rather than the roof,
and a high value such as `18` on an elevated ledge
so the player grounds on the upper surface.
Add `;settle=3` to the example to capture after a three-second settle,
so Sawjaws have woken and are in flight.
A `spot` with no walkable ground fails naming the probe,
and `--view` cannot be combined with `--map`, `--cast`, or the other suite flags.
OldRelay and WormNest spots stay with the scripted suites,
which perform the transfers those areas need.

Manual acceptance: walk and sprint, jump and land, traverse the trail rise, push against habitat/cavern walls, orbit the camera near obstructions, try interacting out of range or through a wall, read/dismiss each dialogue, collect the core once, return to Nemi, confirm the lit beacon, pause/resume using keys and buttons, fall off the ice shelf, pick up materials on the trail and in the cavern, use the inventory quantity field and buttons, drop and recollect stacks near slopes and walls, equip and swap both gear sets, unequip/drop/recollect gear, inspect its fit during animation, and choose **Start Game** after relaunching to confirm fresh quest, inventory, and equipment state.
Automated checks cannot establish how comfortable the movement or composition feels.

The on-demand advisory PR reviewer is documented separately:
see [agent review](agent_review.md).
For Tracy and Chrome tracing captures and the frame-time baseline, see [profiling](profiling.md).

## Portable game archives

Run these commands from a Git checkout with LFS objects downloaded,
Python 3.12 or newer, FFmpeg with libvorbis and a graphical desktop.
Use native x86_64 Rust on Windows (MSVC) or Linux (GNU).
Substitute `python3` if needed.

```sh
python scripts/test_package_game.py
python scripts/package_game.py
python scripts/package_game.py --verify-only
```

The packaging command builds the release player,
copies tracked runtime files and generated music into a fresh directory,
leaves out WAV masters and stale exports,
and writes a versioned ZIP or tar.gz and matching `.sha256` under Cargo's `target/dist/`.
It verifies the checksum and extracted files against the checkout and release binary,
then launches the extracted player from an unrelated temporary directory
with disposable saves and settings.
The window closes when the title UI reports readiness.
A timeout after 90 seconds or any other failure returns a nonzero exit code.
Use only outputs from a successful run.

Use `--verify-only` to repeat verification without rebuilding.
Keep the same checkout and compiled release binary for comparison.
Set the system temporary directory outside the checkout.
