# Navigation

Ground actors need a way round walls, through doorways
and along the walkable ground between two places.
Each [Area](locations.md) has a navigation mesh
that answers where to walk next.

## A mesh rather than authored waypoints

Hand-authored routes and waypoint graphs
need placing again whenever terrain changes,
and each new destination or starting point adds more of them.
They also only cover the walks someone thought to author:
a fleeing villager or a chasing enemy can end up anywhere.

A mesh is generated from the terrain colliders the game already loads,
so it follows the art without a second source of truth.
It serves every ground actor,
and adding a destination needs nothing but its position.

## Path, movement and crowding

The mesh supplies only the corners to walk toward.
Ground movement still collides, probes footing and turns,
and pursuit crowding still spaces enemies apart.
Nothing hands control of an actor to a navigation library:
steering and avoidance from one would compete with those rules
and give the player and the other actors two different ideas of the ground.

The mesh is therefore allowed to be approximate.
A walker that meets something the mesh does not know about
is stopped by collision and asks for a new path.

The mesh follows the same limits as ground movement
for how high a walker can step and how steep it can climb,
so a route the mesh offers is one the actor can walk.
Honoring the steepest slope fixes how coarse the mesh may be,
because the generator rejects ground that rises too far within one voxel.
Generation time grows roughly with the square of that resolution,
so the Surface takes seconds to prepare where an interior takes a fraction of one.

## Path following

A follower keeps one actor's corners and its progress along them.
It plans again when the goal moves,
when the actor is pushed off the route,
or when it stops getting closer to the next corner.
Planning is rate-limited,
so a blocked actor or an unreachable goal costs little.
Path state is transient: it is never saved,
and a restored actor simply plans from where it stands.

A query distinguishes an end that is off the mesh
from two ends with no walkable ground between them,
because a caller may want to treat them differently.
Endpoints snap to the mesh only over a short distance,
and never to a floor above or below the actor.

## Size classes

A mesh keeps walkers clear of walls and ceilings
by the size of the body it was generated for,
so one mesh cannot serve every species.
Actors are grouped into a few named size classes,
with dimensions taken from their colliders,
and a query names the class it walks as.
Every class adds generation time to every Area,
so bodies share a class wherever it fits them.
Guards and villagers walk as one class.
Worms, Centiworms and roaches share a larger one,
as wide and tall as the biggest of them,
rather than one each:
the narrower species only take a slightly longer way round
where they might have squeezed through.
The [Broodmother](enemies.md#corner-chasing-and-returning-home) has no class.

## Dynamic blockers

Only authored Area terrain goes into a mesh.
Actors, corpses, the [Crossing](crossing.md) gate and the auditor's room door are left out,
because they move and regenerating around them would cost more than it gains.
Physical collision still stops a walker at any of them,
and it carries on once the way is clear.

## Readiness

Generation runs off the main thread.
An Area is not ready until its meshes can be queried,
so [loading and transfers](area-residency.md#transfers) hold their covering screen until then
and play never starts with navigation missing.
A generation error or a mesh with nothing walkable
is reported as a loading failure rather than left waiting.

## Caching

Terrain is authored and does not change during play,
so meshes are cached in two tiers:
in memory for the process,
and on disk across launches.

The in-memory cache keeps each built mesh per world layout and Area
for later transfers and checkpoint loads
without reading disk again.
They outlive the Area's own entities.
The smoke arena is a different layout of the Surface
and has its own mesh.

The disk cache stores each generated mesh per world layout, Area, and size class
under the operating system's cache directory
(`$XDG_CACHE_HOME/plutonian-rpg/navmesh`,
`~/.cache/plutonian-rpg/navmesh`,
or `%LOCALAPPDATA%\plutonian-rpg\navmesh` on Windows,
resolved through [`src/paths.rs`](../../src/paths.rs)).
Cached meshes stay separate from saves and configuration
because every file can be regenerated.

Each saved file records a payload checksum
and an order-independent fingerprint covering
the Area's static terrain colliders and their poses,
the world layout,
the Area,
the size class,
the generation settings,
the generator crate versions from `Cargo.lock`,
and the cache format itself.
Any mismatch, missing file, unreadable file, or corrupt payload
triggers regeneration instead of a loading failure,
and a failed write logs a warning without stopping play.
Smoke runs, capture drivers, and the default test harness leave the disk cache disabled,
and tests that exercise persistence point it at temporary directories,
so they never read or write the player's cached meshes.

## Implementation

[`src/navigation`](../../src/navigation/mod.rs) owns generation, caching, queries and following.
[`src/navigation/disk.rs`](../../src/navigation/disk.rs) owns the disk cache format,
terrain fingerprinting,
and atomic persistence,
while [`build.rs`](../../build.rs) records the navmesh generator crate versions from `Cargo.lock`.
Recast builds the mesh from Avian colliders and Landmass answers queries over it;
both stay inside the module,
so either can be replaced in one place.
The readiness step is described in the [system schedules](system-schedules.md#startup-and-world-construction).
Climb and slope limits live in [`src/terrain.rs`](../../src/terrain.rs),
and snapping and replanning thresholds are named constants in the module.
