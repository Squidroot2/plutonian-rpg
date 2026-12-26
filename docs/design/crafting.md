# Crafting

Crafting turns gathered materials into consumables:
ammunition, food, remedies, and utility items.
Weapons and armor are never crafted — they are found, bought, or granted —
so exploration, shops, and backgrounds remain the source of gear.
Crafting exists to close material loops (giving mycelium competing uses and giving every build
a way to prepare remedies), not to inflate a recipe list.

## Station-only, deterministic preparation

Crafting happens only at stations, never from the inventory in the field.
Cooking pots handle food (see [food.md](food.md));
crafting stations handle everything else.
Stations sit in camps and settlements near beds so crafting is part of preparing for an outing,
making inventory space and advance planning part of the balance.

Crafting is completely deterministic:
with the recipe learned, required ingredients in hand, and a station in reach,
crafting always succeeds with no randomness or failure rolls.

## Learned recipes and access

Recipes are learned rather than known by default —
taught by NPCs, quests, manuals, or starting [backgrounds](backgrounds.md) —
and the set of known recipes is saved with the character.
Recipes have no independent ranks.
An authored recipe may optionally require a confirmed [skill rank](skill-trees.md);
unmet requirements hide the recipe and refuse crafting, and draft previews never qualify.
Tutorial recipes carry no skill gate so every build can complete them.

## The mycelium economy loop

Mycelium comes only from hushcap corpses,
tying hunting, trading, and crafting together.
The methane pouch recipe combines shop staples (scrap and methane ice) with mycelium
so players who know the recipe can craft ammunition more cheaply than buying finished pouches,
without creating a sell-price arbitrage loop.
Rogue and Trapper characters start knowing the pouch recipe,
while other builds obtain pouches from shelves and placed stock.
Mycelium also competes across eating raw, cooking dishes, crafting ammunition,
and brewing healing potions — every use consumes it for the others.

## Batteries

Batteries power old survey equipment.
The recipe combines scrap, methane ice, and gullet membrane,
giving membranes a use beyond being sold.
Ilo teaches it on [the waystone road](waystone-road.md),
where his camp has a crafting station and every ingredient can be gathered nearby.

## Remedies and the Heal Power

Crafted remedies are the prepared mid-fight healing route
(see [consumables.md](consumables.md) for the equipped slot and drinking cycle).
They coexist with the [Heal Power](powers.md) by costing different things:
Heal costs Focus investment and on-demand Uumma,
while remedies cost gathered ingredients and station preparation before the fight.
Remedies are tuned so preparation stays the slower, finite answer
while Heal remains the on-demand one.

Noncombat [perks](skill-trees.md) can deterministically improve crafting efficiency
by reducing ingredient consumption per batch while always requiring at least one of each ingredient,
so players can reliably plan supplies before leaving camp.

## Utility and quest items

Future utility consumables follow the same station-crafted, catalog-driven rules
without needing separate crafting systems.
Quests ask for crafting only rarely:
to introduce the crafting and cooking loops in the tutorial,
or to assemble rare quest items from pieces gathered across multiple expeditions.
Ordinary quests never use crafting as routine busywork.

## Catalogs and persistence

Recipes, ingredients, and outputs live in the recipe catalog;
item properties and remedy values live in the item catalog.
Checkpoints save learned recipes alongside other learned character state,
and partial crafting quest objectives persist in the quest journal.
