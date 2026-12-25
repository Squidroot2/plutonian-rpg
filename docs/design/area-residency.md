# Active Area residency

## One playable Area

An [Area](locations.md) is a mechanical space and the unit of world residency.
Only the player's current Area is spawned during play:
its terrain, props, lights, colliders, encounters, interactions, and local effects.
An absent Area has no entities and no gameplay simulation.
Transfers replace the resident Area at discrete entrances and exits.
New runs build only the starting Area;
checkpoint loads and combat death recovery build the checkpoint bed's Area.
In shipped gameplay every checkpoint bed is on the Surface.

Surface remains one Area, including Hushcap Caverns, South Basin, the Crossing,
and the surface approach to the Worm Nest.
Removing the resident interiors removes their render, animation, and physics work.
It does not reduce the work of the Surface's own entities.

## Reconstructing an Area

Build the Area from authored content and the current run's state.
Rebuilding the same state gives the same gameplay result,
regardless of which entity IDs were used before.
A spawn or restore never replays a kill, rolls corpse loot again,
awards XP, or advances the journal just because an entity was rebuilt.
Use stable encounter, NPC, merchant, and placement IDs wherever the content has them.

Ownership is a Bevy ECS relationship, not hierarchy:
each owned entity carries `AreaMember` pointing at its `AreaInstance`,
and the instance holds the reverse `AreaMembers` collection with linked spawning.
Detaching a child therefore keeps its ownership,
loot and transient effects join by gaining `AreaMember`,
and despawning the instance tears down the whole build in one cascade.

The live run and the [bed checkpoint](saves.md) have different lifetimes.
While an Area is resident, its actors and objects carry live changes.
Before unloading it, capture the state needed to rebuild it in the current run.
On a successful bed save, combine the resident changes with the records for absent Areas,
applying the existing checkpoint rules to both.
Starting or loading a run replaces those live records;
combat death rolls back to the checkpoint.
An Area transfer neither writes a checkpoint nor restores one.

### State audit

- **Terrain, fixtures, and presentation.**
  Build the requested Area's scenes and their matching collision
  from the authored layout.
  Static props, local lamps, access points, crafting stations, the bed, and the practice dummy need no saved entity state.
  Ambient motion is presentation too: it is rebuilt with its scene and never saved.
  The smoke arena is an alternative Surface layout and follows the same ownership rule.
  Scene descendants and anything later detached from a hierarchy remain owned by that Area.
- **Quest fixtures and storage.**
  The journal owns quest actions and permanent world effects.
  A recovered core stays gone, a powered beacon comes back lit,
  and the Relay fixtures and the Crossing gate reflect progress when their Area returns.
  Apply those effects on spawn even when the journal has not changed during the transfer.
  Credit Area entry only after a successful transfer.
  Preserve each encounter's quest triggers and their order:
  for example, a qualifying hit can credit exploration before the same hit credits defeat
  under the [Worm Nest quest rules](worm-nest.md#quest-progression-and-sighting).
  Preserve an in-progress gate opening and resume it when the gate is resident.
  Chest and weapon-rack contents come from their existing run state, not from fresh starter stock.
- **Living enemies.**
  On successful re-entry, a living Area actor with natural health regeneration comes back at full health.
  Other living actors retain their wounds, subject to the existing sleep rules.
  This models recovery without tracking elapsed time away.
  The player's health is unaffected by transfer itself because the player stays resident.
  For the first implementation, all living enemies return to their current authored posts
  with pursuit, attack windup, and recovery animation cleared.
  A flying enemy's post can be a home hover point.
  This position reset is provisional pending playtest of retreat and re-entry;
  it does not reset hostility, wounds on non-regenerating enemies, or pending contribution credit.
- **Defeated actors and loot.**
  Retain defeat state, corpse presence and settled pose, and the remaining stacks for unlooted corpses,
  including disposable ones, until the existing looting, sleep, or renewal rules remove them.
  An absent or fully looted body still has a defeat record.
  A restored dead actor cannot act or block movement as a living actor.
  A flying enemy's corpse must settle on reachable ground,
  even if the player left the Area during the death fall.
  Consequential enemies stay defeated and keep their remaining loot across renewal.
  Their deaths do not start or reset the disposable renewal clock.
  Bed saves keep their existing policy:
  disposable deaths are recorded until renewal,
  while only consequential corpses retain unlooted stacks in the checkpoint.
- **Named NPCs, guards, and merchants.**
  Keep Nemi's and the caravan residents' meaningful poses, flee or homebound progress, defeat state,
  and any pending contribution credit that applies to them.
  Restore guards at their current posts under the provisional enemy reset rule
  and preserve their shared hostility and individual defeat and contribution records.
  Restore merchants' current stock, purse, restock timing, and unlocks.
  Bed-load behavior, such as peaceful residents restoring at home,
  does not apply to a round trip during the same outing.
- **Pickups.**
  Build authored pickups from the placement catalog and the collected-ID set.
  Keep each loose pickup stack and pose in its owning Area for player drops.
  A fresh run seeds no loose supplies; every pre-placed pickup is authored.
  Re-entry returns only the remaining stacks,
  so a pickup collected before leaving cannot reappear.
- **Transient activity.**
  Settle accepted loot, trade, quest, and combat consequences before capturing the source,
  including a defeat or contribution that resolves in the departure frame.
  Clear dialogue, loot and storage targets, entity-bound UI, queued input, and camera motion tied to the old space.
  Cancel outgoing attacks, casts, dodge motion, projectiles, and temporary effects.
  Preserve the player's equipment, inventory, pools, progression, and costs already committed.

### Day, renewal, and the caravan

The day counter and each Area's last disposable kill day are run state.
Apply [renewal](respawning.md) at the existing points:
when building a run from a snapshot and when advancing the day through sleep.
On either sleep choice, heal living actors in all Areas,
clear disposable corpse loot, and reset the due Areas' disposable encounters and renewing pickups.
Apply these changes to records for absent Areas without spawning their entities.
Merchant restock follows the same day boundary.
Consequential deaths, guard hostility, journal actions, and one-time rewards survive renewal.
Ordinary entry and exit neither advance the day nor evaluate renewal.

The [caravan](crossing.md) has run state for its waiting, moving, and parked phases and its route progress.
The approach trigger still starts the wagons on Surface.
If the convoy is moving when the player leaves Surface, pause it and resume at the same route progress on return.
Its wagons, lights, colliders, and villagers exist only on Surface.
Parked wagons remain parked, and residents resume their own settling or flee progress.
The journal continues to own the arrival milestone;
restoring a parked convoy does not announce another arrival.

### Checkpoint representation

The save schema already covers the persistent quest and world flags,
per-Area respawn days, authored pickup IDs, encounter and NPC records,
and consequential corpse loot.
Encounter and authored pickup ownership comes from their placement or owning feature.
Loose pickups record their owning Area explicitly:
[`SavedPickup`](../../src/save/types.rs) stores a stack, an Area, and a position,
assigned when each pickup is created rather than inferred from the map's coordinates,
so the player can drop items in an interior and later save at the Surface bed.
The live Area records carry the same remaining stacks for absent Areas,
and a bed save combines them with the resident Area's pickups
under the [current-version-only save rules](saves.md#file-format).
Live-only state such as wounded health, disposable corpse loot, and convoy route progress
does not change what a bed save promises to restore.

## Transfers

Use a dedicated transfer phase with the scene, collider and [navigation mesh](navigation.md) readiness machinery
shared with initial loading.
Entering the run's existing `Loading` state would rebuild from the checkpoint,
so it remains the path for a new run, an explicit load, or combat death recovery.
Prefer a short fade and hold it with a loading indication if preparation takes longer.

1. Validate a request against the current source and its availability,
   including the Old Relay hatch's beacon prerequisite
   and the inn cellar hatch's key.
   The cellar gate reads key possession alone,
   from either issuance path and regardless of cellar quest state,
   and a missing key shows a locked notice without transferring.
   Accept one transfer at a time.
   Portal `DungeonTarget`s request transfers;
   the maintenance switch and survey log remain local interactions.
2. Lock gameplay and interaction input and settle the source frame's accepted consequences.
   An already committed lethal hit takes the combat death path.
   Check destination assets before tearing down the source,
   and keep enough source state to recover the departure pose and gameplay state if preparation fails.
3. Despawn the source, build the destination, and wait for its required scenes, physics registration
   and navigation meshes.
   Probe for walkable ground and enough player clearance at the destination landing.
   A pending scene, a stale collider, or an arbitrary hit from unrelated geometry is insufficient.
4. Commit the resident Area, player pose, camera orientation, and map/HUD context together.
   Record entry or exit quest actions at this point and release input only when the Area is ready to play.
   Consume the original interact press so a held key cannot immediately send the player back.

If preparation or the probe fails, discard the partial destination,
rebuild the source if it was unloaded, and restore the player at the departure pose.
Rollback restores the source's actual health and positions and does not run the successful re-entry resets.
Show the failure without granting destination discovery, quest credit, sleep effects, or a checkpoint rollback.
If rebuilding the source also fails, keep play paused and offer retry or explicit checkpoint recovery.
Apply the same transfer mechanism to out-of-bounds recovery from an interior,
preserving the existing progress-safe return to Surface.
If that transfer fails and the interior is playable,
return the player to their last grounded interior pose so the fall does not immediately repeat.
Falling out of bounds on Surface needs no Area transfer.

## Session-wide presentation and asset residency

The player, camera rig, global UI, quest journal, discovery history, and the day clock survive a transfer.
The HUD resolves its place label from the committed Area and player position,
and the map retains discoveries from all Areas.
Time-of-day and sun settings are session-wide;
an Area applies its intended lighting when it becomes active.
Charon and the baked `Polar night` panorama belong to the Surface scene.
Local light entities belong to their respective Areas.

Keep the existing asset handles warm in the [loading layer](../../src/loading.rs) initially.
Holding scene, mesh, and animation assets does not keep their world instances alive.
[Navigation meshes](navigation.md#caching) are likewise kept for the process
and saved on disk across launches,
so unchanged Areas skip generation after their first build.
This avoids a second asset load on a round trip,
but still pays for scene instantiation, collider construction, and the first rendered frame.
Measure first entry, warm re-entry, and the Surface rebuild before changing the cache policy.

## Same-Area checks

- **Combat and pursuit:** remove live actor Area comparisons from ground pursuit and Gullet Moth AI,
  Nemi and guard combat reactions, and player and enemy projectile targeting once all participants
  and projectiles have resident ownership.
  Keep distance, chamber bounds, hostility, line of fire, and collision rules.
  Discard outgoing combat work before the destination can use it.
- **Nearby interactions:** remove comparisons between the player and resident speakers, authored pickups,
  corpses, facilities, and portal candidates from interaction discovery.
  Keep world sight, reach, life state, and quest availability checks.
  At action dispatch and in open panels, retain validation that referenced targets are still live
  and belong to the current Area; a stale request must not act on a different visit.
  Keep bed Area validation at sleep dispatch
  (the bed must belong to the player's current Area)
  and verify the source when handling a `DungeonTarget` request.
- **Encounter quest triggers:** rely on residency for the player and the encounter sharing an Area.
  Keep checks for the stable encounter identity, sight range and physics occlusion,
  and confirmed player hits where the quest requires them.
- **Data and boundaries:** retain Area identity on placements, map and discovery data, transfer definitions,
  and renewal records.
  Assert that resident entities and the committed player agree at spawn and transfer boundaries,
  where a mismatch diagnoses an ownership bug.

## Verification of the residency change

Use the [headless and desktop verification paths](../contributing/verification.md).
The fixed-step smoke clock may drive presentation frames,
but gameplay does not tick during the transfer and does not catch up afterwards.
Drivers wait for the committed Area and a grounded player before acting or taking screenshots.
Keep a wall-clock backstop so a stuck scene fails even if normal gameplay time has stopped.
World, cave, Crossing, and Worm Nest coverage should use the same transfer entry points as play
where that coverage crosses an Area boundary.

- Exercise both directions of every portal pair,
  including failure, repeated requests, stale targets, and interior fall recovery.
  Assert that inactive Areas have no scene, light, collider, actor, or projectile entities.
- Round-trip wounded regenerating and non-regenerating actors, non-renewed kills, partially looted corpses,
  a flying corpse whose fall was interrupted, a loose interior drop, and a moving or settling caravan.
  Check committed quest and contribution credit and the absence of duplicate rewards.
- Sleep with interiors absent, including at the renewal boundary,
  then re-enter and compare with a bed checkpoint load and a death rollback.
  Cover disposable renewal and corpse clearing, a defeated consequential encounter and its remaining loot,
  and authored pickup renewal without duplicating loose drops.
- Verify fades, camera and HUD handoff, and the first playable frame on desktop.
  Report transfer latency separately from steady-state frame times.
  Measure the Surface cove and the Worm Nest interior separately;
  a benchmark with a Surface anchor does not measure interior rendering.
