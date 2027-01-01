# Placing content in the world

Edit the [world placement catalog](../../data/world/catalog.placement.ron).
Give a pickup or encounter a stable ID in its own namespace,
choose the Area and supply its position in metres.

## Local metres, resolved once

Author every position in its owning Area's local metres,
for outdoor Areas exactly as for interiors.
Never add the Area's `origin` yourself:
shared code adds it exactly once,
at the world boundary where the content spawns, is discovered,
labels a Region, or builds navigation.
The resolved world point is for debugging only —
for reading a log line, a test failure, or a temporary probe —
never an authored value.

Which Area owns a coordinate is named by the record:

- Pickups, encounters, NPC placements and Sawjaw chambers
  name their `area` explicitly,
  and `position_local` (or the chamber's bounds) is relative to that Area.
- Locations, Landmarks and Regions may omit `area`,
  which defaults to Nivalis Basin,
  as does an NPC entry's `area` in the NPC catalog.
- Guard posts are the exception:
  they have no `area` field and always belong to Nivalis Basin,
  relative to its `origin`.
  They share the encounter ID namespace.
- A Sawjaw chamber belongs to its named `area`;
  `chamber_local`, `flight_xz_local`, `min_y_local`, `max_y_local`
  and `floor_y_local` are all in that Area's local metres
  (XZ and Y resolve against the origin separately),
  and only that Area's Sawjaw encounters may name the chamber.

Heights and offsets keep their own meanings after resolution:

- A pickup's height is only where its ground probe starts.
- An encounter's height is its floor;
  the spawner adds the fighter's ground offset.
- A bed's `anchor_local` is its exact interaction point,
  and `arrival_offset` is a delta from the resolved anchor,
  not a further origin translation.
- Region `bounds_local` is a local XZ footprint;
  `min_y_local` and `max_y_local` are optional inclusive local heights,
  and omitting either leaves that side unbounded.
- A patrol `Point` stop's `position_local` is a local `(x, z)` pair
  relative to the route's Area;
  its height comes from the ground at runtime.

A transition end is the one place two frames meet in one record:
its `mouth.anchor_local` is in the Area the player stands in,
while its `landing_local` is a probe origin in the *destination* Area's
local metres, above the landing ground.
The transfer grounds the player below that resolved probe,
facing the end's `yaw`.
See the [Area guide](adding-an-area.md) for its worked transition.

Saved poses are different from authored placements.
A checkpoint stores live actor and drop poses in world space,
as captured, and restores them as saved;
authored content resolves through the `origin` in effect
when its Area is rebuilt.
Changing a shipped `origin` therefore does not rebase saved poses,
so expect old saves to stop aligning;
check a shifted origin in a fresh campaign instead,
with the shift applied before any terrain is built.

## Worked example: a nonzero origin

Example Reach (`authoring_example_reach`) is the data-only outdoor Area
in the [Area guide](adding-an-area.md),
with `origin: (400.0, 0.0, 481.0)` reusing Trapper's Ridge terrain.
Copy these records without calculating any world coordinates.
Each resolved point is shown only so a log or test failure
can be matched against the authored local value:

```ron
// Area catalog, in the Area's `beds` list — a fixture.
(id: "authoring_example_bed", name: "Example camp bed", anchor_local: (88.8, 7.64, -26.0), arrival_offset: (1.2, 0.6, 0.6)),
// Placement catalog, in `pickups`.
(id: "example_reach_scrap", area: "authoring_example_reach", position_local: (90.0, 9.0, -20.0), stack: (item: "scrap", quantity: 1)),
// Placement catalog, in `encounters`.
(id: "example_reach_roach", enemy: "relay_roach", area: "authoring_example_reach", position_local: (95.0, 7.0, -18.0), yaw_degrees: 0.0),
// Location catalog, in `locations`.
(id: "example_reach", name: "Example Reach", kind: Settlement, area: "authoring_example_reach", position_local: (92.0, 7.0, -22.0), radius_m: 14.0, xp: 25),
// Location catalog, in `regions`.
(id: "example_reach", label: "EXAMPLE REACH", area: "authoring_example_reach", max_y_local: Some(20.0), bounds_local: Box(min: (80.0, -30.0), max: (105.0, -10.0))),
```

Adding the origin `(400.0, 0.0, 481.0)` for debugging gives:
the bed anchor at world `(488.8, 7.64, 455.0)`,
its arrival at `(490.0, 8.24, 455.6)`,
the pickup probe at `(490.0, 9.0, 461.0)`,
the encounter floor at `(495.0, 7.0, 463.0)`,
the Location center at `(492.0, 7.0, 459.0)`,
and the Region footprint from world XZ `(480.0, 451.0)` to `(505.0, 471.0)`
under a local ceiling of `20.0`.
A patrol `Point` stop in this Area authors only its local XZ,
such as `position_local: (92.0, -22.0)`.

Check ground clearance in the game.
Keep the ID when adjusting the position.
A consequential Clan encounter in a non-aggro story camp may set `speaker: Some("profile_id")`
so approaching opens a confrontation dialogue profile from `data/dialogue/`
without registering a civilian NPC entry in `data/npcs/catalog.npc.ron`.
Data-only civilian (and merchant) NPCs live in `npc_placements`,
referencing an existing civilian NPC in `data/npcs/catalog.npc.ron` with matching Area,
`position_local`, facing direction, and optional `interaction_height_m`.
The caravan members, Nemi and the auditor are spawned by their own mechanics and cannot be placed.
The innkeeper and Ilo must keep a placement, because the inn hunt and the waystone road need them.
Ilo's rounds use their placement as the camp stop, so moving it moves that stop.
The two waystone stops are `Point` stops in the catalog's `npc_routes`.
No placement needs a Region label.

## Navigation data

After a geometry or `origin` change,
regenerate the derived navigation meshes so their fingerprints
match the new layout, then verify they load with zero generation:

```sh
cargo run --locked --features headless --bin plutonian-navmesh -- build
cargo run --locked --features headless --bin plutonian-navmesh -- verify
```

To check a layout without committing generated output,
build into a temporary directory and verify that same directory:

```sh
cargo run --locked --features headless --bin plutonian-navmesh -- build --out <temporary-directory>
cargo run --locked --features headless --bin plutonian-navmesh -- verify --dir <same-directory>
```

## Verification

Run `cargo run --locked -p plutonian-validate` for catalog checks.
Run `cargo run --locked -p plutonian-assets` for the scene and
transition-landing ground checks of a changed Area.
