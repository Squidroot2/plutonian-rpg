# Profiling

Bevy emits a tracing span for every schedule and system.
Profiling builds record those spans to find frame spikes and CPU or GPU bottlenecks
that the FPS overlay cannot attribute to a single system.
For the overlay's entity-count, CPU, GPU, and memory metrics, build with the `diagnostics` feature
(see [verification](verification.md)).
When `diagnostics` is enabled, `RenderDiagnosticsPlugin` also records per-pass GPU timings
for the overlay and for smoke exit logs (`SMOKE FRAME STATS` and `SMOKE GPU PASS`).

None of the profiling features is on by default,
so the release profile is unchanged.
Dependency debug information is off in the default dev build,
while workspace crates keep theirs.

## Cargo features and profile

| Feature | Enables | Use for |
| --- | --- | --- |
| `trace` | `bevy/trace_tracy` | Interactive profiling with Tracy |
| `trace-memory` | `trace` + `bevy/trace_tracy_memory` | Targeted allocation investigations |
| `trace-chrome` | `bevy/trace_chrome` | File-based capture and text triage |

`[profile.profiling]` inherits `release` and adds `debug = true`.
It keeps release optimizations and full debug information for workspace crates.
External dependencies use `debug = "limited"` to keep call stacks readable with smaller debug files.
Bevy's own `debug` Cargo feature is a different thing from Cargo profile debug info;
Tracy works in `--release`, and the profiling profile only adds the symbols.

## Tracy

```sh
cargo run --locked --profile profiling --features trace
```

Connect the Tracy GUI to `127.0.0.1:8086`.
The GUI must be compatible with the Tracy client library in `Cargo.lock`:
`tracy-client-sys` 0.31.0 bundles Tracy 0.15.0,
so use a 0.15.x profiler.
Check the bundled version again after a Bevy upgrade.

Capture a representative gameplay interval and inspect the Bevy system zones.
On supported devices and backends, Bevy also reports GPU pass timings.
Leave `trace-memory` off for ordinary captures, because allocation tracking adds measurement overhead.

## Chrome trace

Build first, so compilation is not part of the timed run:

```sh
cargo build --locked --profile profiling --features trace-chrome
BEVY_ASSET_ROOT=. TRACE_CHROME=/tmp/plutonian-trace.json target/profiling/plutonian-rpg
```

Run from the repository root so `BEVY_ASSET_ROOT=.` selects this checkout explicitly.
Without that override, the binary looks beside itself first,
then in a checkout above its build directory.
Quit the game normally so Bevy's trace writer can finish the JSON.
Do not end the capture with `timeout` or a signal.
Open the file in [Perfetto](https://ui.perfetto.dev) or summarize it as text.

For an unattended capture, the smoke world scenario exits on its own:

```sh
cargo build --locked --profile profiling --features smoke,trace-chrome
BEVY_ASSET_ROOT=. TRACE_CHROME=/tmp/plutonian-trace.json target/profiling/plutonian-rpg --smoke-world --windowed --no-screenshots
```

The collector needs no profiler GUI,
but representative results still need a desktop display and GPU.
Smoke uses a fixed simulation step, which changes the workload,
so it is a hotspot-triage tool and not a player-facing baseline.

### Text summary

```sh
scripts/trace_summary.py /tmp/plutonian-trace.json --skip-frames 60 --frames --top 30 --sort total
```

The script matches Bevy's `B`/`E` span pairs by process and thread with nesting,
and groups named spans by call count and total, mean, and maximum duration.
`--skip-frames N` ignores the first `N` `update` frames so startup and loading spikes do not skew steady-state totals,
`--frames` prints frame-time percentiles plus per-frame schedule and render averages,
and `--filter TEXT` limits output to span names containing that text.
`--sort` accepts `total`, `mean`, `max`, or `count`.
Totals are inclusive hotspot clues:
nested or parallel spans overlap,
so the totals do not add up to elapsed frame time.

## Frame-time baseline

Measure with tracing disabled, since spans add overhead of their own.

1. Use a release build (`cargo run --locked --release`) with no `trace*` features.
   For uncapped frame times in manual runs, turn VSync off in **Settings**;
   the choice persists as `vsync` in `config.toml` and applies immediately.
   The walk benchmark below runs with VSync off intrinsically, whatever that setting says.
   On Wayland compositors that still pace presented frames to display refresh,
   run with `MESA_VK_WSI_HEADLESS_SWAPCHAIN=1` to isolate engine and GPU frame times.
2. Hold the save, camera route, resolution, and VSync setting constant on the same machine.
3. Warm up first, then walk the same route from the Nivalis tent into the courtyard in real time.
4. For an unattended real-time walk across Nivalis,
   the northern trail,
   and the Worm Nest (unlike fixed-step `--smoke-world`),
   run the walk and transfer benchmark.
   It runs with VSync off intrinsically,
   so its uncapped numbers do not describe the player-facing frame pacing:

   ```sh
   cargo build --release --locked --features smoke --bin plutonian-rpg
   BEVY_ASSET_ROOT=. target/release/plutonian-rpg --smoke-bench
   ```

   Smoke isolation discards the saved directional shadow quality,
   so set `PLUTONIAN_DIRECTIONAL_SHADOWS` to `off`, `low`, or `high`
   to select the preset for one benchmark run (unset keeps `high`).
   The benchmark logs the selected preset
   and asserts it is active on the surface key light,
   so a run never silently measures the wrong quality.
   The `plutonian-shots` captures honor the same variable,
   so per-quality screenshots can be taken of the same isolated view.

5. Record wall-clock frame times, for example with the FPS overlay, an external frame-time recorder,
   or the `BENCH PHASE` / `SMOKE FRAME STATS` / `SMOKE GPU PASS` summary from a `smoke` or `smoke,diagnostics` run.
6. Report median, p95, and p99 frame times over a few repeat runs.
   Compare the `surface_cove` and `worm_nest_interior` samples separately.
   Report `BENCH TRANSFER` wall-clock time to first playable frame separately from steady-state times.

To diagnose a spike, repeat the route with the `trace` or `trace-chrome` build
and look for the systems active in the slow frames.
Compare the traced and untraced frame times to see how much the tracing itself costs.
After a change, re-measure the untraced baseline to learn whether frame pacing improved.
