# Navigation

Ground actors need a way around walls, through doorways,
and across walkable ground between any two places.
Each [Area](locations.md) builds a navigation mesh
generated directly from the static terrain colliders the game already loads,
so navigation follows authored geometry without a second source of truth.
Unlike hand-authored waypoint graphs,
a mesh serves arbitrary start and goal positions
as fleeing villagers or chasing enemies move freely.

## Pathing, movement, and crowding

[Actor simulation levels](actor-simulation.md) describe when a walker can reuse a plan
and how movement continues while a new route is pending.

The mesh supplies only the corners to walk toward.
Ground movement still owns collision, footing, and turning,
and pursuit crowding still spaces enemies apart.
Leaving locomotion in charge avoids competing steering systems
and guarantees every actor obeys the same ground rules as the player.
The mesh uses the same step-height and slope limits as ground movement,
so offered routes are always walkable.

Followers keep transient progress along their corners
and submit replans through a shared, tunable per-fixed-tick queue (`PathQueue`).
The queue budgets runtime searches, coalesces superseded requests for the same actor slot,
staggers retries past the minimum per-follower interval,
prioritizes combat pursuit and observable movement over routine travel,
and reserves fairness capacity so waiting lower-priority requests still progress.
While a request is pending, followers distinguish it from `OffMesh` and `NoRoute`:
they continue along a still-valid route when only a distant goal drifted,
or wait safely in place when no safe route is available.
Stale requests are invalidated on target changes, death, despawn, Area changes,
transfers, and reloads.
Path state is never saved; restored actors plan fresh from where they stand.
Direct validation queries remain available via `Navigation::find_path`
and distinguish off-mesh endpoints from disconnected walkable regions,
snapping only across short distances on the same floor.

## Size classes and dynamic blockers

A mesh keeps actors clear of walls and ceilings by body size,
so actors are grouped into a few shared size classes
sized to the widest and tallest member of each group.
Sharing classes limits generation cost per Area
while only causing slightly wider detours for narrower species.
Stationary actors such as the [Broodmother](enemies.md) need no class.

Only static Area terrain enters the mesh.
Actors, corpses, gates, and doors are excluded
because regenerating around moving blockers costs more than it gains.
Physical collision stops walkers until the way clears,
except route-walking NPCs ([`npc_route.rs`](../../crates/plutonian-game/src/npc_route.rs)),
which steer around a blocking actor ahead (including a stationary player)
using a terrain- and width-checked flank waypoint.

## Readiness and caching

Mesh generation runs off the main thread,
and [loading and transfers](area-residency.md) hold their covering screen
until the Area's meshes are ready so play never begins without navigation.
Release packages ship prebuilt navigation meshes under `assets/navmesh/`,
generated ahead of time with the game's own generator
by `plutonian-navmesh` during packaging rather than committed to git.
Because terrain is static during play,
built meshes are cached in memory for the session
and keyed by a fingerprint of terrain, settings, and generator versions.
At runtime, lookup checks shipped prebuilt meshes first,
then the player's on-disk cache,
and finally falls back to runtime generation (writing only to the player cache).
Development runs keep runtime generation when no shipped mesh is present,
and any missing, mismatched, or corrupt file simply falls through to the next source.

## Implementation

[`crates/plutonian-game/src/navigation/`](../../crates/plutonian-game/src/navigation/mod.rs) owns mesh generation,
caching, queries, and path following,
keeping the underlying mesh and query libraries encapsulated behind one module.
Shared step and slope limits live in [`crates/plutonian-game/src/terrain.rs`](../../crates/plutonian-game/src/terrain.rs).
[`src/navmesh.rs`](../../src/navmesh.rs) drives ahead-of-time generation and verification
through `plutonian-navmesh` for release packaging.
