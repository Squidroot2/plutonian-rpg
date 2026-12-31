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
   the world-space `origin` its scenes are placed at,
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
   Beds, crafting stations, point lights, and generic portal mouths are
   spawned from Area records by shared code.
   They need no Area-specific plugin or observer.
   Add Rust only when the Area has a unique mechanic,
   such as the Abbey's readable hunting note or the Ridge's stateful snare rig.
   Keep those hooks keyed to the relevant `AreaId` constant.
   Terrain loading, navigation, default lighting, renewal, live records,
   map sheets, and fallback HUD labels follow the definition without new code.
5. Place content by key in the other catalogs:
   Locations, Landmarks and Regions in `data/locations/catalog.location.ron`,
   placements in `data/world/catalog.placement.ron`,
   and NPC homes in `data/npcs/catalog.npc.ron`.
   Those records use world-space positions;
   Area fixture records use local metres and add the Area's `origin`.
   See [placing content](world-placements.md) for the coordinate distinction.
   Renewal applies to every Area by key, so nothing per-Area is declared there.
6. Place both landings on clear, level ground a few steps from each mouth,
   facing away from it, clear of encounters.
   The asset check (`cargo run --locked -p plutonian-assets`) confirms
   each landing has ground beneath it and room to stand
   in the destination's collision scenes.
7. Compare the finished Area against the size budget in
   [residency baseline](residency_baseline.md) at realistic population.

## Data-only outdoor example

The test-only [example Area and pass](../../src/headless/fixtures/data_only_area.ron)
reuses the Ridge terrain and collision pair,
the shipped `surface_trail` lighting profile,
and the outpost backdrop.
Its authored records include a checkpoint bed, a bench, a cooking pot,
a point light, and two generic mouths.
The example is added to a copy of the shipped Area catalog before validation
and before the headless game boots it.

An excerpt of its Area record is:

```ron
(
    id: "authoring_example_reach",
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
)
```

The origin adds to each local fixture coordinate.
For the bed, anchor `(88.8, 7.64, -26.0)` resolves to
world position `(488.8, 7.64, 455.0)`.
Its arrival offset `(1.2, 0.6, 0.6)` resolves to
`(490.0, 8.24, 455.6)`.
Changing the RON origin moves these fixtures and the transition landing together.

## Verification

Run `cargo run --locked -p plutonian-validate`:
a definition missing a required fact fails there,
naming the Area and the field, before the game ever starts.
Run `cargo run --locked -p plutonian-assets` for the scene and landing checks.
Then walk both directions of every new transition in a headless scenario:
arrival headings, blocked-landing rollback, checkpoint load at any bed
in the Area, and sleep renewal all follow the shared paths above.
The example is exercised by
`cargo test --locked -p plutonian-rpg a_data_only_area_uses_the_catalog_for_pass_fixtures_crafting_sleep_and_reentry`.

Falling outside the map needs no per-Area setup:
the bounds come from the Area's own terrain colliders,
and recovery returns the player to the entry point for the current visit.
After loading a checkpoint, that entry point is the saved bed;
during a visit reached through a transition, it is the transition landing.
Recovery logs the Area and position.
