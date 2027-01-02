# Locations and the Map

## Purpose

Locations are the places a player discovers by travelling to them,
and the map is the record of where they have been.
The map helps the player reason about the world's shape rather than navigating for them;
moment-to-moment orientation comes from the permanent HUD compass and visible world landmarks.

## World geography terminology

World geography separates four distinct concepts:

- **Landmark** (*What visible or structural feature can I orient by on the map?*):
  a navigational reference charted on its Area's [sheet](#sheets) as soon as that sheet is known
  (such as the beacon, the Relay hatch, or the escarpments),
  with no discovery flag or XP.
- **Location** (*Where have I been?*):
  a discoverable point of interest within an Area.
  Entering its catalog radius reveals its pin and name on the map
  and awards one-time discovery XP.
  Nivalis starts discovered.
- **Area** (*Which mechanical space am I in?*):
  a distinct mechanical space driving residency, respawning, interactions, and active map context
  (see [area-residency.md](area-residency.md)).
  Only one Area is resident at a time, and each Area owns a fallback HUD display name.
  An **outdoor Area** is a large piece of the map, such as Nivalis Basin, Clara Abbey's high ice or the Trapper's Ridge.
  An **interior Area** is an enclosed space entered from another Area.
- **Region** (*Where am I right now on the HUD?*):
  a named, bounded zone within an Area that supplies the HUD place label
  and can influence local lighting.
  Regions are evaluated from the active Area and player position —
  using elevation bounds for vertically stacked spaces like caverns
  and the first match in catalog order where zones overlap —
  and carry no saved state, map reveal, or XP.
  A Region is never a separate piece of the world;
  use "outdoor Area" for that.

Two pairs illustrate why these roles stay separate:

- **The Relay hatch versus the Old Relay:**
  the hatch in Nivalis is a Landmark, charted from the start because its sheet is;
  the Old Relay interior is a separate Area and a discoverable Location that pays XP on entry.
- **The Listening Flats versus the overlook:**
  the Listening Flats is a broad Region of Nivalis Basin shown on the HUD;
  the overlook is a specific Location inside it (sharing its trigger across cliff lip and valley floor)
  that awards discovery XP and gains a map pin.

Locations represent destinations rather than individual buildings inside a settlement.
The Crossing Inn is a Location in Nivalis Basin, while the locked cellar beneath its storeroom is a separate Area
with no second Location or discovery reward of its own.

## The map and orientation

The map is a schematic projected directly from catalog coordinates
so it can never disagree with the world,
aligned to the exact same north as the HUD compass.
Landmarks appear with their sheet (waystone trails stay world-only to avoid map clutter),
while Locations appear only once discovered.

There is **no player dot** on the map.
Navigation relies on reading the compass alongside distinctive world landmarks —
such as South Basin's glowing mushroom formation,
whose tall bioluminescent sightline anchors orientation across the basin toward the caverns.
To help players orient during an outing without revealing live coordinates,
the map names the last Location discovered on the current outing;
this anchor is not saved and clears on sleep, since the next outing begins at a known bed.

### Sheets

Every outdoor Area has its own sheet, and all of them have equal standing.
The map tab shows one sheet at a time at a readable size, with a list of known sheets to choose from.
One combined chart would shrink every place as the world grew,
and its empty space would show where undiscovered Areas lie.

- **Which sheets are known:**
  Nivalis Basin is known from the start.
  Any other sheet joins the list once the player enters its Area,
  since the HUD names the Area from the first step.
  Until then the map does not mention it, count it or leave a gap for it.
  Its Landmarks are charted at once, while its Locations still wait to be discovered.
- **Which sheet opens first:**
  the map opens on the sheet for the player's current Area.
  Inside an interior without a sheet, it opens on the outdoor Area that holds the entrance.
  If the player has never entered that outdoor Area, it opens on Nivalis Basin
  rather than reveal it.
  This shows no more than the HUD place label already does, so it is not a player dot.
- **How sheets connect:**
  a border mark sits where the way through leaves the sheet and names the neighbor.
  Choosing the mark turns to that sheet.
  It appears on both sheets once both are known.
  Neighbors share north and one [world frame](area-residency.md#laying-out-neighbors),
  so a way out at the south of one sheet enters at the north of the next.
- **Interiors:**
  an interior is listed by name under the outdoor Area that holds its entrance, once it is discovered.
  A large interior can have a sheet of its own when its layout is worth charting.
  That sheet joins the list once the player enters the interior,
  in the same place under its outdoor Area.
  The [methane mine](methane-mine.md) has one, with a border mark at each of its two ways out,
  and so do the [Tholin Burrow](snare-site.md#inside-the-burrow)
  and [The Ice Vault](clan-hideouts.md#1-the-ice-vault-northeast-shelf--lower-clan-band).

The map tab also displays the current date in the six-day Plutonian week,
derived from the same day counter used by sleep and checkpoints.

## Compass pins

The HUD compass pins discovered Locations in the player's current Area at their horizontal bearing.
Places in other Areas have no pins, even when their direction is known.
Locations outside the visible arc are dropped rather than clamped to the edges,
keeping the strip strictly about what lies ahead.
Each Location kind uses a distinct silhouette that scales subtly with distance
to convey relative proximity without acting as a rangefinder.

Only the single focused Location closest to the compass pointer is named below the strip
so labels never crowd the heading.
Undiscovered Locations are excluded entirely,
and quest markers never appear on the compass:
finding an objective remains a matter of reading directions and landmarks.

## Discovery rewards and persistence

Discovering a Location awards one-time XP paid in full without kill-style level falloff.
Amounts are tuned to reward exploration itself —
roughly a small quest's worth of XP for a major place, and less for a minor one.
Discovery triggers show a unified discovery-and-XP notice.

All Landmark, Location, and Region definitions — coordinates, radii, kinds, and XP values —
live in `data/locations/catalog.location.ron`.
A Location's discovery center is authored in its Area's local metres,
so it moves with the Area's `origin`.
Region bounds and height limits (`bounds_local`, `min_y_local`, `max_y_local`) are local the same way.
That local frame is the authoring frame in every Area, outdoor included;
discovery, Region labels, compass bearings and map placement then resolve
the authored points into the one shared world frame neighbors keep between sheets.
The discovered Location set is saved in [bed checkpoints](saves.md),
so discoveries made after the last save are lost on combat death just like XP.
The set of Areas the player has entered is saved beside it and follows the same rule.
