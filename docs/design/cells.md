# Cells and seamless outdoor travel

A Cell is a portion of the active [Area](area-residency.md) that the engine can prepare
and release independently.
On the walk from Nivalis to South Basin, the player should see the landscape change,
keep running and remain in the same fight even if the engine replaces most of the scenery behind them.
Only an explicit Area transfer can apply Area re-entry rules.

By default the game keeps whole Areas resident.
An Area can keep that policy or stream parts of its content
without changing how authors place content or how the player experiences it.

The South Basin pilot streams the Guide mushroom's decorative gills and roots.
Its silhouette, lighting, collision and Area-wide navigation stay available during preparation,
and the active Area retains its actors and interactions.
A failed detail load can retry while play continues on the same ground.
See [profiling](../contributing/profiling.md#south-basin-scenery-pilot) to enable and compare the pilot.

## Geography and residency answer different questions

[Regions](locations.md) describe where the player is.
The first matching Region in catalog order supplies the HUD label
and its identity can influence [lighting](../../crates/plutonian-game/src/world/lighting.rs).
The [Region index](../../crates/plutonian-game/src/content/locations.rs) accelerates that lookup.
Its grid depends on the authored bounds and can change when a label zone moves.
It cannot serve as the residency grid.

Authors supply an Area, world coordinates and [stable content keys](content-authoring.md).
The engine derives Cells from a horizontal grid anchored to the Area's coordinate origin.
Each Cell includes its lower edges and excludes its upper edges.
Round down on both axes, including at negative coordinates,
so every point has exactly one home even at a corner or outside all Regions.
Initially each column covers all elevations.
Collision, visibility and navigation still use the actual three-dimensional geometry.

A Region can span many Cells and a Cell can contain several Regions or none.
The HUD, lights and discovery checks use the player's committed pose,
never the set of preloaded objects.
Entering a Location can grant its discovery reward once.
A Landmark remains a map reference regardless of whether its detailed model is resident.

## One owner, multiple dependents

The Area owns the lifetime of its content.
A Cell can request an object without owning a second copy.
Separate the object's identity from the set of places that currently need it.

| Content | Ownership and release rule |
| --- | --- |
| Terrain, bridges and other spanning fixtures | The authored placement owns one instance. Every Cell intersecting its world bounds can retain it. Release only after the last dependency ends. Keep indivisible terrain Area-wide if its bounds or dependencies cannot be isolated safely. |
| Moving actors | The live actor keeps its identity and current state. Acquire support at the destination before releasing the old Cell. The original placement remains claimed even when the actor moves away. |
| Detached scene children | Retain the logical owner's lifetime across changes in transform parenting. An independently released object first acquires its own owner. |
| Loose drops and corpses | Track each by its own live record and current pose. A dropped sword belongs to the world after release, even if its former carrier leaves. Preserve remaining loot and collection state. |
| Projectiles | The Area owns each shot until impact, expiry or explicit cancellation. Retain collision and eligible targets along its swept path even after the shooter leaves. |

[Actor simulation level](actor-simulation.md) controls decision frequency.
Even a dormant actor must remain detectable and collidable.
Keep actors and their required surroundings resident whenever a wake, pursuit, return journey,
scheduled departure or other obligation could be missed.
Only replace live state with a record when all observations and deadlines remain equivalent.
If that guarantee is unavailable, retain the live instance.

## From request to release

1. **Preload.** Request the player's surroundings and the ground reachable before more content can be prepared.
   Account for speed, turns, elevation changes, possible landings and sightlines.
   Include the paths of other actors and projectiles that can affect play.
   Prioritize imminent contact and safe ground over speculative scenery.
2. **Prepare.** Keep incomplete work outside gameplay.
   Resolve dependencies, restore live changes and verify scene readiness, colliders,
   grounding and [navigation](navigation.md) for the intended crossings.
   A distant silhouette can preserve a view but cannot provide a walkable surface.
3. **Activate.** Expose a coherent set of terrain, actors and interactions together.
   Keep the previous support until the handoff succeeds.
   Ordinary crossings require no fade, input lock, discovery event or checkpoint write.
4. **Retain.** Keep recently used Cells beyond the preload boundary so a reversal can reuse them.
   A remaining dependency overrides distance and memory pressure.
   Cancel eviction if demand returns before release.
5. **Evict.** Settle accepted actions and capture changed state before removing any sole live copy.
   If capture fails, retain the instance.
   Release only unneeded objects and their unused asset references.
   Cancel obsolete work and discard late results from superseded requests,
   including a new request for the same coordinates after a session change.

If preparation falls behind, keep the last safe support and retry the missing dependency.
Never allow movement onto missing collision or treat an unprepared target as a miss.
Keep essential terrain and collision resident wherever a jump, fall or shot could outrun preparation.
If safe continuation becomes impossible, suspend affected gameplay together before it enters incomplete space,
preserve the live state and surface a recoverable loading failure.
Do not teleport the player, advance combat during recovery or silently reload a checkpoint.
A route that regularly needs this fallback is unsuitable for streaming.

### Crossing a navigation boundary

Start with the existing Area-wide mesh over static terrain.
An eviction must not turn a known connection into a disconnected route.
A path can identify turns beyond the resident ground,
but movement requires ready physical support along the next leg.
Request that support in advance and retain it until the actor clears the crossing.
While waiting, follow a still-safe segment or wait on supported ground.
Keep time-critical routes resident when waiting would change the outcome.
Discard obsolete route results after a goal or Area change.

## Live state and checkpoints

Releasing a Cell is invisible to the game clock.
Wounds follow the normal healing rules, merchants keep their stock,
and collected items stay collected.
Neither leaving nor returning sends enemies home, rolls loot, renews encounters or awards XP.
For example, wound a guard, drop a sword and empty a chest before leaving.
On returning, expect the guard's uninterrupted progress, one sword and an empty chest.

For each stable identity, a live instance takes precedence over its last captured record.
A completed handoff retires the previous copy.
Preserve removal records so rebuilding authored placements cannot resurrect consumed items.
Combine live and captured records exactly once before an Area departure or [bed checkpoint](saves.md).
Apply the ordinary sleep and [renewal](respawning.md) rules to both sets.
Save gameplay identities and poses independently of Cell coordinates and pending requests.
Death or checkpoint loading replaces the run and rebuilds residency around the restored pose.

## Traversal checks

- **Nivalis to South Basin.** Sprint across a corner with an enemy in pursuit, then reverse.
  Keep the enemy, its target and both sides of the crossing supported.
  The label can change before or after the Cell handoff.
  The pursuit continues without a second spawn or a leash reset.
- **Hushcap Caverns.** Visit the cavern and the ground above it at the same horizontal coordinates.
  Both floors share a column.
  Elevation selects the appropriate Region and lighting,
  while collision and route endpoints remain on the correct floor.
- **Listening Flats.** Follow the long road through negative coordinates and pass through successive Cells.
  Preserve the distant escarpment and keep an approaching caravan moving.
  Release stretches behind the travelers when no dependencies remain,
  even while the player stays in the same Region.
- **Unlabeled ground.** Step outside every Region and leave a pickup there.
  The HUD falls back to the Area label.
  After eviction and return the pickup remains available exactly once.
- **Transfer during preparation.** Enter the Old Relay while Surface requests are outstanding.
  Stop new speculative work and invalidate pending results.
  Preserve the committed source through the normal departure capture.
  On success, late Surface completions cannot populate the Relay.
  On failure, restore the exact departure state and rebuild its required surroundings before resuming.
  Neither outcome grants credit for a speculative arrival.

Replay these routes after splitting a Region and after reversing two overlapping Regions.
Preserve the same residency decisions for the same physical inputs.
Only authored presentation may change when a different Region wins.
Then hold the catalog fixed, change the grid and load a checkpoint from the previous layout.
The resident sets may differ but labels, lighting, discovery, actor outcomes and saved identities must agree.

## Choosing where to stream

Prefer whole-Area residency for compact interiors and outdoor spaces where sightlines,
shared assets or ongoing simulation keep most content needed anyway.
Keep the full Area as the reference for comparing identical routes.
Enable partial residency only when [profiling](../contributing/profiling.md) shows useful savings
without traversal stalls, visible gaps or changed outcomes.

Before committing to a rollout, measure how much memory remains tied to shared terrain and assets,
how much preparation time fast reversals require and whether dense columns justify subdivision.
Compare peak and settled memory, loading time and worst traversal frames on current and expanded routes.
Keep the Area mesh unless its measured cost warrants a separate design for connected tiles.
Grid dimensions, preload margins and retention times remain tuning decisions.
