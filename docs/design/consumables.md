# Consumables

Consumables are carried items the player spends in the field:
equipped once, triggered with one control, and expended on use.
The healing potion establishes this shared slot, drink cycle, HUD presentation, and save state;
future consumables arrive as catalog data on the same system rather than as separate mechanics.

## Role alongside other healing

Consumables do not duplicate existing healing — each healing route costs something different:

- **Passive recovery** costs disengagement (see [combat.md](combat.md)).
- **The Heal Power** costs a Focus build and on-demand Uumma (see [powers.md](powers.md)).
- **Food** costs the day's single meal, eaten ahead of need (see [food.md](food.md)).
- **A healing potion** costs preparation: gathered ingredients, a learned recipe,
  and time at a crafting station before the fight (see [crafting.md](crafting.md)).

## The equipped slot

One consumable can be equipped at a time, mirroring the one-active-Power rule.
Selection is a pre-fight commitment made in menus (from Inventory or the Equipment tab),
with no mid-fight quick-cycle control: the fight is fought with what was brought.

- Equipping selects an item type backed by the bag stack; each use consumes one from the bag.
- Equipping an unowned or non-consumable item is refused.
- An emptied stack stays equipped at zero and displays as spent on the HUD,
  so crafting or finding more re-arms the slot without revisiting menus.
- On the HUD, the equipped consumable icon flanks the pool bars opposite the active Power icon,
  showing the remaining bag count and remaining legible when empty.

## The healing potion

The potion is a crafted remedy with a deliberate tuning role:

- **Flat heal:** restores a flat amount of health capped at maximum health.
  It is never percentage-based, so Vitality does not amplify potion strength.
- **Tuning goal:** one potion should matter in the fight it is drunk in —
  enough to shift the next exchange without erasing a lost fight —
  so a carried stack sustains an expedition while preparation remains slower and cheaper than Heal.
- **Supply loop:** crafted only at a crafting station from a learned recipe centered on mycelium,
  binding the shop, hushcap hunting, and station preparation into one loop.
  A potion is not food and never spends the day's meal.

## Drinking cycle and interruption

Using a consumable is a brief committed action rather than an instant effect,
mirroring the [Power casting cycle](powers.md) so both systems share one mental model:

- The drink duration from the item definition is divided by the Agility weapon-speed derivation
  (see [attributes.md](attributes.md)), so Agility buys shorter exposure rather than stronger healing.
  The tuning goal is a brief, readable vulnerability:
  risky to start directly in front of an enemy, safe to land during a lull.
- Starting requires being grounded with an equipped consumable and at least one in the bag.
  Walking is permitted while drinking; sprinting is not.
  Drinking is mutually exclusive with attacking, blocking, aiming, reloading, casting, and dodging,
  with no input buffering.
- **Cost and effect apply only on completion.**
  Dodging or opening dialogue cancels the drink with nothing spent;
  taking damage does not interrupt it.
- The heal applies directly to health outside combat hit resolution,
  so it passes through no defense and does not restart the passive health-recovery wait.
- A completed drink at full health still consumes the potion, capping the heal at maximum health.

## Data and persistence

Consumable effects, heal amounts, and drink durations live in the item catalog,
and crafting ingredients live in the recipe catalog.
Checkpoints save the equipped consumable ID alongside the active Power (see [saves.md](saves.md)),
while bag counts and learned recipes ride existing inventory and recipe state.
An in-progress drink is never saved.
