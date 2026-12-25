# Food

Food is preparation, eaten before the fight rather than during it.
The design follows a simple principle:
food should be meaningful without being overpowering,
its effects should make thematic sense,
and a cooked dish should be worth more than the sum of its ingredients.
The player eats one meal per day, and its effects last until sleep.

Recipes, learning, and cooking pots belong to [crafting.md](crafting.md);
this document covers eating and meal effects.

## The daily meal

- The player eats one meal per day;
  anything eaten — a cooked dish or a raw ingredient — spends that day's meal.
  Eating again before sleeping is refused.
- A meal's effects last until the player sleeps.
- Food never restores a pool instantly.
  It fortifies a pool (raising its temporary maximum while preserving current balance)
  or quickens its regeneration,
  leaving immediate mid-fight recovery to [consumable remedies](consumables.md)
  and the [Heal Power](powers.md).

One meal a day turns eating into a loadout decision:
the player chooses what today's outing needs and commits to it until rest.

## Ingredients and dishes

Each food source supports one pool according to what it is:

- Meat fortifies health.
- Fungus feeds Uumma.
- Starchy tubers feed stamina.

A cooked dish combines the effects of its ingredients —
for example, worm meat cooked with mycelium fortifies health and feeds Uumma together —
letting one meal cover two pools at once.

Raw ingredients can be eaten anywhere in the field,
but their effects are modest while still spending the day's meal.
Cooked dishes made at a cooking pot provide the stronger benefits,
rewarding advance preparation over improvisation.

## Mycelium tension

Mycelium creates a deliberate resource tension across builds:
eaten raw it gives a small Uumma boost at the cost of the day's meal,
cooked it adds Uumma to a health dish,
and crafted it becomes ammunition or healing potions (see [crafting.md](crafting.md)).
Every use consumes it for the others.

## Setting rule

There are no alcohol-themed foods or drinks;
fermented beverages belong to a different setting than Pluto.

## Data and persistence

Exact pool bonuses live in the item catalog
and add on top of the pools and recovery rates derived from attributes.
The day's meal status and active effects are saved in checkpoints;
sleeping clears the meal's effects and restores the ability to eat on the next day.
