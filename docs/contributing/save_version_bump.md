# Save Version Bump

Run `python3 scripts/saves/bump_save_version.py` after bumping `HEADER` in `crates/plutonian-game/src/save/save.rs` to execute the mechanical steps below in order,
or perform the steps directly:

1. **Update `tests/fixtures/inspector.json` and all golden save fixtures**:
   find the fixtures as `golden-saves/*/*.json`,
   where each scenario keeps its JSON in a matching directory
   (`golden-saves/<scenario>/<scenario>.json`).
   Set `format_version` to the new version,
   and add or update any new or changed fields with representative content.
   Updating fixture content for new or changed fields is the semantic step and stays manual.
2. **Run the checks**:
   run `cargo test --locked`,
   `python3 scripts/saves/golden_saves.py`,
   and `python3 scripts/saves/check_save_schema.py --binary target/debug/plutonian-save`,
   which also confirms `tests/fixtures/` holds only `inspector.json`.

This is a version-only edit plus any hand-written fields.
It is not a recapture:
`python3 scripts/saves/golden_saves.py --recapture-all` replays every scenario
and rewrites the golden fixtures from the current simulation,
so use it only when you intend to change what the fixtures contain,
and [review the diff](golden_saves.md#review-the-diff).
`tests/fixtures/inspector.json` has no runner and is always edited by hand.

The version-rejection tests generate a current-version save
and change its header to the previous version.

For field ownership, lifecycle traces, and where to add a new persisted field,
see [persistence.md](persistence.md).
