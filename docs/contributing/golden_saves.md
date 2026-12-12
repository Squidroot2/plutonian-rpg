# Working with golden saves

Golden saves let you start testing from a known game state.
Each scenario has a tracked JSON fixture at `golden-saves/<scenario>/<scenario>.json`.
The generator writes one game-readable `.save` per fixture directly into
`target/golden-saves/`, named for the scenario.
The generated directory is disposable and ignored by Git.

Run build-only and check commands from the repository root.
The launcher resolves the repository root and can be called by path from any directory.

## Launch all scenarios

```sh
pwsh scripts/play_golden_saves.ps1
```

The script builds the fixtures and launches the normal game with
`target/golden-saves/` as its save directory.
It prints a numbered scenario list immediately before launch.
The numbers follow the **Load Game** order:
descending modification time, then descending path.
Use the list to distinguish scenarios even when their saved player names are alike.
Choose **Load Game** and select the matching row.
The `after-old-relay` scenario starts from a bed save made after completing the Old Relay quest.
The `before-broodmother` scenario starts from a bed save with **Defeat the worm queen** active,
after the tester has sighted the Broodmother and returned to the tent to save.
The `after-broodmother` scenario starts from a bed save after the quest is complete
and the disposable nest population has renewed:
the Broodmother stays dead while ordinary worms, Centiworms, Gullet Moths, and arena drones are alive.

The `caravan-arrived` scenario starts from a bed save made after the caravan has parked
and Tovan's Mycelium quest is turned in.
The Last Light, Contain the Hushcaps, and the Old Relay are complete.
Tovan's shop is unlocked, every named NPC is alive and back at home,
and the player has the Guard background and its halberd, but no other gear or items.
It was derived from a scripted headless run rather than played by hand.
It is the starting point for testing what follows the caravan's arrival.

Both Worm Nest scenarios start at the tent bed with guard gear (halberd, guard armor, and heal),
the `worm_nest` surface discovery, and no Old Relay or beacon progress.

Short route for either scenario:
leave the tent, cross the ice shelf northwest of the beacon trail's midpoint,
step to the open descent burrow on the cove's western rim, and climb down.
Push north from the entry vestibule through the burrow gallery into the vaulted cavern,
then follow the bend west to the amber-lit brood chamber.

Verification points for `before-broodmother`:
the Broodmother holds the chamber rear with perimeter drones alive;
reaching her needs no replayed quests;
defeating her completes **The Worm Nest**;
dying returns to the same journal, encounter, and loadout state.

Verification points for `after-broodmother`:
no living Broodmother and no re-awarded quest XP;
the chamber and tunnels hold a live disposable population,
including Centiworms, Gullet Moths, and arena drones;
the Broodmother's unlooted corpse persists across sleep and checkpoint loads.

To build the saves without launching the game, run:

```sh
python3 scripts/saves/golden_saves.py
```

The generator creates and validates the full new set before replacing the old one.
After a successful build, it clears stale `.save` files and bed saves from
`target/golden-saves/`, then writes one `<scenario>.save` per current fixture.
Cleanup only examines direct `.save` entries in that dedicated directory;
it does not follow symlinks or touch other files.
If fixture generation fails, the previous successful set remains available.
The normal save directory and any separate capture directory are unaffected.

The game uses this save directory for listing, loading, saving, and deleting saves.
A bed save made while testing is removed by the next successful build.

## Recapture a scripted fixture

Headless-derived fixtures can be recaptured reproducibly without manual gameplay:

```sh
python3 scripts/saves/golden_saves.py --recapture after-broodmother
```

This runs the headless scenario,
writes a tent bed save into a temporary directory,
exports the inspected JSON to `golden-saves/after-broodmother/after-broodmother.json`,
and runs the `--check` round-trip verification on the updated fixture.

To list available scenarios or write to an explicit path,
invoke the capture binary directly:

```sh
cargo run --locked --features headless --bin plutonian-golden-capture -- --list
cargo run --locked --features headless --bin plutonian-golden-capture -- after-broodmother --output /tmp/after-broodmother.json
```

## Capture a new fixture

1. Launch the game with a separate directory for the capture.
   Do not use `target/golden-saves/`:
   it is disposable and gets cleared by the next successful build.
   The separate directory keeps the capture available while testing or rebuilding scenarios.

   ```sh
   capture_dir=$(mktemp -d)
   cargo run --locked -- --save-dir "$capture_dir"
   ```

2. Play to the state you want to test,
   save at the bed in the starting tent,
   and quit.

3. Export the capture to JSON.
   Passing the capture directory selects its newest `.save` by modification time.
   Pass the individual save path if you want an earlier capture.

   ```sh
   cargo run --locked --bin plutonian-save -- inspect --json "$capture_dir" > "$capture_dir/fixture.json" &&
       mkdir -p golden-saves/before-caverns &&
       mv "$capture_dir/fixture.json" golden-saves/before-caverns/before-caverns.json
   ```

4. Run `pwsh scripts/play_golden_saves.ps1` to build the saves and launch the full set.
   Verify the `before-caverns` row opens at the expected state.
   Commit the JSON fixture.

## Verify or debug a fixture

Run the same round-trip check as CI.

```sh
python3 scripts/saves/golden_saves.py --check
```

This builds a save from each fixture in a temporary directory,
inspects it,
and compares the parsed JSON with the fixture.
It does not modify `target/golden-saves/`.
To isolate one fixture,
run the two commands directly with an explicit output path.

```sh
check_dir=$(mktemp -d)
cargo run --locked --bin plutonian-save -- create golden-saves/after-old-relay/after-old-relay.json --output "$check_dir/scenario.save"
cargo run --locked --bin plutonian-save -- inspect --json "$check_dir/scenario.save"
```

`create` checks the current format version,
gameplay catalogs,
and saved state before writing.
When a schema or catalog change breaks a fixture,
update the fixture for the current game or recapture it.
Keep positions and rotations at the precision emitted by `inspect --json`
and preserve the order of arrays.

See the [save design](../design/saves.md) for snapshot contents and the save and load lifecycle.
