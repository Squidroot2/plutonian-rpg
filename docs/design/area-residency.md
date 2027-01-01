# Active Area residency

## One playable Area

[Actor simulation levels](actor-simulation.md) govern decision frequency within the resident Area.

An [Area](locations.md) is a mechanical space and the unit of world residency.
Only the player's current Area is spawned during play:
its terrain, props, lights, colliders, encounters, interactions, and local effects.
An absent Area has no entities and no gameplay simulation.
Transfers replace the resident Area at discrete entrances and exits.
New runs build only the starting Area;
checkpoint loads and combat death recovery build the checkpoint bed's Area.

The world grows by adding [outdoor Areas](#outdoor-areas) rather than by extending one of them without limit.
Only one Area is ever built, so a larger world does not make any single place slower.
Unloading an interior removes its render, animation, and physics work
without changing the state of the outdoor Area around it.

## Outdoor Areas

An outdoor Area is a large piece of the map under the open sky.
A border joins it to each neighbor through a short transition.
An interior Area is an enclosed space entered from another Area, such as the Old Relay or the Worm Nest.

Nivalis Basin is the outdoor Area where the game starts.
It holds Nivalis, South Basin, Hushcap Caverns, the Listening Flats, the Crossing Inn
and the ground outside the Worm Nest.
It is one place among several and has no special standing as "the outdoors".
[Clara Abbey](monastery.md) and its high ice are the second outdoor Area, beyond the pass behind the inn.
[The Trapper's Ridge](snare-site.md) is the third, through the sled cutting east of the inn.

### Laying out neighbors

All outdoor Areas share one horizontal world frame,
so each stands where it would if the terrain ran on.
Clara Abbey already lies due south of the pass that leads to it,
and the Trapper's Ridge due east of its own.
Keep the player's heading through a border:
walking south out of one Area means arriving in the next still facing south.
Compass bearings, the sky and the [map](locations.md) then agree on both sides.
Ground beyond a border belongs to the neighbor, so two outdoor Areas never claim the same place.

Simulation lives in that shared world frame,
while content is authored in metres local to its own Area's origin.
An Area's origin places its scenes in the shared frame,
and shared code resolves local authored points against it once,
at spawn, discovery, Region lookup, navigation and map placement.
Keeping those frames distinct is what lets one Area move
without rewriting its neighbors, or its own catalogs:
only the origin changes, and everything authored against it follows exactly once.

### Placing a border

Put a border where the land already closes the view: a pass, a tunnel or a canyon bend.
From the mouth, the player should see neither open ground they cannot reach nor an obvious edge of the world.
The approach should narrow and turn enough that the far side is hidden before the prompt appears.
Mark the way with landmarks, since quest markers never do.

The player chooses to cross by interacting with the mouth.
Walking or dodging into it does nothing, so nobody leaves an Area by accident.
Each border works in both directions.
Its landing on each side is clear, level ground a few steps from the mouth, facing away from it.
A blocked landing rolls back as described in [Transfers and rollback](#transfers-and-rollback).

Give two neighbors one border unless a second route changes how the player approaches the place.
Several borders can leave the same hub.
Their approaches must look different from each other, and their landings must not share ground.

### Suggesting what lies beyond

A neighbor is suggested by a distant backdrop: a ridge line, a glow or a tall silhouette above the near cliffs.
The backdrop belongs to the Area it is seen from and loads with that Area.
It has no collision, actors or interactions, and it never requires the neighbor's scene.
Set it at the neighbor's true bearing so it still points the right way after crossing.
Like the sky, it must stay readable through terrain fog.
Hint at scale and mood, but leave out anything the player is meant to discover or that story events can change.

## Crossing in a fight

Crossing any transition ends the chase.
Pursuers do not follow, because the Area they belong to is no longer resident.
Escaping this way is a fair choice, so borders stay usable during combat.
Hostility, defeats and contribution credit survive the crossing.
Living enemies are back at their posts on return, and those that regenerate are at full health.

Leaving must not be a way to win a fight in installments.
Keep encounter posts, patrols and their pursuit limits clear of every landing and mouth.
A player in combat should have to break away and cross open ground before reaching the border,
and a player who has just arrived should never already be in sight of an enemy.
An encounter that guards a doorway stands in front of it on the approach,
where the player has to get past it to use the door.
It never waits at the landing on the other side.
These rules cover entrances to interiors as well as borders between outdoor Areas.

## Travelers between Areas

An absent Area does not simulate, so nobody walks across the world out of sight.
A traveler is always in exactly one Area, and there is no "on the road" state between them.

- **A routine traveler** follows an itinerary that names an Area and a post for each day.
  A trading caravan is the typical case.
  The move happens when [the day turns over](respawning.md) during sleep, so nobody appears or vanishes in view.
- **A one-time journey** belongs to a story event, such as a freed captive going home.
  The traveler sets out on foot while the player is present.
  The journey is finished once the traveler reaches the border, or the player leaves the Area or sleeps.
  The traveler is then at the destination, even if the player follows at once.

Arrival settles these things together:

- The traveler stands at the destination post and is gone from the old one.
- Health and wounds follow the ordinary re-entry and sleep rules.
- Carried stock, scrip, hostility and dialogue history come along,
  because they belong to the traveler rather than to an Area.
- Quest credit for arriving is recorded once.

Death ends all future travel, and the corpse stays in the Area where the traveler died.
A traveler who is fleeing or hostile stays put until calm.
A journey never happens "off-screen" with a random outcome:
an ambush on the road is an encounter the player can see, or it does not exist.
If a quest needs a routine traveler, either they wait at a fixed post or the journal says where to find them.

The [caravan to Nivalis](crossing.md) stays inside Nivalis Basin.
It keeps its own live route, which pauses while the player is in another Area.

Open question: whether a companion can cross a border together with the player.
No current story needs one.
Decide it with the first design that does, including what happens when the companion is in combat or out of reach.

## Size of one Area

An outdoor Area should feel continuous to walk across,
yet load quickly enough that crossing a border is a short pause.
Every outdoor Area works within the same budget for terrain, colliders, navigation, actors and memory.
The current starting values and how they were measured are in the
[residency baseline](../contributing/residency_baseline.md#budget-for-one-outdoor-area).

When an Area approaches its budget, try these in order:

1. Remove cost that adds nothing to play, such as unshared art or dense collision.
2. Move an enclosed place into its own interior Area.
3. Split the Area at a natural break in sightlines and add a border there.

Plan new content as a new outdoor Area when it would need the third step soon.
Partial loading within an Area is not one of the options.

## Adding an outdoor Area

1. Choose its neighbor and the natural break where they meet,
   then place it in the shared world frame at that bearing.
2. Shape the approach, mouth and landing on both sides, and add a backdrop to each side.
3. Give it a name and a lighting mood.
   These facts go in its [Area definition](content-authoring.md#area-definitions).
4. Chart its outline and place its [Locations and Regions](locations.md).
5. Place encounters clear of the border, and choose which ones [renew](respawning.md).
6. Compare it with the size budget at realistic population.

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

### Falling outside the map

Leaving the playable space is always a bug, and recovery is only a safety net.
Every Area handles it the same way:
the player returns to where they last entered the current Area,
whether that was a landing, a checkpoint bed or the start of a new run.
They have already stood there safely, so they cannot drop straight back through the same hole.
Live progress is kept, and no transfer is needed.
The game logs a warning with the Area and position so the hole can be found and fixed.
The limits that detect a fall follow the Area's terrain.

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
Clara Abbey shares the outpost sky without requiring Nivalis Basin's collision.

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
