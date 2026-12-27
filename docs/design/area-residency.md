# Active Area residency

## One playable Area

[Actor simulation levels](actor-simulation.md) govern decision frequency within the resident Area.

An [Area](locations.md) is the mechanical boundary for world residency.
Within it, [Cells](cells.md) can manage partial residency without triggering Area transfers.
Only the player's current Area is spawned during play:
its terrain, props, lights, colliders, encounters, interactions, and local effects.
An absent Area has no entities and no gameplay simulation.
Transfers replace the resident Area at discrete entrances and exits.
New runs build only the starting Area;
checkpoint loads and combat death recovery build the checkpoint bed's Area.

Surface remains one Area,
including Hushcap Caverns, South Basin, the Crossing,
the surface approach to the Worm Nest,
and the pass mouth behind the Crossing Inn.
[Clara Abbey](monastery.md) and its high ice are a separate outdoor Area beyond that pass.
Unloading interiors removes their render, animation, and physics work
without changing the Surface's own entities.

## Reconstructing an Area

See [content authoring](content-authoring.md) for stable placement keys
and how to restore ongoing behavior without replaying one-time effects.

An Area is rebuilt from authored content and the current run's state.
Rebuilding the same state produces the same gameplay result,
regardless of previous entity IDs.
Spawning or restoring an Area never replays a kill,
rolls corpse loot again, awards XP, or advances the journal.
Encounters, NPCs, merchants, and authored placements use stable IDs so their state survives teardown and rebuild.

Area ownership is tracked through an ECS relationship rather than transform hierarchy alone,
so detached children, dropped loot, and transient effects remain owned by their Area
and despawning the Area instance tears down the entire space in one cascade.

## Live run state and checkpoints

The live run and the [bed checkpoint](saves.md) have different lifetimes.
While an Area is resident, its actors, fixtures, storage, and drops carry live changes.
Before unloading an Area, the run captures the state needed to rebuild it later in the same outing:
wounds on non-regenerating actors, defeat records, unlooted corpses, merchant stock,
collected authored pickups, loose player drops, and caravan progress.
Living actors with natural health regeneration return at full health on re-entry,
and living enemies reset to their authored posts without clearing hostility or contribution credit.

An Area transfer neither writes a checkpoint nor restores one.
On a successful bed save, the checkpoint combines the resident Area's changes
with the captured records for absent Areas under the standing checkpoint rules.
Starting or loading a run replaces live records;
combat death rolls back to the checkpoint.
Sleep advances the day, heals living actors, clears disposable corpse loot,
and applies [renewal](respawning.md) to absent Area records without spawning their entities.

## Transfers and rollback

Transfers use a dedicated phase that shares scene, collider, and [navigation mesh](navigation.md) readiness
with initial loading, without reloading from the checkpoint.
A transfer validates the entrance and prerequisites (such as keys or quest fixtures),
locks gameplay input, settles the departure frame's accepted consequences,
and verifies destination assets before tearing down the source.
It then despawns the source, builds the destination,
waits for required scenes, colliders, and navigation meshes,
probes for walkable landing clearance,
and commits the new Area, player pose, camera orientation, and HUD together.

If destination assets fail to load, the source remains intact.
If construction or the landing probe fails after teardown,
the partial destination is discarded and the source Area is rebuilt at the exact departure state without re-entry resets.
Both paths report failure without granting discovery, quest credit, or a checkpoint rollback.
Out-of-bounds fall recovery from another Area uses the same transfer path to return to the Surface:
to Nivalis from an interior,
and to the pass behind the Crossing Inn from the high ice.
Each outdoor Area has its own out-of-bounds limits.

## Session-wide presentation and asset residency

The player, camera rig, global UI, quest journal, discovery history,
and day clock survive across Area transfers.
The HUD derives its place label from the committed Area and player position,
and the map retains discoveries from all Areas.
Time-of-day and sun settings are session-wide,
while each Area applies its own lighting, local fixtures, and sky elements when active.
Loading requests the starting or checkpoint Area alongside session catalogs, audio and shared visuals.
Characters, equipment, pickups and powers can follow the player between Areas.
Their handles stay available throughout play.
Clara Abbey shares the outpost sky without requiring Surface collision.

A transfer starts loading during the fade and keeps the source intact until destination assets are ready.
Source handles remain available through landing and rollback.
The last departure stays warm for an immediate return,
then gives up its slot when a different destination is requested.
A failed attempt drops the destination after recovery.
Replacing the session releases the old Area handles and tinted material variants.
Live scenes retain their own dependencies until despawn.
Navigation meshes remain cached by Area and layout across visits,
independently of the terrain scenes.
Offline asset validation still checks the entire campaign.
