# Crafting

Crafting is how the player turns gathered materials
into consumables: ammunition, food, remedies, and utility items.
Rarely, a quest asks for something crafted.
Weapons and armor are never crafted —
they are found, bought, or granted —
so that exploration and background identity
stay the source of gear.

Crafting exists because the tutorial quest line
and the material economy already lean on it:
Tovan teaches it, mycelium needs a use beyond its sell price,
and every build needs a remedy it prepared itself.
Its value is the loops it closes,
not the length of its recipe list.

## Stations

Crafting happens at stations, never from the inventory in the field.
Cooking pots are for food (see `food.md`).
Crafting stations are for everything else.
Stations stand where the player prepares —
camps and settlements, near beds —
so crafting is part of setting out,
not something done mid-fight in a cavern.

The friction is deliberate and is part of the balance:
anything crafted was prepared in advance,
in numbers limited by the ingredients the player carried home.

## Recipes

Recipes live in a catalog, like the game's other authored data.
A recipe names its ingredient items and quantities
and the item it produces.
Crafting is deterministic:
with the recipe available, the required ingredients in hand,
and a station in reach, crafting always succeeds.
There are no success rolls and no failure states.

Recipes are learned, not known by default.
They are taught by quests, by manuals, and by NPCs;
a background can also grant one at creation,
the way starting Powers are granted (see `backgrounds.md`).
The set of known recipes is saved,
the way known Powers are.
Recipes have no ranks of their own.
An authored recipe can also require a confirmed [perk rank](skill-trees.md#noncombat-and-content-access)
for access through the shared `HasSkill` check (`requires_skill` in the catalog).
Below that rank the recipe does not list at the station,
just as an unlearned recipe does not,
and a craft request for it consumes and credits nothing even if one is forced.
A draft proposal never satisfies the check:
only ranks confirmed at a rest (or restored from a checkpoint) count.
Keep the tutorial recipes available to every build:
the shipped recipes carry no `requires_skill`,
so Tovan's and Orla's lessons work for any build.

## Ammunition

The methane pouch recipe is catalog data:
scrap, mycelium, and methane ice
at a crafting station.
Scrap and methane ice are bought from Tovan;
mycelium comes only from hushcap corpses,
so the recipe binds the shop, the hunt, and the station
into one loop: buy staples, hunt hushcaps, craft ammunition.

The tutorial does not teach this recipe:
Tovan's lesson teaches the healing potion instead
(see below),
so pouches reach the player from his shelf,
from placed stock, and from starting backgrounds:
Rogue and Trapper characters know the recipe
from character creation and can craft pouches
at a crafting station,
while other backgrounds do not start knowing it.
The pouch's pricing follows the shops design:
a bought pouch costs more than its buyable ingredients
plus mycelium's sell value,
so the recipe's values leave crafting the cheaper
route per pouch for a player who knows it,
without ever becoming an arbitrage loop.

## Remedies and the Heal Power

Crafted remedies are the mid-fight healing route:
a brief drink when used, finite in number,
prepared at a station before they are needed.
The drink's timing and the slot it is used from
are designed in `consumables.md`;
the remedy is consumed and heals on completion,
not instantly on the Use press.
They coexist with the Heal Power by costing different things.
Heal costs a build — Focus ranks —
and a shared resource, Uumma, in the moment.
A remedy costs ingredients and preparation,
decided before the fight.
Remedy strength is tuned so that preparation is the
cheaper, slower answer and Heal stays the on-demand one;
the exact values live in the item and recipe catalogs.

[Noncombat perks](skill-trees.md#noncombat-and-content-access) can improve crafting efficiency.
The catalog `CraftingCost` modifier scales the ingredients one batch consumes:
the authored quantity is multiplied by the confirmed perk factor,
fractional ingredients are conserved (rounded down),
and every batch still pays at least one of each ingredient.
That floor keeps batches finite and payable even under a maximum-saving perk,
and a quantity-one ingredient is never reduced.
One shared calculation produces the need shown at the station,
the craftable-batch count, and the amount consumed,
so display, affordability, and payment agree at exact boundaries.
The recipe definition itself is never rewritten.
The effect is deterministic so the player can plan supplies before leaving camp.
Recipes that want the savings to bite author ingredient quantities above one
(see [the recipe authoring guidance](gameplay-data.md#add-a-recipe)).

## Utility items

Utility consumables follow the same rules as remedies:
crafted at a station, carried, and spent.
The first consumable is the healing potion remedy;
its slot, drink, and data shape are in `consumables.md`.
No further utility items are designed yet;
the category exists so that when content wants one,
it arrives as recipe data rather than a new system.

## Quest items

Crafting appears in quests rarely, by design —
if many quests asked for crafting, it would be a chore.
Two uses are intended.
The first is the tutorial (below).
The second is assembly:
pieces gathered from several dungeons
combined into a single quest item.
Ordinary quests do not ask the player to craft.

## The tutorial lessons

Tovan's quest after his shop opens teaches crafting.
Accepting the lesson teaches the healing potion recipe.
The journal counts successful crafts toward the objective,
so acquiring potions any other way cannot satisfy it.
Once the objective is met, the player reports back to Tovan for quest XP
and keeps the potions.
The quest is the player's supply chain made visible:
he sells the methane ice, the caverns provide the mycelium,
and the station turns them into the remedy
every build can carry into the next fight.

After the potion lesson, Tovan refers the player to Orla.
Orla teaches braised worm,
which uses worm meat and leaves Mycelium available for other recipes.
The player makes the dish at a cooking pot,
eats it as their daily meal,
and reports back to Orla for quest XP.
A player who has already eaten must sleep before tasting the dish.
Orla explains how raw and cooked food affect the pools
and leaves the player with a bit of news from the crossing.

## Saved state

Known recipes are saved with the player's other learned state.
Partial crafting objectives are saved in the quest journal.
The day's meal is also saved state; it is covered in `food.md`.
