# Locations and the Map

## Purpose

Locations are the places a player discovers by travelling to them, and the
map is the record of where they have been. The map helps the player reason
about the world's shape; it does not navigate for them. Orientation in the
world itself comes from the permanent HUD compass and from distinctive
landmarks the player can see.

## Locations are not areas

Areas are the game's mechanical spaces — the surface and each dungeon
interior — and the `Area` enum drives respawn state, interaction, and
dialogue for them. Locations are a finer,
player-facing grain: Nivalis, the Hushcap Caverns, and the worm nest are
all Surface mechanically, but they are distinct places a player discovers.
Locations live in their own catalog (`data/locations/...`, in the house
RON pattern), not as an extension of `Area`.

A location is a destination you travel to, not a building inside a
settlement. The first roster is Nivalis, the Old Relay, Hushcap Caverns,
South Basin, the worm nest, and the crossing. Buildings inside a settlement
— the Barracks, for example — are not separate discoveries.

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

- **Landmarks** are orientation furniture the player can see in the world
  from a distance — the beacon, the Relay hatch, the waystone trail, the
  escarpments. They are drawn on the map from the start, because hiding
  them would be the map knowing less than the player's own eyes.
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

The map tab is also the natural home for the day counter from issue
#232 (six named days, visible somewhere in the player menu) — that is a
connection to note, not part of this design.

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
