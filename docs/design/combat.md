# Combat

## Decoupled detection and shared resolution

Combat separates attack detection from shared hit resolution.
Player melee swings, ranged shots, and enemy attacks each run their own detection
and submit hits to a single resolver.
The resolver applies defense, hit protection, death checks, and reactions,
then emits confirmed hits and defeat events for quests, experience, and feedback.
This ensures player weapons and enemy attacks obey the same rules without duplicating logic.

## Player melee and fists

The player can swing either equipped hand independently while grounded, drawn,
outside a dodge, and free of blocking menus or dialogue.
A swing checks contact at its impact frame and registers at most one hit per swing.
Damage scales mildly with Strength (see [attributes.md](attributes.md)),
leaving better equipment and Powers as the primary drivers of offensive growth,
while Agility speeds up impact and recovery cadence.

When both hand slots are empty, the holster control draws and holsters bare fists.
Fists are a player-only fallback for a wholly empty loadout:
holding any item, including a shield, uses that equipment instead.
Drawn fists use one-handed combat facing, independent hand swings, Strength scaling,
and Agility timing, without requiring an inventory item, socket, or saved stance.

### Weapon types

Melee weapons fall into distinct physical roles defined in the item catalog
(which supplies per-item damage, reach, and contact radius):

- **Shortswords and daggers** are quick, short-reach one-handed weapons that pair freely with shields or off-hand gear.
- **Spears and polearms** are two-handed weapons with long reach.
- **Staves** use a two-handed sweeping profile with reach between swords and spears.
  Staves scale with Strength like other melee weapons and grant no innate casting bonus,
  though earned [hybrid perks](skill-trees.md) may respond to confirmed staff hits.

A swing captures its weapon stats when it begins,
applying confirmed reach perks (such as two-handed reach bonuses) to that swing
so mid-swing equipment or state changes cannot alter an attack already in flight.

## Enemy attacks

Ground melee enemies pursue within their engagement area, turn toward their target,
and deliver a bite at the end of a windup if the target remains in range,
within a forward cone, and unobstructed.
Rooted ranged enemies such as Hushcaps turn in place,
telegraph a windup with a locked aim so the player can sidestep or take cover,
and fire projectiles that stop on first collision.
Enemy stats, timings, and ranges live in `data/enemies/catalog.enemy.ron`.

## Damage, blocking, and hit protection

Resolution ignores zero-damage hits, defeated actors, and targets currently inside a hit-protection window.
For valid hits, target defense subtracts from incoming damage,
with every accepted hit dealing at least one point of damage so attacks are never completely nullified.
A shield's defense applies only while blocking, at the cost of stamina per blocked hit
(see [shields.md](shields.md)).
The player receives a brief hit-protection window after taking damage
(defined in the combat code) to prevent overlapping multi-hits in the same instant.
Healthless training targets such as the practice dummy confirm contact without taking damage.

## Death and post-hit recovery

Reaching zero health marks an actor defeated unless developer god mode is active
(see [controls.md](../guide/controls.md#developer-console)).
Living actors that opt into health recovery wait for a post-hit delay after taking damage,
then restore health continuously; any new damaging hit restarts the wait.
The player derives both rate and delay from attributes,
while only selected creatures (such as the Broodmother in [worm-nest.md](worm-nest.md)) opt in.

The post-hit delay is load-bearing:
while blows keep landing, passive recovery contributes nothing, so fights are decided by the exchange;
once combat breaks off, recovery quietly restores health so exploration is not a slow war of attrition.
Active healing — [Heal, Mending](powers.md), and [consumable potions](consumables.md) —
is therefore aimed squarely at the mid-fight window that passive recovery leaves open.
Mending heals over time but skips the post-hit delay, so it works inside that window too.

## Outpost guards and settlement deterrence

Two Plutonian guards watch Nivalis using the same attribute formulas, equipment slots,
and melee rules as the player.
Their stats live in the NPC catalog and are tuned to be overwhelming:
enough health and defense that a low-level player has no realistic chance to defeat them,
and enough damage to kill a starting character in about two hits.
Attacking Nemi or either guard turns both surviving guards hostile across the settlement
and persists through checkpoints.
The intended outcome of provoking the outpost is player death and a checkpoint reload,
giving the player a clear deterrent and a chance to undo the decision.
Guards pursue only within settlement bounds before returning to their posts.
Caravan villagers become damageable once parked; surviving speakers flee, return when safe, and resume dialogue.

## Balance simulation

The repository includes a headless simulator (`plutonian-sim`, implemented in `crates/plutonian-sim`)
that reads the live catalogs and shared combat, attribute, experience, and travel formulas
to produce deterministic balance tables for tuning comparisons without launching the game window.
