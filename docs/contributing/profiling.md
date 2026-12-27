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

### South Basin scenery pilot

Set `PLUTONIAN_STREAM_SCENERY=1` to enable Cell residency for the Guide mushroom's decorative gills and roots.
Leave it unset to keep those details resident for the whole Surface visit.
Run the same workload under each policy with separate output directories:

```sh
python3 scripts/residency_bench.py run --out target/residency-whole --copies 0 3 --repeats 1 --full-repeats 1 --rounds 1 --soak-rounds 0
PLUTONIAN_STREAM_SCENERY=1 python3 scripts/residency_bench.py run --out target/residency-stream --copies 0 3 --repeats 1 --full-repeats 1 --rounds 1 --soak-rounds 0
```

Compare frame times and live mesh counts during the distant portion of the tour as well as at the settled samples.
The pilot retains the terrain and its collision and navigation meshes in both policies.
The enlarged fixture copies that retained terrain, so it exercises the pilot under load.
It does not multiply the amount of streamable detail.
See the [pilot comparison](residency_baseline.md#south-basin-scenery-pilot-comparison) for the measured results.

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

## Actor populations

`scripts/population_bench.py` runs seeded populations of civilians and enemies
through the game's production schedules and gameplay systems,
counts the work they cause and times it.
Published results are in [population_baseline.md](population_baseline.md).

```sh
python3 scripts/population_bench.py run --out target/population
python3 scripts/population_bench.py report target/population > target/population-report.md
```

`run` builds with the `profiling` profile and needs an empty output directory.
Leave the machine otherwise idle.
`--workloads` picks some workloads, `--seed` moves the actors,
`--repeats` sets the number of counting runs,
and `--no-desktop` skips the windowed runs, so that nothing needs a GPU.
It fails if an actor did not act as its workload intends
or if two counting runs of one workload did different work.
It never fails on a slow time.

`cargo test --locked` runs a small mixed population and the route workload headless,
and checks their behavior and that a rerun repeats the counts.

### One workload

```sh
cargo run --locked --profile profiling --features population --bin plutonian-population -- --list
cargo run --locked --profile profiling --features population --bin plutonian-population -- \
  mixed-100 --out target/mixed-100
```

Add `--timing` to run the game's multi-threaded schedules and count nothing.
To watch or time one on the desktop:

```sh
cargo build --locked --profile profiling --features smoke --bin plutonian-rpg
BEVY_ASSET_ROOT=. PLUTONIAN_POPULATION_WORKLOAD=mixed-100 PLUTONIAN_POPULATION_OUT=target/mixed-100-desktop \
  target/profiling/plutonian-rpg --smoke-population --windowed
```

`PLUTONIAN_POPULATION_SEED` (default 1) and `PLUTONIAN_DIRECTIONAL_SHADOWS` apply to it.
Set `MESA_VK_WSI_HEADLESS_SWAPCHAIN=1`, as the script does, to keep compositor pacing out of the frame times.

### How a run goes

The run waits for the world to load, adds the actors, lets them settle for 128 fixed ticks
and then measures 640 ticks, which is 10 s at 64 Hz.
The player strolls round a 2 m circle, walking for 2 s and standing for 2 s, and cannot die.
All but `normal` stand on a flat field in the smoke arena.
Each output directory holds `run.json` (build, map, seed, timestep, windows and behavior),
`actors.csv` (placement), `frames.csv` and `ticks.csv` (fixed tick times).
A frame is one tick headless, and whatever real time brings on the desktop.

### Workloads

Sizes and spacing are in `src/population/workload.rs`.
Actors grow outward at a fixed spacing, so a larger population has the same local density.

| Workload | Contents |
| --- | --- |
| `normal` | The shipped campaign with nothing added. |
| `idle-civilians-{25,50,100,200}` | Civilians standing one per 16 m², from 12 m out. |
| `pursuers-{10,25,50}` | Roaches 1.5 m apart, from 2.8 m out, chasing the player. |
| `path-requests-30` | 30 civilians in parallel lanes, each pathing round a wall, released on one tick. |
| `mixed-{25,50,100,200}` | Two fifths idle civilians, and a fifth each of walking civilians, pursuers and roaches too far to notice. |
| `distant-{125,250,500}` | From 40 m out: three fifths idle civilians, a fifth walkers and a fifth roaches. |
| `dense-pursuers-100` | 100 roaches 1.3 m apart. |
| `dense-civilians-100` | 100 civilians 1.3 m apart round the player. |
| `allied-20v20` | Unavailable until allied faction combat exists (#1111). |

### Counts

Counting needs a single-threaded app, so it has its own run.
Counts cover the work these workloads exercise, not every query in the game:
player, camera and the other enemy species probe without being counted.

| Column | Counts |
| --- | --- |
| `pursuit_candidates` | Bodies a pursuer looked at to decide whether to pass one. |
| `route_candidates` | Blockers a civilian route looked at. |
| `interaction_candidates` | Targets examined for the player's interaction prompt. |
| `ground_probes` | Downward rays looking for walkable ground. |
| `line_probes` | Rays testing sight, a clear corridor or an unobstructed target. |
| `movement_probes` | Collider sweeps and overlap tests that move a ground actor. |
| `route_attempts` | Navigation path queries. |
| `routes_found`, `routes_off_mesh`, `routes_unconnected` | Their outcomes. |

To report more, such as queue depth or actors per simulation level,
add a `Counter` in `crates/plutonian-game/src/workload.rs` and call `count` where it happens.
It reaches the CSV files and the report without other changes,
and costs nothing without the `workload-counters` feature.

### Allocation trace

Trace one workload's allocations when a count or a time points at a hot loop.
Tracy slows the run, so do not compare its times with the tables.
Use the `tracy-capture` and Tracy GUI versions that match `tracy-client-sys` in `Cargo.lock`:

```sh
cargo build --locked --profile profiling --features smoke,trace-memory --bin plutonian-rpg
tracy-capture -o target/population-memory.tracy &
BEVY_ASSET_ROOT=. PLUTONIAN_POPULATION_WORKLOAD=dense-pursuers-100 \
  PLUTONIAN_POPULATION_OUT=target/population-memory \
  target/profiling/plutonian-rpg --smoke-population --windowed
```

Let the game exit by itself:
it goes on sending the trace for several minutes after the run has written its results
(about 5 minutes for a 750 MB `dense-pursuers-100` capture).
Frames are so slow under tracing that each runs many fixed ticks.
Open the capture in the Tracy GUI and use its **Memory** window.

### Desktop trace

```sh
cargo build --locked --profile profiling --features smoke,trace-chrome --bin plutonian-rpg
BEVY_ASSET_ROOT=. TRACE_CHROME=target/population-trace.json PLUTONIAN_POPULATION_WORKLOAD=mixed-100 \
  PLUTONIAN_POPULATION_OUT=target/population-trace \
  target/profiling/plutonian-rpg --smoke-population --windowed
scripts/trace_summary.py target/population-trace.json --stream --sort total --top 30
```
