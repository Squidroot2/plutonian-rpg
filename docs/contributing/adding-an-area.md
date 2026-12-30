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
   Spawn it from its fixture observer with `spawn_checkpoint_bed`.
   Saves store the `id`, so renaming one retires every save made there.
   Area-specific fixtures (gates, lights, encounters with their own
   spawn logic) keep their Rust observers keyed to the new `AreaId` constant,
   following the pattern of the existing Areas.
   Everything generic — terrain loading and readiness, navigation,
   lighting defaults, renewal, live records, map sheets, HUD fallback labels —
   follows the definition with no new code.
5. Place content by key in the other catalogs:
   Locations, Landmarks and Regions in `data/locations/catalog.location.ron`,
   placements in `data/world/catalog.placement.ron`,
   and NPC homes in `data/npcs/catalog.npc.ron`,
   each with `area: "your_area_key"`.
   Renewal applies to every Area by key, so nothing per-Area is declared there.
6. Place both landings on clear, level ground a few steps from each mouth,
   facing away from it, clear of encounters.
   The asset check (`cargo run --locked -p plutonian-assets`) confirms
   each landing has ground beneath it and room to stand
   in the destination's collision scenes.
7. Compare the finished Area against the size budget in
   [residency baseline](residency_baseline.md) at realistic population.

## Verification

Run `cargo run --locked -p plutonian-validate`:
a definition missing a required fact fails there,
naming the Area and the field, before the game ever starts.
Run `cargo run --locked -p plutonian-assets` for the scene and landing checks.
Then walk both directions of every new transition in a headless scenario:
arrival headings, blocked-landing rollback, checkpoint load at any bed
in the Area, and sleep renewal all follow the shared paths above.

Falling outside the map needs no per-Area setup:
the bounds come from the Area's own terrain colliders,
and recovery returns the player to where they entered the Area
(a transition landing, a checkpoint bed, or the start of a new run)
and logs the Area and position.
