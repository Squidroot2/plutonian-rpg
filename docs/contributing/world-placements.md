# Placing content in the world

Edit the [world placement catalog](../../data/world/catalog.placement.ron).
Give a pickup or encounter a stable ID in its own namespace,
choose the Area and supply its position in meters.
A pickup's, encounter's or NPC placement's `position_local` is relative to its Area's `origin`,
as is the horizontal `position_local` of a patrol `Point` stop, relative to the route's Area.
A pickup's height is only where the ground probe starts.
A Clan encounter's height is its floor, and the spawner adds the fighter's ground offset.
Sawjaw chambers are authored the same way,
in `chamber_local`, `flight_xz_local`, `min_y_local`, `max_y_local` and `floor_y_local`.
Other placement positions in this catalog are already in world space,
so the Area's `origin` is not added to them.
Beds, stations, point lights, transition mouth anchors, and destination landing
probes in the Area catalog instead use local metres relative to their Area's origin.
See the [Area guide](adding-an-area.md) for an example of the conversion.
For example, a new entry in `pickups` can look like this:

```ron
(id: "ridge_supply", area: "nivalis_basin", position_local: (-12.5, 2.0, 30.0),
 stack: (item: "battery", quantity: 1)),
```

Check ground clearance in the game.
Keep the ID when adjusting the position.
Guard posts use their Nivalis Basin home and share the encounter ID namespace.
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

## Verification

Run `cargo run --locked -p plutonian-validate` for catalog checks.
