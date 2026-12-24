# Worm Nest

## Overview

The Worm Nest is a subterranean ice-worm colony beneath the hidden northwest cove
that already holds the surface pack and scout cache.
An ice burrow in the cove opens into a separate interior `Area` (`Area::WormNest`)
with its own sleep renewal clock and HUD fallback label,
following the same paired visual/collision scene and two-way transfer pattern as the Old Relay
(see [Locations and the Map](locations.md) and [Enemy Respawning Design](respawning.md)).
The surface discovery pin, discovery XP, and cove approach remain unchanged,
and the underground route has no Old Relay or beacon prerequisite.

The nest introduces a single alien species organized into specialized colony castes:
ordinary **ice worms** serve as workers and perimeter drones,
the **Centiworm** is a many-legged ambush flanker,
the **Gullet Moth** is a low-flying predator,
and the **Broodmother** is the giant, non-respawning worm queen at the end of the dungeon.
All four share the same faceted, segmented ice-worm anatomy
and warm amber-orange inner throat glow that fades to the dark mouth cavity on death,
so every caste reads immediately as kin within [Art style](art-style.md).
Horror comes from grotesque anatomical adaptation, unsettling locomotion,
and deep cold darkness punctuated by glowing throats —
never from noisy photorealistic detail that breaks down at third-person camera distance.

## Dungeon route and first view

The surface entrance is a recognizable ice burrow in the existing northwest cove
with a stable approach and return ledge so the shaft never acts as an unintentional fall trap.
Descending transfers the player into a linear four-stage route with a short side pocket
and a clear, readable path back to the exit:

1. **Entry vestibule:**
   a cold, faceted ice landing with a clear return prompt and ordinary ice worms.
   This first space establishes underground lighting, footing, and familiar enemy cadence
   before introducing unfamiliar castes.
2. **Narrow burrow gallery (with a side pocket):**
   tighter carved ice passages and dark side alcoves inhabited by **Centiworms**.
   The cramped sightlines and dark bends let Centiworms rush out unexpectedly
   while keeping enough width for player movement, camera clearance, and Centiworm colliders.
   A short side pocket rewards careful exploration without splitting the main route.
3. **Vaulted cavern:**
   the tunnel opens upward and outward into a tall, wide ice chamber inhabited by **Gullet Moths**.
   The sudden change in vertical and horizontal scale signals a different threat
   and gives flying weaves generous clearance from walls and ceiling.
4. **Occluded approach bend and Broodmother chamber:**
   a deliberate rock-and-ice bend separates the vaulted cavern from the final arena
   so solid collision geometry blocks any early line of sight to the Broodmother.
   Rounding the bend frames the intended first view:
   the giant **Broodmother** dominates the rear center of her cavernous brood chamber,
   her glowing amber throat catching the cold blue-gray facets of the ice,
   while ordinary ice-worm drones patrol the chamber perimeter.
   The floor offers clear flanking room for dodges and strafing,
   and the approach bend remains a legible retreat path if the player needs to disengage.

Lighting stays cold and subdued — blue-gray and near-black faceted ice —
with sparse, concentrated light around the landing, key turns, and creature throats
so floor boundaries, cover, threats, and the return route remain readable at normal camera distance.

## Creature castes

All nest creatures reuse the shared enemy combat, damage resolution, hit reaction,
death, corpse loot, and animation ownership lifecycle
(see [Enemies](enemies.md) and [Combat](combat.md)).
Exact health, damage, speeds, timings, levels, XP, and loot entries belong in
`data/enemies/catalog.enemy.ron` and `data/items/catalog.item.ron`,
and encounter homes and identities belong in `data/world/catalog.placement.ron`.

### Ice worm (worker and drone)

Ordinary ice worms keep their existing surface role, durable pack pursuit, and heavy bite,
using the wider sight and leash profile in `src/worm.rs`
so nearby workers and drones converge together.
Inside the nest they populate the entry vestibule and guard the perimeter of the Broodmother's chamber as her drones.
They remain disposable population encounters that drop renewable worm meat
and award level-scaled XP.

### Centiworm (many-legged caste)

- **Anatomy and silhouette:**
  an elongated, segmented ice-worm body lifted off the ice on dense rows of pale, jointed faceted legs,
  with the same glowing amber-orange jaws and throat.
  Its raised posture and rapid, multi-legged skittering gait make it unmistakable in dark passages.
- **Encounter role:**
  a fast, aggressive ambush flanker placed in dark alcoves and tunnel bends.
  It is faster than an ice worm with a quicker bite cadence and slightly longer reach,
  and less durable than an ice worm while sturdier than a Relay roach.
  The tuning goal is an enemy that punishes hesitation in tight quarters
  without matching the durability of a full ice worm.
- **Combat contract:**
  reuses shared ground movement, pursuit, and bite resolution in `src/enemy/enemy.rs`.
  Its windup rears and splays its forelegs while brightening its throat,
  its forward-cone bite aligns visible jaw contact with the combat frame,
  and a brief recovery pause leaves an opening for counterattacks.
  Defeating it plays a collapse animation and fades its throat glow.
- **Model and clip contract:**
  registers `Idle`, `Attack`, `Death`, and `Locomotion` clips in `ENEMY_MODELS`
  (see [Blender workflow](../contributing/blender_workflow.md)).
  Its collider matches the segmented body so it navigates the narrow burrow gallery
  without snagging or visible collider mismatch.
- **Loot and renewal:**
  disposable population encounter that drops a distinct renewable Centiworm item
  (catalog-defined) and resets at home on area renewal.

### Gullet Moth (flying caste)

- **Anatomy and silhouette:**
  a truncated, swollen ice-worm torso split outward into broad, ragged faceted wings
  framing a gaping, glowing amber gullet.
  Even in low light, the spread wings and suspended glowing mouth read immediately as an airborne horror of the same colony.
- **Bounded single-room flight:**
  rather than building a general 3D flying navigation system,
  the Gullet Moth uses a bounded single-room flight behavior inside its vaulted cavern
  and plugs into the shared health, damage resolution, hit reaction, death, and loot systems.
  - **Patrol and home:**
    each Gullet Moth owns a home hover point and bounded room volume inside the vaulted cavern,
    patrolling in a low aerial hover rather than leaving its chamber through narrow tunnels.
  - **Altitude and melee counterplay:**
    the Gullet Moth is an always-low flyer that hovers just above the floor at melee height
    throughout patrol and combat, using erratic swooping weaves to pressure spacing and aim.
    Staying at melee height guarantees that every melee-only loadout
    (shortsword, staff, and polearm) can strike it whenever in range,
    while ranged weapons and powers can engage it across the cavern.
  - **Aggro, disengage, and surface retreat:**
    it aggros when the player is visible inside its chamber in `Area::WormNest`.
    During pursuit it can leave the inner patrol space to reach the chamber edges
    and pass other enemies.
    If the player leaves its room bounds, dies, or retreats to the surface,
    any active attack cancels immediately and the Gullet Moth returns to its home hover point
    before it can reacquire the player.
  - **Attack tell, contact, and recovery:**
    before striking, the Gullet Moth flares its wings wide, pulls back, and brightens its gullet
    while locking its lunge heading.
    It then darts forward in a swooping strike that can be dodged, sidestepped, or blocked with a shield,
    followed by a brief, steadier recovery hover at melee reach that rewards melee retaliation.
  - **Wall and ceiling clearances:**
    the vaulted cavern provides generous horizontal and vertical margin
    around the hover/weave envelope and wing span so wings and body colliders never clip walls or ceiling.
    Horizontal flight remains collision-aware so the creature slides cleanly inside its chamber
    without getting wedged on geometry.
  - **Death, corpse grounding, and renewable loot:**
    on lethal damage, its combat collider is removed,
    its gullet glow fades,
    and its death sequence drops the body onto walkable cavern floor
    (ground-probed directly below the death position).
    Grounding the corpse guarantees that its distinct renewable drop (catalog-defined)
    is always reachable through the shared loot panel and never stranded in midair or on an unreachable ledge.
  - **Renewal:**
    disposable population encounter; area renewal resets living and defeated Gullet Moths
    back to their home hover points in the vaulted cavern.
- **Model, clip, and chamber contract:**
  registers `Idle` (hover), `Locomotion` (erratic weaving flight),
  `Attack` (wing-flare windup, swoop-strike, and recovery),
  and `Death` (fall to floor and collapse) clips in `ENEMY_MODELS`,
  with a body collider centered on the hovering torso.
  This contract is sufficient to split flying art and flying runtime work into separate issues,
  with observable acceptance requirements for:
  no wall or ceiling clipping during hover, weave, or swoop;
  a readable, dodgeable swoop tell;
  reliable melee hits with all melee weapon types during hover and recovery;
  grounded, reachable corpses and renewable loot on death;
  clean cancellation and home return on disengage or surface retreat;
  and full reset on sleep renewal.

### Broodmother (worm queen)

- **Anatomy and scale:**
  a giant individual ice worm — massive segmented carapace, towering faceted hood,
  and a cavernous amber-lit maw — immediately recognizable as the colony's queen from the approach bend.
- **Consequential encounter:**
  authored in `data/world/catalog.placement.ron` with `consequential: true` and a stable encounter ID.
  She never respawns once defeated,
  pays full one-time contribution-gated XP without level falloff,
  preserves her unlooted corpse and loot across sleep and checkpoint loads,
  and her defeat does not start or reset `Area::WormNest`'s renewal clock
  (see [Enemy Respawning Design](respawning.md) and [Save and Recovery Design](saves.md)).
- **Single-chamber combat loop:**
  the Broodmother uses a dedicated single-chamber encounter built on the shared combat and death lifecycle
  rather than a global boss framework.
  - **Positioning:**
    she holds the center and rear of her brood chamber,
    pivoting and advancing slowly within the chamber rather than pursuing out into the approach tunnels.
    Leaving her chamber or retreating to the surface cancels an active strike and lets her reset to her chamber post.
  - **Tell:**
    she rears high over the player, parting her jaws and flaring her throat bright amber.
  - **Avoidable attack:**
    she commits her facing during the windup and drives down into a heavy lunging jaw slam/strike.
    The windup is long and legible enough to dodge, sidestep, or space clear,
    and heavy enough to punish trading blows carelessly.
  - **Retaliation opening:**
    after impact, her head and forebody rest low against the chamber floor in a clear recovery pause,
    giving melee loadouts a safe window to step in and strike before she coils upright again.
  - **Natural regeneration:**
    while she lives in one continuous chamber visit,
    she gradually regains health through the shared combat recovery system.
    A confirmed damaging hit restarts the post-hit delay,
    and healing then resumes up to her maximum health and no further.
    The delay outlasts a normal slam-and-retaliation cycle,
    so a player who keeps landing hits in her openings makes lasting progress,
    while a longer disengagement gives her time to recover lost ground.
    Lethal damage ends recovery permanently for that run state:
    the defeated queen stays defeated under the consequential rules above,
    and recovery never recreates loot, grants XP, or advances the quest.
    The exact delay and rate are Broodmother tuning in `data/enemies/catalog.enemy.ron`;
    other creatures' regeneration is unchanged.
- **Drone interaction:**
  ordinary ice worms patrol the perimeter of the brood chamber as her disposable drones.
  Players can pull and thin drones back toward the approach bend,
  or weave past them to focus the Broodmother directly.
  Defeating the Broodmother never requires clearing surviving drones.
  When `Area::WormNest` renews after her defeat,
  the disposable drones return while the Broodmother remains dead.
- **Model, collider, and chamber contract:**
  registers `Idle`, `Locomotion` (slow chamber pivot and shift),
  `Attack` (rear-up tell, jaw slam, and grounded recovery),
  and `Death` (collapse and throat fade) clips in `ENEMY_MODELS`.
  Her body collider and attack origin are authored for her giant scale
  rather than reusing the ordinary worm's hard-coded bite origin.
  She exposes a stable target point on her body for the quest sight check.
  The brood chamber provides enough floor radius, ceiling height, and perimeter space
  for her rear-up and slam reach, player dodges, drone movement, and retreat around the approach bend.

## Quest progression and sighting

Discovering the existing `worm_nest` surface location activates the Worm Nest quest in Outpost sessions,
preserving the existing map pin, discovery notice, and one-time discovery XP
(see [Quests](quests.md)).
Loading a valid checkpoint where `worm_nest` is already discovered also activates the quest
without repaying discovery XP.
Journal prose guides the player using world landmarks and cavern progression rather than quest markers.

The quest advances through three ordered objectives:

1. **Enter the worm nest:**
   settles on a successful area transfer into `Area::WormNest`.
   A failed ground probe or cancelled interaction does not advance it.
2. **Explore the worm nest:**
   settles when the player sights the Broodmother inside the nest
   (or engages her with confirmed damage, below).
3. **Defeat the worm queen:**
   settles on the real `ActorDefeated` event for the Broodmother's stable consequential encounter ID.
   Defeating drones, Centiworms, or Gullet Moths never completes this objective.

### Line-of-sight rule

Exploration uses a **player-world sight ray**, not renderer visibility or room proximity:

- **Area and range gate:**
  both the player and the Broodmother must be in `Area::WormNest`
  and within chamber sight range.
- **Origin and target:**
  cast a physics occlusion ray (reusing the Avian obstruction-check pattern from interaction checks)
  from the player's eye height to the Broodmother's stable target point.
- **Occlusion:**
  solid chamber and tunnel colliders block the ray.
  A wall, bend, pillar, or wrong area never awards sight credit.
- **Camera and player facing:**
  neither camera facing nor player facing is required.
  Once the player rounds the occluded bend into an unobstructed world sightline,
  exploration credits reliably regardless of orbit camera angle,
  avoiding missed triggers when strafing and keeping headless verification deterministic.

### Early damage and kill-before-sight

Legal player attacks in the nest already require unobstructed melee contact
or collider-stopped projectile travel inside `Area::WormNest`,
and no other actor in the nest damages the Broodmother.
If a player lands a confirmed hit (`ConfirmedHit`) on the Broodmother in `Area::WormNest`
before the passive sight ray fires
(for example, from a corner-peek projectile or maximum-range shot),
that confirmed hit immediately settles **Explore the worm nest**
and advances the journal to **Defeat the worm queen**.

Because confirmed-hit handling runs before defeat completion
and the Broodmother's defeat is recorded persistently before quest completion XP and checkpoint writes,
both normal sight-then-kill and legitimate kill-before-sight (including a single lethal hit)
resolve cleanly through **Explore the worm nest** → **Defeat the worm queen** → quest completion
without ever crediting passive exploration through a wall
and without ever leaving the journal stuck after a valid kill.

## Implementation and authoring pointers

- **Catalogs:**
  creature stats, behaviors, and levels in `data/enemies/catalog.enemy.ron`;
  new caste drops in `data/items/catalog.item.ron`;
  interior encounter placements, homes, and the Broodmother's `consequential: true` flag in `data/world/catalog.placement.ron`;
  quest definitions and transitions in `data/quests/catalog.quest.ron`.
- **Runtime systems:**
  shared ground pursuit, enemy model registry, and combat/death lifecycle in `src/enemy/enemy.rs`;
  worm throat-fade convention in `src/worm.rs`;
  area identity and two-way transfer in `src/dungeon.rs`;
  quest state and action tracking in `src/quest.rs`;
  collision expectations in `crates/plutonian-assets/src/asset_check/expectations.rs`.
- **Downstream work enabled by this design:**
  underground environment and collision geometry,
  interior area transfer and renewal clock,
  the Centiworm creature and placements,
  separate Gullet Moth art and bounded-flight runtime deliveries,
  the Broodmother and drone chamber encounter,
  and final quest and entrance integration.
