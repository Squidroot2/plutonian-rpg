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
  a distinct mechanical space — such as Surface or the Old Relay —
  that drives respawn state, interaction, dialogue, and the active map context.
  Moving between Areas changes the active map context
  even when both scenes are already resident in the world
  (for example, when the Old Relay interior is prepared during loading
  and the player transfers via the hatch or exit).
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
- **The Listening Flats versus the crossing:**
  the Listening Flats is a **Region** on the surface — a broad bounded zone
  whose name appears on the HUD while the player is inside it,
  with no map pin or XP of its own.
  The crossing is a **Location** inside that space — a specific point of interest
  that is discovered once, awards XP, and appears on the map sheet.

A location is a destination you travel to, not a building inside a settlement.
The first roster is Nivalis, the Old Relay, Hushcap Caverns,
South Basin, the worm nest, and the crossing.
Buildings inside a settlement — the Barracks, for example — are not separate discoveries.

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
  (such as `THE OLD RELAY`,
  or a future interior Area such as the Worm Nest Area,
  while the surface worm nest discovery remains a separate Location).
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
  Waystone trails are world-only navigation features,
  not Landmarks:
  they guide the player in the world itself,
  do not appear on the map sheet,
  and should not be classified or stored as Landmarks.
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

## Follow-ups

Implementing this design (tracked under #412) implies the following code and documentation updates:

- **HUD Regions and Area fallback:**
  replace the ad-hoc `surface_location` checks in `src/crossing.rs`, `src/cave.rs`, and `src/worm.rs`
  with catalog-authored Regions evaluated from the active `Area` and player position,
  add the bounded Nivalis settlement Region so outer shelf and trails fall back to `SURFACE`,
  and move fallback display names onto `Area` itself (including `SURFACE`, `THE OLD RELAY`, and future Areas such as #397's Worm Nest Area).
- **World-only waystones:**
  remove `WaystoneTrail` from `LandmarkKind` in `src/content/locations.rs`
  and from `landmarks` in `data/locations/catalog.location.ron`
  (moving trail placement data to world-only configuration if still needed in-world),
  remove the special-case `WaystoneTrail` skip/filter in `src/ui/map_ui.rs` (`Projection::new` and `spawn_surface`),
  and update the map test in `src/ui/map_ui.rs` so it no longer needs an exception for `WaystoneTrail`.
- **Authoring documentation:**
  update `docs/design/gameplay-data.md` to document Region authoring in `data/locations/catalog.location.ron`
  and the separation of world-only waystones from Landmarks.
- **Player guide:**
  update `docs/guide/guide.md` once the Region/Surface HUD behavior and map updates ship
  so it explains the HUD current-place label alongside the Map tab.
