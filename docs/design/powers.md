# Powers

Plutonians have latent natural abilities.
Studying a manual focuses the mind
enough to use one;
these abilities are called Powers,
and they draw on a resource
named Uumma.
This design establishes the system:
the Focus attribute,
the Uumma pool,
the casting cycle,
learning Powers from manuals,
and the one-active-Power rule.
Two example Powers —
a target-self Heal
and a projectile Crystal Bolt —
pin the system's shape,
the way the methane musket
and the scatter pistol pinned
the ranged weapon system.
More Powers are expected;
the system is designed for them,
and these two are its proof.

## Focus

Focus is the sixth attribute,
governing Powers the way Strength
governs melee and Marksmanship
governs ranged weapons.
Its derived effects use the existing
attributes' formulas
(see `attributes.md`):

- Maximum Uumma follows the pool
  curve health and stamina use.
- Uumma recovery is a percentage
  of maximum per second —
  the slowest of the three pools,
  because Powers are the strongest
  verb a character has.
- Power strength follows the damage
  multiplier curve shared
  with weapons.

The formulas and constants live
with the other derivations
in `src/attributes.rs`.

Each Power also has a minimum Focus,
checked when casting,
the way gear checks minimum Strength
when equipping.
A character can learn a Power
they cannot yet cast,
as they can carry gear
they cannot yet equip.

## Uumma

Uumma is a real-time pool:
casting spends it,
and it recovers continuously
at the rate above.
It is deliberately **not**
a per-day resource.

Like health,
Uumma recovery pauses
after a confirmed hit on the player,
for the same post-hit wait,
restarting on each new hit.
At high Focus
an unpaused pool would refill
fast enough to cast almost
continuously while fighting,
and since damage does not interrupt casting,
the post-hit wait is the only economic pressure
a hit applies to a caster:
burst brought into a fight is unaffected,
while refilling it requires the same disengagement
health does.

The deciding reason is what
already heals the player.
Natural health recovery
(see `combat.md`) restores health
for free once hits stop landing,
so between fights, health scarcity
does not exist to be managed.
A per-day Power budget would guard
a resource that is already free,
and in a fight its effect would be
a hard refusal at exactly the moment
Powers are meant for.
Powers are mid-fight tools:
recovery owns the pauses
between fights,
and the pool's job is burst pacing
inside one —
how many Powers, how soon,
before the pool runs dry
and the character fights on
with weapons and positioning
while it refills.

Current Uumma is not saved.
A loaded character starts
with a full pool,
as they start with full health
and stamina at a checkpoint.

## Build identity

Casting works with weapons drawn.
There is no stance requirement,
no holstering, and no penalty
for holding a weapon.
Build identity comes from attribute investment
and the [perks](skill-trees.md) a player chooses.
Holding a staff grants no casting bonus on its own.

- Attribute points are scarce
  and zero-sum — points per level
  into one shared pool
  (see `attributes.md`
  and `experience.md`).
  A point in Focus is a point
  not in Strength or Marksmanship.
- Recovery is a percentage
  of the pool, so investment raises
  casting *tempo* as well as
  pool size and strength:
  at low Focus a Crystal Bolt
  is an occasional opener;
  at high Focus it is a rotation.
- Minimum Focus keeps the strongest
  Powers specialist-only.
  The two example Powers have
  the lowest minimum — they are
  the basics any character may
  dabble in.

A hybrid build — Focus split
with Strength or Marksmanship —
is a legitimate outcome
of the same arithmetic:
good at both, peak at neither.
The level cap and points per level
are the tuning levers if
convergence ever weakens
these trade-offs.
They are named here
and deliberately not pulled
by this design.

## Casting

One shared casting cycle,
parameterized by the active Power's
definition, the way the firing cycle
is parameterized by a weapon's profile.

- The Cast control (a Gameplay
  control; default Q) casts
  the active Power.
  Q needs no negotiation with Drop:
  Drop is a Menu-category binding,
  consulted while menus are open,
  and Cast is consulted in play —
  the categories are separate
  contexts for the same key.
- Use the effective Uumma cost after any perk or status modifiers
  for the displayed price and the check to start casting.
  Keep that price for the duration of the cast.
  A discount never waives minimum Focus.
- On completion of the cast time,
  the Power's effect happens
  and its Uumma cost is paid —
  a next-cast discount is consumed with that payment.
  Cancellation preserves the charge
  (see the [Battlemage example](skill-trees.md#a-possible-staff-interaction)).
- Cast time is divided by
  the Agility weapon-speed
  derivation (see `attributes.md`) —
  the same derived value that scales
  weapon swings and reloads.
  Uumma recovery is not affected.
  The division is deliberate:
  the pool governs sustained casting,
  so Agility buys burst speed
  and a shorter cast exposure,
  never sustained output.
- Dodging cancels the cast
  with nothing spent.
  Taking damage does not interrupt.
- Walking while casting is allowed;
  sprinting is not.
  Casting is mutually exclusive
  with aiming, reloading,
  and attacking.
- With insufficient Uumma,
  Q starts no cast.
  Pressing Q during another action
  is ignored; there is no
  input buffering.

## Targeting and effects

A Power's definition states
its targeting and its effect.

- **Self** Powers apply to
  the caster directly.
  Healing does not pass through
  the damage resolution —
  it is not a hit.
- **Projectile** Powers fire
  a projectile toward the camera's
  centre — the aim reference
  that always exists, with no
  aim mode required — and resolve
  through the shared combat
  resolution on contact,
  as weapon projectiles do.
  Flat defense reduces a Power's
  damage like any other hit,
  and a landed Power restarts
  the target's health-recovery wait,
  like any confirmed hit.
  There is no magic-specific
  defense rule.

## The two example Powers

**Heal** (self):
its strength, cost, cast time,
and minimum Focus live in its
definition (see Implementation
notes).
Strength is a flat amount scaled
by the Focus multiplier —
not a percentage of maximum health.
A percentage would scale
off Vitality instead,
making Focus decorative
for the Power that introduces it.
At the starting values the pool
holds a couple of full heals,
with another after a short
recovery.

**Crystal Bolt** (projectile):
its damage, cost, cast time,
and minimum Focus live in its
definition (see Implementation
notes).
The bolt flies more slowly than a musket shot
so the player can follow it from release to impact.
It releases to the caster's right
so their silhouette does not hide the launch in the follow camera.
Its luminous, faceted silhouette uses the planet's crystal as its visual reference.

## Learning Powers

Powers are learned from manuals.
A manual is an inventory item;
reading it teaches its Power
and consumes the manual.
If the Power is already known,
reading is refused with a notice
and the manual is not consumed.
Learning does not change
the active Power.
The first pass places a manual
for each example Power somewhere
early and reachable;
their placement is content work
for the implementation,
not part of this design.
Shops, loot, and quest rewards
are future sources on
the same mechanism.

## Interface

- A **Powers tab** on the character
  sheet lists the character's known
  Powers with their cost, strength,
  and minimum Focus.
  Selecting one makes it the active
  Power; exactly one is active
  at a time.
  The selection is a pre-fight
  commitment, like a drawn weapon:
  it is made in menus, so what Q
  will do in a fight never
  surprises the player.
- The HUD shows the Uumma pool
  and a square icon for the active Power
  to the left of the bottom pool-bar stack
  (matching Cast's default Q position
  to the left of forward movement).
  Each Power has its own faceted glyph;
  the icon stays visible at full Uumma
  when the pool bars fade out,
  and greys out whenever current Uumma
  is below the active Power's effective cost.
- The Character tab shows Focus
  like every other attribute,
  and Cast appears in the keybind
  settings as a normal control.

## Save impact

One save version bump covers
the system: Focus ranks
(the sixth attribute),
known Powers,
and the active Power.
Current Uumma is not saved
(see above).
No migration, per the standing
save rule.

## Implementation notes

- Power definitions are data,
  in the content-catalog style
  of the weapon and enemy catalogs:
  name, targeting, strength
  or damage, cost, cast time,
  minimum Focus, and projectile
  values where they apply.
- The casting cycle is one state
  machine over the active Power's
  definition.
  Spending and effects are applied
  through observers, following
  the shared-state rule the ranged
  cycle established.
- Heal adds to the caster's Health
  up to its maximum, outside
  the damage resolution.
- The bolt reuses the ranged
  projectile path and the shared
  resolver.
  It is not a second
  projectile system.
