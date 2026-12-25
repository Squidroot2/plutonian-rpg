# Orbit Skill Tree

Orbit lets a player specialise without choosing a class.
A [background](backgrounds.md) shapes which routes are affordable early,
but every branch remains open to every character.
Only the player learns perks,
and repeating attacks, casts, or crafts never grants ranks.

## Separate budgets and permanent minimums

[Attributes](attributes.md) define what a character can do;
skills reward particular ways of playing.
Keeping skill points separate from attribute points lets a player invest in Strength
to wield a weapon while still choosing how to fight with it.

Characters start at level 1 with no skill points
and bank one point for each even [level](experience.md) reached.
Unspent points never expire.
Each purchase spends one point on the next rank of one perk,
requiring permanent attributes that meet all listed minimums without spending them;
temporary bonuses never qualify.
The point budget is deliberately finite so choices remain meaningful through the level cap;
universal mastery is not a goal.

## Radial structure and connectivity

Four branches — Melee, Ranged, Noncombat, and Powers —
radiate from a free centre, joined by a ring of hybrid perks connecting neighbouring branches.
A player can push outward within a speciality
or bridge sideways into another without retracing back to the centre.

Taking a perk's first rank opens all of its graph connections in both directions.
Any new perk must connect to the centre through already-learned perks.
There is no minimum spend per branch or higher prerequisite rank;
every step provides its own benefit.

## Planning and bed-only commitment

Between rests, the Character tab is read-only,
showing the skill balance, learned ranks, connections, and requirements for locked perks.
Spending happens only during sleep at a bed (see [saves.md](saves.md)):
**Sleep** and **Sleep and Save** project rest rewards first
and open a shared draft for Attributes and Skills whenever either balance has points.
Proposed attribute increases count immediately toward draft skill minimums,
and every draft edit preserves validity and connectivity.
Confirming commits both tabs permanently for that morning;
cancelling or choosing **Spend Later** leaves confirmed ranks untouched.

## Perk categories

Permanent capabilities rebuild from each perk's current rank on commit and load.
Higher ranks replace earlier ones rather than stacking with them.
Perks fall into four categories:

- **Passive modifiers**: unconditional improvements to stats, efficiency, or capabilities.
- **Conditional modifiers**: benefits and drawbacks evaluated against the actor's state
  when an action occurs (such as improved aim while stationary paired with slower aim movement).
- **Temporary triggers**: permanent capabilities that trigger timed or limited-use effects
  managed by the shared [status system](status-effects.md),
  such as a confirmed staff hit discounting the next [Power](powers.md).
- **Noncombat and content access**: deterministic rank checks (no rolls)
  that unlock [dialogue](dialogue.md) options, alternative [quest](quests.md) solutions,
  [crafting](crafting.md) capabilities, or optional world inspections.

## Implementation

Perk definitions, graph connections, minimums, and rank tuning live in the skill catalog
(`data/skills/catalog.skill.ron`).
Progression, draft validation, connectivity checks, and capability derivation live in
[`crates/plutonian-game/src/skills.rs`](../../crates/plutonian-game/src/skills.rs).
The [interactive study](mockups/skill-trees.html) illustrates the radial layout.
