# Shared Status Effects

Status effects belong to the actor they affect:
players, NPCs, and enemies can each carry effects independently.
[Orbit](skill-trees.md) and items own the permanent capability to trigger an effect;
the shared status system owns the resulting active instances, remaining uses, and cooldowns.
This separation lets enemies inflict penalties without learning perks
and lets perks re-trigger cleanly after prior instances expire.

## Confirmed-event rule

Only confirmed gameplay events grant statuses —
confirmed combat hits (carrying the weapon, Power, or consumable used) or paid Power casts —
never raw inputs, missed attacks, or UI previews.
An action settles its own costs and consequences before granting triggered statuses,
so a newly earned bonus never modifies the action that triggered it.
Each grant captures its source identity and strength at grant time
so swapping gear or defeating the source does not invalidate an active effect.
Only confirmed perk ranks can trigger perk statuses,
and temporary statuses never count toward permanent attribute or skill requirements.

## Reapplication and stacking groups

Effects are organized into catalog-defined groups sharing one quantity and direction
(keeping increases and reductions separate so "strongest" is unambiguous).
Each group sets its instance cap, combined magnitude bound, and reapplication rule:

- **Refresh**: resets the matching source's duration and restores its use budget.
- **Replace**: retires the group and installs the new grant.
- **Accumulate**: adds an independent instance up to the group's cap.

Eligible instances combine per group as additive, multiplicative, or strongest-only,
clamping each group to its bound before applying to the mechanic's derived value.
The owning mechanic enforces its own final bounds (such as non-negative Uumma cost
or unchanged minimum Focus requirements).

## Defense and healing over time

A defense status adds to worn defense as each hit resolves, after any block,
so it needs no upkeep on the actor's gear-derived defense.
Neither effect depends on a particular mechanic, unlike a movement slow or a casting discount;
each catalog entry still names the actors and capabilities it is meant for.

A heal-over-time status restores health on the same gameplay clock that expires it,
so whatever freezes the timer also freezes the healing.
It ignores the post-hit wait that governs natural recovery, and never revives a defeated actor.

A status granted by a Power's cast scales with the caster's Power strength when the cast completes;
statuses granted by hits keep their catalog strength.

## Quotes, reservations, and cooldowns

Durations and cooldowns advance only in active gameplay time,
pausing cleanly during menus, loading, and pause.
Mechanics expose a read-only quote for UI previews and action start.
Starting an action reserves the contributing limited-use charges
and locks the quoted cost through completion:
cancelling releases the reservation unspent,
while completion commits payment, consumes one use per contributor,
and starts any post-use cooldown together.

## Transient lifecycle

Status instances, reservations, and cooldowns are strictly transient:

- **Death**: clears all active statuses, reservations, and cooldowns; corpses carry none.
- **[Area transfer](area-residency.md)**: cancels unfinished actions and discards statuses
  on successful transfer, keeping them only for rollback if a transfer fails.
- **[Sleep](saves.md) and checkpoints**: successful sleep clears all active statuses,
  and checkpoints omit them completely; loading restores permanent triggers ready to fire.

The [daily meal](food.md) is kept outside status groups in its own saved record
so transfers, expiry, or replacement never grant a second meal in one day.

## Implementation

Status catalog definitions, stacking groups, reservations, and lifecycle rules live in
[`crates/plutonian-game/src/statuses/`](../../crates/plutonian-game/src/statuses/mod.rs).
