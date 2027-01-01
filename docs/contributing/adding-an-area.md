# Adding an Area

One Area definition in [`data/areas/catalog.area.ron`](../../data/areas/catalog.area.ron)
supplies the facts shared code reads about an Area:
its key, fallback HUD label, outdoor or interior kind,
the Area holding an interior's main entrance,
its scene origin, visual and collision scenes, optional backdrop,
default and sheltered lighting profiles, and whether it has a map sheet.
Loading, navigation cache names, lighting, renewal clocks, live records,
region lookup and the map all read that definition,
so a new Area needs no new branches in shared code.
Rust keeps unique behavior (a locked hatch, a quest-gated entrance,
a place's own region lighting) and names the Areas it singles out
with `AreaId` constants the catalog must supply.

## Steps

1. Author the visual and collision GLBs in Blender
   and export them under `assets/models/` following [blender workflow](blender_workflow.md).
   Name the pair `name.glb` and `name_collision.glb`.
2. Add one definition to `areas` in the Area catalog:
   a stable lowercase `id`, the `hud_label`,
   `kind: Outdoor` or `kind: Interior` (interiors also name `entrance_area`),
   the world-space `origin` its scenes are placed at
   (the one world-space value an author writes;
   every other coordinate in the catalogs is local to its Area),
   the aligned `scenes` pairs, an optional visual-only `backdrop`,
   the default `lighting` profile and optional `sheltered_lighting`,
   and `map_sheet: true` for outdoor Areas.
   An interior points `entrance_area` at the Area holding its main entrance;
   its entrance chain must eventually reach an outdoor Area.
3. Add one transition record per border or doorway, naming both ends together.
   Each end gives the `area` the player stands in,
   the `portal` key of the mouth fixture there,
   the `landing_local` probe in the destination Area's local metres
   (relative to that destination Area's `origin`),
   and the arrival `yaw` in radians.
   Resolved routes add the destination Area's `origin` to `landing_local`
   to produce the world-space landing probe.
   Author `landing_local` in the destination's local metres only;
   never pre-add that `origin` yourself.
   For example, entering The Old Relay (origin `(0.0, -10.0, -8.0)`)
   from Nivalis Basin uses `landing_local: (0.0, 2.6, -2.65)`,
   which resolves to world probe `(0.0, -7.4, -10.65)`.
   The end's `mouth` record gives its `anchor_local`, debug `name`,
   prompt `label`, obstructed-landing `obstruction` notice and `visual`
   (`Scene` or `Hatch`), and needs no Rust change.
   A mouth that restricts passage adds a `gate` with its `kind`
   and the `blocked_label` prompt.
   The gate kinds are decided in Rust, and validation requires each on its own route.
   Validation also rejects an outdoor Area with no transition.
   When both Areas have a map sheet, the transition also puts a border mark on each,
   placed where the way back lands.
4. Ship the terrain as the catalog scenes.
   A checkpoint bed is a record in the Area's `beds` list:
   an `id` unique across all Areas, a debug `name`,
   the interaction point `anchor_local` in the Area's local metres,
   and the `arrival_offset` from that point to where the player wakes.
   Saves store the `id`, so renaming one retires every save made there.
   Beds, crafting stations, point lights, readable notices,
   and generic portal mouths are spawned from Area records by shared code.
   They need no Area-specific plugin or observer.
   A `readable_notices` record names a site `id` unique within its Area,
   a debug `name`, a `prompt`, the exact interaction point `anchor_local`,
   and the dialogue `notice` it shows.
   The site key is scoped to this Area,
   while the notice text keeps its own dialogue-catalog key
   and can be reused by other sites:
   see [adding a readable notice](content_authoring.md#adding-a-readable-notice)
   for the two-edit worked example, local placement, reach and line of sight,
   and the failures for a missing or malformed notice.
   Campaign builds spawn every listed site from its record,
   with no Area-specific Rust and no per-site Rust constants.
   Add Rust only when the Area has a unique mechanic,
   such as the Ridge's stateful snare rig,
   or a read whose availability or effect is bespoke:
   the Relay survey log is offered by its mechanic only once its gate opens
   and records the read,
   so its text stays in dialogue data but no Area record places it.
   Keep those hooks keyed to the relevant `AreaId` constant.
   Terrain loading, navigation, default lighting, renewal, live records,
   map sheets, and fallback HUD labels follow the definition without new code.
5. Place content by key in the other catalogs:
   Locations, Landmarks and Regions in `data/locations/catalog.location.ron`,
   placements in `data/world/catalog.placement.ron`,
   and each NPC's Area in `data/npcs/catalog.npc.ron`.
   Pickups, encounters, guard posts, Sawjaw chambers, NPC placements, patrol `Point` stops,
   Location discovery centers, Landmark geometry, Region bounds and heights,
   and Area fixture records are all authored in their owning Area's local metres,
   outdoor Areas included;
   shared code adds the `origin` once when the content is placed.
   See [placing content](world-placements.md) for ownership, heights and offsets,
   and its nonzero-origin worked example to copy.
   Renewal applies to every Area by key, so nothing per-Area is declared there.
6. Place both landings on clear, level ground a few steps from each mouth,
   facing away from it, clear of encounters.
   The asset check (`cargo run --locked -p plutonian-assets`) confirms
   each landing has ground beneath it and room to stand
   in the destination's collision scenes.
7. Compare the finished Area against the size budget in
   [residency baseline](residency_baseline.md) at realistic population.

## Data-only outdoor example

Example Reach reuses the terrain of Trapper's Ridge at a different origin.
To try it, add both records below to a copy of the Area catalog.
Put the first record in the `areas` list.

```ron
(
    id: "authoring_example_reach",
    hud_label: "EXAMPLE REACH",
    kind: Outdoor,
    origin: (400.0, 0.0, 481.0),
    scenes: [
        (visual: "models/trapper_ridge.glb", collision: "models/trapper_ridge_collision.glb"),
    ],
    backdrop: Some((model: "models/outpost.glb", center_local: (100.0, 0.0, 15.0))),
    lighting: surface_trail,
    map_sheet: true,
    beds: [
        (id: "authoring_example_bed", name: "Example camp bed", anchor_local: (88.8, 7.64, -26.0), arrival_offset: (1.2, 0.6, 0.6)),
    ],
    point_lights: [
        (profile: "nivalis_lantern_amber", position_local: (98.0, 10.0, -14.0), lumens: 18000.0, range_m: 9.0, name: Some("Example camp lantern")),
    ],
    stations: [
        (kind: CraftingStation, ground_local: (101.6, 7.0, -26.0)),
        (kind: CookingPot, ground_local: (98.0, 7.0, -14.0)),
    ],
),
```

Author every coordinate in its owning Area's local metres;
do not add the Area's `origin` yourself.
The resolved world points below are for debugging only,
so a log line or test failure can be matched to the authored value.
For the bed, anchor `(88.8, 7.64, -26.0)` resolves to
world position `(488.8, 7.64, 455.0)`,
and its arrival offset `(1.2, 0.6, 0.6)` then resolves to
`(490.0, 8.24, 455.6)`.

Put the second record in the `transitions` list.
It connects the turnoff mast near the Trapper's Ridge pass in Nivalis Basin
to a hatch in Example Reach.

```ron
(
    id: "example_reach_pass",
    ends: [
        (
            area: "nivalis_basin",
            portal: "example_reach_entrance",
            landing_local: (0.0, 3.0, 0.0),
            yaw: -1.5707964,
            mouth: (
                anchor_local: (-82.4, -1.46, 476.4),
                name: "Example Reach turnoff",
                label: "Travel to Example Reach",
                obstruction: Passage,
                visual: Scene,
            ),
        ),
        (
            area: "authoring_example_reach",
            portal: "example_reach_exit",
            landing_local: (-87.4, 1.54, 476.4),
            yaw: 1.5707964,
            mouth: (
                anchor_local: (-5.4, 0.0, 0.0),
                name: "Example Reach return hatch",
                label: "Return to Nivalis Basin",
                obstruction: Passage,
                visual: Hatch,
            ),
        ),
    ],
),
```

Each end's `anchor_local` is in the Area named on that end.
Its `landing_local` is in the opposite Area, the destination.
Author both as written; neither `origin` is added by the author.
For debugging, travel from Nivalis Basin probes for ground
at world `(400.0, 3.0, 481.0)` in Example Reach,
where the return hatch stands at world `(394.6, 0.0, 481.0)`.
The return trip resolves its probe to world `(-87.4, 1.54, 476.4)`,
because Nivalis Basin's shipped `origin` is zero —
the authored `landing_local` still reads the same either way.

`Scene` uses the existing mast as the visual marker.
`Hatch` adds a lid, ring and handle.
Omitting `gate` leaves both directions open.
The Old Relay's inspection and story effects belong to its specific route,
so reusing the hatch visual here triggers neither.

## Verification

Run `cargo run --locked -p plutonian-validate`:
a definition missing a required fact fails there,
naming the Area and the field, before the game ever starts.
Run `cargo run --locked -p plutonian-assets` for the scene and landing checks.
After a geometry or `origin` change, regenerate the navigation meshes
and verify them as described in [placing content](world-placements.md#navigation-data).
Then walk both directions of every new transition and check arrival headings,
blocked-landing rollback, checkpoint load at each bed in the Area,
and sleep renewal.

Falling outside the map needs no per-Area setup:
the bounds come from the Area's own terrain colliders,
and recovery returns the player to the entry point for the current visit.
After loading a checkpoint, that entry point is the saved bed;
during a visit reached through a transition, it is the transition landing.
Recovery logs the Area and position.
