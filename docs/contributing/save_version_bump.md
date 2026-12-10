# Save Version Bump

Run `python3 scripts/saves/bump_save_version.py` after bumping `HEADER` in `src/save/save.rs` to execute the mechanical steps below in order and report any remaining manual work,
or perform the steps directly:

1. **Regenerate `golden-saves/save.schema.json`**:
   run `cargo run --locked --bin plutonian-save -- schema > golden-saves/save.schema.json`.
2. **Update `tests/fixtures/inspector.json` and all golden save fixtures**:
   find the fixtures as `golden-saves/*/*.json`,
   where each scenario keeps its JSON in a matching directory
   (`golden-saves/<scenario>/<scenario>.json`).
   Set `format_version` to the new version,
   and add or update any new or changed fields with representative content.
   Updating fixture content for new or changed fields is the semantic step and stays manual.
3. **Run the checks**:
   run `cargo test --locked`,
   `python3 scripts/saves/golden_saves.py`,
   and `python3 scripts/saves/check_save_schema.py --binary target/debug/plutonian-save`,
   which also confirms `tests/fixtures/` holds only `inspector.json`.

The version-rejection tests generate a current-version save
and change its header to the previous version.
