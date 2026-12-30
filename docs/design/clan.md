# The Clan

**The Clan** is an old faction of Plutonians who wield [Uumma](powers.md) powers as the mystics do,
but reject belief in The Creator and pursue power rather than wisdom (see [Lore](Lore.md) and [Story](Story.md)).
Guided by ruthless rational self-interest and the conviction that the strong should dominate the weak,
their split with The Order of The Creator is older than surviving records,
and they now hunt the strange lights on the ice in the belief that catching one will yield great power.

The Clan introduces the game's first hostile Uumma-wielding Plutonian encounters.
Rather than building a separate creature pipeline,
Clan enemies share the humanoid rig, [appearance](plutonian-appearance.md),
[navigation mesh](navigation.md), and [Power](powers.md) foundations already used by the player and outpost guards.

## Non-player Uumma casting

Clan casters obey the same underlying mechanics as a player Focus build:

- **Shared Powers, neutral Uumma:**
  Clan casters draw from the same `PowerDefinition` catalog and combat hit pipeline as the player —
  starting with foundational Powers such as `Crystal Bolt` and `Heal`,
  and expanding naturally as new Powers join the catalog.
  Using the same natural abilities reinforces that Uumma itself is neutral;
  what separates the Clan from The Order is the will behind it, not a rival kind of magic.
- **Symmetrical Uumma pacing:**
  Clan casters carry a real-time Uumma pool with continuous recovery
  and the same brief post-hit recovery pause described in [powers.md](powers.md).
  Taking damage does not interrupt a cast already underway,
  but every confirmed hit restarts the caster's Uumma recovery wait.
  Pressuring a caster in melee or with ranged fire therefore carries real tactical weight,
  starving follow-up bursts and heals without needing a separate interrupt mechanic.
- **Readability and counterplay in dim light:**
  Consistent with [enemies.md](enemies.md),
  every cast starts with a clear visual windup and glow cue legible in darkness without a lantern.
  Offensive projectiles lock their heading at commitment so sidestepping and terrain cover work reliably,
  and in-flight projectiles clear if the caster dies or the player leaves the Area.
  Clan projectiles harm the player and opposing allied fighters,
  while terrain and fellow camp members block them without the camp wounding itself.
  Outward pulses are the exception: they strike everyone in reach ([powers.md](powers.md)),
  so a Clan caster risks its own squad by bursting in a crowd.
  Defensive casts such as `Heal` carry a distinct silhouette and glow
  and trigger only when the caster has breathing room and sufficient Uumma,
  rewarding players who close distance and keep pressure on.

## Archetypes and squad tactics

Clan groups fight as mixed squads built from two complementary Plutonian archetypes,
both sharing the standard humanoid collision radius and navigation mesh:

- **Clan Caster:**
  a mid-range Uumma fighter who pressures the player with offensive casts,
  holds comfortable casting range when terrain allows,
  and falls back on defensive casting if left unchallenged.
  When an encounter begins with a confrontation, the senior Clan Caster acts as the camp's speaker.
- **Clan Hunter:**
  a melee-oriented escort in rugged fighting kit who closes distance over the navigation mesh,
  screens the caster, and forces the player to manage spacing and cover rather than trading shots freely.

At the missing Fellow's hunting camp beyond [Clara Abbey](monastery.md),
a compact squad — a Clan Caster leader supported by Clan Hunter escorts —
guards the captive without turning into an unreadable swarm.
Camp members share group hostility so provoking the leader or striking one member commits the entire camp together,
while individual fighters still follow the shared pursuit, search, leash, and return rules in [enemies.md](enemies.md).

## Confrontation, hostility, and renewal

Story hunting camps and future open-ice patrols follow clear engagement and persistence rules:

- **Confrontation before hostility at story camps:**
  the hunting camp holding the missing Fellow does not attack blindly on sight.
  Approaching opens a brief confrontation with the Clan leader so high-Charm builds can talk him
  into releasing the Fellow peacefully (see [Clara Abbey](monastery.md)).
  Because the Clan operates on cold rational self-interest rather than mercy,
  persuasion works by making the pragmatic case — a captive who knows nothing is dead weight not worth the fight —
  rather than appealing to compassion.
  Refusing to leave, declining or failing persuasion, or attacking any camp member turns the whole camp permanently hostile.
  A peacefully persuaded camp stays non-hostile across Area transfers and bed checkpoints unless later attacked.
  Non-story Clan patrols encountered deeper on the ice may engage on sight under ordinary hostility rules.
- **Consequential camps versus disposable patrols:**
  following [respawning.md](respawning.md),
  story sites such as the Fellow's captivity camp, the occupied [methane mine](methane-mine.md),
  and the fueled [snare site](snare-site.md) are **consequential**:
  defeated members never respawn, and their deaths, hostility, and unlooted corpses persist across sleep and [bed checkpoints](saves.md).
  Non-story Clan sites — such as the three repeatable [Nivalis Basin Clan Hideouts](clan-hideouts.md) —
  use disposable renewal without affecting story sites.

## Visual identity and camp language

Clan Plutonians must read immediately distinct from Clara Abbey's serene mystics,
outpost villagers, and Gelida guards under [plutonian-appearance.md](plutonian-appearance.md):

- **Shared-root robes adapted for war and hunting:**
  Clan dress is recognizably cut from the same ancient lineage as The Order's monastic robes —
  visually echoing the murky split between them —
  but stripped down, asymmetrical, or layered with rugged plates, wraps, and practical hunting straps.
  Harsher charcoal, dark mineral, and warm amber or ochre accents separate them cleanly
  from Clara Abbey's quiet pale tones and Gelida's patrol kit in both lamplight and darkness.
  Their visual language carries no occult or Earth-religious iconography —
  just as The Order carries none — relying instead on stark, utilitarian martial dress.
- **Failed light-hunting rigs:**
  around hunting camps stand cold, empty crystal snares and jury-rigged focus pylons aimed toward the horizon,
  communicating without exposition that the Clan is actively trying — and so far failing — to trap a strange light.

## Loot and progression balance

Defeated Clan Plutonians follow the independent-entry drop model in [loot-tables.md](loot-tables.md)
and reward **thematic supplies rather than free endgame gear**:

- Corpses drop modest scrip alongside practical consumables and Uumma-related ingredients
  (such as potions, methane ice, or reagents).
- High-tier Clan robes, weapons, and Power manuals stay out of ordinary camp loot tables
  so early encounters never bypass equipment crafting or The Order's progression,
  while consequential corpses remain worth looting before moving on.

## Pointers

- World background and main-quest framing live in [Lore](Lore.md), [Story](Story.md), and [Clara Abbey](monastery.md).
- Player Power rules, Focus derivations, and Uumma recovery live in [powers.md](powers.md)
  and `crates/plutonian-game/src/powers.rs`.
- Shared pursuit, readability, and renewal rules live in [enemies.md](enemies.md),
  [respawning.md](respawning.md), and [loot-tables.md](loot-tables.md).
- Camp-scoped hostility groups are declared and registered in `crates/plutonian-content/src/defense_groups.rs`,
  and re-exported by `crates/plutonian-game/src/clan.rs` and `crates/plutonian-game/src/hostility.rs`.
- Humanoid appearance and guard combat reference implementations live in
  [plutonian-appearance.md](plutonian-appearance.md) and `crates/plutonian-game/src/guard.rs`.
- Authoring catalogs live in `data/powers/catalog.power.ron`, `data/enemies/catalog.enemy.ron`,
  `data/gear/catalog.gear.ron`, and `data/world/catalog.placement.ron`.
