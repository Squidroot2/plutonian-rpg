# Locations and the Map

## Purpose

Locations are the places a player discovers by travelling to them,
and the map is the record of where they have been.
The map helps the player reason about the world's shape rather than navigating for them;
moment-to-moment orientation comes from the permanent HUD compass and visible world landmarks.

## World geography terminology

World geography separates four distinct concepts:

- **Landmark** (*What visible or structural feature can I orient by on the map?*):
  a charted navigational reference visible on the map from the start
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
- **Region** (*Where am I right now on the HUD?*):
  a named, bounded zone within an Area that supplies the HUD place label
  and can influence local lighting.
  Regions are evaluated from the active Area and player position —
  using elevation bounds for vertically stacked spaces like caverns
  and the first match in catalog order where zones overlap —
  and carry no saved state, map reveal, or XP.

[Cells](cells.md) partition an Area for the engine independently of these geographic concepts.
Region edits never change streaming ownership.

Two pairs illustrate why these roles stay separate:

- **The Relay hatch versus the Old Relay:**
  the surface hatch is a Landmark charted from the start;
  the Old Relay interior is a separate Area and a discoverable Location that pays XP on entry.
- **The Listening Flats versus the overlook:**
  the Listening Flats is a broad Surface Region shown on the HUD;
  the overlook is a specific Location inside it (sharing its trigger across cliff lip and valley floor)
  that awards discovery XP and gains a map pin.

Locations represent destinations rather than individual buildings inside a settlement.
The Crossing Inn is a Surface Location, while the locked cellar beneath its storeroom is a separate Area
with no second Location or discovery reward of its own.

## The map and orientation

The map is a schematic projected directly from catalog coordinates
so it can never disagree with the world,
aligned to the exact same north as the HUD compass.
Landmarks appear from the start (waystone trails stay world-only to avoid map clutter),
while Locations appear only once discovered.

There is **no player dot** on the map.
Navigation relies on reading the compass alongside distinctive world landmarks —
such as South Basin's glowing mushroom formation,
whose tall bioluminescent sightline anchors orientation across the basin toward the caverns.
To help players orient during an outing without revealing live coordinates,
the map names the last Location discovered on the current outing;
this anchor is not saved and clears on sleep, since the next outing begins at a known bed.

Separate Areas cannot be projected meaningfully onto the Surface sheet,
so the map tab displays the Surface as the main sheet
and gives other Areas their own place on the same tab.
Outlying regions like [Clara Abbey](monastery.md) get a sheet of their own beside it,
which appears with the first discovery there so the map never gives the place away.
Interior Areas like the Old Relay are listed by name.
The map tab also displays the current date in the six-day Plutonian week,
derived from the same day counter used by sleep and checkpoints.

## Compass pins

The HUD compass pins discovered Locations in the player's current Area at their horizontal bearing.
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
The discovered Location set is saved in [bed checkpoints](saves.md),
so discoveries made after the last save are lost on combat death just like XP.
