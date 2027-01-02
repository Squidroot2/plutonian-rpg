# Enemies

## Archetypes and combat pressure

[Actor simulation levels](actor-simulation.md) keep threats and committed actions responsive even off camera.

Enemy species share one combat and death lifecycle while creating distinct tactical pressure
through movement, durability, and attack telegraphs:

- **Ice worm:** slower than a Relay roach yet faster than a walking player,
  durable, and carrying the heaviest bite;
  wider perception and leash ranges let nearby packmates converge together.
- **Relay roach:** fast and fragile, applying close pressure with a lighter, quicker bite.
- **Bellows Charger:** a cellar roach variant that trades the bite for a committed rush.
  It approaches, braces low with splayed legs and compressed armor plates while locking its heading,
  then launches a straight rush that cannot turn.
  Sidestepping during the brace evades it cleanly;
  stopping on a hit, solid cover, or momentum leaves its plates spread in vulnerable recovery,
  with cover impacts granting a longer punish window.
- **Hushcap:** rooted in place, turning to aim.
  Its cap contracts and brightens during a windup that locks aim at the start,
  giving players time to sidestep or take cover before a projectile fires and stops on first collision.
- **Fan Spitter:** a mobile ranged roach that scuttles to a preferred firing distance
  (backing away if crowded, or firing if cornered),
  plants with its glowing pleated frill spread wide for an aim-locked spit windup,
  and stays planted while folding its frill during recovery.
- **Sawjaw:** a ceiling-roosting beetle-bat that hangs upside down until a living player is visible inside its chamber or lands a hit.
  It drops from its ceiling hold, weaves into low melee hover,
  and delivers a locked-heading swoop lunge before hovering in recovery.
  While the player stays in its chamber, it keeps pursuing through brief breaks in sight.
  When the chamber empties or pursuit ends, it routes around obstacles in its flight space back to its ceiling hold;
  if killed mid-air or roosting, its corpse settles onto reachable ground.
- **Frost puff:** small, skittish, non-hostile crystal-tufted wildlife that never attacks back.
  Walking allows a closer look before it startles with a quick pop-up hop and alerts nearby packmates,
  while running, sprinting, or taking a hit sends it bounding away across walkable slopes.
  Once safely out of range, it pauses to peek back before hopping home along the navigation mesh.
  Hunting one down yields no XP,
  and only rarely drops a valuable **frost puff eye** (1 in 50).

Exact health, XP, loot, speeds, ranges, and timings live in `data/enemies/catalog.enemy.ron`.
Hostile Uumma-wielding Plutonian archetypes — **Clan Casters** and **Clan Hunters** —
build on the shared Plutonian rig, navigation mesh, and [Power](powers.md) systems rather than creature models
(see [The Clan](clan.md)).

## Shared pursuit, return, and readability

Pursuing enemies spread around a stationary player by steering around neighboring colliders
(checking for walls and walkable ground along detours),
so a pack fans out instead of stacking in a single file.
Another enemy crossing line of sight does not break pursuit,
though terrain still blocks sight and bodies still block movement and strikes.

When a pursuing ground enemy loses sight behind terrain within its leash,
it follows its [navigation mesh](navigation.md) path to the target's last seen position
rather than giving up immediately or tracking a hidden target live.
Attacks still require sight and contact checks,
and search state counts as active combat while remaining transient and unsaved.
Reaching the last seen position without sight, running out of search time,
exceeding the leash, or having no route sends the enemy home.
The Broodmother, Gullet Moths, and rooted Hushcaps do not search around corners;
pursuing Sawjaws hold pursuit through brief breaks in sight inside their chamber rather than resetting behind cover.

When pursuit or search ends, returning ground enemies and guards follow a [navigation mesh](navigation.md) path
sized to their body class so walls and ledges never trap them permanently.
Returning enemies ignore the player until they reach home,
preventing infinite kiting without getting stuck.

Every species communicates attacks and deaths clearly in dim lighting.
Ranged and charge attacks lock aim at the start of a readable visual windup
and clear in-flight projectiles if the owner dies or the player leaves the Area.
Death cues distinguish corpses from living threats:
the ice worm's glowing mouth fades as it collapses,
and the roach family [rolls onto its back](images/roach-death.jpg) with curled legs
(see also the [Bellows Charger](images/charger-roach-poses.jpg) and [Fan Spitter](images/spitter-roach-poses.jpg) poses).

## Encounter placement philosophy

Encounter layouts live in `data/world/catalog.placement.ron` and reinforce each area's role:

- **Nivalis Basin and trail:** ice worms shelter toward the escarpments so the marked waystone road stays safe,
  while a dense pack behind a western ridge guards a high-risk scout cache.
  Small clusters of Frost puffs graze along the northeast ridge climb toward the high crystal cavern —
  in the lower gorge bend, around the midway frost-crystal pocket, and along the ridge overlook balcony —
  scattering off the slope as the player ascends.
- **Old Relay:** spreads roaches, worms, and two Hushcaps
  across the concourse, lower generator vault, west ice breach, and archive conduit.
- **Hushcap Caverns:** pairs rooted Hushcaps with worms and roaches across three chambers
  with rock formations for ranged cover.
- **Listening Flats cave:** houses a disposable colony of ceiling-roosting Sawjaws
  spread over three increasingly dark chambers (see [The Waystone Road](waystone-road.md)).
  Each chamber’s group wakes only when someone enters it.
  The whole colony renews when Nivalis Basin renews.
- **Crossing Inn storeroom and cellar:** stages a permanent, consequential roach infestation
  with no boss — opening with a single storeroom roach,
  then escalating through ordinary roaches, a solo Bellows Charger in an open lane,
  Fan Spitters behind staggered cooling fins, and a combined final vault with mid-room cover.
  Because the infestation is consequential, defeated members never respawn on renewal.
- **Nivalis Basin Clan hideouts:** three wildlife-free interior dungeons off expanded edges of Nivalis Basin
  (the Ice Vault, the Sunken Relay, and the Crystal Fissure; see [Nivalis Basin Clan Hideouts](clan-hideouts.md)),
  always occupied by tiered disposable Clan squads that engage on sight and renew on independent Area clocks.
- **Tholin Burrow:** a compact subterranean burrow near the Trapper's camp ([snare-site.md](snare-site.md))
  housing disposable Centiworms around warm thawed tholin vents and frost crystal seams,
  providing a second renewable frontier source of centiworm chitin and bomb/trap materials,
  the creatures on the burrow's own renewal clock and the outcrops on their gathered-day cooldowns.

## Capability-based lifecycle

All species build on shared enemy helpers for health, hit reactions, loot tables,
XP contribution, death collider removal, and animation playback,
opting into ground pursuit, ranged attacks, or species-specific behaviors as needed.
Attacks feed into the shared [combat](combat.md) resolver,
corpse loot and renewal follow [loot-tables.md](loot-tables.md) and [respawning.md](respawning.md),
and encounter states persist through [bed checkpoints](saves.md).
