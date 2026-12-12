# Enemy Respawning Design

This document describes how disposable enemies return to the world after
the player kills them.
The decisions here were settled in issue #24
and implemented in issue #84.

## The rule

Disposable enemies respawn.
An area's disposable enemies are fully reset once enough days have passed
with no disposable kill in that area.
The period is a named constant (see Implementation notes).
The day counter advances by one when the player sleeps at the starting tent or the crossing inn.
Respawning replaces bodies; it never erases records.
A renewing pickup is the exception:
renewal forgets that it was gathered,
because the plant itself has grown back.

## Disposable and consequential actors

An actor is consequential if it is an individual,
and disposable if it is a population wearing one body.
Consequential actors never respawn,
and their saved state behaves exactly as it does today.

- Disposable: population encounters placed without `consequential: true` in `data/world/catalog.placement.ron`.
  A replacement individual has moved in;
  nothing about the previous one is remembered in the world.
- Consequential: the outpost guards, Nemi, and other named NPCs.
  Their state, including guard hostility, is a story fact and is permanent.

Quest records are not bodies.
The cavern hushcaps' bodies are disposable,
but their defeat records are consequential:
a renewed cavern still counts its chambers as defeated,
and the journal never moves backwards.

The placement catalog declares each placed encounter's classification.
Population placements default to disposable.
Authored individuals set `consequential: true`,
including individual creatures such as the queen and actors assigned to dedicated NPC posts.

Renewal replaces only the due area's disposable placements.
Renewal leaves a consequential placement's health, pose, and defeated record alone.
Its death does not start or reset the area's renewal clock.

## The clock

The snapshot carries a day counter that starts at zero.
Sleeping at either bed advances it by one.
Both sleep choices restore every living actor in every area to full health.
Sleep and Save at any bed also writes a checkpoint at that bed,
which restores living actors at full health when loaded,
with the player spawned at that bed.
There is no real-time clock,
and nothing respawns from play time alone.

## Renewal

Respawn state is tracked per area,
using the area identity:
the surface (which includes the caverns), the Old Relay, and the Worm Nest (`Area::WormNest`).
Each area records the day of its most recent disposable kill.
An area is due when the current day minus that day reaches the
renewal threshold (`RESPAWN_DAYS`, a named constant).
Entering or leaving an area never advances the clock
and never triggers renewal.

Renewal is evaluated at exactly two points:
when the world is built from a snapshot
(game start, save load, and death rollback),
and immediately after a sleep advances the day.
Both are masked transitions,
so nothing ever pops in during play.
The bed's own area renews on sleep like any other;
enemy homes are away from the bed,
and the sleep transition covers the change.

Renewal is a full reset of the area's disposable encounters.
Their saved state is discarded:
the dead return at their homes at full health,
the wounded are reset too,
and corpses, including any unlooted loot, are swept.
There are no wounded survivors.

Wounding an enemy without killing it does not start the timer.
A wounded disposable enemy in an area that is not due heals in place on sleep.
Living consequential actors heal in place on sleep even if their area is due,
keeping their pose and pending contribution credit.
Healing never revives the dead or affects corpse loot;
disposable corpse clearing and area renewal still follow their usual rules.

## Gathered plants

A pickup placement can declare that it renews with its area.
The tuber plants in South Basin do:
a gathered plant returns with the same renewal
that replaces the area's disposable enemies,
so a food source never becomes a finite resource.
One-time loot, such as manuals and stored weapons,
stays collected.

Renewal forgets that a renewing pickup was gathered,
and the bed checkpoint written by the same sleep
does not remember it as gathered either,
so loading that checkpoint shows the plant again.
The renewal flag lives in the placement catalog,
so it adds nothing to the save format.

## Rewards

Every kill of a disposable enemy drops its definition's loot
and awards XP, every time.
Loot is a renewable resource by design;
meat and mycelium are consumables.

Kill XP falls off as the player outlevels the enemy,
so the easiest loop stops paying.
Enemy definitions carry a `level`,
using the shared `Level` type;
the values live in the enemy definitions.
The guard's level is never consulted
(consequential actors are exempt from falloff),
but the field is total,
so no definition is a special case.

`Level` is a general actor attribute,
while progression, earning XP, and advancing stay player-specific.
With `d = player level - enemy level`:

- `d <= 0`: full XP.
- Otherwise the award scales down linearly
  with the difference, reaching zero a few
  levels above the enemy's level.
  The slope is a named constant
  (`FALLOFF_LEVELS`) in the experience code.
- The award is computed in integer arithmetic and floors.

So an area pays in full inside its level band,
decays as the player outlevels it,
and stops paying entirely a few levels above it.
Level costs belong to the progression economy
(see `experience.md`).

Quest XP is never reduced.
Consequential actors are not subject to falloff either:
they die once and award once at full value, as today,
under the existing contribution bookkeeping.
Disposable kills no longer consult or record encounter contributions.

Enemy stats are not scaled to the player, deliberately.
Authored stats stay authored.
An outleveled area becomes safe but unrewarding,
which is the intended pressure toward new areas.

## Why this is enough against farming

This is a single-player game,
so the goal is that farming is never the best strategy,
not that it is impossible.
Two bounds achieve that.
The falloff caps what any area can pay:
an area only pays in full inside its level band
and stops paying four levels above it,
so sleeping to re-clear an area yields a bounded, decaying return.
And renewal requires a period of days with no kill in the area,
so a clear is never immediately repeatable.
Progress, through quest XP and higher-band areas, always pays better.

## Save representation

The new state is the day counter
and one last-kill day per area.
Both are world-level state stored with the snapshot's world state,
not new per-encounter fields.
Adding them was a save format change,
taken with the usual version bump and
golden-fixture and schema updates (see `saves.md`).
The respawn state belongs in the snapshot's
world-state struct.

Death rollback stays consistent by construction:
the day counter and the encounter states live in the same snapshot,
so rolling back restores the pair as of the checkpoint.
A renewal saved at the bed is part of that checkpoint.
Kills and other changes after the checkpoint are undone by dying.

## Implementation notes

Renewal is a rule for building the world from a snapshot,
plus a pass over the live world when a sleep advances the day.
A disposable kill records its area's last-kill day in the run state,
which the next bed save persists;
if the player dies first, rollback discards it consistently.

Tests should cover the day advancing on sleep,
the due boundary just below and at the renewal threshold,
the full reset of dead and wounded enemies,
records surviving renewal
(cavern defeats, journal state, guard hostility),
the falloff curve including the zero floor,
and rollback consistency.
Tuning lives in named constants (`RESPAWN_DAYS`, `FALLOFF_LEVELS`)
and in the enemy definitions' `level` fields,
so the numbers above can move without touching the mechanism.
