# The Crossing and Caravan

## Progression arc

Restoring Nivalis's beacon gives the stranded families a light to follow,
but the crossing gate stays shut while spores drift from South Basin.
Defeating the fifth eligible Hushcap opens the gate and brings the caravan —
two alloy-and-basalt wagons hauled by tame Velliks carrying Isera, Vey, Tovan, and Orla —
to stage beyond the entrance.
Approaching starts the wagons along their routes into two parking bays inside Nivalis,
where the four villagers disembark in staggered order and walk to their homes.

Beyond the gate lies the Listening Flats shelf:
a winding ice road past a wagon-bell cairn,
a cyan waystone climb to a cliff overlook above a long valley
(with a walkable return flank after a low-gravity jump),
a cliffside vault housing a roosting colony of Sawjaws (see [enemies.md](enemies.md)),
and a succession of ice basins hiding the Crossing Inn until the final approach.
The stretch from the overlook turn to the inn, its failing waystones, and their keeper
are described in [The Waystone Road](waystone-road.md).

## The Crossing Inn and cellar

The Crossing Inn is a refuge in Nivalis Basin at the far end of the road,
with a common room, keeper's counter, guest bedroom, auditor's room, and an open east storeroom.
A single permanent Relay roach occupies the storeroom floor out of sight of the common room,
and a sealed cellar hatch leads down to the locked cellar Area holding the rest of the permanent infestation.

The single cellar hatch key starts with the innkeeper:
a living keeper hands it over upon accepting the cellar job,
while if the keeper dies beforehand the key can be looted from their corpse.
Either path grants access, though holding the key completes no objective on its own.
The guest room bed remains refused until the cellar infestation hand-in completes,
explaining what step remains.
If the keeper dies before hand-in, the bed refuses without directing the player to a dead speaker,
while the starting tent bed in Nivalis remains usable on its own terms.
Once the hand-in completes, the inn bed stays free as a checkpoint forever, even if the keeper later dies.

## Settling in Nivalis

Once both wagons park, the caravan villagers become damageable and share standard Plutonian attributes and equipment.
Villagers and the auditor route to their homes and posts over the [navigation mesh](navigation.md),
replanning after being displaced by fleeing or loading.
The mesh excludes gates, doors, and other actors so walkers stop cleanly at obstacles rather than clipping through geometry.
On checkpoint load, parked wagons restore in their bays,
defeated states and active flee states are preserved,
and peaceful living villagers restore at home.

## Petting the parked Velliks

Once the entire caravan is parked and the player is in Nivalis Basin,
the player can interact with either tame caravan Vellik from a clear front approach to pet it.
Starting the interaction holsters drawn gear without changing the loadout,
walks the player to a clear stance if needed,
and plays a synchronized stroke and Vellik crown lean while locking out competing actions.
Movement, dodging, dialogue, menus, or combat interruptions cancel the action immediately
and restore the prior weapon stance.
Petting is strictly transient and repeatable: it alters no quest state, rewards, inventory, or save data.

## Pointers

Caravan behavior, inn interactions, and coordinates live in `crates/plutonian-game/src/crossing/`.
Terrain and architectural layout notes live in [the Blender workflow](../contributing/blender_workflow.md).
