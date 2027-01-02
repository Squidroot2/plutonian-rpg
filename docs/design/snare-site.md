# The Trapper's Camp and the Clan Snare Site

After debriefing the auditor at the [Crossing Inn](crossing.md) with the Overseer's notes
from the [Methane Mine](methane-mine.md),
the main quest branches outward from the inn in a new direction toward a **Clan light-snare site**
fueled by the mined methane.
Before sending the player into that fortified installation,
the auditor directs the player to a frontier contact — a veteran **Trapper**
who specializes in crafting **bombs, traps, and ammunition** (see [Consumables](consumables.md) and [Crafting](crafting.md)).

This chapter weaves together three elements:
a new sighting of the strange light that sharpens the central mystery,
hands-on preparation with new world materials and explosive crafting,
and a consequential strike to destroy the Clan's fueled snare rig with a crafted **Methane Bomb**.

## Geography, crossroads branch, and Area boundary

Rather than extending past [Clara Abbey](monastery.md) in a single straight line,
this region branches off from the [Crossing Inn](crossing.md) along a **separate pass**,
turning the inn into a true frontier crossroads hub with the auditor at its center.

The region is a **separate Area** under [active Area residency](area-residency.md),
entered through a discrete transfer from the Crossing Inn's perimeter:

- **Own Area, lighting mood, and map sheet:**
  keeping the region its own Area bounds Nivalis Basin navigation and rendering,
  gives the fractured high-ice terrain and thawed pitch vents their own lighting mood,
  and adds its own [map sheet](locations.md#sheets).
- **Landmarks and Regions:**
  wayfinding relies on visible landmarks and HUD Regions rather than quest markers —
  the glow of the Trapper's camp ahead along the approach ridge,
  the mouth of a nearby **Tholin Burrow** venting warm dark amber-red pitch a short distance off the camp,
  and the Clan's hauled-methane sled tracks and distant snare pylons marking the fortified site beyond.
- **Discoverable Locations:**
  the Trapper's camp, the Tholin Burrow, and the Clan snare site register as discoverable Locations under [locations.md](locations.md),
  awarding one-time discovery XP and revealing their map pins and compass headings once found.

![The branch east of the inn, the approach, the camp, and the burrow mouth](images/trapper-ridge-camp.jpg)

![The haul trail, the basin gate, and the snare rig intact and shattered](images/trapper-ridge-snare.jpg)

The land and its one-time hovering light are in place:
the pass, both ends of the approach, the camp's cot, station and material sources,
the burrow and its colony, and the snare basin with its intact rig.
Still to come are the Trapper, garrison and rig destruction ([#1140](https://github.com/Squidroot2/plutonian-rpg/issues/1140)).

## The hovering light above the Trapper's camp

As the player first approaches the Trapper's camp along the outer ridge,
a **strange light** floats quietly above the camp.
The moment the player closes in,
the light **darts away behind cover** along the ridge and cannot be seen again.

![The strange light hovering from the outer ridge, approaching the camp, darting across the skyline, and gone behind cover](images/trapper-ridge-light.jpg)

- **One-time world sighting:**
  the encounter happens once on the player's first approach to the camp
  and never replays on later visits, reloads, or Area re-entries once witnessed.
- **No combat, no sermon:**
  the light neither attacks nor speaks;
  its silent retreat reinforces the eerie restraint established on the overlook ([Story.md](Story.md))
  and gives the player and Trapper an immediate shared observation to discuss.

## The Trapper and his camp

The auditor's contact is a seasoned frontier **Trapper** who lives off the deep ice
and tracks both creatures and Clan movements across the shelf.
Characters with the past-tense `Trapper` [background](backgrounds.md)
receive quiet acknowledgment in dialogue without skipping quest steps.

His camp sits on a sheltered ledge along the approach and serves as a self-sufficient staging post:

- **Open shelter cot:**
  a [checkpoint bed](saves.md) open to the player from arrival with no quest or fee,
  remaining usable even if the Trapper dies.
- **Crafting station:**
  allows crafting ammunition, bombs, and traps on site without trekking back to Nivalis.
- **Specialist shop:**
  stocks finished bombs, traps, methane pouches, and frontier crafting components
  (including **Basalt Cord**, **Tholin Resin**, **Frost Crystal**, scrap, and methane ice)
  under [shops.md](shops.md).
- **Nearby renewing material sources and the Tholin Burrow:**
  a **methane ice seam** and salvageable **scrap** sit within reach of the camp,
  while a short walk away lies **the Tholin Burrow** —
  a compact interior burrow Area (under [active Area residency](area-residency.md)) cut around warm thawed pitch vents.
  Its warm passages hold renewing **tholin resin** vents and **frost crystal** seams
  guarded by a small colony of disposable **Centiworms** (see [Worm Nest](worm-nest.md) and [Enemies](enemies.md)),
  providing a second renewable frontier source of **centiworm chitin** for Jaw Traps
  alongside local bomb and trap ingredients,
  and giving the player a nearby hunting ground to test bombs and traps before marching on the snare site.
  Burrow creatures renew on the burrow's independent quiet-days clock (`RESPAWN_DAYS`),
  while material outcrops regrow `RESPAWN_DAYS` after each is gathered, with no kills needed,
  so the player can always gather and craft a **Methane Bomb**
  without depending on Tovan's shop or any NPC staying alive.

### Inside the burrow

One passage leads down from the mouth to a chamber whose roof rests on a pitch-veined column.
From there a short way west ends in a blue pocket of frost crystal,
and a bent passage north-east drops to the deep vents.
Amber marks resin and cold blue marks crystal, so either can be found by its light without a lantern.

Each Centiworm waits round a corner, out of sight of the way in:
in an alcove off the entry passage, beside the pocket's mouth,
on the outside of the bend, and behind the spur that shuts off the deep vents.
The burrow has its own map sheet, with a border mark back to the Ridge.

![The burrow mouth, the vent chamber, the crystal pocket, and the deep vents](images/tholin-burrow-rooms.jpg)

![A Centiworm rearing to bite, a resin vent, the way out, and the burrow's map sheet](images/tholin-burrow-hunt.jpg)

### Dialogue on the light and the preparation quest

Meeting the Trapper begins with a brief exchange about the light that just darted off above his camp —
a tracker's grounded observation that predators circle downwind and leave tracks,
whereas these lights linger near warm camps and slip away without touching a single wire —
before he gets down to business.

Before sending the player to assault the Clan's snare site,
the Trapper gives a compact **ingredient-gathering and crafting quest**:

1. **Teach the foundational recipes:**
   the Trapper teaches the **Methane Bomb** recipe
   (and teaches the existing **Methane Pouch** recipe to any character who does not already know it,
   keeping the single-track ammunition economy in [ranged-weapons.md](ranged-weapons.md)).
   His broader catalog of recipes — **Frost Bomb**, **Jaw Trap**, and **Methane Trip Mine** —
   becomes available through his dialogue and specialist shop
   so players can expand their field kit using the new world materials (see [Consumables](consumables.md) and [Crafting](crafting.md)).
2. **Gather local ingredients and craft a Methane Bomb:**
   heading into the nearby **Tholin Burrow** for **tholin resin** (braving its Centiworms)
   and gathering local methane ice and scrap around the camp,
   the player crafts a **Methane Bomb** at the Trapper's crafting station
   (tracked with the existing `Crafted` objective rule in [quests.md](quests.md)).
3. **Move on the Clan snare site:**
   reporting back with the crafted bomb completes the prep step
   and sends the player along the Clan's haul trail to destroy their fueled snare rig.

## The Clan's fueled snare site

Deeper in the Area stands the Clan's primary frontier installation:
a fortified ice basin built around a towering **methane-fueled light-snare rig**
fed by the shipments tracked in the [Methane Mine](methane-mine.md) Overseer's notes.

- **Consequential Clan garrison:**
  a disciplined squad of Clan Hunters and Clan Casters (see [The Clan](clan.md)) defends the site
  across layered rock cover, choke points, and flanking ledges
  designed to reward **Methane Bombs**, **Frost Bombs**, **Jaw Traps**, and **Methane Trip Mines**
  alongside melee, ranged, and Power builds.
  Consistent with [clan.md](clan.md) and [respawning.md](respawning.md),
  the snare-site garrison is **consequential**: defeated Clan fighters never respawn,
  and their deaths and unlooted corpses persist across sleep and checkpoints.
- **Destroying the snare rig with a crafted Methane Bomb:**
  the objective at the site is to **blow up the fueled snare rig** using a crafted **Methane Bomb**.
  Players can detonate the rig either by landing a thrown **Methane Bomb** blast directly on its core
  or by planting and detonating a carried **Methane Bomb** at the rig's base —
  leaving a visibly shattered, smoking ruin that stays destroyed permanently across Area transfers and saves.
  Because local camp materials renew and the Trapper stocks ingredients,
  spending bombs in combat never soft-locks the objective.

## Debriefing the auditor at the Crossing Inn

Returning to **the auditor** at the [Crossing Inn](crossing.md) with word of the destroyed snare site
and the sighting of the light floating above the Trapper's camp completes the chapter.

Comparing every report now on the Survey's ledger —
the caravan's distant glow, the overlook light that vanished when the player turned,
the Clan's inability to trap one, and now a light hovering over the Trapper's camp
that darted behind cover the moment the player got close —
**the auditor notes a clear pattern: it seems the light does not allow anyone to get close.**
That grounded empirical conclusion sets up the next step in investigating the lights
while the auditor continues filing his dispatches back to Gelida,
preserving the slow-burn betrayal thread established in [The Methane Mine](methane-mine.md).

## Nonlinearity, consequential NPCs, and persistence

Quest handling follows [quests.md](quests.md):

- **Early discovery and credit:**
  a player who enters the Area early still witnesses the hovering light on first approach,
  can rest at the Trapper's open shelter cot, and can discover or strike the snare site early.
  Destroying the snare rig before receiving the Trapper's briefing settles cleanly with early credit
  when reporting to the auditor without requiring a repeat clear.
- **Critical versus ordinary NPCs:**
  - **The auditor** remains critical to the main-quest debrief:
    his death fails the active main quest and fires the narrative doom notice (`THE THREAD IS BROKEN`).
  - **The Trapper** is an **ordinary consequential NPC**:
    his death is permanent and closes his shop and optional recipe coaching,
    while a readable **bench note** at his crafting station preserves the **Methane Bomb** recipe
    (and bearings along the Clan haul trail) so killing him never blocks destroying the snare rig
    or completing the main thread.
  - **The snare-site Clan garrison** is consequential; defeated members and corpses persist permanently.
- **Checkpoints and saves:**
  Area discoveries, the one-time hovering-light sighting, Trapper prep progress,
  snare-site garrison defeats, the snare rig's intact-versus-destroyed state,
  the Trapper's shelter cot checkpoint, and debrief progress persist across [bed checkpoints](saves.md),
  carrying a relative save-version bump (one above the current version) when implemented.

## Pointers

- Narrative overview and setting background live in [Story](Story.md) and [Lore](Lore.md).
- Bombs, placed traps, and new world material loops live in [Consumables](consumables.md) and [Crafting](crafting.md).
- Preceding chapters and Clan combat rules live in [The Methane Mine](methane-mine.md) and [The Clan](clan.md).
- Area residency, map sheets, discovery, renewal, and save rules follow [area-residency.md](area-residency.md),
  [locations.md](locations.md), [respawning.md](respawning.md), [quests.md](quests.md), and [saves.md](saves.md).
- Authored data lives under `data/locations/`, `data/npcs/`, `data/enemies/`, `data/items/`,
  `data/recipes/`, `data/quests/`, `data/dialogue/`, and `data/world/`.
