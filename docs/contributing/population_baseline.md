# Actor population baseline

Measured on 2026-12-27 with the workloads in [profiling.md](profiling.md#actor-populations).
Tables come from `scripts/population_bench.py report`.
Work counts repeated exactly between the two counting runs of every workload.
The headless build compiles the work counters in,
but only counting runs record, so the timing runs do not pay for them.
`allied-20v20` is unavailable until allied faction combat exists (#1111).

## Host, build and settings

- cpu: AMD Ryzen 7 5800X3D 8-Core Processor
- memory: 24501820 kB
- os: Linux-7.3.9-1-cachyos-x86_64-with-glibc2.44
- commit: 47e3e268
- build: cargo build --profile profiling --locked --features population --bin plutonian-population
- MESA_VK_WSI_HEADLESS_SWAPCHAIN: 1
- desktop_build: cargo build --profile profiling --locked --features smoke --bin plutonian-rpg
- seed: 1
- fixed_timestep_ms: 15.625
- warmup_ticks: 128
- measure_ticks: 640
- adapter: AMD Radeon RX 9070 (RADV GFX1201)
- backend: Vulkan
- driver: radv Mesa 26.3.3-arch3.1
- resolution: [1280, 800]
- window: 1280x800, default High directional shadows, VSync off

## Findings

### Compared with normal content

| Workload | Headless tick p50 / p99 | Desktop frame p50 / p95 / p99 |
| --- | --- | --- |
| `normal` | 0.40 / 0.49 ms | 2.54 / 3.10 / 3.28 ms |
| `idle-civilians-100` | 0.39 / 0.46 ms | 3.50 / 4.06 / 4.26 ms |
| `pursuers-50` | 1.19 / 1.45 ms | 2.05 / 3.35 / 3.54 ms |
| `mixed-100` | 0.74 / 0.90 ms | 3.00 / 3.94 / 4.23 ms |
| `distant-500` | 1.15 / 1.47 ms | 9.38 / 11.41 / 12.99 ms |
| `dense-pursuers-100` | 2.47 / 2.89 ms | 2.20 / 5.04 / 5.41 ms |

Only `normal` runs in the campaign world,
so the other rows differ from it in scenery as well as population.
Compare them with each other first.

- No workload comes near the 15.6 ms fixed step; the slowest headless p99 is 2.9 ms.
- On the desktop an idle civilian costs about 17 µs a frame
  (2.2 ms p50 with 25, 5.3 ms with 200), and about 1.3 µs a tick headless.
  Most of its cost is therefore outside the fixed step.
- Distant actors are not cheap:
  500 of them, all 40 m or more away, cost more frame time than any other workload.

### Where work grows

| Work | Growth | Consumer |
| --- | --- | --- |
| Pursuit candidates | Square of the pursuers: 69, 515, 2,229 and 8,747 a tick for 10, 25, 50 and 100. | #1168, #1169 |
| Route candidates | Walkers times civilians, as far as they are apart: 45,099 a tick on average and 80,400 at most in `distant-500`. | #1168, #1169 |
| Interaction candidates | Every target every tick, near or not: 517 in `distant-500`. | #1170 |
| Route attempts | Pre-#1171 baseline bursts on one tick: 100 in `distant-500` and 30 in `path-requests-30` (now budgeted by `PathQueue` at `DEFAULT_SEARCHES_PER_TICK = 8`). | #1171 (baseline) |
| Ground and movement probes | Distant walkers probe as much as nearby ones. | #1173 |

Route outcomes were all found: these fields have no unreachable destinations.

### Desktop trace

A `trace-chrome` capture of the profiling build on the same host,
made before the benchmark was rebased onto `22455934`.
Tracing slows the run, and these figures cover the whole run with loading and warm-up,
so compare them only with each other.

| Span | `normal` | `distant-500` | `dense-pursuers-100` |
| --- | --- | --- | --- |
| Frame (`update`), mean per frame | 4.4 ms | 10.1 ms | 4.9 ms |
| `bevy_animation::animate_targets`, mean per frame | 0.30 ms | 4.15 ms | 0.18 ms |
| `FixedMain`, mean per tick | 1.6 ms | 2.3 ms | 3.7 ms |
| `move_ground_enemies`, mean per tick | under 0.05 ms | 0.11 ms | 1.67 ms |
| `walk_routes`, mean per tick | under 0.05 ms | 0.14 ms | under 0.05 ms |

- Animation is the largest distant cost:
  every civilian animates every frame, however far it is from the player.
  Simulation levels (#1173) would have to cover animation to recover it.
- Ground movement is the largest gameplay system in a fight,
  so it is the first suspect for an allocation or CPU trace of pursuers.

## What the actors did

| workload | actors | hits on player | failures |
| --- | --- | --- | --- |
| dense-civilians-100 | idle 100: 0 moved, 0 engaged | 0 | 0 |
| dense-pursuers-100 | pursuer 100: 98 moved, 98 engaged | 10 | 0 |
| distant-125 | idle 75: 0 moved, 0 engaged; waiting 25: 0 moved, 0 engaged; walker 25: 25 moved, 0 engaged | 0 | 0 |
| distant-250 | idle 150: 0 moved, 0 engaged; waiting 50: 0 moved, 0 engaged; walker 50: 50 moved, 0 engaged | 0 | 0 |
| distant-500 | idle 300: 0 moved, 0 engaged; waiting 100: 0 moved, 0 engaged; walker 100: 100 moved, 0 engaged | 0 | 0 |
| idle-civilians-25 | idle 25: 0 moved, 0 engaged | 0 | 0 |
| idle-civilians-50 | idle 50: 0 moved, 0 engaged | 0 | 0 |
| idle-civilians-100 | idle 100: 0 moved, 0 engaged | 0 | 0 |
| idle-civilians-200 | idle 200: 0 moved, 0 engaged | 0 | 0 |
| mixed-25 | idle 10: 0 moved, 0 engaged; pursuer 5: 5 moved, 5 engaged; waiting 5: 0 moved, 0 engaged; walker 5: 5 moved, 0 engaged | 16 | 0 |
| mixed-50 | idle 20: 0 moved, 0 engaged; pursuer 10: 10 moved, 10 engaged; waiting 10: 0 moved, 0 engaged; walker 10: 10 moved, 0 engaged | 12 | 0 |
| mixed-100 | idle 40: 0 moved, 0 engaged; pursuer 20: 20 moved, 20 engaged; waiting 20: 0 moved, 0 engaged; walker 20: 20 moved, 0 engaged | 12 | 0 |
| mixed-200 | idle 80: 0 moved, 0 engaged; pursuer 40: 40 moved, 40 engaged; waiting 40: 0 moved, 0 engaged; walker 40: 40 moved, 0 engaged | 15 | 0 |
| normal | - | 0 | 0 |
| path-requests-30 | walker 30: 30 moved, 0 engaged | 0 | 0 |
| pursuers-10 | pursuer 10: 10 moved, 10 engaged | 17 | 0 |
| pursuers-25 | pursuer 25: 25 moved, 25 engaged | 12 | 0 |
| pursuers-50 | pursuer 50: 50 moved, 50 engaged | 25 | 0 |

## Work per fixed tick (mean / max, pre-#1171 baseline)

Route-attempt max values below reflect the unbudgeted pre-#1171 baseline; after #1171, runtime follower searches are capped per fixed tick by `PathQueue::budget()`.

| workload | pursuit candidates | route candidates | interaction candidates | ground probes | line probes | movement probes | route attempts | routes found | routes off mesh | routes unconnected |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| dense-civilians-100 | 0.0 / 0 | 0.0 / 0 | 117.0 / 117 | 1.0 / 1 | 2.8 / 4 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 |
| dense-pursuers-100 | 8747.2 / 9200 | 0.0 / 0 | 117.0 / 117 | 529.4 / 576 | 384.1 / 430 | 391.4 / 431 | 0.6 / 13 | 0.6 / 13 | 0.0 / 0 | 0.0 / 0 |
| distant-125 | 0.0 / 0 | 2860.8 / 5100 | 142.0 / 142 | 40.8 / 76 | 1.2 / 2 | 59.4 / 75 | 0.2 / 25 | 0.2 / 25 | 0.0 / 0 | 0.0 / 0 |
| distant-250 | 0.0 / 0 | 11330.9 / 20200 | 267.0 / 267 | 80.6 / 151 | 1.2 / 2 | 118.8 / 150 | 0.4 / 50 | 0.4 / 50 | 0.0 / 0 | 0.0 / 0 |
| distant-500 | 0.0 / 0 | 45099.4 / 80400 | 517.0 / 517 | 160.2 / 301 | 1.2 / 2 | 237.7 / 300 | 0.8 / 100 | 0.8 / 100 | 0.0 / 0 | 0.0 / 0 |
| idle-civilians-25 | 0.0 / 0 | 0.0 / 0 | 42.0 / 42 | 1.0 / 1 | 1.2 / 2 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 |
| idle-civilians-50 | 0.0 / 0 | 0.0 / 0 | 67.0 / 67 | 1.0 / 1 | 1.2 / 2 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 |
| idle-civilians-100 | 0.0 / 0 | 0.0 / 0 | 117.0 / 117 | 1.0 / 1 | 1.2 / 2 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 |
| idle-civilians-200 | 0.0 / 0 | 0.0 / 0 | 217.0 / 217 | 1.0 / 1 | 1.2 / 2 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 |
| mixed-25 | 28.4 / 40 | 95.4 / 170 | 42.0 / 42 | 26.6 / 39 | 15.6 / 23 | 23.6 / 34 | 0.0 / 5 | 0.0 / 5 | 0.0 / 0 | 0.0 / 0 |
| mixed-50 | 140.9 / 180 | 359.0 / 640 | 67.0 / 67 | 60.8 / 80 | 37.3 / 47 | 54.0 / 71 | 0.1 / 10 | 0.1 / 10 | 0.0 / 0 | 0.0 / 0 |
| mixed-100 | 625.5 / 760 | 1391.1 / 2480 | 117.0 / 117 | 128.7 / 167 | 79.9 / 93 | 116.3 / 146 | 0.2 / 20 | 0.2 / 20 | 0.0 / 0 | 0.0 / 0 |
| mixed-200 | 2809.0 / 3120 | 5474.8 / 9760 | 217.0 / 217 | 280.6 / 351 | 176.2 / 192 | 250.5 / 306 | 0.3 / 40 | 0.3 / 40 | 0.0 / 0 | 0.0 / 0 |
| normal | 0.0 / 0 | 0.0 / 0 | 89.0 / 89 | 1.0 / 1 | 1.9 / 3 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 |
| path-requests-30 | 0.0 / 0 | 990.6 / 1920 | 47.0 / 47 | 55.1 / 91 | 1.2 / 2 | 81.0 / 90 | 0.1 / 30 | 0.1 / 30 | 0.0 / 0 | 0.0 / 0 |
| pursuers-10 | 68.8 / 100 | 0.0 / 0 | 27.0 / 27 | 43.4 / 56 | 36.4 / 44 | 29.5 / 42 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 | 0.0 / 0 |
| pursuers-25 | 515.0 / 600 | 0.0 / 0 | 42.0 / 42 | 127.9 / 152 | 104.6 / 118 | 88.6 / 112 | 0.0 / 3 | 0.0 / 3 | 0.0 / 0 | 0.0 / 0 |
| pursuers-50 | 2229.2 / 2400 | 0.0 / 0 | 67.0 / 67 | 273.9 / 301 | 218.8 / 238 | 196.8 / 236 | 0.1 / 10 | 0.1 / 10 | 0.0 / 0 | 0.0 / 0 |

## Headless fixed tick times

| workload | p50 ms | p95 ms | p99 ms | max ms |
| --- | --- | --- | --- | --- |
| dense-civilians-100 | 0.40 | 0.44 | 0.46 | 0.5 |
| dense-pursuers-100 | 2.47 | 2.79 | 2.89 | 3.1 |
| distant-125 | 0.49 | 0.55 | 0.60 | 0.8 |
| distant-250 | 0.73 | 0.85 | 0.90 | 1.1 |
| distant-500 | 1.15 | 1.35 | 1.47 | 2.0 |
| idle-civilians-25 | 0.29 | 0.32 | 0.35 | 0.8 |
| idle-civilians-50 | 0.34 | 0.37 | 0.38 | 0.5 |
| idle-civilians-100 | 0.39 | 0.44 | 0.46 | 0.5 |
| idle-civilians-200 | 0.52 | 0.61 | 0.65 | 1.1 |
| mixed-25 | 0.40 | 0.45 | 0.48 | 0.5 |
| mixed-50 | 0.53 | 0.59 | 0.65 | 1.2 |
| mixed-100 | 0.74 | 0.83 | 0.90 | 1.2 |
| mixed-200 | 1.35 | 1.49 | 1.60 | 2.4 |
| normal | 0.40 | 0.46 | 0.49 | 0.6 |
| path-requests-30 | 0.37 | 0.42 | 0.48 | 1.4 |
| pursuers-10 | 0.42 | 0.48 | 0.51 | 0.6 |
| pursuers-25 | 0.68 | 0.77 | 0.82 | 0.9 |
| pursuers-50 | 1.19 | 1.37 | 1.45 | 1.5 |

## Desktop frame times

| workload | p50 ms | p95 ms | p99 ms | max ms |
| --- | --- | --- | --- | --- |
| dense-civilians-100 | 3.56 | 4.16 | 4.48 | 10.6 |
| dense-pursuers-100 | 2.20 | 5.04 | 5.41 | 8.8 |
| distant-125 | 3.56 | 4.29 | 4.52 | 5.0 |
| distant-250 | 5.41 | 6.41 | 6.95 | 9.9 |
| distant-500 | 9.38 | 11.41 | 12.99 | 15.8 |
| idle-civilians-25 | 2.23 | 2.68 | 2.84 | 4.1 |
| idle-civilians-50 | 2.68 | 3.19 | 3.41 | 4.0 |
| idle-civilians-100 | 3.50 | 4.06 | 4.26 | 4.5 |
| idle-civilians-200 | 5.28 | 6.23 | 6.48 | 9.8 |
| mixed-25 | 2.17 | 2.75 | 2.91 | 4.3 |
| mixed-50 | 2.43 | 3.14 | 3.34 | 6.6 |
| mixed-100 | 3.00 | 3.94 | 4.23 | 5.6 |
| mixed-200 | 4.19 | 5.69 | 5.97 | 6.8 |
| normal | 2.54 | 3.10 | 3.28 | 4.3 |
| path-requests-30 | 2.36 | 2.95 | 3.25 | 4.1 |
| pursuers-10 | 1.98 | 2.53 | 2.66 | 3.7 |
| pursuers-25 | 1.98 | 2.79 | 2.95 | 3.3 |
| pursuers-50 | 2.05 | 3.35 | 3.54 | 3.9 |

## Desktop fixed tick times

| workload | p50 ms | p95 ms | p99 ms | max ms |
| --- | --- | --- | --- | --- |
| dense-civilians-100 | 0.55 | 0.64 | 0.77 | 0.9 |
| dense-pursuers-100 | 2.76 | 3.17 | 3.49 | 4.3 |
| distant-125 | 0.67 | 0.81 | 0.88 | 1.1 |
| distant-250 | 0.92 | 1.09 | 1.21 | 1.4 |
| distant-500 | 1.38 | 1.77 | 2.24 | 2.6 |
| idle-civilians-25 | 0.42 | 0.53 | 0.64 | 2.0 |
| idle-civilians-50 | 0.50 | 0.61 | 0.70 | 0.8 |
| idle-civilians-100 | 0.53 | 0.60 | 0.66 | 0.8 |
| idle-civilians-200 | 0.60 | 0.73 | 0.85 | 1.5 |
| mixed-25 | 0.54 | 0.71 | 0.80 | 0.9 |
| mixed-50 | 0.69 | 0.87 | 0.96 | 1.2 |
| mixed-100 | 0.92 | 1.14 | 1.31 | 1.6 |
| mixed-200 | 1.59 | 1.83 | 1.89 | 2.0 |
| normal | 0.57 | 0.66 | 0.72 | 0.9 |
| path-requests-30 | 0.54 | 0.72 | 0.82 | 1.5 |
| pursuers-10 | 0.56 | 0.72 | 0.78 | 0.8 |
| pursuers-25 | 0.82 | 1.02 | 1.15 | 1.2 |
| pursuers-50 | 1.36 | 1.58 | 1.67 | 1.8 |
