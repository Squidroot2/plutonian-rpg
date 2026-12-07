# Loot Tables

Enemy loot today is a single guaranteed drop:
each enemy definition carries
`loot: (item, quantity)`,
and the corpse holds that one stack.
This design replaces the single drop
with a per-enemy loot table,
settles when loot is rolled,
how long a corpse lasts,
and what sleep does to corpses.

## The table

An enemy definition's loot becomes
a list of entries.
Each entry names:

- an item, by its item catalog key;
- a quantity range, minimum to maximum;
- a chance, from just above 0 to 1.

Entries roll **independently**:
each entry makes its own chance roll,
and a kill can produce several stacks,
one stack, or none.
A guaranteed drop is an entry
with chance 1 —
there is no separate guaranteed flag.
A fixed quantity is a range
whose minimum equals its maximum.
An enemy with no entries drops nothing,
as the outpost guard does today.

Independent entries were chosen over
a weighted single-pick table
(one roll, exactly one outcome)
because "this enemy drops meat
and sometimes a rarer thing"
reads naturally as entries,
and because today's guaranteed drops
become chance-1 entries
with no special case.

## Rolling and the corpse

Loot is rolled **once, at death**,
on the shared death path —
it does not matter what killed
the actor (the player, another NPC,
the environment);
the roll is a property of the death,
not of the player's kill.
The rolled stacks are placed
on the corpse,
and the existing corpse loot UI
presents them.
Stacks can be taken individually;
a corpse the player closes
with loot remaining stays lootable.

A corpse persists exactly
while it has loot.
Taking the last stack starts
the corpse's fade,
as taking the single stack does today.
A kill that rolls **zero stacks** —
an empty table, or every chance missed —
never becomes a lootable corpse at all:
the body plays its death
and fades on the looted-corpse schedule,
with no interaction prompt.
An empty corpse the player must open
and close to dismiss was considered
and rejected:
it makes every unlucky kill a chore,
and the corpse's presence is already
the signal that something dropped.

## Corpses and sleep

Sleep is the world's turnover:
it advances the day,
renews areas,
and drives the respawn clock.
It also **clears corpses**.

- **Disposable actors** (population placements without `consequential: true`
  in `data/world/catalog.placement.ron`) —
  their corpses are cleared at sleep:
  unlooted loot on them is lost
  and the emptied husk is hidden.
  The entity deliberately stays until area renewal,
  so a later bed save still records the kill
  instead of resurrecting it on load.
  This is a player-facing rule,
  stated in the player guide:
  loot your kills before you sleep.
  Because saves are only ever written
  at sleep, and cleared corpses save no loot,
  disposable corpse loot never appears
  in the save format at all.
  Clearing at sleep also bounds
  corpse accumulation:
  no lootable corpse, reachable or not,
  outlives the next sleep,
  and renewed enemies never spawn
  into piles of their predecessors.
- **Consequential actors** (individuals:
  named NPCs, guards, bosses) are
  the escape hatch.
  A consequential corpse **persists
  until looted, across sleep included,
  and its remaining loot is saved**,
  keyed by the actor's id alongside
  the other per-individual world state.
  A boss's special drop must never be
  lost because a relieved player
  walked straight to bed after the kill.
  Consequential actors are finite
  and hand-placed,
  so the accumulation concern
  does not apply to them.

The classification is the existing one
from the respawning design —
an actor is consequential
if it is an individual,
disposable if it is a population —
and it is shared:
an actor classified consequential
for respawning and XP
is consequential for corpse persistence.
One classification, all consumers.
Each placed individual declares `consequential: true` in its placement entry,
whether it is a creature encounter or an actor assigned to a dedicated NPC post.
The spawn, renewal, reward, corpse, and checkpoint paths all read that same classification.

A consequential corpse's remaining stacks are checkpoint state,
keyed by the actor's stable encounter ID.
The existing corpse-loot map holds multiple stacks,
so a corpse with several remaining stacks needs no additional save field.

## First pass: conversion only

The first implementation converts
every enemy to the table shape
at exactly today's values,
so behaviour does not change:
each enemy's current guaranteed
drop becomes a chance-1 entry
with its current quantity, and
the outpost guard keeps no
entries.
The values live in the enemy
definitions in
`data/enemies/catalog.enemy.ron`.

Deliberately **not** in the first pass:
hushcap methane pouches.
The ranged weapons design named
hushcaps as the renewable source
of methane pouches;
this design defers the pouch supply
question to crafting or shops,
which are tracked separately
and undesigned.
Until one of them lands,
methane pouches are finite placed stock.
(The design PR for this document
carries a note in
`docs/design/ranged-weapons.md`
correcting its pouch-source claim.)

## Validation

The content validator checks
every loot table:

- each entry's item exists
  in the item catalog;
- each chance is in range (0, 1];
- each quantity range has
  a minimum of at least 1
  and a maximum at least the minimum.

Invalid loot data fails validation,
not a kill in game.

## Implementation notes

- `CorpseLoot` grows from one stack
  to several;
  the loot UI lists the stacks
  and takes them individually.
- Sleep clearing hooks into
  the shared sleep-effects commit
  used by both Sleep and Sleep and Save,
  alongside area renewal
  and the respawn clock.
- Consequential corpse persistence
  must reuse the shared actor systems
  (death, corpse, save),
  not a boss-only side path.
