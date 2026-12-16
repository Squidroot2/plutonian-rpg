# Character Attributes

The player and Plutonian NPCs use the same attribute formulas and equipment rules.
The NPC catalog supplies starting ranks, worn gear, and bag contents.
Each character owns their current inventory, equipment, and derived capabilities.
Player progression continues to award attribute points to the player.

## Progression

Each attribute has ranks **1–100**.
  New player characters baseline at rank **10** in every attribute —
the neutral rank the derivations anchor to:
  multipliers sit at their
unmodified value there.
  A character's [background](backgrounds.md) sets their actual
starting ranks within the same bounds, usually away from the
baseline in both directions.

The player starts at character level 1 with zero unspent points.
  Each level
gained grants attribute points to a shared pool.
  How many points a
level grants is progression tuning;
it lives in the progression code
(`src/player/progression.rs`).
  One point raises one
attribute by one rank.
  Players can bank points or spend them in the **Character**
tab, which shows their level, unspent points, and the current and next rank's
effects for each attribute.
  Each spend takes effect immediately.
  See the
[experience design](experience.md) for XP sources, thresholds, and level
pacing.

## Scaling

Each derived effect scales with its attribute's rank.
  The formulas and constants live in `src/attributes.rs`
(`AttributeEffects`);
  what follows is the shape each scaling takes
and the goal it serves.

- **Vitality** · Maximum health grows linearly with rank,
  so higher ranks have lower proportional change.
  Health recovery is a fixed percentage of maximum health per second.
- **Endurance** · Maximum stamina grows on the same linear curve.
  Stamina recovery is a percentage of the maximum,
  and carrying capacity grows slowly and linearly.
- **Strength** · Melee damage is a percentage multiplier
  on the weapon's base damage.
  The scaling is mild,
  since damage grows primarily by unlocking
  higher-level equipment and Powers.
- **Marksmanship** · Ranged damage uses the same multiplier shape.
- **Focus** · Maximum Uumma grows on the pool curve,
  its recovery is the slowest percentage of the three pools,
  and Power strength uses the damage multiplier shape.
- **Charm** · The price multiplier uses the same percentage shape.

At the baseline rank every multiplier is at its unmodified value;
  below it, effects are weaker than base,
  and above it, stronger.

**Vitality** sets the passive healing rate after the existing post-hit wait
following damage.
  The shared pool recovers fractional healing straight into the HP balance.
Taking damage restarts the wait and clears the accumulated healing.
  Recovery
applies to living characters up to their maximum health.

**Endurance** grants full stamina recovery while eligible and stationary and
half that rate while walking.
  Sprinting drains stamina
continuously while it lasts on the ground.
  In current behaviour that drain is flat
  and is not reduced by Endurance rank:
  more Endurance buys a longer sprint
  by funding a larger pool,
  not by making each second of sprinting cheaper.
  The same pool also pays for jumps, dodges, and blocked hits,
  so Endurance funds how much total movement and defense
  a character can afford,
  while Agility (below) sets what each jump and dodge costs.
  Carried
weight includes equipped gear.
  The player can run, sprint, jump, and dodge at
or below carrying capacity.
  Above capacity, the player can only walk up to a second, higher threshold.
  That threshold is rounded down to a whole kilogram.
  Exceeding it prevents movement.
  Movement, attack input, and the inventory display use the same
derived limits.
  For sustained travel, steady running is intended to win
  at starting ranks,
  with repeated full sprints and full walking recoveries winning
  only after meaningful Endurance investment
  around the middle of progression;
  see [Movement](movement.md)
  for that crossover and the burst-versus-sustained distinction.

Blocking spends stamina per blocked hit,
reduced by a Strength multiplier,
and stamina does not recover while the block is held.
  See `shields.md` for the cost model.

**Strength** scales each connecting melee weapon hit, including each hand when
dual wielding.
  Round to the nearest whole point with halves rounding up, then
apply the target's defense.

**Marksmanship** derives the same damage multiplier for future ranged weapons.
It uses the same rounding and saturation as melee damage.

**Focus** governs Powers: the size of the Uumma pool, its recovery rate, and Power strength.
  See the [Powers design](powers.md) for the casting model, the pool's reasoning, and the two example Powers.

**Charm** governs trade and talk: merchant prices and gated dialogue options.
  It has no combat effect.
  See [Shops, Scrip, and Charm](shops.md).

Raising maximum health, stamina, or Uumma preserves the current amount.
  The HUD uses
the new maximum immediately, and regular recovery fills the additional capacity.

### Agility

Weapon action playback speeds up linearly with Agility rank:
  at the baseline it runs at the base speed,
  each rank above baseline adds the same small increment,
  and the maximum rank acts at not quite twice the base speed.
Impact and recovery occur at their normal animation frames,
so their real-time durations both shrink by the same multiplier.
This derivation applies to any actor with attribute ranks;
actors without them use normal speed.
Ranged weapons share the same multiplier.
  Casting a Power divides its cast time by the same multiplier (see `powers.md`); Uumma recovery is unaffected.

Jump and dodge stamina costs fall on a logarithmic curve:
  larger savings per rank early on,
  smaller savings near the cap,
  and exactly zero only at the maximum rank.
  The curve's constants live with the other derivations
in `src/attributes.rs`.

Keep full precision for affordability and spending, and display costs to two
decimal places.
  Use the same derived dodge cost for attack priority and the
actual charge.
  Charge once per successful action.
  **Only the maximum rank** allows a
jump or dodge at zero stamina, subject to the usual action requirements.

Agility is therefore the primary route to cheaper jumps and dodges.
Endurance is the counterpart in total rather than price:
a larger pool allows more jumps and dodges at any given Agility,
and funds sprinting and blocking from the same pool,
but grants no discount on any individual action.
Investing in Agility makes evasion cheaper;
investing in Endurance makes the whole stamina budget larger.

### Sprinting, Endurance, and the travel crossover

The pool and recovery derivations live in `src/attributes.rs`
(`AttributeEffects::from`),
the jump and dodge derivations in `MovementCosts` there,
and the sprint drain with the gait speeds
in `src/player/movement.rs`.
In current behaviour, as set out above,
sprinting pays that flat drain from the shared pool,
so Endurance lengthens bursts only by enlarging the pool
and Agility has no effect on sprinting cost.

An alternative awaiting evidence is to shift some Endurance progression
from pool growth into cheaper sprinting.
Each rank would then buy longer bursts partly by lowering the drain
rather than only by enlarging the pool.
That is intended to bring the sprint-walk crossover
in [Movement](movement.md) earlier
and make Endurance a more travel-focused investment,
but the same ranks would fund fewer jumps, dodges, and blocked hits
than a pure pool increase,
because the shared pool itself would grow more slowly.
How much progression should move, and in what shape,
is the open cost-curve question in #187,
to be compared in #721 and playtested in #722.

Free sprinting at maximum Endurance,
as a counterpart to maximum Agility's free jumps and dodges,
is likewise open rather than agreed.
At the cap it would take sprinting out of the shared pool
while leaving the pool to fund jumps, dodges, and blocks,
but sustained travel would then simply be sprinting:
walking would no longer be needed to recover travel stamina,
and pursuit over a long distance would be decided at sprint speed
rather than by managing bursts and recovery.
Whether that capstone rewards mastery
or trivialises pursuit, disengagement, and the value of walking
should be settled by that simulator and playtest evidence,
not assumed here.
Any such free sprinting would still respect
grounding, burden, stance, and sprint-direction restrictions,
and walking would keep its precision and interior roles
even if it lost its recovery role for travel.

## Strength requirements

Each melee weapon or armor piece has a minimum Strength rank.
  Each requirement is part of the item's gear definition
in the item catalog.
  Most shipped gear is effectively ungated;
  the reinforced pieces and the trident carry the meaningful gates.

Show the requirement on gear details and disable ineligible choices in the
Equipment slot picker.
  A double-click on ineligible gear in Inventory shows
a dismissible warning.
  Enforce the same check on both quick-equip and
slot-specific requests before moving any items.
  Characters can carry gear
they have yet to qualify for.

## Data, saves, and extension

- Keep ranks, inventory, and equipment on their owning actor.
  The player also owns character level and unspent points.
  Grant
  points for each newly reached level and record the new level in the same
  operation.
  Repeated or older levels award zero points.
  Check
  the point balance and rank cap when applying each spend.
- Define attributes centrally with stable IDs, default ranks, display text,
  and tuning.
  Gameplay systems and Character tab previews use the same
  derived values.
  To add an attribute, register its definition and connect
  its effects to the systems that use them.
- Store actual ranks by stable ID alongside character level and unspent points
  in bitcode bed saves.
  Missing ranks use their configured
  defaults.
  Return newly ineligible equipped items to the backpack through
  checked transfers.
  If a transfer fails, report the load error and preserve
  the original save file.
- Bed saves checkpoint ranks and points.
  Combat death restores that checkpoint,
  while fall recovery preserves current allocations.
  Initialize health and
  stamina at their restored maxima when loading a checkpoint.

## Bevy ECS implementation

### Component ownership

Put the attribute definitions, formulas, and progression systems in an
`attributes` module registered from `main.rs`.
  Keep definitions in a static
catalog keyed by a typed `AttributeId`.
  Each ID has an explicit stable save
key.
  The catalog also provides display order, so the Character tab can build
its rows from the definitions and automatically include new attributes.

Attach the following components to the player root entity, alongside
`Player` and `WeaponAttack`.

| Component | Owns |
| --- | --- |
| `AttributeRanks` | Current ranks keyed by attribute ID |
| `CharacterProgress` | Character level and unspent points |
| `Health` | Current and maximum HP on the shared fractional pool |
| `HealthRecovery` | HP per second and the post-hit wait |
| `Stamina` | Current and maximum stamina and the full recovery rate, on the shared pool |
| `Uumma` | Current and maximum Uumma and its recovery rate, on the shared pool |
| `MovementCosts` | Derived jump and dodge costs |
| `CarryLimits` | Derived carrying capacity and walk-only weight limit |
| `MeleeDamageMultiplier` | Derived damage multiplier as a whole percentage |
| `PowerStrengthMultiplier` | Derived Power strength as a whole percentage |

Use `AttributeRanks` and `CharacterProgress` as the source of truth for
progression.
  Compute the derived values with pure functions.
  The same
functions initialize actors, update capabilities when ranks change, and
preview a candidate rank in the Character tab.
  Keep the current HP, current
stamina, and recovery timers in their owning components during a stat update.
The shared recovery system continues to query `Health` and
`HealthRecovery`, so actors can opt into healing with authored values.

### Systems and ordering

| Schedule | Work |
| --- | --- |
| `Update`, before `CombatSystems::Detect` | Apply spend requests, then synchronize capabilities for changed ranks. Chain these systems so weapon detection reads the updated values. |
| `FixedUpdate` | Movement reads `MovementCosts` and `CarryLimits` and spends or recovers `Stamina`. Keep the existing grounded, action, and walk-pace checks for stamina recovery. Health recovery uses `Time<Fixed>` and recovers fractionally into the shared pool on living actors; Uumma recovers the same way and shares health's post-hit wait. A fixed tick uses the latest committed values. |
| `Update`, `CombatSystems::Detect` | Weapon detection uses the same dodge cost and carrying limits as movement. At contact, scale that hand's base weapon damage and emit the existing `Hit` message. |
| `Update`, `CombatSystems::Resolve` | Shared combat applies defense and hit protection, emits `ConfirmedHit`, resets the recovery wait on a damaging hit, and marks deaths. |
| `Update`, after `CombatSystems::Resolve` | Award XP and apply level gains before saving or refreshing the Character panel. |
| `Update`, after capability synchronization | Refresh inventory. Keep the HUD refresh after bed saves so it sees both the derived maxima and any health restored by the cot. |

Gate progression updates to `GameState::Playing`.
  The Character tab's
button observer submits a spend request containing the player entity and
attribute ID.
  At application time, verify that the target is the current
living player and that the menu still accepts Character input.
  Apply each
spend against the balance left by the previous one, updating the rank and
point balance together.
  The XP system commits its resulting absolute level
and grants points only for newly reached levels.
  Those points are available
to spend on the next update.
  Requests for despawned players are discarded.

Use `Changed<AttributeRanks>` to trigger capability synchronization.
  Compare
derived values before writing components, so a Strength spend marks only
its affected capabilities.
  Keep the remaining post-hit wait when Vitality changes.
  Fractional balances are preserved by the pool itself.
  Reset both on the next damaging hit using the
existing combat path.

Equipment checks read the current Strength rank directly.
  Put the minimum
rank in the item's `GearDefinition` and call one eligibility check from both
equip paths and their UI controls.
  Check the requirement before mutating
`Inventory` or `Equipment`, including when a two-handed weapon would
displace off-hand gear.
  Refresh load text and statuses when inventory,
equipment, or `CarryLimits` changes.
  Refresh gear controls when Strength
changes and refresh both panels when opened.

### Spawn and save lifecycle

In the existing `SpawnWorld` path, pass the starting rank and progression
data into player spawning.
  Use the same initializer for a new game, the
smoke arena, and checkpoint restoration.
  Select the saved values from
`RunSave` when it holds a checkpoint and use the starting profile otherwise.
Insert ranks and derived capabilities together, with health, stamina,
and Uumma initialized to their computed maxima, before the loading state
releases the player to gameplay.
  The visual scene child continues to bind animations and
equipment sockets when its instance becomes ready.

Capture the player's progression components with the rest of the bed
snapshot after combat resolution.
  Decode the snapshot before
the loading path installs its inventory and equipment resources.
  Apply
gear transfers to the decoded snapshot as a unit so that the session
starts with a consistent bag and equipped set.

## Acceptance checks

- Verify values at the minimum, baseline, and maximum ranks, recovery timing, live HUD maxima, and
  encumbrance boundaries at multiple Endurance ranks.
- Verify both Agility costs decrease toward the maximum rank, stay positive below
  it, and allow actions at zero stamina only at the maximum rank.
- Verify damage scaling per hand before armor, equipment gating through both
  equip paths, and inventory preservation when an equip attempt fails.
- Verify level awards, spending, banking, save round-trips, gear
  transfers on load, combat death rollback, and fall recovery.
- Use renderer-free Bevy apps to test multiple spends against one point
  balance, same-update capability changes, the first fixed tick after
  loading, and combat resolution with rank-scaled damage.
