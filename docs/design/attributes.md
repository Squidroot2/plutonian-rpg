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
gained grants points to a pool shared by the seven attributes.
[Orbit skill points](skill-trees.md) have a separate balance.
  How many points a
level grants is progression tuning;
it lives in the progression code
(`src/player/progression.rs`).
  One point raises one
attribute by one rank.
  Players bank points as they earn them
and allocate them only while resting at a bed (below).
  The **Character**
tab is read-only between rests:
it shows their level, banked unspent points, and each attribute's
confirmed rank and effects for inspection,
and no input there spends points.
The tab has two subtabs, **Attributes** and **Skills**,
and always opens on **Attributes**.
Every attribute there permanently shows what it governs,
its confirmed effects, and a read-only preview of its next rank;
a capped attribute explains that it cannot increase further.
Nothing is selected or hovered,
because with nothing to spend a selection would have no purpose.
Each subtab shows its own banked balance,
and the reminder to rest at a bed for it.
**Skills** lists only the learned skills,
so it reads as a summary of the current build.
The whole [skill graph](skill-trees.md) opens from there as a full-screen view,
because the menu panel is too small to read it comfortably.
The player menu is tall enough to show every attribute without scrolling
when the window allows.
Menu Left and Menu Right switch subtabs, as on the quest log,
and Menu Action opens and closes the tree.

The sleep allocation screen fills most of the window for the same reason,
and the world fades to black before it appears,
so spending points reads as part of going to sleep.
The sleep fade that follows starts from that black.
Reading a preview never changes live ranks or balances.
  A confirmed allocation takes effect when the chosen sleep commits,
not when a preview is edited.
  See the
[experience design](experience.md) for XP sources, thresholds, and level
pacing.

## Allocating points during sleep

Points are earned and banked during play,
but the player allocates them only while resting at a bed.
Reserving allocation for sleep puts the decision at a place the player
already seeks out to heal and, with **Sleep and Save**, to checkpoint,
so a new player meets spending in the flow of play
rather than having to discover a control on the **Character** tab
in the middle of an outing.
Banked points never expire,
and spending them is never required to rest, save, load,
or continue after death.
This allocation is player progression;
NPC ranks come from the catalog and are not allocated at beds.

After the player chooses **Sleep** or **Sleep and Save** at a bed,
the game projects that rest's effects (see the order of a night
in [saves](saves.md)).
If either projected balance has unspent points,
it presents one allocation screen for the chosen action,
keeping that action visible so the player knows whether the night will save.
If both balances are zero, the chosen sleep proceeds directly.
The **Attributes** and **Skills** tabs share one draft.
Each balance includes its banked points and any earned by the projected rest,
so a level gained through *Rest Before the Relay* can fund both tabs that night.
Either sleep choice offers the screen;
at a bed without a save choice it simply offers it before plain **Sleep**.

The screen edits a draft that is separate from the character.
Proposed attributes count toward draft perk requirements immediately.
They leave live ranks, balances, derived capabilities, pools and equipment eligibility unchanged.
The draft never enters a save.
Each attribute point can raise one proposed attribute rank by one,
up to the rank cap,
and the screen explains when an increase is unavailable
because the rank is capped or the draft budget is empty.
Previews compare the confirmed and proposed ranks
and their permanent derived effects on comparable terms.
A temporary meal bonus expires overnight either way,
so a preview neither treats its expiry as a cost of allocating
nor promises meal-boosted pools in the morning:
morning pools are derived from the ranks confirmed for that morning,
with the meal cleared.

An undo can only reverse a proposed increase.
If lowering an attribute would invalidate a perk,
block the undo and identify the dependent perk.
**Reset All** discards proposals on both tabs together,
restoring the starting ranks and both projected balances.
**Confirm** applies the draft as it stands,
whether it spends some, all, or none of either budget,
and carries any remainder forward as banked points.
**Spend Later** is the explicit no-spending route:
it discards every draft increase, even after editing,
keeps the starting ranks and both projected balances banked in full,
and continues the chosen sleep action without returning to the bed choices.
A player on a no-spending challenge can therefore bank points across
many levels, sleep and save repeatedly, load, and continue after death
without ever gaining ranks from points.
**Cancel** is distinct:
it discards the draft and returns to the bed choices without sleeping —
no allocation, quest completion, XP, day turnover, or file write.
Keyboard and mouse users must both be able to increase and undo draft ranks,
reset, confirm, choose **Spend Later**, and cancel.

The allocation screen, the **Character** tab's reminder to rest at a bed
while points are banked, and the level banner's direction to a bed
are ordinary gameplay feedback, not supplementary tutorial help.
Each reminder explains the cap instead
when every attribute is already at maximum rank.
On the **Character** tab that covers only the **Attributes** subtab,
since **Skills** directs a banked skill balance to a bed by itself;
the level banner explains the cap
only when no skill points remain banked either.
Turning tutorial tips or popups off therefore suppresses only optional tips —
such as the contextual rest guidance coordinated with #685 —
and never hides the allocation screen, **Spend Later**, or those reminders.

Confirmed increases take effect only when the sleep commits:
plain **Sleep** commits them to the live character as part of the night,
while **Sleep and Save** captures them in the checkpoint and commits them
live only after the write succeeds (see [saves](saves.md)).
At that commit the attribute and skill ranks and both balances change together,
capabilities resynchronize from the new ranks,
and morning pools derive from them.
Allocation only raises ranks,
so it cannot by itself make equipped gear ineligible.
The three states must not be confused:
a draft is neither live nor saved and vanishes on cancel or failure;
a plain-**Sleep** allocation is live only until a later bed save captures it
or combat death rolls the run back to the checkpoint;
a **Sleep and Save** allocation is saved morning progression
that loading and death recovery restore as-is.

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

Raising maximum health, stamina, or Uumma preserves the current amount
when a confirmed rank change applies.
  The HUD uses
the new maximum once that change takes effect,
and regular recovery fills the additional capacity —
except after sleep, which restores the pools outright.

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
  The player also owns character level and both unspent point pools.
  Grant
  attribute points for each newly reached level
  and a skill point for each newly reached even level,
  recording the new level in the same operation.
  Repeated or older levels award zero points.
  Check the projected point balance and rank cap
when drafting an allocation and again when committing it;
a draft itself is transient state, never part of the saved progression.
- Define attributes centrally with stable IDs, default ranks, display text,
  and tuning.
  Gameplay systems and the Character tab use the same
  derived values.
  To add an attribute, register its definition and connect
  its effects to the systems that use them.
- Store actual ranks by stable ID alongside character level, both unspent pools,
  and the granted skill-point total in bitcode bed saves.
  Missing ranks use their configured
  defaults.
  Return newly ineligible equipped items to the backpack through
  checked transfers.
  If a transfer fails, report the load error and preserve
  the original save file.
- Bed saves checkpoint the ranks and banked points confirmed
  by that night's allocation outcome, together with the night's
  projected XP and level (see [saves](saves.md)).
  Combat death restores that checkpoint — so a plain-**Sleep** allocation
  made after it is rolled back —
  while fall recovery preserves the live confirmed allocations.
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
  The catalog also provides display order, so the Character tab
and the sleep allocation screen can build
their rows from the definitions and automatically include new attributes.

The `attributes` module holds no presentation:
the Character tab, its subtabs, and the skill tree
belong to `CharacterUiPlugin`
in [`src/ui/character_ui.rs`](../../src/ui/character_ui.rs),
which reads ranks and derived effects and never writes them.

Attach the following components to the player root entity, alongside
`Player` and `WeaponAttack`.

| Component | Owns |
| --- | --- |
| `AttributeRanks` | Current ranks keyed by attribute ID |
| `CharacterProgress` | Character level, both unspent pools, and granted skill points |
| `Health` | Current and maximum HP on the shared fractional pool |
| `HealthRecovery` | HP per second and the post-hit wait |
| `Stamina` | Current and maximum stamina and the standing and walking recovery rates, on the shared pool |
| `Uumma` | Current and maximum Uumma and its recovery rate, on the shared pool |
| `MovementCosts` | Derived jump and dodge costs |
| `CarryLimits` | Derived carrying capacity and walk-only weight limit |
| `MeleeDamageMultiplier` | Derived damage multiplier as a whole percentage |
| `PowerStrengthMultiplier` | Derived Power strength as a whole percentage |

Use `AttributeRanks` and `CharacterProgress` as the source of truth for
progression.
  Compute the derived values with pure functions.
  The same
functions initialize actors, update capabilities when ranks change,
describe confirmed ranks on the Character tab,
and preview candidate ranks in the allocation draft.
  Keep the current HP, current
stamina, and recovery timers in their owning components during a stat update.
The shared recovery system continues to query `Health` and
`HealthRecovery`, so actors can opt into healing with authored values.

### Systems and ordering

| Schedule | Work |
| --- | --- |
| `Update`, before `CombatSystems::Detect` | Synchronize capabilities for ranks committed by a successful sleep. Chain these systems so weapon detection reads the updated values when play resumes. While a developer movement trial is active, capability sync leaves the player's stamina untouched and the chained player tuning sync owns it, so a smaller shipped maximum never clamps a trial balance. |
| `FixedUpdate` | Movement reads `MovementCosts` and `CarryLimits`, applies any active developer trial tuning to the player's stamina, and spends or recovers `Stamina`. Keep the existing grounded, action, and walk-pace checks for stamina recovery. Health recovery uses `Time<Fixed>` and recovers fractionally into the shared pool on living actors; Uumma recovers the same way and shares health's post-hit wait. A fixed tick uses the latest committed values. |
| `Update`, `CombatSystems::Detect` | Weapon detection uses the same dodge cost and carrying limits as movement. At contact, scale that hand's base weapon damage and emit the existing `Hit` message. |
| `Update`, `CombatSystems::Resolve` | Shared combat applies defense and hit protection, emits `ConfirmedHit`, resets the recovery wait on a damaging hit, and marks deaths. |
| `Update`, after `CombatSystems::Resolve` | Award XP and apply level gains before saving or refreshing the Character panel. |
| `Update`, after capability synchronization | Refresh inventory. Keep the HUD refresh after bed saves so it sees both the derived maxima and any health restored by the cot. |

Gate progression updates to `GameState::Playing`.
  The Character tab submits no spend request:
it only displays confirmed ranks and the banked balances.
  The allocation screen for a pending rest likewise submits no live change;
it produces a draft outcome — confirm, spend later, or cancel —
against the projected balances for that night.
  At commit time, verify that the target is still the current living player,
that the selected bed and sleep action are still valid,
and that the draft respects both budgets and rank caps,
with perk requirements and connectivity met by each newly bought rank.
  Then apply the confirmed ranks, the remaining balances,
and the projected XP and journal outcome together
at the sleep commit point described in [saves](saves.md):
live for plain **Sleep**, and only after a successful write
for **Sleep and Save**.
  **Spend Later** commits the starting ranks and both full projected balances;
cancel and failed commits apply nothing.
  The XP system commits its resulting absolute level during play
and grants points only for newly reached levels;
those points are banked, not spendable,
until the next successful sleep allocates them.
  A commit for a despawned or otherwise invalid player applies nothing.

Use `Changed<AttributeRanks>` to trigger capability synchronization.
  Compare
derived values before writing components, so a confirmed Strength increase marks only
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

Capture the player's progression with the rest of the bed
snapshot after combat resolution,
encoding the night's confirmed allocation outcome
and projected XP and level rather than any draft.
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
- Verify level awards banking points immediately,
  allocation only through a successful sleep, save round-trips preserving
  confirmed ranks and banked points, gear
  transfers on load, combat death rollback of plain-**Sleep** allocations
  to the checkpoint, and fall recovery preserving live allocations.
- Use renderer-free Bevy apps to test drafting against both projected
  budgets, undoing and reallocating, Reset, partial confirmation,
  **Spend Later** after editing, and cancel isolation;
  cover several banked levels, the last point, capped ranks,
  a completely unspendable balance, and invalid requests rejecting the commit.
  Preview, undo, and cancellation must never change live ranks, points, or pools,
  and previews must match the derived effects of the ranks they propose.
- Verify capability changes from a committed allocation on resumed play,
  the first fixed tick after loading, and combat resolution with rank-scaled damage.
