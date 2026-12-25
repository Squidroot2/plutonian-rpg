# Design documents

Design documents live in `docs/design/`.
They explain design decisions, communicate the philosophy behind them, and give a high-level overview of how a feature is implemented.

A design document is the authority over implementation on questions of design.
If code and document disagree about what the game should do, the document is right and the code is wrong —
or the design has changed, and the document must be updated to record that decision.

## The rule

Design documents do not carry low-level details, especially constants likely to be tuned later.
State the goal the tuning should achieve instead, and point to where the exact numbers live (a catalog file or named constants in code).

The heuristic: **would changing this be considered a design change?**
If not, it does not belong in a design document.
Recording details that change during tuning forces a choice between updating the design on every tweak or letting the document silently go stale;
neither is acceptable.

## Example

Bad: "The guards have 140 health and do 20 damage."

Good: "The guards have enough health that a low-level player has no chance to kill them,
and do enough damage to kill a low-level player in about two hits.
The most likely outcome of attacking the guards or other NPCs is player death and a reloaded save,
giving the player a chance to undo their decision.
Guard stats are derived from the same formulas as the player's,
and exact values live in the NPC catalog."

## What belongs

- Design decisions and the reasoning behind them.
- The philosophy a system follows.
- The goals tuning should achieve.
- A high-level overview of how a feature is implemented.
- Pointers to where exact numbers and content live.

## What does not belong

- Tuning constants and stat tables.
- Exact damage, health, prices, speeds, and chances.
- Anything that could change without the design changing.
- Scoping: design documents do not carry an Out of scope section; scoping belongs in issue bodies.
