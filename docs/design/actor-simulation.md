# Simulation levels for resident actors

A player walking away from a fight must not change who wins.
A civilian approaching from across the valley must still arrive on time.
We can save work when the next decision would only repeat an answer that remains safe.
If delaying it could change an outcome, run the actor at full frequency.

These rules apply within the [resident Area](area-residency.md).
Simulation level controls how often an actor reconsiders optional decisions.
It grants no permission to remove an actor, pause a gameplay clock or hide a target.
Rendering and skeletal animation have separate budgets.

## Choosing a level

Use the most demanding reason that applies.
Consider other actors, interaction range, travel paths and impending threats as well as the player.
Camera visibility alone cannot establish safety.

| Level | When it applies | Work that can wait |
| --- | --- | --- |
| Active | An immediate decision matters, a commitment is underway or safety is uncertain. | None. Run every decision at its normal opportunity. |
| Nearby | An observable or approaching actor has a safe current plan. | Briefly reuse optional choices such as idle facing away from conversation. |
| Distant | An actor outside immediate observation can continue a predictable routine. | Reconsider optional plans less often while the route and local conditions remain valid. |
| Dormant | An idle, stationary actor has no pending obligation and reliable wake detection. | Suspend routine planning until a relevant change. Keep the actor detectable and collidable. |

A moving actor can be Distant but cannot be Dormant.
A quest journey, an alarm response, a pursuit, a search, flight from danger and the return to safety
all stay Active through their consequential steps.
Keep an actor Active while an attack, cast, recovery or target choice can affect a fight.
A purely ambient walk can reuse its destination only while steering, progress and arrival remain correct.

## Transitions and deadlines

| From | Trigger | Result and deadline |
| --- | --- | --- |
| Any | Threat, interaction, consequential command or invalid safety assumption | Promote directly to Active in the same tick, before the affected work. |
| Distant or Dormant | Approaching observation or the player’s travel corridor | Promote to at least Nearby early enough to refresh before the actor is observable. |
| Dormant | A routine becomes due away from observers | Resume at Distant or higher before the scheduled departure. |
| Active | All commitments have settled and no urgent reason remains | Reassess for Nearby or Distant after a sustained quiet interval. |
| Nearby | Clear of the wider exit boundary with a safe continuing plan | Demote to Distant after the quiet interval. |
| Distant | Stationary, idle and covered by wake detection | Enter Dormant after sustained inactivity. |
| Newly resident or restored | Relevance has yet to be established | Start Active and classify from live state before permitting any deferral. |

Use separate approach and retreat boundaries.
Allow for relative speed and the longest permitted gap between optional checks when choosing the approach margin.
A new reason to promote cancels any pending demotion.
Repeatedly crossing the approach boundary therefore cannot oscillate the actor between levels.
On abrupt relocation or a sudden view change, refresh newly relevant actors before presenting stale motion.
If advance warning cannot be guaranteed, retain the higher level.

### Waking without polling every planner

Keep cheap wake detection independent of the work it suspends.
Consider approaching hostile pairs even when both are far from the player.
Check movement through a threat or interaction volume, including a projectile's swept path,
so a fast crossing cannot fall between observations.
A changed allegiance, alarm, newly blocked route, scripted order, scheduled departure
or status change that affects the current plan also invalidates the previous decision.
If a behavior lacks a reliable trigger, keep it Active.

Wake before target acquisition, contact, avoidance or interaction would first depend on the actor.
A threat wakes potential participants without granting knowledge through cover.
Normal sight, range and hit rules still decide what happens.
A miss can wake an actor but cannot award hit credit or cause a damage reaction.

A same-tick wake respects the owning system's schedule.
For a threat known before fixed-step planning, include the actor in that step.
For a hit confirmed later during frame resolution, apply damage, interruption, alarm, death
and quest consequences in their normal order that frame, before dependent checkpoint capture.
The next eligible movement step sees the new decision.
Never replay an already completed physics step or wait for a distant planning interval.

Coalesce repeated wake reasons for the same actor and prioritize urgent work over routine refreshes.
Spread optional reconsideration across ticks with a bounded deadline for each actor.
If a crowd wakes together, pay the required cost immediately.
Defer speculative route refreshes and idle choices first.
When relevance information is stale or incomplete, restore full updates for the affected population.

## What keeps running

- **Movement and physics.** Advance steering, turning, collision, grounding, gait and route arrival on their usual steps.
  Preserve velocity and route progress across level changes.
  Replace invalid movement intent before it moves the actor.
  A level change alone never restarts a walk or snaps an actor to a predicted position.
- **[Navigation](navigation.md).** A pending route request leaves the actor eligible for wakes and fair queue service.
  Continue a still-safe route or stop safely until a usable answer arrives.
  A pending answer does not mean the goal is unreachable.
  Discard results whose actor, goal or Area has changed.
  Keep time-critical journeys on their normal planning path if queue delay would change their outcome.
- **[Combat](combat.md).** Keep perception needed for first contact, attack timing, projectile travel,
  collision, damage, defeat, loot and contribution credit on their normal schedules.
  Include allies, victims and potential intervening actors.
  A projectile continues independently of its shooter's level.
- **Gameplay time.** Advance [statuses](status-effects.md), healing, cooldowns, reservations,
  route waits and quest deadlines exactly as full simulation would.
  Preserve each system's pause and dialogue rules.
  Only optional reconsideration may measure elapsed eligible gameplay time since its last run.
  Refresh once against current state when due.
  Never apply a large accumulated movement step, burst of attacks or second round of timer updates.
- **[Dialogue](dialogue.md).** Keep prompts, eligibility and speaker selection responsive.
  While conversation pauses route walking and enemy planning, the speaker can still turn toward the player.
  Closing dialogue resumes eligible work without charging the conversation time to paused systems.

## Worked sequences

### A passing civilian

A distant walker follows an existing route at normal speed.
The player approaches and the walker becomes Nearby before coming into view.
The player steps into the route.
The walker becomes Active in time to steer around the stationary player.
Opening dialogue stops the walk and allows the speaker to face the player.
After closing it, the walker continues from the current pose.
Leaving sight permits a later demotion, while the walker still reaches the next stop on schedule.
The [Crossing caravan](crossing.md) stays Active while its arrival gates progression,
even if the player leaves the road.

### A shot at a dormant actor

An arrow approaches an idle civilian outside the player's view.
Its path wakes the civilian before contact.
A wall intercepting the arrow leaves health and the journal unchanged.
On a clear shot, a confirmed hit interrupts eligible activity and triggers the usual reactions.
A survivor flees and returns at full frequency.
A lethal hit resolves death instead of starting flight.

### Distant allied combat

In the [mine revolt](methane-mine.md), advancing allies approach a hostile squad while the player retreats.
The encounter wakes both sides before either can acquire a target.
They can engage, switch targets, take damage and die while off camera.
Keep surviving actors Active through disengagement and any required return journey.
Only then can quiet survivors demote.
Distance grants neither immunity nor extra player XP.

### An Area round trip

Leave Nivalis Basin for an interior while a walker is en route and another actor has a pending path.
Settle accepted consequences and capture the normal departure state.
Discard scheduling decisions and invalidate outgoing requests.
An absent Area has no simulation level and accrues no deferred ticks.
[Sleep](saves.md) applies normal healing, status clearing and renewal to the appropriate records
without waking absent actors.
On return, use normal Area reconstruction, including its re-entry resets,
then evaluate relevance afresh.
A failed transfer instead restores the exact departure gameplay state and transient statuses.
Neither path replays missed movement, attacks or rewards.
Checkpoint loads likewise rebuild relevance without saving levels or wake queues.

## Verifying the policy

For [the implementation](https://github.com/Squidroot2/plutonian-rpg/issues/1173),
replay each sequence with the same inputs and fixed timestep against a full-frequency run.

- Compare walker poses and arrival times, interruption, dialogue availability and route resumption.
  Reverse direction repeatedly near the boundary and check for needless transitions.
  Inspect gait and turning in a real window.
- Compare blocked, surviving and lethal shots through resolution and the following movement step.
  Check status expiry and healing across dialogue, pause and wake.
- Compare first contact, attack timing, casualties, credit and disengagement in distant combat.
  Wake a crowd together and verify every urgent actor meets its deadline even with pending paths.
- Exercise transfer success, failure, sleep and checkpoint reload.
  Check restored state, absence of stale path results and exactly-once quest effects.
- Record population by level, optional decision counts, wake latency, transition counts
  and peak activation cost alongside [desktop traces](../contributing/profiling.md).
  Demonstrate fewer distant decisions and measure the cost of wake detection itself.
  If a path diverges from the reference or its safety is unproven, leave it at full frequency.

## Implementation inventory

The shared activation mechanism lives in `crates/plutonian-game/src/simulation_level.rs`.
`ActorRelevance` is attached transiently via `#[require(ActorRelevance)]` and starts `Active` on every spawn,
and in-place restore paths reset it back to `Active`.
Population counts by level, decision counts (`route_decisions`, `enemy_decisions`),
transitions (`level_promotions`, `level_demotions`) and urgent wakes (`urgent_wakes`)
are reported through `plutonian-game::workload::Counter`.

### Paths reading `ActorRelevance`

- **`npc_route::walk_routes`.**
  Defers optional blocker-passing scans and flank probes (`passing_waypoint`) to the `Nearby` or `Distant` cadence,
  spreading distant refreshes across deterministic stagger slots.
  Pause timers, stop arrival, initial path acquisition, continuous path stepping, and dialogue facing stay at full frequency.
- **`enemy::plan_actions` (ground melee: worm, centiworm, broodmother, roach).**
  Skips per-tick sight checks for `Waiting` enemies at home outside `sight_range + ACTIVE_MARGIN_M` (and outside any chamber bounds).
  Pursuing, searching, returning, windup, recovery, displaced, and woken actors stay `Active` every tick.

### Tracked stationary actors

- **`npc_flight::move_fleeing_actors`.**
  Peaceful stationary civilians carry `ActorRelevance` and demote to `Dormant` in telemetry while remaining detectable and collidable.
  `move_fleeing_actors` itself already skips peaceful route/homebound actors and evaluates active flight and return at full frequency.

### Full-rate planners

- **`charger_roach::plan_charger_actions` and `spitter_roach::plan_spitter_actions`.**
  Run at full frequency on their shared disengagement and return path.
- **`enemy::ranged::plan_shots` (hushcap ranged spit).**
  Aiming and launch run at full frequency; projectile travel (`advance_spit`) emits swept wakes for non-`Active` actors.
- **`gullet_moth::plan_moth_actions` / `move_moths`.**
  Airborne 3D chamber AI with vertical swoops; runs at full frequency without vertical wake margins.
- **`sawjaw::plan_sawjaw_actions` / `move_sawjaws`.**
  Single boss encounter with multi-phase chamber mechanics; runs at full frequency.
- **`guard::plan_guard_actions`.**
  Outpost defense AI with faction hostility checks; runs at full frequency.
- **`crossing::village::walk_home` (`Homebound`) and `crossing::caravan::move_caravan`.**
  Scripted arrival and progression-gating travel; kept `Active` as required above.
- **Skeletal animation (`bevy_animation::animate_targets`).**
  Separate presentation budget from decision-level cadence.
