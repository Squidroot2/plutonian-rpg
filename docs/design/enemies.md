# Enemies

## Purpose and roles

The ice worm, Relay roach, Fan Spitter roach, and Hushcap give encounters different pressures using a common combat and death lifecycle.
Worms and roaches close distance and bite;
the Spitter scuttles to a firing distance and pauses to spit;
the rooted Hushcap makes the player read a ranged windup and use movement or cover.
Their different speeds, durability, damage, and attack timings make the same shared rules produce distinct encounters.

The ice worm is slower than a Relay roach
yet faster than a walking player,
and durable, with the heaviest bite.
The Relay roach is fast and
fragile, with a lighter, quicker
bite.
The Fan Spitter keeps its distance
and pauses to spit,
with a readable fan windup.
The Hushcap does not move at
all: its spit is the damage,
with a readable windup.
Their exact health, XP, loot,
speeds, and timings are the
shipped values in
`data/enemies/catalog.enemy.ron`.

Damage is the input to shared combat resolution, so defense and hit protection affect the result.

## Shared pursuit

A line of enemies should spread around a stationary player.
Every living enemy with a collider participates,
including rooted enemies that others need to pass.
Ground attackers, guards and low flyers use the same positions from the start of each fixed step
so one planner cannot react to another actor's movement a step early.
The trailing pursuer steers around the closest body in its way.
Ground pursuers check for walls and walkable support along the detour.
If the preferred side is blocked, they try the opposite side before resuming direct pursuit.
The colliders determine the space needed to pass,
and a flyer high enough to clear another enemy can continue straight ahead.

Another enemy briefly crossing the line of sight does not end pursuit.
Terrain still blocks sight,
and enemies still block physical movement and attack contact.
A biting enemy completes its pass before committing to a heading.
Guards use their own strike check and steer while closing distance,
following a [navigation path](navigation.md) when the direct corridor is blocked
and keeping their direct approach when clear.
While following a navigation path, ground pursuers apply the same crowd passing to the next corner.
Once an attack starts, its facing and contact rules take precedence over steering.

New ground melee enemies inherit this behavior through the shared planner.
Custom planners use the same [pursuit helpers](../../src/enemy/pursuit.rs)
and keep their own movement limits, attack timing and return behavior.
Patrol space can be smaller than the area where an enemy pursues a player.
A deliberate restriction such as the Broodmother's post still limits travel.

## Corner chasing and returning home

When a pursuing ground enemy loses sight behind terrain,
it follows its [navigation path](navigation.md) to where it last saw the player
instead of giving up at once or tracking the hidden player's live position.
Seeing the player again resumes normal pursuit;
while clear sight grazes a tight corner,
the enemy keeps its path until its body corridor clears.
Attacks still require their existing sight and contact checks,
so Chargers never begin a rush and Spitters never begin a windup while the player is hidden.
A searching enemy still counts as a combat threat in [`src/combat/engagement.rs`](../../src/combat/engagement.rs),
and search state is transient and never saved in bed checkpoints.

Reaching the last seen position without seeing the player,
running out of search time (`SEARCH_SECONDS`, currently 4 seconds),
exceeding the leash for either the enemy or the last seen position,
or finding no route sends the enemy home.
Once returning, the existing arrive-first rule applies:
a returning enemy ignores the player until it reaches home.

A wall or ledge between an enemy and its home would leave it stuck and,
because it cannot reacquire the player until it arrives,
passive for good.
Returning ground enemies and guards therefore walk a [navigation path](navigation.md) home,
sized to their own bodies,
so none of them picks a gap it cannot fit through.
The path is dropped as soon as the enemy does anything else or dies.
With no route, it heads straight home.

The Broodmother never leaves the small post in her chamber,
so she does not search around corners, heads straight back, and needs no size class of her own.
Flyers (Gullet Moths and Sawjaws) and rooted Hushcaps are unchanged and have no ground path to plan.

Planners name home in `GroundMovement::homeward` or step a search/chase through `ReturnPath` in [`src/enemy/returning.rs`](../../src/enemy/returning.rs),
so a new ground species only needs a `ReturnPath` with its size class at spawn.

## Melee pursuit

Worms, Centiworms, roaches and the Broodmother share ground movement and melee decisions in `src/enemy/enemy.rs`.
They see the player at perception range when a clear line of sight exists and both are near the enemy's home.
Ice worms use wider sight and leash ranges from `src/worm.rs`
so nearby packmates converge together instead of peeling off singly.
They pursue within the same area, turn toward the player, and begin a bite when in range.
At the end of the windup, the bite hits only if the player is still in range, within a forward cone of the enemy's facing, and visible from the bite origin.
It then recovers before pursuing again.

When sight is lost within the leash, the enemy searches along its navigation path to the player's last seen position before giving up;
when pursuit or search conditions fail, the enemy returns home and must arrive before reacquiring the player.
Movement uses collision-aware sliding and ground probes to avoid unsupported or excessively steep steps.
AI and movement run in fixed updates during gameplay outside dialogue.
The worm's slower, stronger bite contrasts with the faster, more fragile Relay roach.

## Charger roach rush

The Bellows Charger is a cellar roach variant that trades the Relay roach's close-range bite
for a committed charge.
It crawls toward a visible player through the same shared ground pursuit,
then stops at brace distance and compresses low with its legs splayed,
gathering for a short straight rush.
The heading locks when the brace begins,
so sidestepping during the visible telegraph evades the rush entirely.
Once launched, the rush cannot turn.
It stops at the player with a single hit,
at solid cover,
or when its momentum runs out,
and each ending leaves the Charger in a vulnerable recovery
with its armour plates separated wide.
Impacting cover leaves a longer opening than a hit or a miss,
rewarding players who bait the charge into walls.
Thin cover still stops the rush:
each step sweeps the Charger's full collider ahead of it,
so cover cannot be tunnelled through at rush speed.
Killing the Charger during the brace interrupts the attack,
and after recovery it reacquires the player under the same return-home rules as ordinary melee pursuit.
Movement, damage resolution, death, corpse loot and experience all use the shared enemy lifecycle;
only the brace, locked rush and recovery decisions are Charger-specific,
in `src/charger_roach.rs`.
Its pursuit and rush speeds, brace trigger distance, damage and recoveries
are tuning values in `data/enemies/catalog.enemy.ron`,
adjustable without changing the design.

## Hushcap spit

Hushcaps turn in place instead of pursuing.
A visible player in range triggers a windup: the cap contracts and its glow brightens.
The Hushcap locks its aim at the start, giving the player time to sidestep or move behind cover.
The projectile travels over a limited range, sweeping a small radius and stopping at the first collision.
It emits a hit when it contacts the player.
Attacks and projectiles pause outside active gameplay or during dialogue; defeating the owner or leaving its area clears its projectiles.
The ranged implementation lives in `src/enemy/ranged.rs`, with the model and collider in `src/hushcap.rs`.

## Mobile Spitter roach spit

The Fan Spitter is the mobile counterpart to the rooted Hushcap.
Between volleys it scuttles along the shared ground movement:
collision-aware sliding, ground probes, and crowd passing
carry it to a preferred firing distance from a visible player.
Crowded inside that distance, it backs away to regain it;
cornered with no room to back away,
it fires from where it stands instead.
It then plants with its frill spread wide and begins its windup,
locking its aim at the start exactly like the Hushcap,
so sidestepping during the windup or breaking line of sight behind cover
still evades the committed shot.
At full fan extension the shot releases from the mouth
and follows the same projectile rules as Hushcap spit:
a limited travel range, a small swept radius,
the first collision stops it,
and contact with the player emits a hit into shared combat resolution.
The roach stays planted through recovery while its frill dims and folds,
which leaves a readable opening before it can move again.
Killing the Spitter during the windup prevents the shot,
and defeating the owner or leaving its area clears any shot in flight.
Attacks and projectiles pause outside active gameplay or during dialogue.
When sight is lost within its engagement area,
the Spitter searches along its navigation path to the player's last seen position without winding up a shot;
when search ends or the player leaves its leash,
the Spitter returns home and must arrive before reacquiring,
under the same rules as ordinary ground pursuit.
Only the repositioning and firing decisions are Spitter-specific,
in `src/spitter_roach.rs`;
projectile flight, damage, and cleanup stay in `src/enemy/ranged.rs`,
so Hushcaps remain rooted and unchanged.
Its movement speed, preferred firing distance, sight, projectile speed,
damage, and timings are tuning values in `data/enemies/catalog.enemy.ron`,
adjustable without changing the design.

## Sawjaw ceiling roosts and swooping flight

The Sawjaw is a ceiling-roosting beetle-bat implemented in `src/sawjaw.rs`,
with its combat stats and timings in `data/enemies/catalog.enemy.ron`.
Each Sawjaw spawns hanging upside down from an authored ceiling foot anchor
(offset by `ROOST_FOOT_ANCHOR_OFFSET` in `src/sawjaw.rs`)
playing the looping `SawjawRoost` clip.
The colony can pursue a visible player throughout the chamber,
including the approach just inside the entrance.
The inner flight box under the roosts has clearance for high flight.
Sawjaws descend before crossing its edge,
stay low under the sloping roof,
and climb again on their return under the roosts.

The Listening Flats colony lives in the placement catalog as three disposable Surface encounters.
Each placement stores a ceiling foot anchor rather than a model root,
and both ordinary spawning and renewal convert that anchor through the same spawn path,
so a renewed bat always hangs from its own authored hold.
The holds sit more than a wingspan apart above one landing floor,
so folded wings clear the ceiling and a releasing bat can unfold beside its neighbors.
Because the colony is disposable population,
a defeated Sawjaw stays defeated across saves, reloads, and area re-entries
until the Surface renewal clock comes due.
Renewal is a full reset of the area's disposable placements (see [Respawning](respawning.md)):
each Sawjaw placement is replaced exactly once,
the defeated returning at their own holds and any survivors reset with the rest,
while quest records are unaffected.

A roosting Sawjaw wakes when a living player is visible inside the chamber
or when a direct hit lands (`ConfirmedHit`).
A player behind the cliff or outside the chamber cannot wake it by proximity.
On wake, the bat plays the one-shot `SawjawRelease` clip while dropping vertically clear of the ceiling hold before banking.
It then enters `SawjawFlight`, weaving horizontally toward the player while descending into low melee hover altitude.
Pursuing Sawjaws steer around nearby colony members to approach from different angles.
Other Sawjaws can block a bite without breaking sight of the player.

Within melee reach, the Sawjaw locks its heading and plays `SawjawAttack`:
an open-mandible windup with a slight rear-up,
a forward swoop lunge resolving a single bite if the target remains in range, within the forward cone, and unobstructed,
and a low punishable recovery hover.
Dodging out of the swoop, leaving the chamber, or defeating the bat mid-windup prevents contact.
When the player leaves the chamber, breaks line of sight, or dies,
the Sawjaw disengages wherever it is in the chamber.
It stays low until it reaches the high flight box,
flies back beneath its anchor,
ascends vertically to re-grip the ceiling, and returns to `SawjawRoost`, ready to wake again.
On death—whether hanging or airborne—active behavior stops immediately,
`SawjawDeath` plays, and a ground-probed `CorpseDrop` settles the body once above walkable ground.

## Encounter design

Surface worms shelter toward the ice escarpments,
leaving the marked waystone route clear in keeping with Orren's description of a safe path.
West of the trail's midpoint,
a dense pack of ice worms gathers around burrow mounds and a lost scout cache.
A faceted ice ridge hides the worms' glowing mouths and the cache from Nivalis,
including from the zoomed-out camera.
Explorers can head west from the waystones beyond the ridge and follow the bend around the escarpment into the nest.
Its pack density overwhelms low-level explorers,
while a prepared player can pull worms around cover to claim the Survey pike and salvage supplies.
Old Relay contains a worm at the junction, a roach, and a Hushcap beside the archive conduit.
The archive Hushcap replaced a worm, but defeating it is not required to reach the survey log.
Hushcap Caverns combines rooted firing positions with worms and roaches across three chambers; rocks provide cover from spit.
The cavern is part of the surface combat area, while Old Relay is a separate area.

The quest *Contain the Hushcaps* asks for five cavern Hushcap defeats.
The Mycelium ask belongs to Tovan's follow-on quest; see [Shops, Scrip, and Charm](shops.md).
Eligible early defeats count once the objective is reached; the archive Hushcap is separate from the cavern count.
See `data/quests/catalog.quest.ron` for the objective transitions and `src/cave.rs` for encounter identities and defeat tracking.

The Crossing Inn infestation spans the Surface storeroom and `Area::InnCellar` in a staged encounter sequence with no boss.
A single ordinary Relay roach holds the east storeroom's open fight floor,
kept behind solid walls and beyond sight range from the keeper, common room, and bedrooms.
Descending through the locked hatch leads down a ramp to an entry pair of ordinary Relay roaches,
then introduces the Bellows Charger alone in a straight unobstructed charge lane,
followed by Fan Spitters behind staggered solid cooling fins that block spit while leaving weaving lanes,
and ends in an overgrown vault combining ordinary, Charger, and Spitter roaches around mid-room cover with lateral retreat paths.
Every member of this infestation is tagged `consequential: true` and `group: Some(InnInfestation)` in `data/world/catalog.placement.ron`,
so it never revives on renewal or pays duplicate XP,
and `Placements::inn_infestation_roster` exposes the eligible roster directly from authored data without duplicating counts in quest logic;
ordinary Relay roaches elsewhere in Old Relay and Hushcap Caverns remain disposable populations.
Adjust infestation composition and home positions in `data/world/catalog.placement.ron`,
and adjust enemy stats, speeds, ranges, and timings in `data/enemies/catalog.enemy.ron`
(with shared ground sight and leash in `src/enemy/enemy.rs` and variant contracts in `src/roach.rs`, `src/charger_roach.rs`, and `src/spitter_roach.rs`).

## Shared lifecycle and authoring

Species spawn through shared enemy helpers with health, hit reactions, loot, experience reward, death collider removal, and animation ownership.
Worm and roach add ground pursuit; Hushcap adds ranged attack capabilities;
the Spitter combines ground repositioning with ranged attacks.
This capability-based structure lets future enemy types reuse the lifecycle without requiring every enemy to move or attack alike.
Scenes bind animation players when ready;
each model supplies idle, attack, and death clips,
plus optional locomotion and species-specific extra clips (such as a roost-to-flight release).
The ice worm's jaws and inner mouth fade to the color of the mouth cavity as its death clip plays,
giving the player a visible death cue for an enemy that already moves along the ground.
The Relay Roach [rolls onto its back](images/roach-death.jpg) and curls its legs upward,
so players can recognize the corpse even if they missed the roll.
The Crossing Inn cellar roach variants share that faceted chestnut family and belly-up death cue
while distinguishing their roles by silhouette and telegraph in dim cellar light:
the [Bellows Charger](images/charger-roach-poses.jpg) (`charger_roach.glb`)
braces low with splayed legs and compressed overlapping armour plates before its committed rush,
then separates the plates wide during vulnerable recovery;
the [Fan Spitter](images/spitter-roach-poses.jpg) (`spitter_roach.glb`)
keeps its pleated russet frill folded back while scuttling,
plants its feet and spreads the translucent yellow-green glowing fan during windup to spit from the mouth at full extension,
then dims and folds the fan before moving again.
Their exact clip timings, contact and release offsets, ground offsets, and collider dimensions
live in `src/charger_roach.rs` and `src/spitter_roach.rs`.

Attacks emit `Hit` into the shared combat resolver, which applies damage and emits confirmed hits and defeat events.
The player earns XP when they contributed damage to an enemy that is defeated, even if another source lands the final hit.
Unlooted corpses remain available through the Take/Close loot panel; after successful looting they shrink and despawn.
Bed save data preserves encounter state and loot for rollback, including whether the player has contributed toward an XP reward.
See [Combat](combat.md), [Gameplay Data](gameplay-data.md), and [Save and Recovery Design](saves.md) for the related systems and authoring rules.
