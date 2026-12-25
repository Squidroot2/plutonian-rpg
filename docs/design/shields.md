# Shields

A shield is off-hand gear for one-handed weapons.
Blocking is a stance, not a passive stat:
while the player holds the block input with weapons drawn,
the shield's defense joins their total,
blocked hits spend stamina instead of health,
and the player trades away attacking, dodging, jumping,
and most movement speed until the shield is lowered.

## Pairing and input

A shield occupies the off-hand slot,
pairing only with one-handed melee weapons or the scatter pistol;
two-handed weapons and dual wielding exclude it.
As a future balance direction, two-handed weapons should compensate
for giving up a shield with longer reach.

Holding the off-hand control raises the shield for as long as it is held.
Because aiming requires an empty off hand (see [ranged-weapons.md](ranged-weapons.md)),
pairing a shield with a scatter pistol disables aiming,
making it a hip-fire weapon that can block between shots.
A holstered shield cannot block.

## Defense and projectiles

Blocking reuses the shared flat-defense combat resolution without adding a new formula:

- The shield's defense counts only while the raise has completed and block is held.
- Chip damage needs no separate rule:
  hits exceeding total defense deal the remainder,
  and valid blocked hits still obey the one-point damage floor.
- Blocking covers the front hemisphere relative to the player's facing;
  hits from behind resolve against unblocked armor defense.
- Projectiles, including enemy spit, block just like melee hits.

If high-damage enemies later make flat defense feel thin,
a dedicated block-reduction multiplier on the shield profile
is the named future tuning lever.

## Stamina and guard break

Holding the shield up costs nothing; only blocked hits spend stamina.

- Cost scales from the incoming hit **before** defense,
  so defense does not discount the same blow twice.
- Strength reduces block stamina cost on an inverted damage-multiplier curve,
  bottoming out around half price at maximum rank.
  Unlike Agility's evasion curve, blocking never becomes free,
  preserving guard break as a real threat;
  Endurance still determines the pool size backing those blocks.
- Stamina does not recover while blocking; lowering the shield is the recovery decision.
- **Guard break**: if a blocked hit costs more than remaining stamina,
  stamina empties, the block drops, the breaking hit resolves against unblocked defense,
  and the player is briefly staggered, unable to block, attack, or dodge.

## Movement and rhythm

While blocking, sprinting, jumping, dodging, and attacking are disabled.
Attacking does not auto-cancel a block;
the intended rhythm is block, release, swing, and re-block.
Movement is allowed in any direction for controlled retreat,
capped at a dedicated blocking speed tuned independently of aiming.
Raising and lowering the shield are brief timed transitions
scaled by Agility's weapon-speed multiplier,
and defense applies only after the raise completes.

## The carapace shield and enemies

The first shield is the **carapace shield**,
cut from a hushcap shell in the scavenged register of field gear.
It has no new item type — it is simply off-hand gear
with high conditional defense, a low minimum Strength for early access,
and enough weight to matter against carry capacity.

Blocking is currently player-only,
since no enemy loadout carries a shield yet,
but the implementation builds on shared actor combat, defense, and stamina systems
so humanoid enemies can adopt the same stance later without a refactor.

## Implementation

Shield stats live in the item catalog (`data/items/catalog.item.ron`).
Blocking stance transitions, stamina cost, guard-break stagger,
and movement speed constants live in [`crates/plutonian-game/src/blocking.rs`](../../crates/plutonian-game/src/blocking.rs).
