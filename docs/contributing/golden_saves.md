# Working with golden saves

Golden saves let you start testing from a known game state.
Each scenario has a tracked JSON fixture at `golden-saves/<scenario>/<scenario>.json`.
The generator writes one game-readable `<scenario>.save` per fixture into the disposable, gitignored `target/golden-saves/` directory.

Run build and check commands from the repository root;
the launcher resolves the root and can be called from any directory.

## Launch all scenarios

```sh
pwsh scripts/play_golden_saves.ps1
```

This builds the fixtures, prints a numbered scenario list matching **Load Game** order (descending modification time, then path), and launches the game pointed at `target/golden-saves/`.
Choose **Load Game** and select the matching row.
Any bed save created while testing is cleared by the next successful build.

To build the saves without launching the game:

```sh
python3 scripts/saves/golden_saves.py
```

The generator validates the full set before replacing the previous `.save` files;
if generation fails, the prior set remains intact.
Your normal save directory is unaffected.

## Verify or debug a fixture

Run the same round-trip check as CI (builds into a temp directory, inspects, and compares parsed JSON without touching `target/golden-saves/`):

```sh
python3 scripts/saves/golden_saves.py --check
```

To isolate one fixture:

```sh
check_dir=$(mktemp -d)
cargo run --locked --bin plutonian-save -- create golden-saves/after-old-relay/after-old-relay.json --output "$check_dir/scenario.save"
cargo run --locked --bin plutonian-save -- inspect --json "$check_dir/scenario.save"
```

When a schema or catalog change breaks a fixture, update or recapture it;
preserve array order and the coordinate precision emitted by `inspect --json`.

## Starting states

| Scenario             | Starting state                                                              |
| -------------------- | --------------------------------------------------------------------------- |
| `before-broodmother` | Starting tent; level 2, Broodmother sighted and still alive.                |
| `after-old-relay`    | Starting tent, after reporting the archive sighting; caverns unvisited.     |
| `after-broodmother`  | Starting tent after Worm Nest renewal; Broodmother dead, corpse unlooted.   |
| `caravan-arrived`    | Starting tent; caravan families settled in Nivalis, Mycelium sold to Tovan. |
| `after-inn-cellar`   | Crossing Inn bed, with the storeroom and cellar clear.                      |

Each is a no-spending checkpoint: level-up attribute and skill points stay banked.

## Recapture scripted fixtures

Every tracked fixture has a headless runner, so recapture needs no manual play.
Recapture one scenario, or all of them:

```sh
python3 scripts/saves/golden_saves.py --recapture after-broodmother
python3 scripts/saves/golden_saves.py --recapture-all
```

Both run each selected scenario into a temporary directory,
round-trip-check the result,
and only then replace `golden-saves/<scenario>/<scenario>.json`.
`--recapture-all` takes its scenarios from `plutonian-golden-capture --list`,
and refuses to start if a tracked fixture has no runner.

### Recovery

- A discovery, capture or validation failure names the scenario and phase,
  and leaves every tracked fixture as it was.
  Fix the cause and rerun.
- A publication I/O error lists the files already replaced.
  The batch is not atomic across files,
  so either rerun it or restore those files with `git restore`.
- A missing or stale fixture needs no repair first; recapture recreates it.

### Review the diff

Simulation details can vary between runs, so read `git diff golden-saves/` before committing:

- The scenario's milestone still holds: quests, facts, defeated encounters and location.
- Level is as expected, and no attribute or skill points were spent.
- Inventory, money and equipment changes follow from the change you made.
- Drop incidental churn (positions, clocks and the like) from unrelated fixtures.

`cargo test --locked` (and CI) runs every scenario in `scenario_names()` into a temporary directory and validates the output through the save creation path,
without comparing its exact contents to the committed fixture.
It also checks the progression invariants of every registered scenario's committed JSON.
To write a scenario to an explicit path, invoke `plutonian-golden-capture` directly:

```sh
cargo run --locked --features headless --bin plutonian-golden-capture -- --list
cargo run --locked --features headless --bin plutonian-golden-capture -- after-broodmother --output /tmp/after-broodmother.json
```

## Register a new runner

1. Write the runner in `src/golden_capture/`.
2. Add it to `SCENARIOS` in `src/golden_capture/golden_capture.rs`.
3. Generate its fixture with `--recapture <scenario>` and commit the JSON.

That enrolls it in `--recapture-all` and the progression check automatically;
there is no second list to edit.

## Export a save manually

A manual export is for local exploration.
A tracked fixture needs a runner, or `--recapture-all` and CI's progression check will not cover it.

1. Launch the game with a separate save directory (not `target/golden-saves/`):

   ```sh
   capture_dir=$(mktemp -d)
   cargo run --locked -- --save-dir "$capture_dir"
   ```

2. Play to the desired state, save at a bed, and quit.
3. Export the newest `.save` in that directory to JSON:

   ```sh
   cargo run --locked --bin plutonian-save -- inspect --json "$capture_dir" > "$capture_dir/fixture.json" &&
       mkdir -p target/manual-saves &&
       mv "$capture_dir/fixture.json" target/manual-saves/before-caverns.json
   ```

4. Rebuild a save from the export with
   `cargo run --locked --bin plutonian-save -- create target/manual-saves/before-caverns.json --output <path>.save`.

See the [save design](../design/saves.md) for snapshot contents and the save/load lifecycle.
