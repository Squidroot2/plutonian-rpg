# Verification

Run these commands from the repository root with Rust 1.100 or newer.
PowerShell 7.0 (`pwsh`) or newer on `PATH` is required for smoke scenarios and the golden-saves launcher.

## Command cheatsheet

```sh
cargo fmt --all --check                                             # Rust formatting (`cargo fmt --all` applies it)
cargo clippy --locked --workspace --all-targets --all-features      # Workspace lints (all features)
cargo clippy --locked --workspace --all-targets                     # Workspace lints (default features)
cargo check --locked --features smoke --lib --bins                  # Smoke and capture code without test-only helpers
cargo check --locked --features headless --lib --bins               # Headless binaries without test-only helpers
cargo test --locked --workspace                                     # All workspace unit and headless integration tests (matches CI)
cargo test --locked                                                 # Default-member tests only (skips opt-in tools like plutonian-sim)
cargo test --locked -p plutonian-sim                                # Balance simulator unit tests only
cargo test --locked -p plutonian-game                               # Gameplay crate unit tests only
cargo test --locked -p plutonian-ui --features diagnostics --lib settings # Diagnostics overlay tests
cargo run --locked -p plutonian-validate                            # Gameplay catalog validation
cargo run --locked -p plutonian-save -- schema                      # Save schema check
cargo test --locked -p plutonian-asset-contracts                    # Shared asset contract tests (Asset validation CI job)
cargo test --locked -p plutonian-assets                             # Asset checker tests (Asset validation CI job)
cargo run --locked -p plutonian-assets                              # GLB, rig, and asset contract validation (Asset validation CI job)
cargo run --locked --features headless --bin plutonian-navmesh -- build  # Generate prebuilt .nav files under assets/navmesh/
cargo run --locked --features headless --bin plutonian-navmesh -- verify # Verify prebuilt .nav files load with zero generation
cargo run --locked -p plutonian-sim                                 # Headless combat/travel balance report (`--help` for flags)
ruff check scripts/                                                 # Python lint, including Blender scripts
ruff format --check scripts/                                        # Python formatting, including Blender scripts
python3 -m unittest discover -s scripts/release -p 'test_*.py'      # Release policy and preparation tests
python3 -m unittest discover -s scripts/saves -p 'test_*.py'        # Golden-save recapture tests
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
On Ubuntu, build/test, formatting/Clippy, asset validation, content and save validation, and script checks
(Ruff, release-policy tests, PSScriptAnalyzer, Pyright) run as separate parallel jobs,
so each reports its own failures without waiting on the others.
The `Asset validation` job runs the `plutonian-asset-contracts` and `plutonian-assets` tests and then the shipped asset checker (`cargo run --locked -p plutonian-assets`),
without installing desktop dependencies or building gameplay.
The `Content and save validation` job still runs gameplay catalog validation, golden save round trips, and the save schema check.
To repeat the asset checks locally, run the three commands above separately from the repository root.
The checker needs a full checkout with Git LFS assets because it reads the `.blend` sources under `art/`, the GLBs under `assets/models/`, and the catalogs under `data/`,
even though it builds no gameplay or engine code.
Declarations both gameplay and the checker must agree on belong in `plutonian-asset-contracts`,
checker-only expectations (such as authored solids and tolerances) belong in `plutonian-assets`,
and behavior that loads, spawns, or plays an asset belongs in `plutonian-game`.
Both platform test jobs run `cargo test --locked --workspace` so opt-in workspace packages
outside `default-members` (such as `plutonian-sim`) are tested without being built by default `cargo build --locked`.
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

## Menu lists

Inventory, Trade, the save picker (Title and Pause) and the Quest Log share a small set of private helpers
in [`menu_ui/list.rs`](../../crates/plutonian-ui/src/menu_ui/list.rs)
and [`menu_ui/screen.rs`](../../crates/plutonian-ui/src/menu_ui/screen.rs):

- `sync_rows` keeps the row handles of surviving keys, spawns missing rows, despawns departed ones,
  and touches the hierarchy only when membership or order changes.
- `PendingReveal` holds the key a pane still has to show, and `reveal_row` serves it.
- `scroll_row_into_view`, `scroll_range_y` and `scroll_hovered` are the scroll primitives.

[`sync_inventory_rows`](../../crates/plutonian-ui/src/inventory_ui/inventory_ui.rs) is the smallest example of `sync_rows`:
build the desired keys, then pass the list's fixed children and a spawn closure.

### Screen contracts

| Screen | Key and order | Fallback when the selection leaves |
| --- | --- | --- |
| Inventory | `InventoryRow` (bag key or equipped slot), item catalog order, equipped first within a kind | A bag row of the same item, else its equipped row, else the first. The popup closes |
| Trade | Side and `ItemKind`, positive quantity in item catalog order | Keep and clamp the quantity, else first on the same side, the other side, then Close |
| Save picker | Full `SaveEntry.path`, `SaveSlot.entries` order | Keep the path, else the entry now at its old position, else the previous one |
| Quest Log | `QuestId`, journal catalog order within the subtab's status | Keep the ID, else the first, else none. Reopening starts on Active |

Code: [Trade](../../crates/plutonian-ui/src/trade_ui.rs),
[save picker](../../crates/plutonian-ui/src/title/picker.rs),
[Quest Log](../../crates/plutonian-ui/src/quest_ui.rs).

### Rules for a list screen

- **Membership changes.** Key rows by domain identity, never by label or position.
  Row handles and observers survive `sync_rows`, so observers must read the key from a component
  and consult current domain state when activated.
  Spawned rows are not queryable until commands apply,
  so spawn them already current or add `ApplyDeferred` before reading them.
  A button whose target changes (such as the picker's delete confirmation) gets its action component replaced.
- **Data, focus and details.** Refresh row text in place, guarded by the inputs it displays.
  Moving focus must not rebuild rows, and only write a component when its value differs.
- **Reveal.** Set `PendingReveal` when keyboard navigation or a replaced selection needs a row shown.
  Serve it in `PostUpdate` after `UiSystems::Layout`; `reveal_row` returns `false` until the pane and row have a size.
  A wheel gesture over the pane drops the request, so manual scrolling holds until the next navigation.
  Inventory predates this and calls `scroll_row_into_view` directly from its arrow-key handler.

### Focused tests

Run one with `cargo test --locked -p plutonian-ui <name>`.

| Path | Tests |
| --- | --- |
| Inventory rows and selection | `each_shortsword_row_can_be_selected_equipped_and_unequipped_separately`, `reopening_after_a_change_while_closed_refreshes_stale_labels` |
| Trade membership and fallback | `depletion_moves_items_across_panes_and_keeps_trading`, `keyboard_pass_buys_quantity_and_sells_through_trading_transactions` |
| Trade prices and refusals | `displayed_prices_match_charm_scaled_trading_prices`, `unavailable_actions_show_reason_without_mutating` |
| Trade reveal and pointer | `keyboard_focus_scrolls_only_its_own_pane_and_manual_scroll_persists`, `hover_sync_respects_parked_pointer_guard` |
| Picker identity and deletion | `rows_stay_bound_to_their_file_through_navigation_and_deletion`, `delete_confirmation_holds_input_and_stale_actions_do_nothing`, `a_load_follows_the_highlighted_file_not_its_row` |
| Picker reveal and both hosts | `wrapped_rows_stay_revealed_without_overriding_manual_scrolling`, `title_and_pause_pickers_load_older_and_newer_files_at_their_own_beds` |
| Quest Log rows and details | `clicking_subtabs_filters_rows_and_moves_the_selection`, `recording_through_the_bypass_refreshes_the_rows_and_details`, `progress_updates_keep_the_reading_position_until_the_selection_changes` |
| Quest Log tracking and reopening | `checkbox_clicks_toggle_only_tracking_across_frames`, `menu_keys_wrap_around_subtabs_and_reopening_resets_to_active` |
| Quest Log reveal | `selection_is_revealed_without_overriding_manual_scrolling` |

Data the shipped content cannot easily produce (empty lists, unreadable saves, stale actions) is covered by these tests, not by hand.

### Desktop checks

Run these after changing a list's layout, scrolling or input.
They use disposable saves in temporary directories, so personal saves, configs and tracked fixtures stay untouched.
Save the script below as `menu_saves.py` outside the repository.

```python
"""Write disposable saves for the menu list desktop checks into <dir>/{trade,quest,picker}."""

import copy
import json
import subprocess
import sys
from pathlib import Path

root = Path(sys.argv[1])
base = json.loads(Path('golden-saves/caravan-arrived/caravan-arrived.json').read_text('utf-8'))


def create(folder, name, data):
    directory = root / folder
    directory.mkdir(parents=True, exist_ok=True)
    source = root / f'{name}.json'
    source.write_text(json.dumps(data | {'player_name': name}), 'utf-8')
    command = ['cargo', 'run', '--locked', '--quiet', '--bin', 'plutonian-save', '--']
    output = directory / f'{name.replace(" ", "-")}.save'
    subprocess.run([*command, 'create', source, '--output', output], check=True)


# Both panes overflow, and Methane Bomb is the only single copy the merchant has.
trade = copy.deepcopy(base)
goods = [
    'scrap', 'methane_pouch', 'methane_ice', 'worm_meat', 'centiworm_chitin', 'gullet_membrane',
    'roach_meat', 'mycelium', 'tuber', 'tholin_resin', 'frost_crystal', 'basalt_cord',
]  # fmt: skip
trade['scrip'] = 5000
trade['merchants']['tovan']['stock'] = {'methane_bomb': 1} | dict.fromkeys(goods, 3)
entries = [
    {'contents': {'Stack': {'quantity': 2}}, 'item': item, 'key': key}
    for key, item in enumerate(goods, start=1)
]
trade['inventory'] = {'entries': entries, 'next_key': len(entries) + 1}
create('trade', 'Trade Check', trade)

# Several active quests for tracking, beside the completed ones.
quest = copy.deepcopy(base)
for quest_id, objective in [
    ('tovans_crafting', 'craft_potions'),
    ('learn_to_cook', 'cook_braised_worm'),
    ('greet_the_caravan', 'greet_isera'),
    ('inward_mending', 'study_mending'),
    ('inward_second_wind', 'study_second_wind'),
    ('outward_frost_pulse', 'study_frost_pulse'),
]:
    quest['journal']['progress'][quest_id] = {
        'completed': [],
        'crafted': 0,
        'outcome': {'Active': objective},
    }
create('quest', 'Quest Check', quest)

# Enough rows to overflow the picker, with names long enough to wrap when narrow.
for number in range(1, 15):
    create('picker', f'Wrapping Survivor No {number:02}', base)
```

From the repository root, generate the saves, then launch one folder at a time:

```sh
dir=$(mktemp -d)
python3 /path/to/menu_saves.py "$dir"
cargo run --locked -- --windowed --save-dir "$dir/trade" --config-dir "$dir/config"   # or quest, picker
```

Shrink the window so the lists overflow and long rows wrap:
about 800×540 pixels for Trade, 640×400 for the Quest Log and 640×480 for the picker.
On each scrollable list, also wheel away, pause with the pointer still, and press W or S:
the manual position must hold until the key, and the newly focused row must then be visible.
A still pointer over a row must not take focus back.

**Trade** (`trade`). Load, walk southwest to Tovan's tall-roofed workshop beside the beacon, press E and open the shop.

1. Move down the merchant pane past its bottom edge, then switch sides with A and D.
2. Select a row, change the quantity with `-` and `+`, and buy or sell.
3. Buy the single methane bomb.
   It must leave the merchant pane, appear in the backpack, and leave a valid next selection.
4. Sell every copy of one backpack row.
   Scrip, price, quantity, both panes and the selection must agree.

**Quest Log** (`quest`). Load and press L.

1. Switch subtabs with A and D, and move through each list with W and S.
2. Track and untrack with Enter on Active; the checkbox and HUD tracker must agree.
3. Wheel the details pane, close the menu and reopen it.
   It must open on Active, with the selected row and detail text matching.

**Save picker** (`picker`). Run once from Title (**Load Game**), then load a save, press Escape and repeat from Pause.

1. Move with S past the bottom edge through the wrapped rows, and back up with W.
2. Press Delete on a middle save and cancel; the same save stays selected.
3. Delete it for real; the next save (or the previous, at the end) is selected and its file alone is gone.
4. Load that survivor and check its name matches the row (press H).

## Documentation screenshots and recognition review

`plutonian-shots` captures scripted 1280×800 documentation and review screenshots using isolated save and config directories.
Both argument parsing and `--help` are generated from the single descriptor catalog in [`src/shots/catalog.rs`](../../src/shots/catalog.rs).
Run `--help` for the current suite flags and `--view` grammar:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --help
cargo run --locked --bin plutonian-shots --features smoke -- --out docs/images
```

Always pass a fresh temporary directory to `--out` when verifying locally so tracked images under `docs/images/` stay unchanged.

### Outward Power review

After changing an outward Power's model, burst, or lighting, capture them all:

```sh
cargo run --locked --bin plutonian-shots --features smoke -- --cast --out /tmp/plutonian-cast-shots
```

This casts Crystal Bolt in lamplit Nivalis, then every outward Power on the unlit Flats as `cast-dim-<power>.png`.
Check that each reads clearly against the dark and that no two could be confused.

### Arbitrary views

`--view` captures one Nivalis Basin spot per repeatable flag, in flag order.
Each spec is `;`-separated `key=value` fields:

| Field | Required | Meaning |
| --- | --- | --- |
| `file=<name.png>` | Yes | Plain output file name (no path separators or colons; unique within the run). |
| `spot=<x,z>` | Yes | Player placement coordinates in metres. |
| `look=<x,z>` | One of `look` or `bearing` | Target point in metres. |
| `bearing=<degrees>` | One of `look` or `bearing` | Compass direction (`0` looks north, `90` east). |
| `pitch=<degrees>` | No | Camera pitch, non-negative (default `6`). |
| `distance=<metres>` | No | Camera distance, positive (default `7.5`). |
| `settle=<seconds>` | No | Non-negative settle time before capture (default is `SETTLE_FRAMES` manual frames). |
| `probe_y=<metres>` | No | Elevation where the downward ground probe starts (default `3.0`; lower inside roofed interiors, higher on elevated ledges). |
| `player=<shown\|hidden>` | No | `shown` (default) or `hidden`, which hides the player and everything worn or carried for that view only. |
| `orbit_yaw=<degrees>` | No | Extra yaw offset added to the camera's yaw after placement. |
| `lantern=<on\|off>` | No | Carries the restored lantern, lit (`on`) or unlit (`off`). |
| `equip=<item-id,...>` | No | Comma-separated item catalog IDs; replaces equipment with the weapon holstered. |
| `measure_frames=<frames>` | No | Whole number (default `0`). Values above `0` uncap present mode, enable continuous updates, and print frame-time statistics before the capture. |
| `clear_enemies=<true\|false\|1\|0>` | No | Default `false`; despawns every enemy when placing that view. |

When `measure_frames` is above `0`, the driver prints one summary line per measured view before saving its PNG:

```text
FRAME_TIME <file> count=<n> mean=<ms>ms (<fps> fps) p50=<ms>ms p95=<ms>ms p99=<ms>ms
```

**Save isolation.**
By default, `--view` starts a new game.
`--save <fixture.json>` takes a JSON fixture in the format of `plutonian-save inspect --json`,
stages a disposable copy in the run's isolated save directory,
loads it once from the title screen,
and applies it to every view in the run.
The source fixture is never modified.
Export a bed save (or copy one from `golden-saves/`), edit it, and capture from it.
For example, to view a repaired waystone,
change `"waystones": {}` in the export to `"waystones": {"waystone_west_bend": "Lit"}`:

```sh
cargo run --locked --bin plutonian-save -- inspect my.save --json > /tmp/bed.json
$EDITOR /tmp/bed.json
cargo run --locked --bin plutonian-shots --features smoke -- --save /tmp/bed.json \
  --view "file=waystone.png;spot=-101,295;look=-101,299.7;player=hidden" --out /tmp/plutonian-views
```

### Adding an ordinary screenshot suite

An ordinary suite needs only three edits — neither [`src/shots/runner.rs`](../../src/shots/runner.rs) nor [`src/shots/startup.rs`](../../src/shots/startup.rs) lists ordinary suites:

1. Declare the module in [`src/shots/mod.rs`](../../src/shots/mod.rs).
2. Implement the driver in its own file with a private `#[derive(Resource, Debug)] enum Step` (or wrapper struct),
   an `install(app: &mut App)` function that calls `runner::track(app, initial_step)` exactly once,
   and systems registered in the matching `DriverSystems` set.
   The runner asserts that `track` (or `track_existing`) was called once so every run has a single watchdog that reports the suite flag, `GameState`, `Startup`, and the driver's real step on timeout.
3. Add one entry to `NAMED` in [`src/shots/catalog.rs`](../../src/shots/catalog.rs) with its unique flag, installer, help description, and `Launch` policy.

See [`src/shots/power_cavern.rs`](../../src/shots/power_cavern.rs) for a small `Playing`-only driver and [`src/shots/documentation.rs`](../../src/shots/documentation.rs) for the default tour.

**Schedule choices.**
`runner::configure_driver_sets` provides four `DriverSystems` sets:

- `DriverSystems::PlayingInput` (`PreUpdate`, gated on `in_state(GameState::Playing)` and `startup::play_reached`):
  use for ordinary world tours that only advance while actively playing, such as `power_cavern` and `documentation`.
- `DriverSystems::AnyStateInput` (`PreUpdate`, gated only on `startup::play_reached`):
  use for drivers whose menus leave `GameState::Playing` (for example opening a crafting station or cooking pot in [`src/shots/crafting.rs`](../../src/shots/crafting.rs)),
  so the driver keeps running across state transitions.
- `DriverSystems::PlayingInput` + `DriverSystems::PlayingCapture` (`PostUpdate`, gated on `in_state(GameState::Playing)` and `startup::play_reached`):
  split input injection from capture checks when a timed effect must be observed in the same frame after simulation updates,
  as in [`src/shots/cast.rs`](../../src/shots/cast.rs) and [`src/shots/bombs.rs`](../../src/shots/bombs.rs).
- `DriverSystems::TitleInput` (`PreUpdate`, gated on `in_state(GameState::Title)`):
  use for suites that run from the title screen without loading the world, such as [`src/shots/settings.rs`](../../src/shots/settings.rs) with `Entry::SettingsOnly`.

**Panel resizing vs window resizing.**
Fixed-size captures lock the OS window to 1280×800 (`Launch::NORMAL`).
When a suite only needs to verify a compact layout of one menu panel (such as `--settings`),
it keeps the 1280×800 window and resizes the panel node with `CompactCapture::resize_node`.
Only suites that test how the entire screen responds to different window shapes (such as `--creation`)
opt into `Launch { resizable_window: true, .. }` so the window's resize constraints are relaxed.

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
