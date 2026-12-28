# Worm Nest

The Worm Nest is a subterranean ice-worm colony beneath a hidden cove west of the ice shelf.
An ice burrow opens into a separate interior Area
with its own sleep renewal clock and two-way transfer
(see [Locations](locations.md) and [Enemy Respawning](respawning.md)),
requiring no Old Relay or beacon prerequisite.

## Finding the cove

Nothing on the ice shelf announces the nest.
West of the beacon trail lies a quiet hollow that seems to end at bare cliffs.
A rock spur at its back hides the mouth of a narrow canyon,
which bends twice before it opens into the cove.
No surface nest worm is in view from the hollow or the first two legs of the canyon;
the player goes looking, and the first glowing throats appear only on the last leg.
The nest's Location pin, HUD label and quest wait for the cove itself, so none of them gives the way in away.
The map's charted shelf escarpment leaves the canyon out for the same reason.

## Colony identity and tone

The nest presents one alien species organized into four kin castes:
ordinary **ice worms** (workers and perimeter drones),
**Centiworms** (ambush flankers),
**Gullet Moths** (low-flying predators),
and the **Broodmother** (the giant, non-respawning queen).
All four share faceted, segmented ice-worm anatomy
and a warm amber-orange inner throat glow that fades on death,
staying cohesive within the [art style](art-style.md).
Horror comes from grotesque adaptation, unsettling locomotion,
and deep blue-gray ice darkness punctuated by glowing throats.

## Four-stage dungeon flow

A linear four-stage route descends from the cove entrance
with a readable path back to the exit:

1. **Entry vestibule**: cold faceted landing with ordinary ice worms
   to establish lighting, footing, and familiar cadence.
2. **Narrow burrow gallery**: tighter dark passages and a short side pocket
   where **Centiworms** ambush from bends and alcoves.
3. **Vaulted cavern**: a tall, wide ice chamber signaling a shift in scale
   and giving **Gullet Moths** generous room to weave.
4. **Occluded approach bend and Broodmother chamber**:
   a solid rock-and-ice bend blocks early sightlines until the player rounds it,
   framing the giant **Broodmother** at the rear centre with ice-worm drones patrolling the perimeter,
   while leaving flanking room for dodges and a clear retreat path.

## Caste roles and counterplay

All castes reuse the shared combat, damage, death, and loot systems
(see [Enemies](enemies.md) and [Combat](combat.md)):

- **Ice worm**: disposable worker and drone keeping its surface pack pursuit and heavy bite.
- **Centiworm**: fast, aggressive disposable ambush flanker,
  quicker and longer-reaching than an ice worm but less durable,
  punishing hesitation in tight quarters with a readable rear-up windup and recovery pause.
- **Gullet Moth**: disposable predator using bounded single-room flight inside the vaulted cavern
  rather than a general 3D flying navigation system.
  It hovers always-low at melee height so every melee weapon can strike it during hover and recovery,
  telegraphs its swoop with a wing flare and bright gullet,
  cancels and returns home if the player leaves its chamber,
  and drops its corpse onto walkable cavern floor on death so its renewable loot is never stranded.
- **Broodmother**: a consequential individual who never respawns,
  pays full one-time contribution-gated XP without level falloff,
  and leaves her corpse and loot across renewals while her disposable perimeter drones respawn.
  She holds her chamber rather than chasing into tunnels,
  rearing high to telegraph a heavy jaw slam followed by a grounded retaliation opening.
  While alive in a visit, she regenerates health slowly after a post-hit delay
  that outlasts a normal slam-and-retaliation cycle —
  rewarding steady pressure while letting long disengagements cost progress.

## Quest flow and sighting

Discovering the surface cove activates the Worm Nest quest
with three ordered objectives guided by journal prose (see [Quests](quests.md)):
entering the nest, exploring to sight the Broodmother, and defeating her.

Sighting requires an unobstructed player-to-Broodmother world sightline
inside the nest within chamber range, independent of camera or player facing,
so walls and the approach bend never award sight credit early
while rounding the bend credits reliably.
If a player lands a confirmed hit on the Broodmother before the passive sight check fires
(even a single lethal shot), that hit settles exploration immediately
so the quest advances cleanly through defeat to completion.

## Implementation

Creature stats, levels, and regeneration tuning live in
[`data/enemies/catalog.enemy.ron`](../../data/enemies/catalog.enemy.ron),
caste drops in [`data/items/catalog.item.ron`](../../data/items/catalog.item.ron),
the canyon walls in [`scripts/blender/perimeter.py`](../../scripts/blender/perimeter.py)
and the spur and cove in [`scripts/blender/worm_nest.py`](../../scripts/blender/worm_nest.py),
placements and consequential flags in [`data/world/catalog.placement.ron`](../../data/world/catalog.placement.ron),
and quest transitions in [`data/quests/frontier.quest.ron`](../../data/quests/frontier.quest.ron).
Nest sighting, encounter wiring, and Broodmother rules live in
[`crates/plutonian-game/src/worm_nest.rs`](../../crates/plutonian-game/src/worm_nest.rs),
alongside shared enemy combat in `crates/plutonian-game/src/enemy/enemy.rs` and throat-fade behavior in `crates/plutonian-game/src/worm.rs`.
