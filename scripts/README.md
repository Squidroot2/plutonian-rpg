# Contributor scripts

Run these commands from the repository root,
except `scripts/play_golden_saves.ps1`, which resolves the root when called by path.

- `pwsh scripts/smoke.ps1 <scenario>` runs a desktop smoke scenario;
  see the [verification guide](../docs/contributing/verification.md#desktop-smoke-setups).
- `blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/assets.py -- --list` lists Blender asset commands.
  Use `-- --export` to re-export edited sources without rebuilding them.
  Rebuild flags regenerate and overwrite sources;
  `-- --rebuild-all` (as the only script argument) rebuilds all source art and overwrites the editable `.blend` sources.
  Running the command with no script arguments prints usage.
  See the [Blender workflow](../docs/contributing/blender_workflow.md) for details,
  including grounding and title rendering.
- `python3 scripts/saves/golden_saves.py` generates golden saves,
  and `python3 scripts/saves/golden_saves.py --check` checks their round trips;
  `pwsh scripts/play_golden_saves.ps1` builds and launches all scenarios;
  see the [golden saves guide](../docs/contributing/golden_saves.md).
  `python3 scripts/saves/check_save_schema.py --binary target/debug/plutonian-save` checks the save schema,
  and `python3 scripts/saves/bump_save_version.py` runs the version bump workflow;
  see the [save version guide](../docs/contributing/save_version_bump.md).
- `scripts/trace_summary.py <trace.json>` summarizes a `trace-chrome` capture as a table of span hotspots;
  see the [profiling guide](../docs/contributing/profiling.md#text-summary).
- `python3 scripts/ui/ranged_icons.py`, `python3 scripts/ui/power_icons.py`,
  and `python3 scripts/ui/consumable_icons.py`
  generate HUD icons in `assets/ui/`.
  All require `rsvg-convert` on `PATH`.
