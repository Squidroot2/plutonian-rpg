# Enemy Respawning

Disposable enemies return to the world after enough quiet days pass,
keeping combat and consumable ingredients renewable without erasing story consequences.

## Disposable and consequential actors

Every placed actor is either disposable or consequential:

- **Disposable** actors represent a local population wearing one body.
  When their area renews, replacements move in with no memory of the previous individuals.
- **Consequential** actors are named individuals or permanent encounters —
  such as outpost guards, Nemi, the Broodmother, and the inn infestation.
  They never respawn, and their deaths, hostility, and remaining corpse loot are permanent.

Hostility belongs to a defending group, not to a faction:
hitting one member turns only that group against the player,
so two camps of the same faction react independently.
A consequential group stays hostile for the rest of the run;
a disposable group forgets when its area renews.
A new game starts with every group friendly.

Quest records are never bodies:
even when disposable cavern creatures renew,
completed cavern defeats and journal progress never move backwards.

## The day clock and renewal

The world tracks a day counter that advances by one when the player sleeps at a bed;
there is no real-time respawn clock.
Both sleep choices restore all living actors across every area to full health.

Renewal is tracked separately for each [Area](area-residency.md), whether outdoor or interior.
Each area records the day of its most recent disposable kill.
Once enough quiet days pass without a disposable kill in that area,
the area becomes due for renewal.
Wounding an enemy without killing it does not start the timer,
and killing a consequential actor never affects an area's renewal clock.

Crossing into another Area is not renewal.
Living enemies return to their posts, but the dead stay dead and collected plants stay gone
however often the player leaves and comes back.
Clearing one outdoor Area never delays or triggers renewal in its neighbors.
[Routine travelers](area-residency.md#travelers-between-areas) also change Area when the day turns over.
They are consequential, so renewal never replaces them.

Renewing pickups run on a separate per-pickup clock (see below),
so gathering plants never starts or moves an Area's encounter renewal.

Renewal runs only during masked transitions —
world construction from a snapshot and immediately after sleep advances the day —
so nothing ever pops in during live play.
When an area renews, its disposable encounters reset completely:
the dead return at their homes at full health,
wounded disposable enemies reset,
and disposable corpses and unlooted drops are swept clean.
Living consequential actors heal in place without moving or losing contribution credit.

## Renewing plants and material outcrops

Authored pickups can opt into renewing on their own schedule.
Gathering a renewing placement stamps that day on its stable ID,
and the source regrows or reforms `RESPAWN_DAYS` later —
no disposable kill is needed,
so a peaceful route still restocks food and field materials.
Gathering another source never moves a pending cooldown,
and killing an enemy neither delays nor hastens a return.
Each source fires exactly once on its deadline,
including after a save and reload,
and a source whose home Area is unloaded returns when the Area is next visited.
Encounter renewal before a source is due leaves it gathered,
and a source regrowing never renews its Area's encounters, corpses, or drops.
One-time loot like manuals and stored weapons stays collected permanently.
Items with a distinct outcrop model render as that outcrop at renewing placements
and as their loose pickup model when dropped or placed as one-time loot.

## Level falloff and anti-farming

Disposable kills always drop loot and award XP,
so hunting remains a valid source of consumables and trade goods.
To keep farming low-level areas from outperforming progression,
kill XP falls off linearly once the player's level exceeds an enemy's level,
reaching zero a few levels above the enemy's band.
Quest XP and consequential kills are exempt from falloff.

Enemy stats deliberately do not scale to the player.
An outleveled area becomes safe but unrewarding,
creating natural pressure to explore harder outdoor Areas and interiors.
Combined with the quiet-days delay between renewals,
farming yields a bounded, decaying return
while quests and higher-band areas always pay better (see [experience.md](experience.md)).

## Implementation

Renewal period (`RESPAWN_DAYS`) and XP falloff width (`FALLOFF_LEVELS`)
live as named constants in the respawn and experience modules.
The clock stores each Area's last disposable-kill day
and each renewing pickup's gathered day beside the day counter,
and checkpoints save both maps with the world day.
Actor classifications and renewing-pickup flags live in
[`data/world/catalog.placement.ron`](../../data/world/catalog.placement.ron),
and enemy levels live in the enemy catalog.
