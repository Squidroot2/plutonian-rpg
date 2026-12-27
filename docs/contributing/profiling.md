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

## World loading, memory and residency

`--smoke-residency` drives the real game through loading, outdoor travel and Area transfers,
and records what each costs.
It needs a desktop with a GPU.
Published results are in [residency_baseline.md](residency_baseline.md).

```sh
python3 scripts/residency_bench.py run --out target/residency
python3 scripts/residency_bench.py report target/residency > target/residency-report.md
```

`run` builds the release game, needs an empty output directory and takes about 40 minutes.
Leave the machine otherwise idle.
`--copies`, `--repeats`, `--full-repeats`, `--rounds` and `--soak-rounds` shorten or extend it.

### Workloads

| Workload | Contents |
| --- | --- |
| `startup` | A new game, then a reload from the `after-inn-cellar` checkpoint. |
| `full` | `startup`, a sprint-speed Surface tour with reversals, then 4 round trips through each of the 4 interiors. |
| `trips` | `full` without the tour. The long "soak" run uses it with 16 rounds. |

`--copies N` adds `N` copies of the Surface terrain (scenes, colliders and navigation) east of the real one.
Copies share assets and add no actors, pickups or lights,
so they show what grows with distant geometry, not with distinct art or population.
The tour sets the player's position along a fixed route and ignores collision,
so it measures streaming-relevant movement, not character physics.
The player cannot die.

A **cold** start gets an empty navigation cache, an empty Mesa shader cache
and asks the kernel to drop the game files from the page cache (Linux, best effort).
A **warm** start reuses the caches of the cold start before it.
The first full run of a workload generates interior navigation meshes; later ones load them from disk.

The runner sets `MESA_VK_WSI_HEADLESS_SWAPCHAIN=1` so compositor frame pacing cannot skew frame times,
which also leaves the window blank.
Set it to `0` to watch a run.

### What is measured

| Data | Source |
| --- | --- |
| Time to play | Wall clock from launch to the first playable frame, and from each load or transfer request. |
| Frame times and stalls | Every frame, labelled by phase. |
| Resident and peak memory, swap | `/proc/self/status` (Linux only). |
| GPU memory | DRM fdinfo `vram` and `gtt` for this process (Linux drivers that publish it). |
| Live assets, entities, colliders | Counts in the running app. |
| Cached navigation | Areas, meshes, vertices and polygons in memory, and bytes on disk. |
| Grid replay | **Estimate**: the recorded positions replayed offline against cell grids. |

The replay counts the triangles and colliders that would be resident under a policy,
with each item held by every cell it overlaps, or only by the cell containing its centre.
Loading is instantaneous in the replay,
so its lead time is the budget a real load would have.
It does not estimate bytes or frame time.

The runner passes settings through `PLUTONIAN_RESIDENCY_*` variables,
documented in `src/smoke/residency/residency.rs`.

### Desktop trace

A trace grows by about 300 MB per second, so write it to a real disk, never a RAM-backed `/tmp`,
and shorten the pauses between steps:

```sh
cargo build --locked --profile profiling --features smoke,trace-chrome
mkdir -p target/residency-trace
MESA_VK_WSI_PRESENT_MODE=fifo BEVY_ASSET_ROOT=. TRACE_CHROME=target/residency-trace/trace.json \
  PLUTONIAN_RESIDENCY_OUT=target/residency-trace/out PLUTONIAN_RESIDENCY_SCENARIO=trips \
  PLUTONIAN_RESIDENCY_ROUNDS=1 PLUTONIAN_RESIDENCY_SETTLE_MS=200 \
  PLUTONIAN_RESIDENCY_SAVE=golden-saves/after-inn-cellar/after-inn-cellar.json \
  target/profiling/plutonian-rpg --smoke-residency --windowed
scripts/trace_summary.py target/residency-trace/trace.json --stream --sort max
```
