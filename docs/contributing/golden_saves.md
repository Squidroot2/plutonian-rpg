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

## Recapture a scripted fixture

Headless-derived fixtures can be recaptured reproducibly without manual play:

```sh
python3 scripts/saves/golden_saves.py --recapture after-broodmother
```

This runs the headless scenario, exports the bed save to `golden-saves/<scenario>/<scenario>.json`, and runs `--check`.
`cargo test --locked` (and CI) runs every scenario in `scenario_names()` into a temporary directory and validates the output through the save creation path,
without comparing its exact contents to the committed fixture.
To list available scenarios or write to an explicit path, invoke `plutonian-golden-capture` directly:

```sh
cargo run --locked --features headless --bin plutonian-golden-capture -- --list
cargo run --locked --features headless --bin plutonian-golden-capture -- after-broodmother --output /tmp/after-broodmother.json
```

## Capture a new fixture manually

1. Launch the game with a separate save directory (not `target/golden-saves/`):

   ```sh
   capture_dir=$(mktemp -d)
   cargo run --locked -- --save-dir "$capture_dir"
   ```

2. Play to the desired state, save at a bed, and quit.
3. Export the newest `.save` in that directory to JSON:

   ```sh
   cargo run --locked --bin plutonian-save -- inspect --json "$capture_dir" > "$capture_dir/fixture.json" &&
       mkdir -p golden-saves/before-caverns &&
       mv "$capture_dir/fixture.json" golden-saves/before-caverns/before-caverns.json
   ```

4. Run `pwsh scripts/play_golden_saves.ps1` to verify the new row opens as expected, then commit the JSON fixture.

See the [save design](../design/saves.md) for snapshot contents and the save/load lifecycle.
