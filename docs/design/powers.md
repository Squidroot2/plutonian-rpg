# Powers

Plutonians have latent natural abilities called Powers.
Studying a manual focuses the mind enough to use one,
drawing on a personal resource named Uumma.
The system is built to support an expanding set of Powers,
anchored by two foundational examples: Heal and Crystal Bolt.

## Focus

Focus is the sixth attribute,
governing Powers the way Strength governs melee
and Marksmanship governs ranged weapons.
It uses the same derivation families as the other attributes
(see [attributes.md](attributes.md)):

- Maximum Uumma follows the shared pool curve.
- Uumma recovery scales as a percentage of maximum per second,
  recovering more slowly than health or stamina
  because Powers are a character's strongest verbs.
- Power strength follows the shared weapon damage-multiplier curve.

Each Power also requires a minimum permanent Focus to study and cast,
parallel to minimum Strength on gear.
Characters may carry a Power manual before meeting its minimum Focus,
just as they may carry equipment they cannot yet wield,
and study the manual once their confirmed Focus reaches the requirement.

## Uumma

Uumma is a real-time pool that spends on cast and recovers continuously.
It is deliberately not a per-day resource:
natural health recovery (see [combat.md](combat.md)) already restores health between fights,
so a daily budget would guard a resource that is free out of combat
while refusing Powers in the middle of a fight where they belong.
Instead, Uumma governs mid-fight burst pacing —
how many Powers a caster can spend before falling back on weapons and positioning.

Like health, Uumma recovery pauses briefly after a confirmed hit on the caster,
restarting on each new hit.
Because taking damage does not interrupt casting,
this post-hit wait is the economic pressure a hit applies to a caster:
bringing burst into a fight is unaffected,
but refilling the pool requires disengaging just as health recovery does.
Current Uumma is not saved; loading a checkpoint restores a full pool.

## Build identity

Casting works with weapons drawn, with no holstering or weapon penalty;
holding a staff grants no intrinsic casting bonus on its own.
Build identity comes from zero-sum attribute investment
and chosen [perks](skill-trees.md).
Because Uumma recovery scales with pool size,
Focus raises casting tempo alongside capacity and power strength,
turning an occasional opener into a sustained rotation at high ranks.
Minimum Focus reserves stronger Powers for specialists,
while hybrid builds naturally trade peak output for versatility.

## Casting and targeting

All Powers share one casting cycle parameterized by their definition:

- Starting a cast requires meeting minimum Focus
  and affording the effective Uumma cost after active perk or status modifiers.
  The quoted cost is held for the duration of the cast
  and spent only when the cast completes.
- Agility scales cast time through the same weapon-speed derivation
  used for swings and reloads, buying faster burst and shorter exposure
  without increasing Uumma recovery.
- Dodging cancels a cast with nothing spent and preserves next-cast charges.
  Taking damage does not interrupt casting.
- Walking is permitted while casting, but sprinting is suppressed;
  casting is mutually exclusive with aiming, reloading, and attacking,
  with no input buffering.

A Power's definition chooses its targeting:

- **Self** Powers apply directly to the caster —
  such as direct healing, stamina restoration, or temporary [status effects](status-effects.md) —
  bypassing combat damage resolution.
- **Projectile** Powers launch toward the camera centre for the player
  (requiring no aim mode),
  or along a heading locked when the cast starts for a non-player caster.
  They resolve through the shared combat hit pipeline,
  respecting flat defense, resetting the target's health-recovery wait,
  and optionally applying a confirmed [status effect](status-effects.md) on hit.
  There is no separate magic-defense stat.
- **Outward pulse** Powers radiate a short-range burst around the caster,
  resolving hits and any attached status effects through the shared combat pipeline.
  A pulse strikes everyone in reach except its caster, friend and foe alike:
  the player's can wound civilians and turn guards hostile,
  and a non-player caster's can wound its allies.
  Terrain between the caster and a target is cover.

## Learning and active selection

Powers are learned by reading manual items from the inventory.
Reading a manual requires meeting the Power's permanent minimum Focus;
if Focus is too low, reading refuses cleanly without consuming the manual so the player can return after training.
Otherwise reading consumes the manual unless the Power is already known,
and learning never swaps the currently active Power.
The player selects exactly one active Power from the character sheet's Powers tab
as a pre-fight commitment, so casting in combat always has a predictable result.

While foundational manuals can be found in the world,
deeper study and additional Powers are tied to [The Order of The Creator](mystic-order.md)
and the optional Novice Focus lessons at Clara Abbey
(see [Story](Story.md) and [Lore](Lore.md)).

## Foundational Powers

- **Heal** (self): restores a flat amount scaled by Focus rather than maximum health,
  ensuring Vitality cannot substitute for Focus.
  Tuned so a starting pool supports a couple of casts before needing recovery.
- **Crystal Bolt** (projectile): a slower, visible crystalline projectile
  giving casters a readable mid-range attack that shares the ranged projectile path.
  The player releases it slightly right of centre
  so their own silhouette does not obscure it;
  a non-player caster releases it from the centre line.

## Inward Novice Powers

The Order's Inward Elder teaches three self-targeting Powers across the Novice Focus band
(see [The Order of The Creator](mystic-order.md)):

- **Crystalline Ward**: a brief shell that takes a flat amount off every hit while it lasts.
  Hits do not wear it out, so it is worth most against many small blows,
  and a hit always deals at least the shared minimum damage.
  It holds from every side and through a broken guard, unlike a raised shield.
- **Second Wind**: restores stamina at once, scaled by Focus rather than maximum stamina,
  trading the slower pool for the one that pays for dodges, blocks, and sprints.
- **Mending**: heals steadily for a while.
  It restores more health for its Uumma than Heal but takes time to do it,
  so Heal stays the answer to an emergency.
  Unlike natural recovery, it keeps healing through hits.

Focus scales the strength of a granted status, never its duration.
Recasting a ward or Mending replaces the running one instead of stacking.
The status HUD shows what is active and for how long.

## Outward Novice Powers

The Order's Outward Elder teaches three Powers across the Novice Focus band
(see [The Order of The Creator](mystic-order.md)):

- **Frost Pulse** (outward pulse): a ring of white frost sweeps out to exactly the pulse's reach,
  damaging and briefly slowing everyone inside it but the caster.
- **Rime Bolt** (projectile): a pale, spiked burr of frost that hits lightly
  but slows its target for longer.
- **Crystal Lance** (projectile): a violet spear that flies faster and hits harder than Crystal Bolt,
  at a higher cost and a longer cast.

Each keeps its own silhouette and color so the four offensive Powers stay distinct in dim light
([side by side on the unlit Flats](images/outward-powers.jpg)).
Both slows share the movement-slow stacking group with weapon-inflicted slows.

## Implementation

Focus derivations live alongside the other attributes in
[`crates/plutonian-game/src/attributes.rs`](../../crates/plutonian-game/src/attributes.rs).
Power definitions live in the power catalog under `data/powers/`,
and casting reuses the shared ranged projectile and combat hit resolution.
A `SelfStatus` Power names a status in `data/statuses/catalog.status.ron`,
which must use the `ConfirmedCast` trigger.
The outward burst lives in
[`crates/plutonian-game/src/outward_pulse.rs`](../../crates/plutonian-game/src/outward_pulse.rs).
A projectile or pulse may name an `on_hit_status`,
which must use the `ConfirmedPowerHit` trigger in `data/statuses/catalog.status.ron`.
Each outward Power also needs a scene in `POWER_MODELS`
in [`crates/plutonian-game/src/loading.rs`](../../crates/plutonian-game/src/loading.rs).
Hostile Clan casters share this same catalog, casting cycle, and post-hit Uumma recovery pause
(see [The Clan](clan.md)).

A non-player caster is spawned with `caster_components`
in [`crates/plutonian-game/src/powers.rs`](../../crates/plutonian-game/src/powers.rs),
and its AI triggers `RequestCast` where the player presses the cast control.
It also needs actor statuses and a matching status profile to cast a status-granting Power;
without them the cast is refused rather than paid for nothing.
Its `CastCycle` reports the progress and whether the cast is offensive or defensive,
for presentation to read.
