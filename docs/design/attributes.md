# Character Attributes

The player and Plutonian NPCs share the same attribute formulas and equipment rules.
Each actor owns their current inventory, equipment, and derived capabilities;
NPC starting ranks come from the NPC catalog,
while player progression awards attribute points over time.

## Scale and progression

Every attribute runs on a **1–100** rank scale anchored at **10**.
Rank 10 is the neutral baseline where multipliers sit at their unmodified value;
ranks below 10 are weaker than baseline and ranks above 10 are stronger.
A character's [background](backgrounds.md) sets starting ranks within these bounds,
typically pushing some attributes above baseline and others below.

The player starts at level 1 with zero unspent points.
Each level gained grants attribute points to a shared pool
(separately from [skill points](skill-trees.md);
exact awards live in `crates/plutonian-game/src/player/progression.rs`).
One point raises one attribute by one rank.
See [Experience and Leveling](experience.md) for XP sources and level pacing.

## Banked-until-sleep allocation

Points are earned and banked during play,
but the player allocates them only while resting at a bed.
Reserving allocation for sleep puts build decisions at a natural pause the player already seeks out
to heal and checkpoint, rather than interrupting an outing.
Banked points never expire,
and spending them is never required to rest, save, load, or continue after death.

Between rests, the **Character** tab is read-only:
it displays level, banked balances, confirmed ranks, derived effects, and learned skills,
and directs banked points to a bed without letting the player spend them there.

When the player chooses **Sleep** or **Sleep and Save**,
the game projects that rest's effects (including any quest XP completed by resting)
and opens a shared allocation screen if either attribute or skill points are available.
The screen edits a transient draft that never alters live stats or enters a save:
proposed attribute ranks immediately count toward draft perk requirements,
and previews compare confirmed and proposed permanent effects on equal terms
(excluding temporary meal bonuses that expire overnight).
From the draft, the player can **Confirm** any partial or full allocation,
choose **Spend Later** to discard draft edits and sleep while keeping all points banked,
or **Cancel** to return to the bed without sleeping.

Confirmed allocations commit only when the sleep commits (see [saves.md](saves.md)):
plain **Sleep** commits them to the live run only
(so combat death still rolls back to the last checkpoint),
while **Sleep and Save** writes them into the checkpoint and commits them live after the save succeeds.

## The seven attributes

Exact formulas and constants live in `crates/plutonian-game/src/attributes.rs`.
Each attribute serves a distinct mechanical role:

- **Vitality** governs survivability:
  maximum health grows linearly with rank,
  and passive post-hit health recovery scales as a fixed share of maximum health.
- **Endurance** governs total physical capacity:
  maximum stamina grows on the same linear curve,
  stamina recovery scales with the pool (full rate while stationary, half while walking),
  and carrying capacity grows linearly.
  Carried weight includes equipped gear;
  exceeding capacity restricts the player to walking,
  and exceeding a higher threshold halts movement.
  Sprinting drains the shared stamina pool continuously,
  so Endurance buys longer bursts and more total actions by enlarging the pool.
  Steady running is tuned to outpace sprint-walk cycles at starting ranks,
  with Endurance investment eventually crossing over in favor of sprinting (see [Movement](movement.md)).
- **Strength** governs melee power and heavy gear:
  melee weapon damage scales mildly by a percentage multiplier
  (since offense grows primarily through stronger equipment and Powers),
  and Strength also reduces the stamina cost of blocking (see [shields.md](shields.md)).
- **Marksmanship** governs ranged weapon damage on the same multiplier shape as Strength.
- **Focus** governs [Powers](powers.md):
  maximum Uumma grows on the pool curve,
  its recovery is the slowest of the three pools,
  and Power strength follows the damage multiplier shape.
- **Charm** governs trade and persuasion:
  it improves merchant prices and unlocks Charm-gated dialogue options,
  with no combat effect (see [shops.md](shops.md)).
- **Agility** governs speed and evasion efficiency:
  weapon attacks, reloads, casts, and consumable drinking speed up linearly with rank
  (approaching double speed at the cap),
  while jump and dodge stamina costs fall on a logarithmic curve,
  yielding larger savings early and reaching zero only at maximum rank.

Agility and Endurance split movement economy deliberately:
Endurance expands the total stamina budget shared by sprinting, jumping, dodging, and blocking,
whereas Agility discounts the per-action cost of jumps and dodges without enlarging the pool.

Raising a pool's maximum preserves the current amount during play,
letting normal recovery fill the new headroom;
sleep restores pools outright to their newly confirmed maxima.

## Strength requirements

Melee weapons and armor pieces carry a minimum Strength rank in the item catalog.
Most starting gear is effectively ungated,
while heavier or reinforced equipment requires meaningful Strength investment.
Characters may carry gear they do not yet qualify to wear,
but all equip paths enforce the same Strength check before moving items.
On checkpoint load, any equipped gear that no longer meets its requirement
is returned safely to the backpack.

## High-level implementation

Attribute definitions, stable save keys, and pure derivation functions live in `crates/plutonian-game/src/attributes.rs`
so gameplay systems, UI previews, and checkpoint serialization share one source of truth.
Actor progression and confirmed ranks are stored per actor,
and derived capabilities resynchronize whenever confirmed ranks change.
Checkpoints store confirmed ranks, level, and banked point pools by stable ID
so saved progression restores consistently without persisting transient drafts.
