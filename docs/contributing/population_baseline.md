# Actor population baseline

Measured on 2026-12-27 with the workloads in [profiling.md](profiling.md#actor-populations).
Tables come from `scripts/population_bench.py report`.
The runs were measured before the benchmark was rebased onto `22455934`;
a headless rerun after the rebase did identical work in every workload.
Work counts repeated exactly between the two counting runs of every workload.
`allied-20v20` is unavailable until allied faction combat exists (#1111).

## Host, build and settings

- cpu: AMD Ryzen 7 5800X3D 8-Core Processor
- memory: 24501820 kB
- os: Linux-7.3.9-1-cachyos-x86_64-with-glibc2.44
- commit: a3d3f722 plus the benchmark
- build: cargo build --profile profiling --locked
- MESA_VK_WSI_HEADLESS_SWAPCHAIN: 1
- seed: 1
- fixed_timestep_ms: 15.625
- warmup_ticks: 128
- measure_ticks: 640
- adapter: AMD Radeon RX 9070 (RADV GFX1201)
- backend: Vulkan
- driver: radv Mesa 26.3.3-arch3.1
- resolution: [1280, 800]

- headless build features: `population`, which compiles the work counters in
- desktop build features: `smoke`, which does not
- window: 1280x800, default High directional shadows, VSync off

## Findings

### Compared with normal content

| Workload | Headless tick p50 / p99 | Desktop frame p50 / p95 / p99 |
| --- | --- | --- |
| `normal` | 0.42 / 0.54 ms | 2.66 / 3.29 / 3.66 ms |
| `idle-civilians-100` | 0.41 / 0.49 ms | 3.58 / 4.16 / 4.37 ms |
| `pursuers-50` | 1.22 / 1.48 ms | 2.09 / 3.43 / 3.63 ms |
| `mixed-100` | 0.76 / 0.94 ms | 3.07 / 4.01 / 4.28 ms |
| `distant-500` | 1.14 / 1.54 ms | 9.27 / 10.61 / 11.20 ms |
| `dense-pursuers-100` | 2.53 / 3.05 ms | 2.22 / 5.06 / 5.32 ms |

Only `normal` runs in the campaign world,
so the other rows differ from it in scenery as well as population.
Compare them with each other first.

- No workload comes near the 15.6 ms fixed step; the slowest headless p99 is 3.1 ms.
- On the desktop an idle civilian costs about 17 µs a frame
  (2.3 ms p50 with 25, 5.5 ms with 200), and about 1.5 µs a tick headless.
  Most of its cost is therefore outside the fixed step.
- Distant actors are not cheap:
  500 of them, all 40 m or more away, cost more frame time than any other workload.

### Where work grows

| Work | Growth | Consumer |
| --- | --- | --- |
| Pursuit candidates | Square of the pursuers: 69, 515, 2,229 and 8,747 a tick for 10, 25, 50 and 100. | #1168, #1169 |
| Route candidates | Walkers times civilians, as far as they are apart: 45,099 a tick on average and 80,400 at most in `distant-500`. | #1168, #1169 |
| Interaction candidates | Every target every tick, near or not: 517 in `distant-500`. | #1170 |
| Route attempts | Bursts on one tick: 100 in `distant-500` and 30 in `path-requests-30`. | #1171 |
| Ground and movement probes | Distant walkers probe as much as nearby ones. | #1173 |

Route outcomes were all found: these fields have no unreachable destinations.

### Desktop trace

A `trace-chrome` capture of the profiling build, on the same commit and host.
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

## Work per fixed tick (mean / max)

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
| dense-civilians-100 | 0.41 | 0.47 | 0.50 | 0.5 |
| dense-pursuers-100 | 2.53 | 2.89 | 3.05 | 3.2 |
| distant-125 | 0.50 | 0.57 | 0.62 | 0.8 |
| distant-250 | 0.75 | 0.86 | 0.93 | 1.1 |
| distant-500 | 1.14 | 1.37 | 1.54 | 2.6 |
| idle-civilians-25 | 0.30 | 0.34 | 0.37 | 1.4 |
| idle-civilians-50 | 0.35 | 0.40 | 0.46 | 1.0 |
| idle-civilians-100 | 0.41 | 0.46 | 0.49 | 0.6 |
| idle-civilians-200 | 0.56 | 0.65 | 0.69 | 2.1 |
| mixed-25 | 0.39 | 0.44 | 0.49 | 0.5 |
| mixed-50 | 0.53 | 0.60 | 0.66 | 2.2 |
| mixed-100 | 0.76 | 0.85 | 0.94 | 1.0 |
| mixed-200 | 1.37 | 1.52 | 1.65 | 1.7 |
| normal | 0.42 | 0.49 | 0.54 | 0.6 |
| path-requests-30 | 0.39 | 0.45 | 0.51 | 1.5 |
| pursuers-10 | 0.43 | 0.50 | 0.54 | 0.6 |
| pursuers-25 | 0.69 | 0.82 | 0.92 | 1.3 |
| pursuers-50 | 1.22 | 1.42 | 1.48 | 1.5 |

## Desktop frame times

| workload | p50 ms | p95 ms | p99 ms | max ms |
| --- | --- | --- | --- | --- |
| dense-civilians-100 | 3.62 | 4.20 | 4.43 | 5.2 |
| dense-pursuers-100 | 2.22 | 5.06 | 5.32 | 5.9 |
| distant-125 | 3.64 | 4.38 | 4.66 | 6.0 |
| distant-250 | 5.47 | 6.46 | 6.84 | 7.2 |
| distant-500 | 9.27 | 10.61 | 11.20 | 11.7 |
| idle-civilians-25 | 2.31 | 2.79 | 3.06 | 4.7 |
| idle-civilians-50 | 2.70 | 3.23 | 3.46 | 8.8 |
| idle-civilians-100 | 3.58 | 4.16 | 4.37 | 4.9 |
| idle-civilians-200 | 5.45 | 6.37 | 6.58 | 7.0 |
| mixed-25 | 2.22 | 2.80 | 2.98 | 3.9 |
| mixed-50 | 2.48 | 3.20 | 3.36 | 4.2 |
| mixed-100 | 3.07 | 4.01 | 4.28 | 6.8 |
| mixed-200 | 4.28 | 5.83 | 6.11 | 7.0 |
| normal | 2.66 | 3.29 | 3.66 | 20.5 |
| path-requests-30 | 2.37 | 2.93 | 3.10 | 4.2 |
| pursuers-10 | 2.03 | 2.61 | 2.78 | 3.6 |
| pursuers-25 | 2.05 | 2.88 | 3.04 | 4.0 |
| pursuers-50 | 2.09 | 3.43 | 3.63 | 5.2 |

## Desktop fixed tick times

| workload | p50 ms | p95 ms | p99 ms | max ms |
| --- | --- | --- | --- | --- |
| dense-civilians-100 | 0.54 | 0.65 | 0.70 | 0.8 |
| dense-pursuers-100 | 2.77 | 3.14 | 3.25 | 3.4 |
| distant-125 | 0.67 | 0.82 | 0.95 | 1.7 |
| distant-250 | 0.92 | 1.07 | 1.18 | 1.3 |
| distant-500 | 1.37 | 1.68 | 1.90 | 2.1 |
| idle-civilians-25 | 0.43 | 0.56 | 0.71 | 1.0 |
| idle-civilians-50 | 0.49 | 0.63 | 0.76 | 1.0 |
| idle-civilians-100 | 0.54 | 0.62 | 0.66 | 0.7 |
| idle-civilians-200 | 0.62 | 0.75 | 0.86 | 1.0 |
| mixed-25 | 0.55 | 0.71 | 0.86 | 1.7 |
| mixed-50 | 0.70 | 0.87 | 0.95 | 1.0 |
| mixed-100 | 0.94 | 1.16 | 1.31 | 1.5 |
| mixed-200 | 1.61 | 1.85 | 2.00 | 2.2 |
| normal | 0.59 | 0.71 | 0.91 | 1.7 |
| path-requests-30 | 0.52 | 0.70 | 0.83 | 1.8 |
| pursuers-10 | 0.58 | 0.76 | 0.84 | 1.0 |
| pursuers-25 | 0.84 | 1.01 | 1.11 | 1.5 |
| pursuers-50 | 1.38 | 1.62 | 1.74 | 2.2 |
