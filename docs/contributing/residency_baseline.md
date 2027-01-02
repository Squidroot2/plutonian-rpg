# World residency baseline

Measured on 2026-12-26 with the workloads in [profiling.md](profiling.md#world-loading-memory-and-residency).
"Current" is the shipped Nivalis Basin and "3 copies" adds three copies of its terrain.
Tables come from `scripts/residency_bench.py report`;
everything is observed except the grid replay, which is an **estimate**.

## Host, build and settings

- cpu: AMD Ryzen 7 5800X3D 8-Core Processor
- memory: 24501820 kB
- os: Linux-7.3.9-1-cachyos-x86_64-with-glibc2.44
- commit: 7b1e31f7
- build: cargo build --release --locked --features smoke
- MESA_VK_WSI_HEADLESS_SWAPCHAIN: 1
- adapter: AMD Radeon RX 9070 (RADV GFX1201)
- backend: Vulkan
- debug_build: False
- driver: radv Mesa 26.3.3-arch3.1
- window: 1280x800, default High directional shadows, VSync off

The measured commit differs from the one that added this page only in trace and report code.

## Findings

### What scales with distant content

| Cost | Current | 3 copies | Scales? |
| --- | --- | --- | --- |
| Cold launch to playable | 4.1–4.3 s | 14.9–15.3 s | Strongly |
| Nivalis Basin navigation generation | 3.5 s | 14.1–14.6 s | With area |
| Peak RSS on a cold start | 2.0 GiB | 5.4 GiB | Strongly (navigation generation) |
| Warm launch to playable | 0.52–0.62 s | 0.66–0.70 s | Slightly |
| Checkpoint load | 89–98 ms | 213–225 ms | Yes |
| Entities / colliders after a new game | 11,996 / 835 | 28,421 / 3,193 | Yes |
| Navigation polygons, Nivalis Basin | 8,906 | 35,549 | With area |
| Nivalis Basin tour frame p50 / p99 | 2.5 / 3.1 ms | 2.7 / 3.6 ms | Slightly |
| Worst stall during a transfer | 39–40 ms | 93–94 ms | Yes |
| Worst stall on checkpoint load | 56 ms | 126–129 ms | Yes |
| Return to Nivalis Basin | about 400 ms | about 500 ms | Yes |
| Settled RSS after a new game | 777–819 MiB | 850–857 MiB | Slightly |
| VRAM | 537 MiB | 537 MiB | No (copies share assets) |
| Live mesh / glTF assets | 5,795 / 123 | 5,795 / 123 | No (copies share assets) |

Navigation generation is the largest distant cost, and the disk cache hides it after the first launch.
An uncached 3-copy Nivalis Basin used half of the game's 30 s transfer build budget.
Every model in the campaign is requested at load, whatever Area the player is in,
so asset memory follows campaign content and no residency policy changes it today.
The copies cannot show how much new art would cost.

### Memory after repeated trips

Intentional retention: the first visit to each interior adds its navigation meshes
(1 to 5 Areas, 3,025 polygons) and they stay cached.
Entity, collider and asset counts are then identical at the end of every round, through 16 rounds,
so no counted object accumulates.

Unexplained growth: resident memory in the 16-round run still rose from 885 to 1,039 MiB, in steps,
and GTT rose from 175 to 286 MiB.
The counts above cannot attribute it; allocator or GPU staging pools are candidates, not findings.
Swap stayed at zero.
Repeat this run when checking residency changes.

### Would a neighbourhood keep most of Nivalis Basin resident?

Yes.
A 3 x 3 block of 256 m cells holds on average 84% of the current Nivalis Basin's triangles and at most 99%,
so it would save little.
With 128 m cells it holds 58% on average and 96% at most,
so it still keeps nearly everything at its peak.
Only with expanded content does either width leave most of the world unloaded.

Other observations from the replay, all estimates:

- Large merged meshes matter: standing in one 128 m cell needs 25% of triangles when every overlapped mesh is held,
  against 10% if each mesh belonged to one cell.
- Preload distance buys lead time of `distance / 8.4 m/s` at a sprint: 7.6 s at 64 m and 15.3 s at 128 m.
  Whole interiors currently load in under 1 s, so 64 m looks ample, though Cell loads are not measured.
- Reversals reload often: 31 of 57 loads with 128 m cells and 3 x 3 happened within 60 s of eviction.
  Streaming will need eviction hysteresis.

The 128 m and 256 m widths and the 3 x 3 block are starting experiments, not decisions.

## Budget for one outdoor Area

The [size goal](../design/area-residency.md#size-of-one-area) starts at the "3 copies" workload, the largest size measured here.
That is about four times Nivalis Basin terrain as it stood at the commit listed above.
The ceiling is the fixed totals below, so it does not move as Nivalis Basin changes:

| Measure | Starting ceiling |
| --- | --- |
| Drawn and collision triangles | 0.94 M |
| Colliders | about 3,200 |
| Entities after a new game | about 28,400 |
| Navigation polygons | about 35,500 |

At that size, frame times stayed close to those of the unexpanded Nivalis Basin, and returning to it took about 500 ms.
Generating navigation without a cache took over 14 s and raised peak memory to 5.4 GiB,
so navigation was the first limit expected until prebuilt meshes shipped with release packages (#1242);
see [Prebuilt navigation meshes](#prebuilt-navigation-meshes-1242) for the measured cold-start improvement.
Stay under these totals rather than aiming to fill them.

These values are provisional.
The copies reused existing models and textures and added no actors,
so they say nothing about the cost of new art or a larger population.
Repeat the measurement with unique art and realistic populations before relying on them,
and use the [population baseline](population_baseline.md) for actor costs.

### Outdoor Areas against the budget

Counts from one `trips` round on 2026-12-29, sampled after settling in each Area.
They come from a dev build of the change that added the Trapper's Ridge (#1138), on the host listed above,
not from the release build and commit behind the rest of this page.
Counts do not depend on the build profile, but times do, so none are given here.
Triangles are the drawn and collision terrain scenes only.

| Area | Terrain triangles | Colliders | Entities | Navigation polygons |
| --- | --- | --- | --- | --- |
| Nivalis Basin (new game) | not repeated | 849 | 12,137 | 9,529 |
| Clara Abbey | not repeated | 36 | 2,916 | 2,406 |
| Trapper's Ridge | 24,186 | 42 | 2,168 | 2,188 |

The Trapper's Ridge had no actors when measured, so repeat this once its garrison exists (#1140).

The Clara Abbey row predates the methane mine approach (#1112),
which grew its terrain to 65,526 triangles; repeat its other counts once the mine's garrison exists (#1113).

## Time to play

| copies | cache | scenario | launch to playable (s) | new game load (ms) | checkpoint load (ms) | navigation on disk (MB) |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | cold | startup | 4.28, 4.17, 4.14 | 3890, 3909, 3889 | 98, 97, 92 | 1.2 |
| 0 | warm | full | 0.52, 0.54 | 333, 351 | 91, 98 | 1.7 |
| 0 | warm | startup | 0.55, 0.62, 0.55 | 364, 392, 355 | 97, 89, 95 | 1.2 |
| 0 | warm | trips | 0.54 | 352 | 95 | 1.7 |
| 3 | cold | startup | 14.85, 15.33, 14.90 | 14604, 15080, 14610 | 225, 214, 217 | 5.0 |
| 3 | warm | full | 0.68, 0.66 | 478, 468 | 213, 216 | 5.4 |
| 3 | warm | startup | 0.70, 0.67, 0.67 | 473, 475, 468 | 219, 214, 214 | 5.0 |

## Frame times

| run | phase | frames | p50 ms | p95 ms | p99 ms | worst ms | > 33 ms | > 100 ms |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| x0-full-warm-1 | new_game_load | 14 | 14.96 | 114.14 | 114.14 | 114 | 2 | 1 |
| x0-full-warm-1 | standing still | 50365 | 2.25 | 2.88 | 3.07 | 18 | 0 | 0 |
| x0-full-warm-1 | checkpoint_load | 6 | 13.22 | 55.75 | 55.75 | 56 | 1 | 0 |
| x0-full-warm-1 | surface_tour | 83433 | 2.53 | 2.95 | 3.14 | 14 | 0 | 0 |
| x0-full-warm-1 | area transfers | 5353 | 2.04 | 2.79 | 10.27 | 39 | 16 | 0 |
| x0-full-warm-2 | new_game_load | 20 | 7.58 | 117.68 | 117.68 | 118 | 2 | 1 |
| x0-full-warm-2 | standing still | 51284 | 2.23 | 2.84 | 3.01 | 12 | 0 | 0 |
| x0-full-warm-2 | checkpoint_load | 6 | 13.26 | 55.51 | 55.51 | 56 | 1 | 0 |
| x0-full-warm-2 | surface_tour | 84487 | 2.50 | 2.91 | 3.11 | 8 | 0 | 0 |
| x0-full-warm-2 | area transfers | 5151 | 1.97 | 2.75 | 10.44 | 40 | 16 | 0 |
| x3-full-warm-1 | new_game_load | 34 | 2.00 | 121.64 | 130.65 | 131 | 4 | 2 |
| x3-full-warm-1 | standing still | 48944 | 2.16 | 3.29 | 3.49 | 6 | 0 | 0 |
| x3-full-warm-1 | checkpoint_load | 6 | 29.16 | 125.60 | 125.60 | 126 | 2 | 1 |
| x3-full-warm-1 | surface_tour | 78215 | 2.66 | 3.35 | 3.53 | 10 | 0 | 0 |
| x3-full-warm-1 | area transfers | 5284 | 1.99 | 3.00 | 25.18 | 93 | 32 | 0 |
| x3-full-warm-2 | new_game_load | 19 | 6.87 | 131.90 | 131.90 | 132 | 4 | 2 |
| x3-full-warm-2 | standing still | 48021 | 2.22 | 3.32 | 3.52 | 7 | 0 | 0 |
| x3-full-warm-2 | checkpoint_load | 6 | 27.54 | 128.66 | 128.66 | 129 | 2 | 1 |
| x3-full-warm-2 | surface_tour | 77047 | 2.70 | 3.39 | 3.59 | 10 | 0 | 0 |
| x3-full-warm-2 | area transfers | 4911 | 2.02 | 3.06 | 25.60 | 94 | 32 | 0 |

## Area transfers

The first run of each workload generates interior navigation meshes, which is its slower first visit.

| run | destination | first visit ms | revisit median ms | revisit max ms |
| --- | --- | --- | --- | --- |
| x0-full-warm-1 | OldRelay | 378 | 356 | 364 |
| x0-full-warm-1 | Nivalis Basin | 402 | 402 | 407 |
| x0-full-warm-1 | WormNest | 443 | 357 | 358 |
| x0-full-warm-1 | InnCellar | 391 | 357 | 358 |
| x0-full-warm-1 | ClaraAbbey | 816 | 352 | 356 |
| x0-full-warm-2 | OldRelay | 361 | 355 | 355 |
| x0-full-warm-2 | Nivalis Basin | 400 | 402 | 405 |
| x0-full-warm-2 | WormNest | 358 | 356 | 371 |
| x0-full-warm-2 | InnCellar | 359 | 359 | 361 |
| x0-full-warm-2 | ClaraAbbey | 355 | 354 | 356 |
| x0-soak | OldRelay | 362 | 354 | 356 |
| x0-soak | Nivalis Basin | 406 | 404 | 413 |
| x0-soak | WormNest | 367 | 357 | 368 |
| x0-soak | InnCellar | 371 | 357 | 368 |
| x0-soak | ClaraAbbey | 358 | 354 | 363 |
| x3-full-warm-1 | OldRelay | 385 | 371 | 371 |
| x3-full-warm-1 | Nivalis Basin | 498 | 500 | 506 |
| x3-full-warm-1 | WormNest | 454 | 381 | 385 |
| x3-full-warm-1 | InnCellar | 406 | 384 | 389 |
| x3-full-warm-1 | ClaraAbbey | 840 | 366 | 377 |
| x3-full-warm-2 | OldRelay | 366 | 369 | 381 |
| x3-full-warm-2 | Nivalis Basin | 503 | 500 | 508 |
| x3-full-warm-2 | WormNest | 378 | 380 | 384 |
| x3-full-warm-2 | InnCellar | 382 | 385 | 385 |
| x3-full-warm-2 | ClaraAbbey | 377 | 365 | 379 |

## Peak memory

| run | window | peak RSS MiB | peak swap MiB | peak VRAM MiB | peak GTT MiB |
| --- | --- | --- | --- | --- | --- |
| x0-full-warm-1 | 1280x800 | 1163 | 0 | 538 | 200 |
| x0-full-warm-2 | 1280x800 | 965 | 0 | 538 | 281 |
| x0-soak | 1280x800 | 1039 | 0 | 538 | 286 |
| x0-startup-cold-1 | 1280x800 | 1989 | 0 | 537 | 161 |
| x0-startup-cold-2 | 1280x800 | 2034 | 0 | 537 | 161 |
| x0-startup-cold-3 | 1280x800 | 2007 | 0 | 537 | 160 |
| x0-startup-warm-1 | 1280x800 | 834 | 0 | 537 | 161 |
| x0-startup-warm-2 | 1280x800 | 868 | 0 | 537 | 160 |
| x0-startup-warm-3 | 1280x800 | 866 | 0 | 537 | 162 |
| x3-full-warm-1 | 1280x800 | 1275 | 0 | 538 | 200 |
| x3-full-warm-2 | 1280x800 | 1095 | 0 | 537 | 196 |
| x3-startup-cold-1 | 1280x800 | 5511 | 0 | 537 | 179 |
| x3-startup-cold-2 | 1280x800 | 5492 | 0 | 537 | 161 |
| x3-startup-cold-3 | 1280x800 | 5515 | 0 | 537 | 157 |
| x3-startup-warm-1 | 1280x800 | 858 | 0 | 537 | 164 |
| x3-startup-warm-2 | 1280x800 | 872 | 0 | 536 | 154 |
| x3-startup-warm-3 | 1280x800 | 866 | 0 | 536 | 153 |

## Settled memory and residency

Selected points; `report` prints every round of every run.

| run | point | RSS MiB | peak RSS MiB | swap MiB | VRAM MiB | GTT MiB | entities | mesh entities | colliders | mesh assets | image assets | glTF assets | nav areas / polygons |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| x0-full-warm-1 | new_game | 809 | 809 | 0 | 536 | 108 | 11996 | 5003 | 835 | 5795 | 63 | 123 | 1 / 8906 |
| x0-full-warm-1 | after_tour | 952 | 952 | 0 | 537 | 191 | 13038 | 5421 | 829 | 5799 | 65 | 123 | 1 / 8906 |
| x0-full-warm-1 | round 1 in Nivalis Basin | 1106 | 1163 | 0 | 538 | 197 | 13062 | 5421 | 829 | 5799 | 65 | 123 | 5 / 11931 |
| x0-full-warm-1 | final | 1114 | 1163 | 0 | 538 | 200 | 13062 | 5421 | 829 | 5799 | 65 | 123 | 5 / 11931 |
| x0-soak | round 1 in Nivalis Basin | 885 | 885 | 0 | 538 | 175 | 13059 | 5421 | 829 | 5799 | 65 | 123 | 5 / 11931 |
| x0-soak | round 4 in Nivalis Basin | 904 | 907 | 0 | 538 | 197 | 13059 | 5421 | 829 | 5799 | 65 | 123 | 5 / 11931 |
| x0-soak | round 8 in Nivalis Basin | 979 | 979 | 0 | 538 | 200 | 13059 | 5421 | 829 | 5799 | 65 | 123 | 5 / 11931 |
| x0-soak | round 12 in Nivalis Basin | 982 | 988 | 0 | 538 | 200 | 13059 | 5421 | 829 | 5799 | 65 | 123 | 5 / 11931 |
| x0-soak | round 16 in Nivalis Basin | 1034 | 1034 | 0 | 538 | 283 | 13059 | 5421 | 829 | 5799 | 65 | 123 | 5 / 11931 |
| x3-full-warm-1 | new_game | 857 | 857 | 0 | 536 | 114 | 28421 | 13802 | 3193 | 5795 | 63 | 123 | 1 / 35549 |
| x3-full-warm-1 | after_tour | 1063 | 1063 | 0 | 537 | 195 | 29463 | 14220 | 3187 | 5799 | 65 | 123 | 1 / 35549 |
| x3-full-warm-1 | round 1 in Nivalis Basin | 1176 | 1275 | 0 | 538 | 195 | 29487 | 14220 | 3187 | 5799 | 65 | 123 | 5 / 38574 |
| x3-full-warm-1 | final | 1184 | 1275 | 0 | 538 | 200 | 29487 | 14220 | 3187 | 5799 | 65 | 123 | 5 / 38574 |

## Grid replay (estimates)

### 0 extra copies (0.36 M drawn and collision triangles, 834 colliders)

| cell m | assignment | policy | mean cells | mean M triangles | mean share | max share | mean collider share | loads | reloads | min lead s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 128 | overlap | 3 x 3 | 9.0 | 0.21 | 58% | 96% | 49% | 57 | 31 | 15.3 |
| 128 | overlap | within 0 m | 1.0 | 0.09 | 25% | 53% | 11% | 19 | 9 | 0.0 |
| 128 | overlap | within 64 m | 3.8 | 0.15 | 40% | 80% | 29% | 28 | 11 | 7.6 |
| 128 | overlap | within 128 m | 8.0 | 0.21 | 56% | 96% | 47% | 50 | 26 | 15.3 |
| 128 | overlap | within 256 m | 21.6 | 0.29 | 80% | 99% | 74% | 80 | 43 | 37.4 |
| 128 | centre | 3 x 3 | 9.0 | 0.19 | 51% | 96% | 47% | 57 | 31 | 15.3 |
| 128 | centre | within 0 m | 1.0 | 0.04 | 10% | 36% | 9% | 19 | 9 | 0.0 |
| 128 | centre | within 64 m | 3.8 | 0.11 | 29% | 72% | 27% | 28 | 11 | 7.6 |
| 128 | centre | within 128 m | 8.0 | 0.18 | 49% | 96% | 46% | 50 | 26 | 15.3 |
| 128 | centre | within 256 m | 21.6 | 0.28 | 77% | 99% | 72% | 80 | 43 | 37.4 |
| 256 | overlap | 3 x 3 | 9.0 | 0.31 | 84% | 99% | 81% | 39 | 23 | 64.1 |
| 256 | overlap | within 0 m | 1.0 | 0.11 | 31% | 53% | 19% | 13 | 7 | 0.0 |
| 256 | overlap | within 64 m | 2.5 | 0.18 | 50% | 96% | 42% | 10 | 6 | 7.6 |
| 256 | overlap | within 128 m | 3.9 | 0.24 | 65% | 96% | 59% | 13 | 7 | 15.3 |
| 256 | overlap | within 256 m | 8.0 | 0.31 | 84% | 99% | 81% | 31 | 18 | 58.7 |
| 256 | centre | 3 x 3 | 9.0 | 0.30 | 83% | 99% | 80% | 39 | 23 | 64.1 |
| 256 | centre | within 0 m | 1.0 | 0.06 | 16% | 36% | 17% | 13 | 7 | 0.0 |
| 256 | centre | within 64 m | 2.5 | 0.15 | 40% | 96% | 39% | 10 | 6 | 7.6 |
| 256 | centre | within 128 m | 3.9 | 0.22 | 60% | 96% | 57% | 13 | 7 | 15.3 |
| 256 | centre | within 256 m | 8.0 | 0.30 | 82% | 99% | 79% | 31 | 18 | 58.7 |

### 3 extra copies (0.94 M drawn and collision triangles, 3192 colliders)

| cell m | assignment | policy | mean cells | mean M triangles | mean share | max share | mean collider share | loads | reloads | min lead s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 128 | overlap | 3 x 3 | 9.0 | 0.33 | 35% | 57% | 16% | 57 | 31 | 15.3 |
| 128 | overlap | within 0 m | 1.0 | 0.16 | 16% | 26% | 3% | 19 | 9 | 0.0 |
| 128 | overlap | within 64 m | 3.8 | 0.23 | 24% | 41% | 8% | 28 | 11 | 7.6 |
| 128 | overlap | within 128 m | 8.0 | 0.31 | 33% | 57% | 14% | 50 | 26 | 15.3 |
| 128 | overlap | within 256 m | 21.6 | 0.46 | 49% | 64% | 30% | 80 | 43 | 37.4 |
| 128 | centre | 3 x 3 | 9.0 | 0.21 | 22% | 48% | 15% | 57 | 31 | 15.3 |
| 128 | centre | within 0 m | 1.0 | 0.04 | 4% | 14% | 2% | 19 | 9 | 0.0 |
| 128 | centre | within 64 m | 3.8 | 0.11 | 11% | 28% | 7% | 28 | 11 | 7.6 |
| 128 | centre | within 128 m | 8.0 | 0.19 | 20% | 44% | 13% | 50 | 26 | 15.3 |
| 128 | centre | within 256 m | 21.6 | 0.36 | 38% | 56% | 29% | 80 | 43 | 37.4 |
| 256 | overlap | 3 x 3 | 9.0 | 0.53 | 56% | 76% | 39% | 39 | 23 | 64.1 |
| 256 | overlap | within 0 m | 1.0 | 0.20 | 21% | 32% | 7% | 13 | 7 | 0.0 |
| 256 | overlap | within 64 m | 2.5 | 0.31 | 32% | 57% | 16% | 10 | 6 | 7.6 |
| 256 | overlap | within 128 m | 3.9 | 0.40 | 42% | 57% | 24% | 13 | 7 | 15.3 |
| 256 | overlap | within 256 m | 8.0 | 0.51 | 54% | 75% | 36% | 31 | 18 | 58.7 |
| 256 | centre | 3 x 3 | 9.0 | 0.44 | 46% | 70% | 38% | 39 | 23 | 64.1 |
| 256 | centre | within 0 m | 1.0 | 0.07 | 7% | 17% | 6% | 13 | 7 | 0.0 |
| 256 | centre | within 64 m | 2.5 | 0.18 | 20% | 48% | 15% | 10 | 6 | 7.6 |
| 256 | centre | within 128 m | 3.9 | 0.28 | 30% | 48% | 23% | 13 | 7 | 15.3 |
| 256 | centre | within 256 m | 8.0 | 0.41 | 44% | 69% | 35% | 31 | 18 | 58.7 |

## Desktop trace

One round trip through each interior, VSync forced on, on the real desktop.
Tracing adds overhead, so use these to find hotspots and not as frame-time baselines.

| span, longest occurrence in ms | current | 3 copies |
| --- | --- | --- |
| whole frame | 180.620 | 416.078 |
| scene instance spawning | 130.477 | 321.392 |
| session reset on checkpoint load | 45.621 | 136.140 |
| Area transfer step | 50.524 | 136.846 |
| loading `outpost.glb` (off the main thread) | 99.416 | 110.783 |
| relief map filtering | 93.728 | 90.927 |
| render schedule | 42.386 | 44.084 |

## Limits

- One machine, Linux with Mesa only.
  Process and GPU memory are unavailable on other platforms.
- The copies add geometry, colliders and navigation, not actors or distinct assets;
  population costs are a separate workload.
- The tour moves the player along a route without collision or combat.
- Frame times were measured with Mesa's headless swapchain, so they exclude presentation;
  only the trace was shown on screen.
- Page cache eviction is a request to the kernel, not a guarantee.

## Prebuilt navigation meshes (#1242)

Measured on the same host on 2026-12-28 with prebuilt `.nav` files in `target/navmesh/`
supplied via `PLUTONIAN_RESIDENCY_SHIPPED_NAV` and an empty player cache directory
(3 cold/warm startup repeats, page cache evicted before each cold run, 0 extra copies).

| Metric | Baseline cold | Baseline warm | Shipped cold (empty cache) | Shipped warm |
| --- | --- | --- | --- | --- |
| Launch to playable (s) | 4.14–4.28 | 0.55–0.62 | 0.64–0.73 | 0.56–0.57 |
| New game load (ms) | 3,889–3,909 | 355–392 | 388–422 | 365–377 |
| Checkpoint load (ms) | 92–98 | 89–97 | 92–106 | 92–98 |
| Peak RSS (MiB) | 1,989–2,034 | 834–868 | 921–978 | 840–877 |
| Player navigation cache (MB) | 1.2 | 1.2 | 0.0 | 0.0 |

In a 1-round `trips` run with shipped meshes and an empty player cache,
all 5 Areas loaded from `target/navmesh/` (staged as `assets/navmesh/` when packaged)
(`shipped_loads = 10`, `disk_loads = 0`, `generations = 0`, 0 files written to the player cache):

| Area | Navigation load | First visit (ms) | Baseline uncached first visit (ms) |
| --- | --- | --- | --- |
| `nivalis_basin` | 6.4 ms (`shipped`) | — | — |
| `old_relay` | 1.2 ms (`shipped`) | 366 | 378 |
| `worm_nest` | 1.1 ms (`shipped`) | 363 | 443 |
| `inn_cellar` | 0.5 ms (`shipped`) | 372 | 391 |
| `clara_abbey` | 3.3 ms (`shipped`) | 369 | 816 |

All 10 generated `.nav` files (1.75 MB uncompressed) and their fingerprints matched byte-for-byte
between Linux (`x86_64-unknown-linux-gnu`) and Windows (`x86_64-pc-windows-msvc`),
and each platform's `plutonian-navmesh verify` accepted the other platform's files.
`scripts/package_game.py` still builds and verifies them per platform
so local and CI packaging stays self-contained and resilient to future math-library changes.
