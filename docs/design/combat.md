# Combat

## Overview

Combat separates attack detection from shared resolution. 
Attack systems emit `Hit` messages during `CombatSystems::Detect`; `CombatSystems::Resolve` applies damage, reports accepted hits, and marks defeated actors. 
This lets player weapons and enemy attacks share defense, hit protection, death, reaction, and downstream quest/experience behavior.

## Player melee

The player can attack independently with either equipped hand.
  The weapon must remain equipped for its swing to continue.
  Attacks start only while grounded, drawn, outside a dodge, and with menus/dialogue not blocking input. 
A sphere shape cast checks contact at the weapon's impact frame.
  Only the first contact at impact produces a hit.

Player weapon damage is scaled by the Strength derived multiplier before a `Hit` is emitted.
  The multiplier follows the shared damage curve (see `attributes.md`):
  mild scaling around the baseline,
  since damage grows primarily through better equipment.

### Drawn fists

With both hand slots empty, the Holster binding draws and holsters fists instead of weapons.
New and restored empty-handed players start holstered;
an armed loadout keeps the drawn spawn stance,
and stance is never saved.
Fists are a player-only fallback for a wholly empty loadout:
one occupied hand slot, including a shield, keeps the current equipment actions and never punches.
Fists need no inventory item, equipment socket, or save-format change.
Drawing fists uses the same one-handed combat facing and movement as a drawn weapon,
the drawn-fist locomotion block, and the normal main- and off-hand attack bindings,
with each hand winding up, hitting, and recovering independently.
A punch follows the existing melee input gates and toggle-frame precedence,
seeks its clip from the same elapsed time that drives impact,
under the timing contract the fist clip check derives from `SwingKind::Fist.timing()`,
and is cancelled if the loadout stops qualifying before impact.
Punch damage is the named base constant `FIST_BASE_DAMAGE`
through the shared integer Strength rounding,
so neighboring Strength ranks can deal equal damage;
Agility advances impact and recovery through the usual weapon-speed scaling.
Contact is a short forward shape cast from the striking hand's side (`FIST_REACH_M`).
Holstering restores neutral locomotion and travel facing.

## Melee types

Field spear and trident use the two-handed spear animation profile, with a polearm's long reach.
The shortsword uses the independent sword animations and a short reach.
Staves use their own two-handed staff animation profile — a swung sweep, both hands on the shaft — with a reach between the sword's and the spear's.
Staves are ordinary melee weapons whose damage scales with Strength.
They grant no innate casting benefit.
The earned Battlemage [hybrid perk](skill-trees.md#the-staff-interaction) responds to a confirmed staff hit.
Such a trigger uses the weapon that made the hit:
every impact carries the `AttackOrigin` captured when its attack was generated,
so equipping a staff after launching a projectile cannot qualify that projectile,
and swapping weapons after a swing began cannot rewrite its origin at confirmation.
The first staff is the Hushcap Staff, cut from a cavern stalk: an entry-level weapon any character can lift.
Further staves are item catalog entries on the same profile.
The item catalog supplies damage, reach, and contact radius per item.
Starting a swing copies those stats;
a confirmed reach perk such as Wide Sweep then scales the copied reach for two-handed weapons only.
Later capability changes cannot alter a swing already in progress,
and the shared item definition never changes.
Fists, one-handed weapons, and actors without the perk swing at base reach.
An active weapon swing holds the equipped item ID and attack stats for that hand;
a punch holds no item and uses the shared fist stats.
See [Gameplay Data](gameplay-data.md) for authoring details.

## Enemy melee

Enemies use shared pursuit and melee behavior.
The enemy catalog supplies each variant’s movement speed, bite range, windup, recovery, and damage.
A bite is emitted once when its windup expires. 
The worm's bite is the heavier of the two. 
Enemy attacks enter the same shared resolver as player attacks.

## Outpost guards

Two Plutonian guards stand watch at separate posts in Nivalis.
  They stand outside the barracks throughout the caravan arrival.
  One overlooks the Old Relay hatch and the other faces the ice trail out of the settlement.
  A confirmed hit from the player on Nemi or either guard makes both surviving guards hostile.
  Hostility is shared across the outpost and follows the checkpoint.
  A guard pursues only within the settlement's bounds on the surface.
  Leaving that area cancels an active thrust and sends the guards back to their posts,
  where they resume watching their assigned approaches.
  Returning to the courtyard exposes the player to another attack.

Guards use the same equipment slots, swing timing, contact casts, and Strength scaling as the player.
  Their AI alternates usable hands when dual wielding.
  The guards are built to be overwhelming:
  health and defense far beyond a starting player's reach,
  and enough damage to kill a low-level player in about two hits.
  The expected outcome of attacking them is player death and a reloaded save,
  giving the player a chance to undo the decision.
  Their stats live in the NPC catalog,
  derived from the same formulas as the player's.
  Each guard awards XP and leaves the equipped main-hand weapon.
  Guard-inflicted player death uses the normal checkpoint reload.

Nemi and the caravan speakers use the same attribute formulas and equipment rules.
  Caravan speakers become damageable once parked.
  A surviving speaker flees, returns when safe, and resumes dialogue.
  If Tovan dies before examining the five Mycelium samples,
  the examination cannot happen and there is no alternative route.

## Enemy ranged attacks

Hushcaps take root and turn in place to aim.
The enemy catalog supplies their spit and projectile tuning.
  One grows beside a cracked archive conduit in Old Relay.
  Hushcap Caverns groups several across three chambers,
  with rock cover between firing positions.
  A target in range and visible from the vent starts a windup,
  with a contracting cap and a brightening glow.
  Aim locks at the start of the windup so a sidestep or solid cover can break the shot's path.
The projectile sweeps its radius against colliders over a limited range.
  It stops at first contact and submits damage through the shared resolver only when it hits the player.
  The Hushcap recovers between releasing a shot and lining up the next one.
  Dialogue and paused gameplay suspend attacks and flight.
  Defeating a Hushcap clears its projectiles.
  Crossing between Old Relay and the surface clears projectiles in the area the player left.
  The corpse yields one Mycelium through the shared loot panel.

## Damage resolution

For a hit against an actor with health, resolution rejects zero damage,
  an active hit-protection window on the target,
  or a defeated source or target.
  A player in [god mode](developer-console.md#editing-a-character) can still deal and receive hits at zero health.
  Otherwise defense is subtracted with saturation, but a valid hit always deals at least one point:

`applied damage = max(1, saturating_sub(incoming damage, defense))`

Health is reduced by that amount and saturates at zero.
  A shield's defense is a conditional contributor to that defense:
  it counts only while the wearer is blocking,
  and a blocked hit spends the blocker's stamina.
  See `shields.md` for the blocking model.
  A hit-protection timer, when present, is reset to its configured duration after damage.
  The player has a brief protection window;
  its duration is a named constant in the combat code.
  Targets without health accept no ordinary hit; the healthless training target is a deliberate exception that confirms contact without damage.
  Confirmed hits drive reactions, recovery delay, combat feedback, quest responses, and experience credit.

## Death and recovery

When health changes, zero health marks an actor `Dead` and emits `ActorDefeated` unless god mode is active.
  God mode permits recovery from zero and confirmed hits still restart the recovery delay.
  Turning god mode off at zero triggers the same defeat check on resuming play.
  Components opt actors into collider removal and optional corpse lifetime.
  Player health recovery waits after a confirmed damaging hit, then restores fractional-rate health in whole points; any new hit restarts the delay and clears fractional progress.
  Recovery belongs to the actor, not the player alone:
  `HealthRecovery` carries each actor's own post-hit delay and rate.
  The player derives both from attributes (see [Attributes](attributes.md)),
  while creature actors opt in with authored tuning instead.
  The Broodmother is the first creature to do so (see [Worm Nest](worm-nest.md));
  other creatures carry no recovery and never heal naturally.
  The delay is the load-bearing part of that design.
  While hits keep landing, recovery contributes nothing, so a fight is decided by the fight; once an actor breaks contact, the same recovery quietly erases the damage, so an expedition is not a war of attrition either.
  Recovery owns the pauses between fights — which is why active healing (see `powers.md`) is aimed at the middle of a fight, the one window recovery leaves open.
  A corollary for future effects: damage over time only matters if its ticks count as confirmed hits and keep restarting the wait; attrition that never touches the delay is healed as fast as it lands.
  Only the first contact at impact produces a hit.
protection timers advance in fixed updates while playing and outside dialogue.
  Death and hit reactions, collider release, corpse expiry, and presentation are handled by their owning systems.

## Headless balance simulation

`cargo run --locked --bin plutonian-sim` prints deterministic Markdown balance tables without opening a window.
`--ranks` replaces the default rank profiles, and `--data-root` selects another authored catalog directory.
The simulator reads the same item, enemy, NPC, placement, background, and quest catalogs as the game,
and it calls the shared combat, attribute, weapon-timing, and experience formulas rather than keeping its own copies.
This makes it suitable for before-and-after tuning comparisons in design documents and pull requests.

The combat model assumes direct hits.
It does not simulate AI, blocking, hit protection, or projectile travel.
The sustained-travel section models stamina arithmetic separately,
as described below.
Melee time-to-kill uses the weapon's impact and recovery cadence,
while ranged rows start loaded, count direct-hit shots with every pellet landing, and include the fire-and-reload cycle.
Alongside the baseline and all-ranks offense tables,
each background has an offense table for its equipped starting weapons.
These tables use the background's actual starting ranks to show damage, cadence, and time-to-kill at spawn.
Player survivability uses each background's actual starting ranks and equipment,
and an armor matrix covers every body-and-helmet combination, including empty slots.
Shields and blocking are excluded from the survivability tables.

The XP section reports configured enemy rewards and walks the main quest route through the trail, Old Relay, and the cavern Hushcaps.
It applies the same level falloff and level curve as play,
adds quest completion rewards at their route steps,
and reports when each level is reached.
The route list and its direct-hit assumptions are modeling choices in `src/sim.rs`;
the catalogs remain the source of every number.

The sustained-travel section sweeps every Endurance rank
with Agility held at the baseline,
and separately varies Agility
at the baseline pool
to show jumps and dodges per full stamina bar.
Each case compares steady running
against repeating a full grounded sprint
followed by walking back to full stamina,
dividing total cycle distance by total cycle time.
It assumes level ground,
a permitted sprint direction,
no burden penalty, bonuses, or other actions,
and immediate release and re-press between cycles.
It simulates no collisions, AI, or attack timing.
Standing refill is reported for recovery between efforts,
but the travelling cycle walks to recover.
A tie at unrounded precision is distinct
from the first Endurance rank
where the cycle is strictly faster,
and a case that wins at rank 1
or never wins says so explicitly.
A zero sprint drain has unlimited sprint duration and distance,
so its sustained speed is the sprint speed,
and a zero jump or dodge cost is unlimited per full bar.

The pure calculations and candidate parameters live in `src/travel.rs`,
shared with future live trials.
The shipped baseline derives its gait speeds and sprint drain
from `src/player/movement.rs`
and its pool and recovery from `src/attributes.rs`,
while health and Uumma stay out of the experiment.
The three reference cases are reproducible fixtures from #187,
not shipped balance:
change speeds only,
raise the flat drain,
or shift growth into Endurance-discounted sprint drain
with free sprinting at maximum Endurance.
Any `--travel-*` flag adds a custom candidate
starting from the shipped values,
so gait speeds, drain, walking and standing refill,
pool growth, and the Endurance drain discount
can be varied one factor at a time
without recompiling.
Each case prints its effective inputs with units
and the ranks immediately around its crossover,
representative ranks,
and the starting backgrounds' ranks.

## System order

Player and enemy attack detection runs before shared hit resolution.
  Resolution then delays health recovery, marks deaths, releases opted-in colliders, and updates reactions.
  Systems such as experience and quest reactions consume confirmed hits or defeat messages after resolution.
