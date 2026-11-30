# Design documents

Design documents live in
`docs/design/`.
They explain design decisions,
communicate the philosophy
behind them, and give an
overview of how a feature is
implemented at a high level.

A design document is the
authority over implementation
on questions of design.
If the code and the document
disagree about what the game
should do, the document is
right and the code is wrong —
or the design has changed, and
the document must be changed
by that design decision.

## The rule

Design documents do not carry
low-level details, especially
constants that are likely to
be tuned later.
State the goal the tuning
should achieve instead, and
point to where the exact
numbers live — a catalog file,
or the code's named constants.

The heuristic: **would
changing this be considered a
design change?**
If not, it does not belong in
a design document.

A document carrying details
that are likely to change
forces a choice: either every
tuning change must update the
design, or the document
quietly stops being
authoritative.
Neither is acceptable.

## Examples

Bad: "The guards have 140
health and do 20 damage."

Good: "The guards have enough
health that a low-level player
has no chance to kill them,
and do enough damage to kill a
low-level player in about two
hits.
The most likely outcome of
attacking the guards or other
NPCs is player death and a
reloaded save, giving the
player a chance to undo their
decision.
Guard stats are derived from
the same formulas as the
player's, and the exact stats
are defined in the NPC
catalog."

Bad: "The Soldier starts with
X Strength, Y Endurance…"

Good: "The Soldier is the
Strength build archetype, with
enough Vitality and Endurance
to last long in a fight.
Starts with sword and shield.
Very beginner friendly.
Stat details and the flavour
description are found in the
background catalog."

## What belongs

- Decisions, and the reasoning
  behind them.
- The philosophy a system
  follows.
- The goals tuning should
  achieve.
- A high-level overview of how
  a feature is implemented.
- Pointers to where the exact
  numbers and content live.

## What does not belong

- Tuning constants and stat
  tables.
- Exact damage, health,
  prices, speeds, and chances.
- Anything that could change
  without the design changing.
- Scoping: design documents do
  not carry an Out of scope
  section; scoping belongs in
  issue bodies.
