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

Each area records the day of its most recent disposable kill.
Once enough quiet days pass without a disposable kill in that area,
the area becomes due for renewal.
Wounding an enemy without killing it does not start the timer,
and killing a consequential actor never affects an area's renewal clock.

Renewal runs only during masked transitions —
world construction from a snapshot and immediately after sleep advances the day —
so nothing ever pops in during live play.
When an area renews, its disposable encounters reset completely:
the dead return at their homes at full health,
wounded disposable enemies reset,
and disposable corpses and unlooted drops are swept clean.
Living consequential actors heal in place without moving or losing contribution credit.

## Renewing plants and material outcrops

Authored pickups can opt into renewing alongside their area.
Gathered food plants, such as the tubers in South Basin,
and world material outcrops, such as frost crystal seams and tholin vents,
regrow or reform on area renewal so food and field crafting stay sustainable,
while one-time loot like manuals and stored weapons stays collected permanently.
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
creating natural pressure to explore harder regions.
Combined with the quiet-days delay between renewals,
farming yields a bounded, decaying return
while quests and higher-band areas always pay better (see [experience.md](experience.md)).

## Implementation

Renewal period (`RESPAWN_DAYS`) and XP falloff width (`FALLOFF_LEVELS`)
live as named constants in the respawn and experience modules.
Actor classifications and renewing-pickup flags live in
[`data/world/catalog.placement.ron`](../../data/world/catalog.placement.ron),
and enemy levels live in the enemy catalog.
