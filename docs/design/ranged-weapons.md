# Ranged weapons

Ranged weapons give the player a slow,
deliberate way to deal heavy damage at distance,
paid for in ammunition,
reload time,
and mobility.
The first ranged weapons are the methane musket,
a two-handed single-shot weapon that fires one methane pouch per shot,
and the scatter pistol,
a one-handed weapon that fires a cone of crystal shards.
This document settles the attribute,
the aiming model,
and the ammunition economy that later ranged weapons build on.

## The Marksmanship attribute

Ranged weapons are governed by a new attribute,
Marksmanship,
which mirrors Strength's relationship to melee weapons.

- A ranged weapon's catalog entry carries a minimum Marksmanship,
  enforced at equip the same way `minimum_strength` is enforced for gear,
  including the inventory warning flow.
- Marksmanship derives a ranged damage multiplier from the rank
  using the same curve as the melee multiplier
  (see `attributes.md`), neutral at the baseline rank,
  and the character menu displays it as "% ranged damage"
  beside Strength's "% melee damage".
- The fiction for the damage increase is shot placement:
  a better marksman hits more vital areas.
  The weapon's power does not change —
  the projectile is no faster,
  no larger,
  and flies no farther.
  Marksmanship therefore does not affect spread,
  projectile speed,
  range,
  or reload time.

Adding an attribute changes the saved attribute ranks,
so the implementing change bumps the save version
and refreshes the inspector fixtures and golden saves.
No migration:
old saves are rejected,
per the standing save rule.
NPC definitions,
which already carry per-attribute values,
gain a Marksmanship value the same way.

## The methane musket

The first ranged weapon is a two-handed musket
that burns condensed methane as its propellant.
Its ammunition already exists:
the methane pouch,
catalogued as "a reinforced pouch of condensed methane."
The pouch is treated as a self-contained cartridge —
charge and slug in one package,
the way a historical musket's paper cartridge held powder and ball —
so one pouch is consumed per shot
and no second ammunition item exists.

Its exact values — damage,
reload, projectile speed and
range, spread — live in the item
catalog.
The musket's identity: the
hardest single hit available,
a slow and deliberate cycle,
and a hip-fire spread that
aiming eliminates entirely —
the aimed shot goes where the
crosshair sits.

Its minimum Marksmanship mirrors the field spear's minimum Strength:
the first ranged weapon is effectively ungated,
so every player can try the system.
Later ranged weapons are where meaningful minimums belong,
the way the trident's minimum Strength gates it above the spear.

## The scatter pistol

The second ranged weapon is a one-handed pistol
that spends the same methane pouch charge
to throw a cone of crystal shards.
One ammunition type serves the whole ranged family:
the pouch is the standard cartridge,
and the supply and carry-weight economy stays single-track.

Its exact values live in the
item catalog.
Its identity: a cone of pellets,
each light on its own —
devastating if the whole cone
lands at point blank, for more
total damage than the musket
deals — on a short range and a
faster reload than the musket's.

Each pellet is its own projectile with its own spread roll,
and the Marksmanship multiplier applies per pellet.
The spread makes a full hit unlikely past a few meters,
which is the pistol's identity:
devastating close,
wasteful far.

The pistol is also the design's one-handed test case.
It can be dual wielded,
fired from the off hand,
and swapped loaded-for-loaded under the loaded-state rules —
none of which the two-handed musket can exercise.

## The firing cycle

All ranged weapons in this design are single-shot.
The cycle is aim,
fire,
recover,
reload —
every shot,
with no magazines or fire modes.
A multi-shot weapon is a future design extension,
not a variant this document absorbs.

- Firing requires the weapon drawn,
  as with melee attacks.
- After a shot,
  the weapon is empty.
  Pressing the hand's Attack control while empty starts the reload,
  which consumes one methane pouch from the bag on completion.
- The Reload control (`R` by default) is a second way to start a reload.
  It starts a reload on every equipped ranged hand that is empty and drawn,
  and leaves loaded hands, melee hands, and holstered weapons alone.
  A dual-wield press with a mixed pair reloads only the empty ranged hand;
  a press with both hands empty reloads both,
  each consuming its own pouch.
  With every equipped weapon loaded, or no ranged weapon equipped,
  the press changes nothing.
- Pressing Reload during a hand's reload does not restart it or spend another pouch.
  Pressing it during post-fire recovery is ignored;
  the hand starts a reload only from a later press after it returns to idle.
- Combat reloads follow the same action gates as attacks:
  they do nothing while holstered, airborne, dodging, blocking, or casting,
  or while the player menu is open.
- A reload with no pouches in the bag starts nothing,
  whichever control started it;
  the HUD already shows the empty chamber and the zero pouch count.
- Dodging, holstering, or swapping the hand's weapon away cancels a reload in progress,
  and a cancelled reload leaves the weapon empty.
- The gameplay HUD displays an icon to the right of the bottom pool bars
  (past the reserved right-hand slot space)
  indicating **Loaded**, **Empty**, or **Reloading** (with live reload progress)
  for each equipped ranged weapon,
  dimmed while holstered.
  One-handed weapons occupy a square slot aligned with their mouse button
  (left for main hand, right for off hand, with a small gap when dual wielding),
  and two-handed weapons occupy the combined area of both one-handed slots.
- The ranged HUD shows the bag's methane-pouch count
  as `Pouches: N` to the right of the weapon icons,
  whenever an icon is shown, including while holstered and dimmed with the icons.
  The count reads the inventory only and excludes loaded rounds.
  The slot icons and the aiming crosshair warning show chamber state.
   All ranged weapons share the pouch, so one count serves every equipped weapon.

## Inventory handling

A ranged weapon's Inventory item popup can **Load** an empty chamber or **Unload** a loaded one.
Each action targets one equipped hand or one copy in the bag.
The weapon can be holstered;
the action still takes the normal Agility-scaled reload time,
so the live menu offers no shortcut around reloading.
A drawn hand uses its ordinary reload cycle for Load,
and equipped hands keep independent timers.
Bag handling works on one copy at a time.
Replacing an equipped weapon interrupts that hand's action.
In the bag, handling follows the selected entry.
If that entry leaves the bag or its chamber state changes, the action cancels without moving a pouch.
Moving a different copy of the same weapon does not interrupt the action.

Completion moves one pouch between the bag and that chamber.
If that transfer fails, the chamber stays as it was
and the menu shows why.
The HUD reads the resulting equipped chambers and bag pouch count.
Completed transfers use the existing saved chamber state and bag counts;
in-progress operations end when a checkpoint is loaded.

## Loaded state

Loaded state belongs to the individual weapon.
In the backpack and chests, each ranged weapon has its own keyed entry and chamber state.
Equipped weapons and weapons on the rack record their chamber state in their slot.
Checkpoints preserve each entry and slot with its chamber state.
Putting a loaded weapon back in the inventory keeps it loaded;
drawing it again later,
or loading the game,
brings it back exactly as it was left.

This makes carrying several loaded ranged weapons a real tactic:
fire one,
put it away,
and draw another already loaded instead of reloading —
the pirate's answer to a slow reload.
That play is intended,
not an exploit.
Its counterweights are exposure and time:
the equipment menu is not a pause menu,
so swapping weapons mid-fight happens in real time
with enemies still moving.
If swapping still proves too strong,
draw and holster time is the lever to add —
a weapon would take time to ready after being drawn,
naturally scaled by weapon speed (issue #49).
Draw time is deliberately not in this design;
it is named here as the future fix,
to be added only if the feel demands it.

## Aiming

Holding the Off-hand attack control aims the equipped ranged weapon.
A two-handed ranged weapon has no off-hand attack,
so the control is free to mean aim;
melee weapons keep their off-hand attacks untouched.

Aiming is a property of the player's hands,
not of the weapon:
the player can aim only while the off hand is not holding a second weapon.
The musket is two-handed and is always aimable.
The scatter pistol is aimable while wielded alone,
and cannot be aimed while dual wielding —
with a weapon in each hand,
both are hip-fired,
the off-hand weapon through the Off-hand attack control.

While aiming:

- The camera tightens to an over-the-shoulder view
  with a modest field-of-view squeeze,
  and a crosshair is shown.
- An empty chamber shows a warning below the crosshair.
  The warning indicates when reloading is in progress
  and clears when the weapon is loaded.
- The shot takes the weapon's aimed spread.
  Aiming narrows spread;
  whether it eliminates it is a property of the weapon.
  The musket's aimed spread is zero —
  the shot goes where the crosshair sits —
  while the scatter pistol keeps a narrowed cone.
- Movement is a dedicated aim speed,
  slower than walking.
  Sprinting and dodging are unavailable.
- A confirmed conditional perk can scale a copy of the aimed or hip-fire cone
  when the shot leaves,
  evaluated against the shooter's state at that moment,
  so a stationary benefit ends as soon as the shooter moves.
  The catalog weapon keeps its base spread.
- A confirmed aiming drawback can scale that dedicated aim speed
  while aim is held.
  Leaving aim ends the drawback at once,
  and gait cadence follows the effective aim speed.
  Unconditional movement perks still apply to travel in and out of aim.
- A one-handed ranged weapon's aim hold is presented two-handed,
  so the free off-hand requirement reads visually:
  both hands hold the scatter pistol through the aim hold,
  aimed shot,
  and any reload performed while holding aim,
  and releasing aim returns the support arm to locomotion.
  Hip fire,
  unaimed reloads,
  dual wielding,
  and pistol-plus-melee remain one-handed.

Hip fire is always available while the weapon is drawn and loaded.
A hip-fired shot takes the weapon's full hip-fire spread,
has no crosshair or camera change,
and is otherwise the same shot —
same damage,
same pouch,
same reload after.

## Agility and weapon speed

Weapon speed (issue #49) applies to ranged weapons
through the same derived multiplier it applies to melee weapons.
For a ranged weapon it scales:

- the reload duration,
- the post-fire recovery before another action can begin,
- and the reload animation's playback rate,
  so the animation and the timer never disagree.

Marksmanship decides how much a hit hurts and what may be equipped;
Agility decides how fast the weapon cycles;
Endurance still owns stamina and the carry capacity
that hauling pouches draws on.

## Ammunition supply

The renewable pouch supply is Tovan's shop:
buying pouches from his workshop stock replenishes
ammunition,
and the stock refreshes on the six-day cycle.
Placed pouches remain as starting and early stock.
The methane pouch recipe is catalog data,
but the tutorial does not teach it —
Tovan's lesson teaches the healing potion instead
(see `crafting.md`).
Rogue and Trapper characters start knowing
the recipe,
so they can craft pouches at a crafting station
from their ingredients;
a saved known set carries that knowledge
like any other learned recipe.

## Acquisition

The first musket is found in the Barracks.
It is the guards' weapon,
it gives the weapon rack a reason to hold one,
and a stock of methane pouches placed nearby teaches the ammunition
economy in the same room.
The first scatter pistol is in the Supply chest by the starting tent,
next to the Lamp chest's methane pouches,
so the one-handed system is available from the start of the game.

## Balance anchors

Melee weapons are light hitters
next to the musket:
one musket shot kills the
weakest enemies outright —
a roach or a worm — while a
Hushcap survives one shot with
enough health left to demand a
second shot, or a melee finish
while the reload runs.
The scatter pistol's full
point-blank cone also kills the
weakest enemies; each pellet
that spreads wide is damage
gone, so its expected damage
falls off with distance through
geometry rather than a falloff
rule.
Enemy health and weapon damage
live in their catalogs.

There is no damage falloff in this design.
Falloff is the first tuning lever to reach for
if the musket proves too strong at range;
it is deliberately left out of the first implementation
and added later only if the feel demands it.

## Consequences for the follow-on work

- Art (issue #128) refreshes against this document:
  the musket's and scatter pistol's pickup and worn models,
  fire and reload clips under the clip-name contract,
  the slug and shard projectiles and a methane muzzle flash,
  and display on the weapon rack.
  Before-and-after screenshots are the acceptance evidence.
- Coding (issue #129) refreshes against this document:
  the Marksmanship attribute and its save bump,
  saved chamber state for each ranged weapon,
  the ranged weapon profile in the item catalog
  (damage,
  pellets per shot,
  minimum Marksmanship,
  reload duration,
  projectile speed and travel,
  hip-fire and aimed spread),
  aiming and hip fire,
  multi-pellet firing,
  the projectile implementation following the enemy spit pattern
  in `src/enemy/ranged.rs`,
  the Barracks and Supply chest placements,
  and the player guide's ranged weapons section.
