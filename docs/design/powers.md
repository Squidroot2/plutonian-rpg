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

- Maximum Uumma: `80 + 4 × rank` —
  the pool curve health
  and stamina use.
- Uumma recovery: 5% of maximum
  per second — the recovery grammar
  of the other resources,
  slower than health (10%)
  and stamina (25%),
  because Powers are the strongest
  verb a character has.
- Power strength: `(95 + rank)%`
  of the Power's base strength —
  the damage multiplier curve,
  shared with weapons.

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
Identity between weapon builds,
hybrids, and Power builds comes
from the attribute economy,
not from friction:

- Attribute points are scarce
  and zero-sum — 3 per level
  into one shared pool
  (see `attributes.md`
  and `experience.md`).
  A point in Focus is a point
  not in Strength or Marksmanship.
- Recovery is a percentage
  of the pool, so investment raises
  casting *tempo* as well as
  pool size and strength:
  at Focus 5 a Crystal Bolt
  is an occasional opener;
  at Focus 100 it is a rotation.
- Minimum Focus keeps the strongest
  Powers specialist-only.
  The two example Powers have
  minimum 1 — they are the basics
  any character may dabble in.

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
- On completion of the cast time,
  the Power's effect happens
  and its Uumma cost is paid —
  cost on completion, as a reload
  pays its pouch on completion.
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
  Q gives the standard notice
  and no cast starts.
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
strength 30, cost 40,
cast time 1.0 s, minimum Focus 1.
Strength is a flat amount scaled
by the Focus multiplier —
not a percentage of maximum health.
A percentage would scale
off Vitality instead,
making Focus decorative
for the Power that introduces it.
At base values the pool holds
two full heals, with a third
after a few seconds of recovery.

**Crystal Bolt** (projectile):
damage 30, cost 25,
cast time 0.8 s, minimum Focus 1,
projectile speed 60 m/s,
range 45 m.
The ballistics are the methane
musket's on purpose:
what differentiates the bolt
from a shot is the resource
and the cast, not the flight.
Its visual language is the planet's
crystal — the scatter shard
is the reference.

## Learning Powers

Powers are learned from manuals.
A manual is an inventory item;
reading it teaches its Power
and consumes the manual.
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
  and the active Power's name.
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

## Out of scope

- Further Powers beyond the two
  examples.
  The system is designed for them;
  each will need its own numbers
  and minimum Focus.
- Casting enemies.
  The first pass is player-only,
  but the pool, casting, and effect
  machinery is built on the shared
  actor components where avoidable,
  because casting enemies are
  the expected future.
- Casting implements (staves, foci)
  and any gear that interacts
  with Powers.
- Interrupting casts with damage —
  a named future lever if casting
  proves too safe.
- Per-Power animation sets:
  the art contract for the first
  pass is one shared cast gesture,
  a glow on the caster for Heal,
  and the bolt's crystal projectile,
  with combat-audio notes
  (cast and release cues)
  following the scatter pistol's
  pattern.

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
