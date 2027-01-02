# Consumables

Consumables are carried items the player spends in the field:
equipped once, triggered with one control, and expended on use.
The healing potion establishes this shared slot, committed use cycle, HUD presentation, and save state;
thrown bombs, placed traps, and future remedies all run on the same system
rather than as separate equipment mechanics.

## Role alongside other tools

Consumables do not duplicate existing combat or healing verbs — each route costs something different:

- **Passive recovery** costs disengagement (see [combat.md](combat.md)).
- **Powers** cost a Focus build and on-demand Uumma (see [powers.md](powers.md)).
- **Food** costs the day's single meal, eaten ahead of need (see [food.md](food.md)).
- **Consumables (potions, bombs, traps)** cost preparation: gathered world materials, learned recipes,
  carry weight, and time at a crafting station before the fight (see [crafting.md](crafting.md)).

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

## Consumable families

### Remedies (self-drink)

The **healing potion** is a crafted remedy with a deliberate tuning role:

- **Flat heal:** restores a flat amount of health capped at maximum health.
  It is never percentage-based, so Vitality does not amplify potion strength.
- **Tuning goal:** one potion should matter in the fight it is drunk in —
  enough to shift the next exchange without erasing a lost fight —
  so a carried stack sustains an expedition while preparation remains slower and cheaper than Heal.
- **Supply loop:** crafted only at a crafting station from a learned recipe centered on mycelium,
  binding the shop, hushcap hunting, and station preparation into one loop.
  A potion is not food and never spends the day's meal.
- Future pool tonics (such as stamina or Uumma draughts) follow the same flat self-drink pattern.

### Thrown bombs

Thrown bombs expand the equipped slot into short-to-mid-range area-of-effect tools
taught by the auditor's frontier Trapper contact (see [The Trapper's Camp and the Clan Snare Site](snare-site.md)):

- **Lobbed arc and impact detonation:**
  completing the throw cycle launches a visible arcing projectile toward the player's aim heading
  that detonates on first solid or actor contact.
  Range is deliberately shorter than a musket or `Crystal Bolt` so bombs complement rather than replace ranged builds.
- **Shared combat resolution:**
  detonations resolve damage and any attached [status effects](status-effects.md)
  against targets inside the blast radius through the shared combat hit pipeline,
  respecting flat defense and resetting hit targets' passive recovery waits.
  Point-blank detonations carry modest self-damage so bombs stay deliberate throws rather than risk-free melee panic buttons.
- **Initial bomb roster:**
  - **Methane Bomb:** explosive AoE blast crafted from scrap, methane ice, and **tholin resin**;
    breaks up grouped squads and cover, and doubles as the demolition charge used to destroy the Clan's fueled snare rig.
  - **Frost Bomb:** lighter AoE burst crafted from **frost crystal**, gullet membrane, and methane ice
    that applies the shared movement-slow status to targets in its radius,
    giving non-Focus builds a prepared spacing and kiting tool.

### Placed traps

Placed traps reward advance positioning, choke-point control, and luring enemies into ambushes:

- **Grounded arming and trigger rules:**
  completing the placement cycle arms a visible floor fixture on walkable ground directly in front of the player.
  Armed traps trigger only on hostile enemies entering their trigger radius —
  never on the player or peaceful NPCs — preventing accidental self-tripping or harming villagers.
  A trip mine's blast spares them for the same reason:
  it strikes only hostile enemies, unlike a thrown bomb, which hits everyone in its radius.
  Calm guards and unprovoked camps count as peaceful until their group turns on the player.
- **Active cap and transient lifecycle:**
  each Area enforces a small cap on simultaneously armed traps
  (placing another past the cap replaces the oldest armed trap)
  so traps reward deliberate setup rather than carpeting a room to trivialize a boss.
  Consistent with [status-effects.md](status-effects.md) and [area-residency.md](area-residency.md),
  armed traps are strictly transient: they clear on Area transfer, death, and sleep, and are never persisted in saves.
- **Initial trap roster:**
  - **Jaw Trap:** spring-loaded mechanical snare crafted from scrap, **centiworm chitin**, and **basalt cord**;
    snaps shut on the triggering enemy for sharp single-target damage and a strong brief movement slow.
  - **Methane Trip Mine:** armed floor charge crafted from scrap, methane ice, **tholin resin**, and **basalt cord**;
    detonates in an AoE blast when an enemy crosses it.

![A Jaw Trap armed and sprung on an ice worm, and a Methane Trip Mine armed and detonating, on the unlit Listening Flats](images/placed-traps.jpg)

## Use cycle and interruption

Using any consumable — drinking a potion, throwing a bomb, or arming a trap —
is a brief committed action rather than an instant effect,
mirroring the [Power casting cycle](powers.md) so both systems share one mental model:

- The action duration from the item definition is divided by the Agility weapon-speed derivation
  (see [attributes.md](attributes.md)), so Agility buys shorter exposure rather than stronger effects.
  The tuning goal is a brief, readable vulnerability:
  risky to start directly in front of an enemy, safe to land during a lull or before contact.
- Starting requires being grounded with an equipped consumable and at least one in the bag.
  Walking is permitted while drinking or throwing; arming a trap requires staying grounded on clear footing,
  checked at the start and again on completion, so a blocked spot spends nothing;
  sprinting is suppressed during every use cycle.
  Using a consumable is mutually exclusive with attacking, blocking, aiming, reloading, casting, and dodging,
  with no input buffering.
- **Cost and effect apply only on completion.**
  Dodging or opening dialogue cancels the action with nothing spent;
  taking damage does not interrupt it.
- Self-remedies apply directly to pools outside combat hit resolution,
  passing through no defense and never restarting passive health-recovery waits.
  A completed healing drink at full health still consumes the potion, capping the heal at maximum health.

## Data and persistence

Consumable effects, durations, blast radii, trigger radii, status links, and active-trap caps
live in the item catalog and gameplay constants rather than in this document,
and crafting ingredients live in the recipe catalog.
Checkpoints save the equipped consumable ID alongside the active Power (see [saves.md](saves.md)),
while bag counts and learned recipes ride existing inventory and recipe state.
In-progress uses, in-flight bombs, and armed traps on the floor are never saved.
