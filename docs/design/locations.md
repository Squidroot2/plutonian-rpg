# Locations and the Map

## Purpose

Locations are the places a player discovers by travelling to them, and the
map is the record of where they have been. The map helps the player reason
about the world's shape; it does not navigate for them. Orientation in the
world itself comes from the permanent HUD compass and from distinctive
landmarks the player can see.

## World geography terminology

World geography uses four distinct concepts,
each answering a different question for the player and the game:

- **Landmark** (*What visible or structural feature can I orient by on the map?*):
  a charted navigational reference visible on the map sheet from the first opening,
  such as the beacon, the Relay hatch, or the escarpments.
  Landmarks live in the locations catalog,
  have no discovery flag,
  and award no XP.
- **Location** (*Where have I been?*):
  a discoverable point of interest within an Area.
  Its catalog entry provides its Area, discovery position, radius, and one-time XP reward.
  Discovering a Location reveals its pin and name on the map sheet
  and pays XP once under the existing discovery rules.
  Nivalis begins known.
- **Area** (*Which mechanical map space am I in?*):
  a distinct mechanical space
  that drives respawn state, interaction, dialogue, and the active map context.
  Only the player's current Area is spawned.
  A successful transfer through a hatch, burrow entrance, or exit replaces the resident Area
  and changes the active map context together.
  See [Active Area residency](area-residency.md) for how the world is restored on entry.
  Each Area owns its fallback HUD display name.
- **Region** (*Where am I right now on the HUD?*):
  a named, bounded part of one Area used only to label the player's current place on the HUD.
  A Region is derived from the active Area and current player position;
  it has no saved state, map reveal, or XP reward.

Two pairs illustrate why these roles stay separate:

- **The Relay hatch versus the Old Relay:**
  the hatch on the surface is a **Landmark** — charted on the surface map from the start
  so the player can orient toward it, with no discovery or XP.
  The Old Relay interior is a separate **Area** and a **Location** within that Area;
  entering it switches the active map context and triggers discovery and XP for the interior.
- **The Listening Flats versus the overlook:**
  the Listening Flats is a **Region** on the surface — a broad bounded zone
  whose name appears on the HUD while the player is inside it,
  with no map pin or XP of its own.
  The overlook is a **Location** inside that space — a specific point of interest
  that is discovered once, awards XP, and appears on the map sheet.

A location is a destination you travel to, not a building inside a settlement.
The first roster is Nivalis, the Old Relay, Hushcap Caverns,
the worm nest, the overlook, and the crossing inn.
The overlook stands on a cliff above the Listening Flats valley.
The cliff lip and the valley below share a discovery
so a jump past the markers cannot skip the encounter.
Buildings inside a settlement — the Barracks, for example — are not separate discoveries.
The crossing inn is a second Surface stop reached by a long stretch of road beyond the overlook spur.
It awards discovery XP and appears on the Surface map after the player reaches it.
The innkeeper shares travelers’ sightings,
and the inn has separate bedrooms for the player, the auditor, and the keeper.
The cellar below the storeroom hatch is its own Area,
entered only with the keeper’s key.
It has no Location of its own,
so the inn remains the single Surface discovery
and the cellar pays no second discovery reward.

## HUD current-place labels and Regions

The HUD displays a single current-place label derived from the active `Area`
and the player's current position:

- **Inside a Region:**
  the HUD shows that Region's display label.
- **On unnamed Surface ground:**
  when no Surface Region matches the player's position,
  the HUD falls back to the Surface Area's display name (`SURFACE`).
- **Inside an Area without Regions:**
  the HUD shows that Area's display name
  (such as `THE OLD RELAY` or `THE WORM NEST` for the underground interior,
  while the surface `worm_nest` Region displays `WORM NEST`
  and its surface Location pin and discovery reward remain on the Surface Area).
- **After an Area transfer or save load:**
  because the label is derived every time from the active `Area` and player position
  with no saved Region state,
  transferring between Areas or loading a checkpoint immediately shows the matching Region or Area fallback label.

`OUTPOST / NIVALIS` is the HUD label for a bounded settlement Region on the surface,
covering Nivalis's inhabited ground and immediate approaches.
The outer shelf and trails outside that footprint do not belong to the Nivalis Region
and fall back to `SURFACE`.

The existing named surface zones — South Basin, Hushcap Caverns,
the Listening Flats, and the surface worm nest — remain Regions on the Surface Area.
Where spaces are stacked vertically or overlap horizontally,
Region evaluation must resolve to one deterministic label:

- **Vertical separation:**
  underground or vaulted Regions such as Hushcap Caverns include elevation bounds
  so the cavern label applies inside the cave
  without overriding the surface terrain above it.
- **Overlap precedence:**
  Regions are evaluated in a defined specificity or priority order
  so any overlap between adjacent or nested Regions picks a single consistent label.

### Boundary authoring and Area label ownership

Region definitions — their owning Area, display label, bounds, and evaluation order —
belong in data alongside the locations catalog
(rather than scattered across unrelated gameplay modules).
Exact boundary coordinates and tuning constants stay in data or code,
not in this design document.
Area fallback display names are owned by the `Area` definition itself
so every Area has a single authoritative label when no Region matches.

## Discovery and its reward

Discovering a location awards XP, paid in full like quest XP. Locations
are finite and one-time, so there is nothing for a kill-style level
falloff to bite on. The amount is per location, defined in the catalog.

The intent the amounts should serve: discovery rewards the exploring
itself — a major place is worth roughly a small quest's worth of XP, a
minor place less. The exact amounts live in the catalog as tuning, not
in this document.

## The map tab

The map is a schematic drawn from the catalog data: each location's world
position projected onto the sheet, so the map can never disagree with the
world and a new location appears by adding a catalog row. The sheet's
north is the HUD compass's north — if the projection and the compass
disagreed about north, the whole orientation scheme would break.

There are two kinds of marks on the sheet:

- **Landmarks** such as the beacon, the Relay hatch, and the escarpments
  are visible on the map from the start.
  (Note: Waystone trails are world-only navigation features,
  not Landmarks. 
  Treating them as landmarks clutters up the map)
- **Locations** are the named places. A location's pin and name appear
  only when it is discovered. Some places are both a landmark and a
  location (the Old Relay); some locations have no far-visible landmark
  at all (the worm nest) and simply do not exist on the map until the
  player finds them.

There is **no player dot** on the map. The player navigates by the
permanent HUD compass plus distinctive landmarks — the same pairing as a
hardcore mode that removes the player marker and stays navigable on
compass plus landmarks. An option to hide the compass for hardcore
players is a named later lever, not part of this design.

The map tab names the last place discovered on the current outing.
This gives the player a known landmark to orient from while exploring,
without reporting their position.
Both kinds of bed sleep clear this anchor:
the next outing starts at a known place, the bed.
The anchor is not saved;
the discovered places themselves remain on the map.

The Old Relay is an interior space, so projecting it onto the surface
sheet would be geometrically meaningless. There is one map tab: the
surface as the main sheet, the Relay as a separate panel on the same
tab. Future areas can get panels the same way.

This design makes the landmarks themselves load-bearing: the world needs
distinctive ones for the scheme to work. The glowing-mushroom landmark
(issue #25) is worth more than decoration under this design.

The map tab also shows the live date from the six-day Plutonian week
(for example `Pluna · Day 1` or `Kerros · Day 10`),
alongside all six weekday names in order with the current day highlighted.
That display is derived from the same shared conversion used for the active clock and saved snapshots,
without changing the underlying zero-based day counter or save format.

## Compass pins

The compass strip pins each discovered location in the player's current area
at its horizontal bearing from the player.
A location off the visible arc is dropped, not clamped to an edge,
so the strip only ever shows what is ahead.
A location at zero horizontal distance has no bearing and gets no pin.

Each kind of place has its own silhouette,
so the strip says what lies ahead before the name is read.
The kind is authored with the location in the catalog.
Icons shrink a little with distance, within bounds that keep every silhouette legible:
enough to rank two pins at a glance without becoming a rangefinder.

Only the focused place is named, below the strip,
while its bearing sits close to the pointer.
Naming every pin would crowd the strip and compete with the region label.
The focus goes to the bearing closest to the pointer.
Near-equal bearings count as tied,
so that the nearer place wins rather than a difference too small to see;
a stable location ID settles what is left,
so closely aligned places always resolve the same way.
The tie width and focus tolerance are named constants in `src/ui/compass.rs`;
overlapping pins stack in that same order.
The pins have their own row under the direction marks to keep the heading readable.

The pins extend the map's rule to the HUD:
an undiscovered location leaves no trace,
so hidden places are filtered out before layout
rather than hidden after it.
Quest markers are excluded by design,
and tracking a quest changes nothing on the strip;
finding the way to an objective stays a matter of reading directions and landmarks.

The pins follow the live discovery set rather than holding their own copy,
so restoring a checkpoint removes a later discovery's pin with no extra bookkeeping.

## Discovery, presentation, and saves

- **Trigger:** discovery fires when the player enters the radius around a catalog point
  in that location's area.
  The catalog sets the radius:
  a settlement gets a generous one,
  while the nest gets a tight one.
- **Presentation:** a "Discovered: <place>" notice, with the XP folded
  into the existing XP-notice pattern rather than a second line style.
- **Start state:** Nivalis begins discovered — the player wakes up
  there; discovering home would be odd.
- **Save:** the discovered set is checkpoint state — a discovery made
  after the last bed save is lost on death, same as XP. Expect one save
  version bump, taken by the first implementation issue that needs it.
