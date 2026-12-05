# Food

Food is preparation, eaten before the fight, not during it.
The design is adapted from Slightly More Interesting Food Effects,
a Skyrim mod, on a simple principle:
food should be meaningful but not powerful,
its effects should make thematic sense,
and a cooked dish should be worth more
than the sum of its ingredients.
Where this game differs from the mod, it differs deliberately:
one meal a day instead of a varied diet,
and effects that last until sleep instead of minutes.

How dishes are made — recipes, learning, and cooking pots —
is crafting (see `crafting.md`).
This document is about eating.

## The meal

- The player eats one meal per day.
  Anything eaten — a cooked dish or a raw ingredient —
  is that day's meal.
  Eating again before sleeping is refused:
  "You've already eaten today."
- A meal's effects last until the player sleeps.
- Food never restores a pool instantly.
  It fortifies a pool, making it temporarily larger,
  or quickens its regeneration.
  Food therefore never does the work of a remedy
  or of the Heal Power, which act in the moment.
  Its whole role is to be eaten ahead of need.

One meal a day makes the dish a decision, like a loadout:
the player chooses what today needs
and commits to it until sleep.

## What feeds what

Each food source feeds one pool, by what it is:

- Meat fortifies health.
- Fungus feeds Uumma.
- Starchy tubers feed stamina.

A cooked dish carries the effects of everything in it,
so a dish of worm meat and mycelium
fortifies health and feeds Uumma together —
the way to cover two pools with the day's one meal,
and the sense in which a dish is worth more
than the sum of its ingredients.

## Raw and cooked

Raw ingredients can be eaten anywhere,
but their effects are small —
and they still spend the day's meal.
Cooked dishes are made at a cooking pot
and are where the real effects are.
The gradient is the design:
a raw ingredient is a field decision with a real cost,
a cooked dish is preparation rewarded.

## Mycelium

Mycelium is the deliberate tension in this table.
Eaten raw in the caverns, it is a small Uumma boost
that costs the day's meal.
Crafted, it is ammunition (see `crafting.md`).
Cooked into a dish, it lends Uumma to a health meal.
One material serves the Mystic, the marksman,
and the melee fighter differently,
and every use destroys it for the others.

## What is not food here

There are no alcohol-themed foods.
Fermented drinks belong to another world's setting, not this one.

## Saved state

The day's meal is saved state:
whether the player has eaten, and the meal's active effects,
must survive a save and a load in the middle of the day.
Sleeping clears the meal's effects and restores the day's meal,
on the same clock as the rest of the sleep effects.

The item catalog defines the pool bonuses.
Meal bonuses add to the pools and recovery rates derived from the player's attributes,
and a fortified pool keeps its current balance when its maximum rises.
