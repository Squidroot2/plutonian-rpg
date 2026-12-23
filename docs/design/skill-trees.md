# Orbit skill tree

Orbit lets a player specialise without choosing a class.
A [background](backgrounds.md) changes which routes are affordable early.
Every branch remains open to every background.
Only the player learns perks,
and repeated attacks, casts or crafts never grant ranks.

The [interactive study](mockups/skill-trees.html) illustrates the layout.
Its presets, point income and whole-path purchases were experiments.
The progression and purchase rules below govern play.

## Two kinds of investment

[Attributes](attributes.md) describe what a character can do.
Skills reward particular ways of playing,
such as following a block with an attack.
Keeping separate budgets lets a player build the Strength to wield a weapon
and still choose how to use it.

Start at level 1 with no skill points.
Bank one for each even [level](experience.md) reached, starting at level 2.
An award from level 3 to level 6 earns two points, for 4 and 6.
Revisiting the same level grants nothing.
Unspent points never expire.

Each purchase spends one skill point on the next rank of one perk.
Every rank, including the first step out of the centre,
requires one or more permanent attributes.
Meet **all** the listed minimums without spending those attributes.
Temporary bonuses never qualify.
Higher ranks can strengthen an effect, extend its trigger or soften a drawback.

At the current cap of level 100 a character has earned 50 skill points.
Suppose a specialist has learned 18 perks,
raised 12 of them to rank two and taken seven of those to rank three.
That accounts for 37 purchases and 13 banked points.
The player can leave those points unspent even if no further ranks qualify.
The budget keeps choices meaningful through the last level.
Universal mastery is not a progression goal.

## Routes through Orbit

Melee, Ranged, Noncombat and Powers radiate from a free centre
in that order around the circle.
A ring of hybrid perks connects neighbouring branches.
A player can work outward within a speciality
or move sideways into another without retracing the route to the centre.

The first rank of a perk opens all its connections in both directions.
A new perk must touch the centre or a learned perk connected to it.
Either approach to a hybrid works,
and both check the same attributes.
There is no minimum spend per branch or higher prerequisite rank.
Each step gives a benefit of its own,
so following a route is part of building the character.

## Planning and spending at a bed

Between rests the **Character** tab is read-only.
Show the skill balance, learned ranks, connections and next-rank effects.
Selecting a locked perk explains what would open it.
Identify a missing skill point, show current and required attributes,
and highlight the neighbours that could connect a disconnected node.

Both **Sleep** and **Sleep and Save** project the night's quest rewards first.
If either balance has points,
open one draft with **Attributes** and **Skills** tabs and the chosen sleep action visible.
With both balances empty, proceed directly.
Use the same views and rules for keyboard and mouse.
Distinguish proposals from confirmed ranks.
Each tab spends only its own points,
and proposed permanent attributes immediately count toward draft skill requirements.
Buy one rank at a time, even along a highlighted route.

Every edit must leave a valid draft.
Block an attribute reduction that would break a perk requirement
and name the dependent perk.
Before removing a first rank, check reachability from the centre
through the remaining confirmed and proposed nodes.
Block the edit and identify the stranded perks if any lose their last route.
**Reset All** restores both tabs to the starting ranks and full projected balances.
Only proposals can be undone.
Purchases committed on a previous night are permanent.

### A Mystic's first hybrid

Consider a route from the study, using the [Mystic's starting ranks](../../data/backgrounds/catalog.background.ron).
The Mystic starts with a staff and strong Focus but little Strength.
In this example Focus already qualifies for the Powers route,
while the hybrid also requires more Strength.

1. At level 2 the Mystic earns a first skill point.
   Choosing **Spend Later** at the bed banks it and all unspent attribute points.
2. By level 7, awards at 4 and 6 bring the unspent skill balance to three.
   Suppose the next rest completes a quest and projects level 8.
   The fourth point is available in that night's draft.
3. Propose Concentration, Shardcraft and Splinter in turn from the Powers side.
   Battlemage is now connected but still fails its Strength check.
   A temporary combat bonus cannot close that gap.
4. On **Attributes**, put enough of the banked points into Strength to meet the displayed minimum.
   Back on **Skills**, spend the fourth point on Battlemage.
   Undoing the required Strength now fails until Battlemage is undone.
   Confirming a successful rest commits both investments and the level gain once.

### A second route and the fate of the draft

Consider a different checkpoint with seven banked skill points,
no learned perks and the attributes for both approaches to Battlemage.
With only the Powers route proposed,
undoing Splinter would disconnect Battlemage and is blocked.
Add Footwork, Leverage and Wide Sweep from the centre.
This spends the last three points.
Now undoing Splinter succeeds and returns one skill point.
Battlemage stays connected through Wide Sweep.

The [order of a night](saves.md#the-order-of-a-night-at-a-bed) determines what survives.
Consider the alternatives from this same draft.

- **Cancel** returns to the bed choices.
  Nothing changes in play or on disk, including any pending rest quest.
- **Spend Later** discards both tabs' edits and continues the chosen sleep.
  A successful night banks both projected balances in full.
- **Confirm** accepts both tabs together and banks any remainder.
  With plain **Sleep**, the new route works on waking.
  The checkpoint still holds the earlier build.
  Combat death before another save restores that earlier build and its balances.
- With **Sleep and Save**, a failed write discards the draft and projection.
  The original character and checkpoint remain intact.
  Retrying projects the night again.
  Only a successful write commits the same morning to disk and live play.
  With no new levels that night, loading or recovering from combat death
  restores six learned ranks including Battlemage through Melee,
  and one unspent skill point.

## From catalog to character

Follow the [gameplay data](gameplay-data.md) conventions for a RON skill catalog.
Give each perk a stable ID, display information, position, connections
and an ordered list of ranks with attribute requirements and typed effects.
The catalog owns thresholds, rank counts and effect tuning.
The connections define the graph independently of screen positions.
The native Bevy UI draws those connections and uses the same purchase checks as the draft.
Validate unique IDs, references, rank definitions, layout and reachability from the centre
at startup and in `plutonian-validate`.

The player owns confirmed ranks keyed by stable ID.
An absent perk has rank zero.
The skill balance is the number of even levels reached minus the sum of purchased ranks.
Use the projected level and draft ranks for previews,
and the saved level and confirmed ranks for restoration.
Save the level and confirmed perk ranks alongside attribute progression.
Check the budget, requirements, rank limits and connectivity again at commit and load.
Reject invalid checkpoints, including unknown perk IDs.
The save format advances by one version when learned ranks are introduced.

Rebuild permanent capabilities from the current rank of each perk on commit and load.
Higher ranks describe the resulting effect,
so an upgraded bonus does not add all previous versions of itself.
A perk can combine benefits and drawbacks under different conditions.
For example, it could improve accuracy while standing still and slow movement while aiming.
The action checks its conditions when it uses the capability.

### Temporary effects

A learned rank can also grant the ability to trigger a temporary effect.
The shared status system owns active instances on eligible actors,
including NPCs and enemies, along with expiry, consumption and cooldowns.
For each stacking group the catalog sets limits
and specifies whether to add modifiers, multiply them or use only the strongest.
For repeated triggers it specifies refresh, replacement or accumulation up to a cap.
The affected mechanic still enforces its own bounds.

Successful sleep clears active statuses.
A cancelled or failed night clears nothing.
Checkpoints omit active statuses,
so loading restores the ability to trigger an effect without restoring a pending charge.

### The staff interaction

[Staves](combat.md#melee-types) have no innate casting benefit.
Battlemage is the shipped earned exception.
Its catalog ranks carry a `TriggeredStatus` effect
binding the learned perk to the `next_cast_discount` status,
whose catalog entry owns the discount, use budget, refresh rule
and post-use cooldown.

Combat carries an `AttackOrigin` from the swing through `Hit`
and `ConfirmedHit`:
the exact per-hand item and weapon kind captured when the swing began,
or a projectile, fist or other delivery with no swing weapon.
A confirmed staff hit from a Battlemage learner
grants the discount through the shared status system.
A miss grants nothing,
and neither does a projectile landing while the attacker holds a staff,
because neither carries a staff-swing origin.
Another qualifying hit refreshes the single charge
under the granting skill's source identity.

Show the effective cost and use it for the HUD and the affordability check.
Keep the Power's minimum Focus requirement.
When the cast starts, retain that quoted cost through completion.
Cancelling a cast spends no Uumma and leaves the charge available.
A successful cast pays the quoted cost and consumes the charge together.
Sleep, checkpoint reload and Area transfer clear the pending charge
while the learned rank keeps the ability to trigger it again,
exactly as for every other temporary status.

## Noncombat and content access

Noncombat perks can improve efficiency, grant capabilities or open content.
A [crafting](crafting.md) perk could conserve an ingredient,
a travel perk could reveal nearby resources,
and a trade perk could unlock a new way to settle a dispute.

For example, a [dialogue](dialogue.md#authoring) option to challenge a merchant's figures
could require `HasSkill(id: "barter", minimum_rank: 2)`.
The option stays hidden with only the first rank or a proposed second rank.
When the second rank commits, the option appears if the other topic conditions hold.
Loading an earlier checkpoint with only the first rank hides it again.
The check reads the player's confirmed rank by stable ID and never rolls for success.
Quest choices, recipe access and world interactions reuse the same check.

A world interaction authors the same check on an existing entity
as an inspection the player may optionally make there,
for example `SkillInspect` with a `HasSkill` requirement, an Area and height,
a prompt label and a notice to show.
While the confirmed rank qualifies, the inspection is offered in place of
the entity's default action,
under the ordinary reach, obstruction and Area rules.
Using it shows the notice and consumes the inspection,
so the default action resumes afterwards
and stays available throughout for players without the rank.
The execution rechecks the confirmed rank,
so a stale prompt from an earlier build cannot force it,
and a draft proposal never offers it.
An inspection grants no items and records no quest progress,
so repeat use and checkpoint rollback cannot duplicate either;
loading an earlier build only hides it again.
Content validation and loading reject an inspection whose skill reference
the Orbit catalog does not define at a reachable rank.
The sealed hatch northwest of the beacon tower carries the first one:
learned Gatherers can inspect its survey markings for a clue
before inspecting or entering the hatch itself.
