# Nivalis Basin Clan Hideouts

Beyond the story hunting camp at [Clara Abbey](monastery.md)
and the consequential occupation of the [Methane Mine](methane-mine.md),
**the Clan** maintains three smaller hideouts tucked into expanded edges of Nivalis Basin.
Unlike the story encounters, every Clan fighter inside these three dungeons is **disposable**
under [Enemy Respawning](respawning.md),
giving players repeatable Uumma-wielding humanoid combat,
bounded kill XP, and Clan supply loot across Nivalis Basin.

An optional side quest offered by the surviving foreman after liberating the Methane Mine
acts as a practical guide pointing players toward all three hideouts,
rewarding exploration with discovery XP and one-time quest completion XP
without creating an infinite radiant-quest loop.

## World expansion and Area boundaries

Each hideout opens from a discrete exterior entrance along an unused outer edge of Nivalis Basin
and transitions into its own interior **Area** under [active Area residency](area-residency.md):

- **Expanded Nivalis Basin perimeter:**
  opening exterior spurs off the northeast shelf escarpment past Nivalis
  and off both flanks of the Listening Flats widens the playable Nivalis Basin
  and gives returning travelers a reason to roam beyond the marked roads.
- **Independent interior Areas:**
  giving each hideout its own interior Area bounds Nivalis Basin rendering and navigation,
  gives each site its own lighting mood and [map sheet](locations.md#sheets),
  and grants each dungeon its own quiet-days renewal clock (`RESPAWN_DAYS`)
  so clearing one hideout never resets or delays renewal in the others.
- **Discoverable Locations:**
  each hideout registers as a discoverable Location under [locations.md](locations.md),
  paying one-time discovery XP and revealing its map pin and compass silhouette once found
  so later return trips orient naturally without quest markers.

## Always occupied, disposable, and tiered

All three hideouts exist in Nivalis Basin and are occupied by the Clan from the start of a run,
matching the open-world design of the [Worm Nest](worm-nest.md):

- **Natural level gating:**
  consistent with [respawning.md](respawning.md),
  Clan squads do not scale to the player.
  Each hideout sits in a distinct enemy level band tuned above early outpost wildlife,
  deterring brand-new characters naturally while giving mid-game builds a rising ladder of repeatable fights
  before linear level falloff (`FALLOFF_LEVELS`) tapers kill XP down.
- **Immediate combat readiness:**
  consistent with [The Clan](clan.md),
  non-story hideout squads engage on sight under ordinary hostility rules
  rather than opening confrontation dialogue on every repeat clear.
- **Wildlife-free Clan interiors:**
  every combatant inside these three dungeons is a disposable Clan Plutonian
  using the shared humanoid rig, navigation mesh, and [Power](powers.md) casting rules.
- **Renewal and rewards:**
  after enough quiet days pass without a disposable kill in a hideout's Area,
  a fresh Clan squad moves back in during a masked transition with no memory of the previous garrison.
  Repeat clears yield standard kill XP (bounded by level falloff)
  and thematic Clan supply loot under [clan.md](clan.md) and [loot-tables.md](loot-tables.md).

## The three Nivalis Basin hideouts

Each hideout carries a distinct physical identity, Nivalis Basin region, tactical layout, and Clan strength tier:

### 1. The Ice Vault *(northeast shelf — lower Clan band)*

- **Location in Nivalis Basin:**
  reached via a new spur breaking out of the northeast shelf escarpment past Nivalis,
  balancing the [Worm Nest](worm-nest.md) on the western shelf.
- **Identity:**
  a hollowed-out Clan supply cache staging sled packs, alloy crates, and frontier rations
  far enough off the north trail to stay out of sight of Nivalis's watch.
- **Tactical layout:**
  tighter cut-ice storage corridors, crate cover, and an inner staging room
  favoring close-to-mid-range skirmishes against disposable Clan Hunters
  and a Clan Caster drawing on foundational and early Novice Powers (such as `Crystal Bolt`, `Frost Pulse`, and `Heal`).

![The northeast shelf spur and the sheltered Ice Vault entrance](images/ice-vault-approach.jpg)

![The split storage corridor, inner staging room, Clan cast telegraph without a lantern, and map sheet](images/ice-vault-interior.jpg)

### 2. The Sunken Relay *(east Listening Flats — mid Clan band)*

- **Location in Nivalis Basin:**
  tucked off the eastern flank of the mid-Listening Flats road south of the Sawjaw cave
  ([waystone-road.md](waystone-road.md)).
- **Identity:**
  a half-buried abandoned Survey relay shelter that the Clan has squatted in
  and fitted with jury-rigged focus pylons and field cots.
- **Tactical layout:**
  alloy-and-stone corridors opening into a split conduit hall with pillars and longer sightlines,
  showcasing Clan Casters (using `Crystal Bolt`, `Rime Bolt`, and `Heal`) screened by Clan Hunters —
  rewarding cover, ranged pressure, and closing distance to restart casters' post-hit Uumma recovery pause.

### 3. The Crystal Fissure *(west Listening Flats — upper Clan band)*

- **Location in Nivalis Basin:**
  set off the western rim of the lower Listening Flats shelf toward the southern ice basins.
- **Identity:**
  a deep, dark crystalline ice cavern where the Clan has erected failed light-snare rigs
  and an austere staging sanctum beneath the shelf.
- **Tactical layout:**
  tall, dim multi-chamber ice vaults — readable without a lantern while strongly rewarding
  [Ilo's lantern](waystone-road.md) — culminating in a vaulted fissure held by a tougher disposable Clan Cast Leader
  (using upper-Novice Powers such as `Crystal Lance` and `Crystalline Ward` alongside `Heal`)
  backed by Hunters and a junior Caster.

## The freed miners' helper quest

Clearing the [Methane Mine](methane-mine.md) unlocks a single combined optional side quest
offered by the surviving miners' foreman:

- **Purpose as a discovery guide:**
  the foreman shares what the crew overheard or spotted of the Clan's other Nivalis Basin hideouts,
  providing plain landmark and compass directions to all three sites in the journal
  without quest markers (see [quests.md](quests.md)).
- **Any order, early credit, and auto-completion:**
  the quest tracks clearing each of the three hideouts using independent `Occurred` clear actions
  with `credit_early: true` (matching the pattern used by `greet_the_caravan` in `data/quests/caravan.quest.ron`).
  Clearing the hideouts in any order — including clearing one or more before liberating the Methane Mine —
  credits cleanly, and the quest **completes automatically as soon as all three have been cleared**,
  requiring no return trip to the foreman.
- **Rewards:**
  clearing each hideout for the first time grants its Location discovery XP,
  and finishing all three pays one-time quest completion XP.
  Subsequent clears after renewal never replay quest completion or quest XP;
  they reward standard disposable kill XP (with level falloff) and Clan supply loot.
- **Consequential miners:**
  if every miner died in the Methane Mine, the helper quest is simply never offered,
  while all three Nivalis Basin hideouts remain open to discover, clear, and revisit through exploration.
  Because completion requires no hand-in, the foreman's death after offering the quest never blocks completion.

## Persistence

Each hideout's Location discovery, Area renewal clock, live disposable squad state,
and one-time clear `QuestAction` history persist across [bed checkpoints](saves.md)
under [area-residency.md](area-residency.md) and [respawning.md](respawning.md).
Introducing the new interior Areas and `QuestAction` variants carries a relative save-version bump
(one above the current version) when implemented.

## Pointers

- Clan combat archetypes, Uumma casting, supply loot, and disposable patrol rules live in [The Clan](clan.md).
- The Methane Mine liberation and foreman dialogue live in [The Methane Mine](methane-mine.md).
- Renewal clocks, level falloff, and quest early-credit rules follow [respawning.md](respawning.md),
  [experience.md](experience.md), and [quests.md](quests.md).
- Area residency, map sheets, and discovery rules follow [area-residency.md](area-residency.md) and [locations.md](locations.md).
- Authored catalogs live under `data/locations/`, `data/enemies/`, `data/world/`,
  `data/quests/`, and `data/dialogue/`.
