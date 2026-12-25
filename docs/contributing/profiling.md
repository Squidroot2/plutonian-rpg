# Profiling

Bevy emits a tracing span for every schedule and system.
Use the opt-in profiling features (`trace`, `trace-memory`, `trace-chrome`) and `[profile.profiling]` in `Cargo.toml` to find CPU or GPU bottlenecks that the FPS overlay cannot attribute to a single system.
For overlay metrics (entity counts, CPU, GPU pass timings, memory) and smoke `SMOKE GPU PASS` logs, build with `--features diagnostics`.

## Tracy

```sh
cargo run --locked --profile profiling --features trace
```

Connect the Tracy GUI to `127.0.0.1:8086`, using a GUI version compatible with the `tracy-client-sys` version pinned in `Cargo.lock`.
Leave `trace-memory` off for ordinary captures because allocation tracking adds significant overhead.

## Chrome trace

Build first so compilation is not part of the timed run:

```sh
cargo build --locked --profile profiling --features trace-chrome
BEVY_ASSET_ROOT=. TRACE_CHROME=/tmp/plutonian-trace.json target/profiling/plutonian-rpg
```

Quit normally (do not use `timeout` or signals) so Bevy finishes writing the JSON,
then open it in [Perfetto](https://ui.perfetto.dev) or summarize it as text.

For an unattended capture, run `--smoke-world` with `smoke,trace-chrome`:

```sh
cargo build --locked --profile profiling --features smoke,trace-chrome
BEVY_ASSET_ROOT=. TRACE_CHROME=/tmp/plutonian-trace.json target/profiling/plutonian-rpg --smoke-world --windowed --no-screenshots
```

Because smoke uses a fixed simulation step, treat it as hotspot triage rather than a player-facing baseline.

### Text summary

```sh
scripts/trace_summary.py /tmp/plutonian-trace.json --skip-frames 60 --frames --top 30 --sort total
```

Run `scripts/trace_summary.py --help` for all options (`--skip-frames`, `--frames`, `--filter`, `--sort`, `--top`).
Totals are inclusive hotspot clues: nested and parallel spans overlap, so they do not sum to elapsed frame time.

## Frame-time baseline

Measure with tracing disabled because spans add overhead of their own.

1. Use a release build (`cargo run --locked --release`) with no `trace*` features.
   For uncapped manual runs, disable VSync in **Settings** (`vsync` in `config.toml`).
   On Wayland compositors that still pace frames to display refresh, set `MESA_VK_WSI_HEADLESS_SWAPCHAIN=1` to isolate engine and GPU frame times.
2. Hold the save, camera route, resolution, and VSync setting constant on the same machine, warm up, and walk the same route in real time.
3. For an unattended real-time walk and transfer benchmark across Nivalis, the northern trail, and the Worm Nest (VSync off intrinsically):

   ```sh
   cargo build --release --locked --features smoke --bin plutonian-rpg
   BEVY_ASSET_ROOT=. target/release/plutonian-rpg --smoke-bench
   ```

   Set `PLUTONIAN_DIRECTIONAL_SHADOWS` to `off`, `low`, or `high` (default `high`) to select the shadow preset for a benchmark or `plutonian-shots` run;
   the benchmark asserts the preset is active on the surface key light.
4. Record wall-clock frame times (FPS overlay, external recorder, or `BENCH PHASE` / `SMOKE FRAME STATS` / `SMOKE GPU PASS` logs) and report median, p95, and p99 across repeat runs.
   Compare `surface_cove`, `worm_nest_interior`, and `BENCH TRANSFER` (time to first playable frame) separately.

Diagnose spikes with `trace` or `trace-chrome`, then re-measure the untraced baseline after changes.
