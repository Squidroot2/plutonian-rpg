# Shared status effects

A status belongs to the actor it affects.
A player, NPC or enemy can carry the same effect independently.
[Orbit](skill-trees.md#temporary-effects) owns learned ranks and the permanent ability to trigger a perk.
The shared status system owns the resulting instances, remaining uses and cooldowns.
That separation lets an enemy inflict a penalty without either actor learning a skill,
and lets a perk trigger again after its last effect has gone.

## From an event to an effect

The originating mechanic decides what happened.
Combat confirms a hit after resolving protection and damage,
carrying the weapon used for the attack through confirmation.
Powers confirms a cast on successful payment.
An input, an attempted hit or a preview cannot grant an effect.

Process each confirmed event once in the order the mechanic resolves it.
Settle the action's costs and consequences before granting anything it triggers,
so a bonus cannot modify the action that earned it.
Resolve simultaneous grants from the same event in stable catalog key order.
Later actions see the result, even in the same frame.
Applying a status does not itself emit another hit or cast.

The source supplies its identity, the originating actor and the facts of the event.
The status catalog defines the trigger conditions, recipient (such as attacker or victim),
eligible actor kinds and required capabilities.
The status system rejects a missing or defeated recipient,
a failed condition or a source still cooling down.
Only confirmed ranks can supply a perk trigger.
A recipient must support the affected mechanic, such as having a movement speed to slow.

On each recipient, distinguish grants by effect ID, granting capability or item definition,
and originating actor.
Repeated attacks by the same actor with the same source share that identity.
Changing weapons after the hit cannot change the grant.
Different attackers can contribute independently within the same group.
Capture the strength at grant time so the source can leave or die without invalidating the effect.

## Reapplication and stacking

Each catalog group names one quantity and a common unit and direction,
such as reductions to movement speed.
It sets the reapplication rule, instance limit and maximum combined change.
Keep increases and reductions in separate groups so “strongest” has one meaning.
The catalog supplies magnitudes, durations, use budgets and cooldown lengths.

First decide which instances the recipient keeps.

- **Refresh** resets the matching source's duration and restores its use budget to the defined limit.
  It keeps a single instance and never banks spare uses.
- **Replace** retires the whole group and installs the new grant with its own strength and lifetime.
  Use this when the latest choice must displace even a stronger earlier one.
- **Accumulate** admits a separate instance with its own expiry for each accepted grant,
  including repeats from the same source.

At the instance limit, reject a new entry without extending any existing timer.
Refresh and replacement can still reuse occupied slots.
The limit counts all sources on that recipient, including suppressed instances.

Then combine eligible instances for the action being evaluated.
Additive groups sum signed fractional changes and add the sum to the neutral factor of one.
Multiplicative groups multiply individual factors.
Strongest-only groups take the largest change from neutral,
with the earliest accepted instance winning ties.
Weaker entries keep aging and can take over when the winner ends.
Clamp each group's result to its catalog bound before multiplying group factors together.
Apply that product to the value derived with permanent modifiers under the same action conditions.
The mechanic rounds as needed and enforces its final bounds once.
For example, Uumma cost cannot fall below zero,
and a discount cannot satisfy a Power's minimum Focus requirement.
Temporary changes never count toward permanent progression requirements.

## Time, uses and action costs

Advance durations and cooldowns only in active gameplay time.
Pause and loading freeze both without catch-up.
At a deadline, expire the instance or release the cooldown before processing new actions.
A timed effect lasts until its deadline,
a limited-use effect until its last use,
and one with both ends at the first limit reached.
A cooldown blocks new grants for the same recipient and source identity,
including refreshes, without disabling existing uses or other sources.
Start it on admission for a purely timed effect,
or on spending the last use for a limited-use effect.
Rejection, cancellation and unused expiry start no cooldown.

The affected mechanic exposes one read-only calculation for previews and action start.
Return the effective value and the identities of the limited uses contributing to it.
For additive and multiplicative groups, include contributors in grant order until the cap is reached.
For strongest-only groups, include only the winner.
To avoid spending redundant uses, try removing each candidate in reverse grant order,
keeping earlier removals in place.
Drop it from the quote if the final bounded and rounded value stays the same.
Keep suppressed entries out of this calculation so a runner-up cannot pay for the winner.
The menu and HUD can ask repeatedly without changing any state.
Show the effective price and affordability,
and distinguish an unmet requirement from a shortage of resources.
Show the player active effects, stacks or uses, remaining time and cooldowns,
and indicate which effects are suppressed or reserved.

At action start, check requirements and affordability with a fresh quote.
Reserve its contributing uses together and hold the quoted value through completion.
Other actions cannot claim those uses.
A reservation counts against the use budget even on refresh.
Expiry or replacement ends availability for new actions,
but the in-flight action retains its terms and cannot debit a replacement.
On cancellation or failed payment, release the reservation without spending anything.
Only a still-live instance regains availability.
On success, commit payment, the action and one reserved use per contributor together.
This keeps a long cast from changing price mid-animation.

### A staff hit and the next Power

Consider [Battlemage](skill-trees.md#a-possible-staff-interaction) with a single refreshing charge
and a cooldown after use.
Start with the perk learned, no charge and the trigger ready.

1. Combat confirms a staff hit.
   The status system grants the attacker the charge.
   Uumma is unchanged and the cooldown has not started.
   A miss or a projectile landing while the attacker holds a staff grants nothing.
2. Another confirmed staff hit refreshes the same charge.
   There is still one discount, no Uumma payment and no cooldown.
3. [Casting](powers.md#casting) checks Focus and the discounted price.
   Insufficient Uumma leaves the charge ready.
   Starting the cast reserves it without payment or cooldown.
   Dodging cancels the cast and releases the charge.
   The dodge's own cost belongs to movement.
4. A retry quotes the current cost again and reserves the charge.
   On completion Powers spends the quoted Uumma and applies the Power.
   The status system consumes the charge and starts its cooldown in that same commit.
   Hits during cooldown grant nothing.
   When it ends, a new qualifying hit is needed.

### Two attackers slowing an NPC

Combat confirms a slowing hit from one attacker against a living NPC.
The status system admits a timed slow and starts that source's cooldown.
A second attacker lands a qualifying hit before the first slow expires.
Its independent cooldown is ready,
so the status system adds another instance with a later deadline.

Suppose those grants fill the group and their summed reductions exceed its bound.
The status system caps the reduction and movement enforces its own speed minimum.
A repeat from the second attacker during cooldown fails the source check.
A third eligible source at capacity gains no entry and starts no cooldown.
Neither attempt refreshes either slow.
At the first deadline the status system frees a slot and recomputes from the second slow alone.
At the second deadline movement again uses the NPC's ordinary modified speed.
Each source's cooldown ends on its own clock, independently of those expiries.

## Leaving play and waking up

- **Death.** Cancel the defeated actor's unfinished actions and discard its statuses,
  reservations and cooldowns.
  A corpse carries none of them.
  A lethal departure-frame hit resolves before transfer.
- **[Area transfer](area-residency.md#transfers).** Settle accepted consequences,
  cancel unfinished actions without payment and freeze the source state.
  Keep the remaining effects and cooldowns available for rollback only.
  If preparation fails, restore them to the corresponding source actors with their remaining time,
  including live charges released by cancellation.
  On success discard them for all outgoing actors, including the resident player.
  No Area record stores them.
  Equipment, pools, committed costs and the day's meal survive.
- **[Sleep](saves.md).** Project the morning without changing live actors.
  Cancelling, failing validation or failing to write leaves all charges, timers,
  cooldowns and the meal intact.
  Plain Sleep commits the morning live without changing the checkpoint.
  Sleep and Save commits only after a successful write.
  In either successful night clear all actors' statuses, reservations and cooldowns,
  clear the meal, derive pools from confirmed progression and restore living actors' health.
- **Checkpoint load.** Checkpoints omit all status instances, reservations and cooldowns.
  Restore permanent capabilities ready to trigger, with no pending uses.
  Loading after a failed night still starts from the previous checkpoint,
  even though continuing play after that failure kept the live effects.

The [daily meal](food.md#the-meal) has its own saved record.
Eating spends the day's meal and applies its pool and recovery bonuses until successful sleep.
Restore the recorded meal and its bonuses exactly once on load.
A morning checkpoint therefore has the meal available again.
Keeping food outside status groups prevents transfer, expiry or replacement from granting another meal.
