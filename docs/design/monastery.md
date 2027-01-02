# Clara Abbey

Beyond the [Crossing Inn](crossing.md), Survey waystones end and the ice rises toward **Clara Abbey**,
a monastery of **The Order of The Creator** (commonly called **The Order**).
After the inn debrief, the Gelida Survey's auditor sends the player here to meet his counterpart,
the abbey's **Master**, hoping The Order knows something about the strange lights on the Flats.

This document settles the monastery's geography, roster, shelter rules,
and the missing Fellow main quest described in [Story](Story.md) and [Lore](Lore.md).
Hostile Clan combat behavior and Uumma casting are described in [The Clan](clan.md),
and The Order's optional Focus lessons and new [Powers](powers.md) are described in [The Order of The Creator](mystic-order.md).

## Geography, route, and Area boundary

The monastery region is a **separate Area** under [active Area residency](area-residency.md),
entered through a discrete pass beyond the Crossing Inn rather than extending Nivalis Basin terrain indefinitely.
Keeping the region its own Area bounds Nivalis Basin navigation and rendering cost,
avoids merge contention with work on `art/listening_flats.blend` (see [The Waystone Road](waystone-road.md)),
and gives the high ice its own lighting mood and [map sheet](locations.md#sheets).

Leaving the Crossing Inn through the pass carries the player onto higher, quieter ice
where no Survey waystones stand.
Wayfinding relies on visible landmarks rather than quest markers:

- **The Order's trail markers** — stacked fired-stone cairns and wind-hung crystal chimes —
  guide travelers up the ridge toward the silhouette of Clara Abbey.
  Three more cairns lead from the Crossing Inn to the pass itself.
- **The Fellow's trail** branches off from the abbey toward a colder outer shelf,
  marked by calm field notes and small cairns that end in signs of a struggle near the Clan's hunting camp.
- **The Clan's haul road** runs on east from there over the far shelf,
  marked only by sled ruts and dropped ice, to the [methane mine](methane-mine.md#geography-route-and-area-boundary).
- **Discoverable Locations and Regions** follow [locations.md](locations.md),
  giving Clara Abbey, the Clan hunting camp and the methane mine their own map pins and compass headings once found,
  with a fallback Area display name and bounded HUD Regions for the ridge, the shelves and the mine head.

The pass is open from the player's first visit to the inn.

![The pass behind the inn, the ridge trail, the abbey forecourt, and the Clan hunting camp](images/clara-abbey-trail.jpg)

![The abbey courtyard, central hall, scriptorium, and guest room](images/clara-abbey-rooms.jpg)

## Clara Abbey

Clara Abbey is built from spare fired stone cut into dark high ice,
deliberately quieter and starker than Nivalis's salvaged alloy warmth or the Crossing Inn's timbered common room.
Its layout reflects a small, self-sustaining contemplative house:

- **A central hall and courtyard** where visitors are received and the Master holds audience.
- **Quiet study spaces and a scriptorium** tended by the Elders and Fellows,
  where natural-religion treatises and Focus manuals belong.
- **Working quarters and stores** tended by resident Fellows so the house reads as a lived-in community.
- **A travelers' guest room** holding the monastery's [checkpoint bed](saves.md).

### The travelers' guest bed

The guest bed is open to the player from arrival.
Like Ilo's travelers' cot on the waystone road,
monastic hospitality asks for no favor, quest, or fee before offering shelter off the ice,
and the bed remains usable even if members of The Order die.

## The Order's roster

Clara Abbey is home to **seven named Plutonians**,
enough for **The Order of The Creator** to feel like a real institution across all four ranks:

- **1 Master:** **Aumer**, head of the house, the auditor's counterpart, and anchor of the main quest here,
  who receives visitors on the hall dais.
- **2 Elders:** senior teachers who tend the study and scriptorium —
  **Ysolde** among the scriptorium desks, teaching inward self-targeting Powers,
  and **Brannoc** in the quiet study, teaching outward-targeting Powers
  across The Order's Novice Focus lessons (see [The Order of The Creator](mystic-order.md)).
- **3 Fellows:**
  - **1 missing Fellow**, **Hollis**, who walked out onto the ice to investigate a strange light and never returned,
    and is held at the Clan hunting camp.
  - **2 resident Fellows**, **Cael** in the courtyard and **Maren** among the stores,
    engaged in the abbey's everyday scholarly and practical work.
- **1 Novice:** **Pim**, the newest member of the house, tending the hearth and the travelers' guest room,
  offering grounded everyday perspective and local bearings.

All seven wear The Order's robes.
Each can be spoken to about the house from the player's first visit,
flees when struck and returns to their post,
and stays dead once killed.

Even within shared monastic dress,
every member carries a distinct combination of scale, build, head growth, marking, and restrained cloak tint
under [plutonian-appearance.md](plutonian-appearance.md),
so that each stays recognizable in both lamplight and darkness.
Exact profiles, equipment, and dialogue topics live in `data/npcs/catalog.npc.ron`
and `data/dialogue/campaign.dialogue.ron`.

In each recognition image below, front views are on the left and rear views on the right.
The top row is four villagers with Aumer at the right end,
the middle row is Ysolde, Brannoc, Cael, Maren, and Hollis,
and Pim stands alone at the bottom.

![The Order's members under lamplight, front and rear](images/clara-abbey-roster-lit.jpg)

![The Order's members in darkness, front and rear](images/clara-abbey-roster-dark.jpg)

## The missing Fellow

The main quest at Clara Abbey is designed for every character,
regardless of background, Focus investment, or learned Powers.

### The auditor's handoff and the philosophical divide

After `inn_debrief` completes at the Crossing Inn,
the auditor — open to following any lead on the strange lights —
directs the player beyond the inn to his counterpart, the abbey's Master.
The tension between the auditor and The Order is **pragmatism versus hopefulness**:

- Grounded in natural religion, the mystics hold that everything with being receives its being from The Creator,
  who is good, and treat evil as a privation of good.
  That gives them an initially positive, curious outlook toward the lights on the ice.
- Having walked the wider world and seen many evils,
  the auditor does not buy metaphysical arguments that evil is merely privation
  when travelers vanish in the dark.

### Discovering the disappearance

At Clara Abbey, the Master welcomes word from the auditor,
defends The Order's hopeful stance calmly,
and shares that one of his Fellows went out to observe a strange light and has not returned.
The Master asks the player to follow the Fellow's route and bring him back.

### The Clan hunting camp and freeing the Fellow

Following the Fellow's trail leads to a forward hunting camp of **the Clan** —
an old faction of Uumma-wielders who pursue power rather than wisdom.
Around the camp stand cold, empty snares and crystal focus rigs,
making visible without exposition that the Clan is actively hunting the strange lights
in the belief that catching one will yield great power — and that they have not caught one yet.
The missing Fellow is held alive inside the camp;
the Clan captured him assuming The Order held secret knowledge about the lights,
only to learn he knew very little.

Two paths free the Fellow, neither requiring Focus or Powers:

- **Combat:** defeat the Clan hunting party holding the camp and release the Fellow.
- **High-Charm persuasion:** talk the Clan captors into releasing the Fellow peacefully,
  arguing that a captive who knows nothing is not worth a fight or upkeep.
  This uses a Charm-gated [dialogue](dialogue.md) choice tuned high enough
  that only Charm-focused characters qualify;
  the exact threshold is tuned in the dialogue catalog.

### Returning home and branching outcomes

Once freed, the Fellow **navigates himself back to Clara Abbey** over the [navigation mesh](navigation.md)
rather than requiring a fragile escort.
If the player leaves the Area or sleeps while the Fellow is alive and on his way back,
[area-residency.md](area-residency.md) settles him safely at the abbey on return.

Whether the Fellow lives or dies,
the missing Fellow quest **completes only when the player reports back to the Master**:

- **If the Fellow lives:**
  he tells the player he overheard his Clan captors talking about working a distant **[methane mine](methane-mine.md)**.
  Reporting to the Master completes the missing Fellow quest
  and launches the next main quest with that concrete methane mine lead in the journal.
- **If the Fellow dies** (during the fight, at the player's hand, or before reaching safety):
  the main thread does not break.
  Returning to the Master completes the missing Fellow quest with a somber report,
  and only then does the next quest begin —
  with the Master able to advise only to **look for Clan activity out on the ice**.
  The consequence of losing the Fellow is **less direction**:
  the player must find the Clan's activity and the [methane mine](methane-mine.md) through exploration
  rather than following a named lead.

### Debriefing the auditor

Carrying the news back to the auditor at the Crossing Inn
brings the Clan's presence and the Master's sobered outlook into the Survey's record,
keeping the established rhythm of walking the ice and debriefing the auditor on what was found.

## Nonlinearity, consequential NPCs, and persistence

Quest behavior follows [quests.md](quests.md):

- **Early discovery and credit:**
  a player who crosses into the monastery Area before speaking to the auditor
  can explore, rest in the guest bed, and speak with The Order normally.
  Freeing the Fellow (or witnessing his death at the camp) before accepting the Master's quest
  settles cleanly with early credit when reporting to the Master,
  never forcing the player to repeat the rescue.
- **Critical versus ordinary NPCs:**
  - **The Master** and **the auditor** are critical to this main-quest leg:
    killing either fails the active main quest and fires the narrative doom notice (`THE THREAD IS BROKEN`).
  - **The missing Fellow** is consequential but **not critical**:
    his death is permanent and shifts the resolution into the reduced-direction branch without breaking the main thread.
  - The **Elders**, **resident Fellows**, and **Novice** are ordinary consequential NPCs:
    their deaths persist permanently and withhold or fail optional topics or side trials depending on them
    without blocking the main quest.
- **Checkpoints and saves:**
  Area discoveries, quest states, Clan camp outcomes (defeated or persuaded),
  the Fellow's survival and settled home state, and the travelers' guest bed checkpoint
  persist across [bed checkpoints](saves.md).
  Introducing new persistent fields for the Area, quest actions, or settled NPC states
  carries a relative save-version bump when implemented (one above the current version when each change lands).

## Pointers

- Narrative overview and world lore live in [Story](Story.md) and [Lore](Lore.md).
- Area loading, teardown, and return settlement follow [area-residency.md](area-residency.md).
- Map sheets, compass pins, and Regions follow [locations.md](locations.md).
- Roster silhouettes and review captures follow [plutonian-appearance.md](plutonian-appearance.md).
- Dialogue authoring, Charm gating, and quest rules follow [dialogue.md](dialogue.md) and [quests.md](quests.md).
- Authoring catalogs live under `data/locations/`, `data/npcs/`, `data/quests/`, `data/dialogue/`, and `data/world/`.
