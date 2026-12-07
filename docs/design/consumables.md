# Consumables

Consumables are carried items the player spends in the field:
equipped once, used with one control, and gone.
The first consumable is a healing potion.
It proves the shared slot —
one equipped consumable, the Use control,
the drink cycle, the HUD icon, and the saved selection —
the way Heal and Crystal Bolt proved Powers
(see [powers.md](powers.md))
and the methane pouch proved crafting
(see [crafting.md](crafting.md)).
Later consumables arrive as catalog data
on the same slot, not as new systems.

Nothing in this design is a second healing system.
The game already heals the player other ways,
and the potion earns its place
only by costing a different thing from each:
natural recovery costs disengagement
(see [combat.md](combat.md)),
Heal costs a Focus build and Uumma at the moment
(see [powers.md](powers.md)),
and food costs the day's meal, eaten ahead of need
(see [food.md](food.md)).
The potion costs preparation:
ingredients gathered, a recipe learned,
and time at a station before the fight.
That is the same settlement [crafting.md](crafting.md)
already made for remedies;
this document names the potion as that remedy
and designs the slot it is used from.

## Scope of the first slice

The first slice is the healing potion only.
One consumable kind, one effect, one recipe,
one equipped slot, and one drink.

Grenades and traps were requested alongside the potion
and are deferred, not canceled.
Each is missing the model it would reuse,
and designing either here would design it badly:

- **Grenades** have no area-of-effect model.
  Every hit in the game is single-target
  through the shared resolver (see `combat.md`).
  Open questions for a grenade design:
  how area damage falls off,
  whether flat defense applies per target,
  whether the throw is an arc or a projectile
  on the ranged path,
  whether it can harm the thrower,
  and how its aim is read from the camera.
- **Traps** have no placed-entity model.
  Nothing the player places persists, arms,
  and triggers later.
  Open questions for a trap design:
  how placement is previewed and validated,
  what triggers a trap and what it may target,
  whether traps persist across areas, sleep, and saves,
  whether the player can recover or disarm one,
  and whether enemies avoid or trigger their own side's traps.

Neither list is a design.
Each gets its own design document
when its model is the work in front of us,
and each then arrives as a new effect
on the consumable kind defined below.

## The equipped slot

One consumable is equipped at a time,
mirroring the one-active-Power rule.
The selection is a pre-fight commitment,
made in menus, so what Use will do in a fight
never surprises the player:

- The player equips a stack type.
  Equipping names an item, not a pile:
  the bag stack stays where it is,
  and each drink draws one from it.
  How many remain is always the bag's count.
- Selection has two entrances over one decision:
  an equip action on the stack in the inventory,
  and a consumable row on the Equipment tab.
  Both set the same equipped item;
  unequipping back to nothing is the same decision reversed.
- Equipping something the player does not hold,
  or something that is not a consumable, is refused.
  Re-equipping what is already equipped changes nothing.
- An emptied stack does not unequip.
  The equipped item stays selected at zero,
  shown spent on the HUD,
  so crafting or finding more of the same item
  re-arms the slot with no menu visit.

The slot is deliberately not a quick-cycle.
No control swaps the equipped consumable mid-fight,
for the same reason no control swaps the active Power:
the commitment is the loadout decision,
and the fight is fought with what was brought.

## The potion

The potion is a crafted remedy,
under the remedy rules in `crafting.md`:

- **Flat heal.**
  A potion restores a flat amount of health,
  capped at the drinker's maximum.
  It is not a percentage of maximum health:
  a percentage would scale off Vitality,
  making the pool it refills set its strength,
  for the reason Heal is flat in `powers.md`.
  Its strength lives in the item catalog,
  beside the item's other authored values.
- **Tuning goal.**
  One potion should matter in the fight it is drunk in —
  enough health to change the next exchange,
  not enough to erase a lost fight —
  and a carried stack, not a single potion,
  is what sustains an expedition.
  Preparation stays the cheaper, slower answer
  and Heal stays the on-demand one,
  as `crafting.md` settles;
  the exact amount is item-catalog tuning.
- **Mycelium-based recipe.**
  The recipe is made at a `CraftingStation`,
  never from the inventory in the field
  and never at a cooking pot:
  potions are preparation, not food.
  Its cost centres on mycelium,
  one hushcap's yield being the natural unit,
  so every potion is also a methane pouch not made
  (see `crafting.md` on the pouch loop)
  and mycelium gains a fourth use
  beside eating, cooking, and ammunition
  (see `food.md`).
  A bought staple may join it as a solvent;
  exact ingredients and output live in the recipe catalog.
- **Crafted only.**
  In this slice, crafting is the potion's only source:
  no shop stock and no placed pickups.
  The supply loop stays buy staples, hunt hushcaps,
  and prepare at a station,
  and a later content pass can stock shelves
  on the same item without a new system.
- **Learned like other recipes.**
  The recipe is taught, not known by default,
  under the learning rules in `crafting.md`.
  Its teacher in this slice is a remedy manual
  placed early and reachable,
  on the manual pattern Powers use (see `powers.md`):
  reading it teaches the recipe,
  and its placement is content work,
  not a quest dependency on a killable NPC.
  The known recipe is saved with the other known recipes.

A potion is not food and never spends the day's meal.
It restores health in the moment,
which `food.md` reserves to remedies and Heal,
and it carries no meal effect however it is made.

## Drinking

Use is a brief drink, not an instant effect.
This amends `crafting.md`,
which described remedies as instant when used:
a drink with no duration cannot be played around,
priced, or interrupted,
and would make the potion a pause-proof panic heal
limited only by stack size.
The drink instead mirrors the casting cycle
in `powers.md`, rule for rule,
so a player who knows casting already knows drinking:

- The **Use control** (a Gameplay control; default `F`)
  drinks the equipped consumable.
  It is consulted in play only,
  and `F` needs no negotiation with menu controls,
  as Cast needs none with Drop.
- The drink has a duration from the item's definition,
  divided by the Agility weapon-speed derivation
  (see `attributes.md`),
  the same derived value that scales casts, swings, and reloads.
  Agility buys a shorter exposure, never a stronger potion.
  The tuning goal is a real but brief vulnerability:
  long enough that starting a drink in front of an enemy
  is a decision, short enough that a drink begun
  in a lull lands before the fight resumes.
- Starting requires the player grounded,
  with a consumable equipped and at least one in the bag.
  Walking while drinking is allowed; sprinting is not.
  Drinking is mutually exclusive with aiming, reloading,
  attacking, blocking, casting, and dodging.
  Pressing Use during another action is ignored;
  there is no input buffering.
- **On completion, and only on completion,**
  one potion is consumed and the heal applies —
  cost on completion, as a cast pays its Uumma
  and a reload pays its pouch on completion.
  Starting or abandoning a drink costs nothing.
- Dodging cancels the drink with nothing spent,
  as it cancels a cast.
  Taking damage does not interrupt it,
  as damage does not interrupt casting.
  Opening dialogue cancels it, as it cancels casting.
- The heal applies directly to the drinker's health,
  outside the damage resolution:
  it is not a `Hit` (see `combat.md`),
  passes through no defense,
  and does not restart the health-recovery wait.
  Drinking is how the player heals while recovery
  is still paused by recent hits;
  it does not also reset that clock.
- With nothing equipped, or the equipped stack empty,
  Use gives the standard notice and no drink starts.

**A completed drink at full health still consumes the potion.**
This is a deliberate break from the manual pattern,
where reading a manual for a known Power is refused
and the manual kept (see `powers.md`).
The difference is what completion means:
a manual is checked before it is spent,
while a drink is spent by being drunk —
the heal caps at maximum health,
and the waste is the price of drinking early.
A drink cancelled by dodge or dialogue
has not completed, and costs nothing.

## Interface

- The HUD shows a square icon for the equipped consumable
  to the **right** of the bottom pool-bar stack,
  flanking it opposite the active Power's icon,
  which stays to the left (see `powers.md`).
  The original request put both icons on the left;
  one side per slot is what keeps the two commitments
  readable at a glance, and the consumable's side
  matches Use sitting to the right of forward movement,
  as the Power's side matches Cast.
- The icon carries the equipped stack's bag count,
  so the remaining supply reads without a menu.
  It is the potion's own presentation,
  derived from the item, never a Power's faceted glyph.
- With nothing equipped, no icon shows.
  With the equipped stack at zero, the icon stays visible
  and greys out, as the Power icon greys below its cost:
  what ran out stays legible.
- The icon stays visible when the pool bars fade out,
  under the same conditions as the Power icon,
  and reflects a new equipped item, a changed count,
  and a completed drink's consumption as they happen.
- Use appears in the keybind settings as a normal control,
  and the inventory and Equipment entrances
  show the equipped state the player is changing.

## Data shape

A consumable is an item kind with per-item effects,
in the content-catalog style of the weapon and enemy catalogs
(see `gameplay-data.md`).
The item definition carries what the item does —
for the potion, its flat heal and drink duration —
and the recipe catalog carries what it costs.
Adding a consumable is then a catalog entry
and, for a genuinely new effect, one new effect variant:
never a second inventory, equip, or use system.
This is the arrival-as-data rule `crafting.md`
set for utility items, given its concrete shape.

Exact numbers live where the other authored values live:
heal strength and drink duration in the item catalog,
ingredients and output in the recipe catalog.
Changing any of them is tuning, not a design change.

## Saved state

The equipped consumable is saved with the checkpoint,
the way the active Power is saved (see `saves.md`).
The bag stack needs no new saved state:
it is ordinary inventory, already saved.
Known recipes, including the remedy recipe,
are already saved state under `crafting.md`.
No current drink is saved;
a character loaded at a checkpoint
starts ready to drink, as they start uncast.
The change bumps the save version one above
the version current when it lands.
No migration and no legacy decoder,
per the standing save rule.
