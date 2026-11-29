# Character Attributes

The player and Plutonian NPCs use the same attribute formulas and equipment rules.
The NPC catalog supplies starting ranks, worn gear, and bag contents.
Each character owns their current inventory, equipment, and derived capabilities.
Player progression continues to award attribute points to the player.

## Progression

Each attribute has ranks **1–100**.
  New player characters start at rank **10** in every attribute.
  Rank 10 reproduces the health, stamina, melee damage, movement
costs, and carrying capacity that rank 5 reproduced before the
baseline rose (see [Backgrounds](backgrounds.md)).
  A character's background sets different starting ranks
within the same bounds.

The player starts at character level 1 with zero unspent points.
  Each level
gained grants **3 attribute points** to a shared pool.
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

In each formula, `rank` is the rank of the attribute on that row.

| Attribute effect | Formula | Rank 1 | Rank 10 | Rank 100 |
| --- | --- | ---: | ---: | ---: |
| **Vitality** · Maximum health | `60 + 4 × rank` | 64 | 100 | 460 |
| **Vitality** · Health recovery per second | `10% × maximum health` | 6.4 | 10 | 46 |
| **Endurance** · Maximum stamina | `60 + 4 × rank` | 64 | 100 | 460 |
| **Endurance** · Full stamina recovery per second | `25% × maximum stamina` | 16 | 25 | 115 |
| **Endurance** · Carrying capacity | `50 + rank` kg | 51 kg | 60 kg | 150 kg |
| **Strength** · Melee weapon damage | `(90 + rank)% × base damage` | 91% | 100% | 190% |
| **Marksmanship** · Ranged weapon damage | `(90 + rank)% × base damage` | 91% | 100% | 190% |
| **Focus** · Maximum Uumma | `60 + 4 × rank` | 64 | 100 | 460 |
| **Focus** · Uumma recovery per second | `5% × maximum Uumma` | 3.2 | 5 | 23 |
| **Focus** · Power strength | `(90 + rank)% × base strength` | 91% | 100% | 190% |
| **Charm** · Price multiplier | `(90 + rank)%` | 91% | 100% | 190% |

**Vitality** sets the passive healing rate after the existing five-second wait
following damage.
  The shared pool recovers fractional healing straight into the HP balance.
Taking damage restarts the wait and clears the accumulated healing.
  Recovery
applies to living characters up to their maximum health.

**Endurance** grants full stamina recovery while eligible and stationary and
half that rate while walking.
  Sprinting costs 14 stamina per second.
  Carried
weight includes equipped gear.
  The player can run, sprint, jump, and dodge at
or below carrying capacity.
  Above capacity, the player can only walk, up
through `floor(1.2 × capacity)` kg.
  Exceeding that second threshold prevents
movement.
  Movement, attack input, and the inventory display use the same
derived limits.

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

Weapon action playback runs at `1 + (rank - 10) × 0.01` times its base speed.
Thus rank 10 preserves existing timing,
and rank 100 attacks at 1.90 times that speed.
Impact and recovery occur at their normal animation frames,
so their real-time durations both shrink by the same multiplier.
This derivation applies to any actor with attribute ranks;
actors without them use normal speed.
Ranged weapons will share the same multiplier.
  Casting a Power divides its cast time by the same multiplier (see `powers.md`); Uumma recovery is unaffected.

Use `base cost × ln(105 / (rank + 5)) / ln(7)`, with base costs of **20
stamina for a jump** and **25 for a dodge**.
  The curve gives larger stamina
savings per rank early on and smaller savings near the cap.
  The final rank
removes the entire remaining cost, about 0.10 stamina for a jump and 0.12 for a
dodge.

| Agility rank | Jump cost | Dodge cost |
| --- | ---: | ---: |
| 1 | 29.42 | 36.77 |
| 10 | 20.00 | 25.00 |
| 25 | 12.88 | 16.09 |
| 50 | 6.65 | 8.31 |
| 99 | 0.10 | 0.12 |
| **100** | **0.00** | **0.00** |

Keep full precision for affordability and spending, and display costs to two
decimal places.
  Use the same derived dodge cost for attack priority and the
actual charge.
  Charge once per successful action.
  **Only rank 100** allows a
jump or dodge at zero stamina, subject to the usual action requirements.

## Strength requirements

Each melee weapon or armor piece has a minimum Strength rank.
  The initial
requirements are **7** for the Reinforced Helmet, **8** for the Trident, and
**10** for Reinforced Armor.
  The remaining shipped gear requires rank 1.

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
  Migrate v1 and v2 saves to level 1, ranks of 5, and zero unspent
  points.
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
| `FixedUpdate` | Movement reads `MovementCosts` and `CarryLimits` and spends or recovers `Stamina`. Keep the existing grounded, action, and walk-pace checks for stamina recovery. Health recovery uses `Time<Fixed>` and recovers fractionally into the shared pool on living actors; Uumma recovers the same way with no post-hit wait. A fixed tick uses the latest committed values. |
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
  Decode and migrate legacy snapshots before
the loading path installs their inventory and equipment resources.
  Apply
legacy gear transfers to the decoded snapshot as a unit so that the session
starts with a consistent bag and equipped set.

## Acceptance checks

- Verify rank 1, 5, and 100 values, recovery timing, live HUD maxima, and
  encumbrance boundaries at multiple Endurance ranks.
- Verify both Agility costs decrease through rank 100, stay positive at ranks
  1–99, and allow actions at zero stamina only at rank 100.
- Verify damage scaling per hand before armor, equipment gating through both
  equip paths, and inventory preservation when an equip attempt fails.
- Verify level awards, spending, banking, save round-trips, gear
  transfers on load, combat death rollback, and fall recovery.
- Use renderer-free Bevy apps to test multiple spends against one point
  balance, same-update capability changes, the first fixed tick after
  loading, and combat resolution with rank-scaled damage.
