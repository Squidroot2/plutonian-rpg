# Ranged Weapons

Ranged weapons give the player a slow, deliberate way to deal heavy damage at distance,
paid for in ammunition, reload time, and mobility.
Two foundational weapons pin the system's shape:
the two-handed methane musket and the one-handed scatter pistol.

## Marksmanship

Marksmanship governs ranged weapons
the way Strength governs melee weapons (see [attributes.md](attributes.md)).
Each ranged weapon carries a minimum Marksmanship required to equip it,
and Marksmanship derives a ranged damage multiplier on the same curve as melee.
The fiction is shot placement — hitting more vital areas —
so Marksmanship increases damage without altering spread, projectile speed, range, or reload time.

## Ammunition and single-shot cycle

All ranged weapons share a single ammunition type: the methane pouch,
treated as a self-contained cartridge so the supply and carry-weight economy stays single-track.
Renewable pouches are bought from Tovan's workshop stock (see [shops.md](shops.md)),
and characters who know the recipe can craft them (see [crafting.md](crafting.md)).

Every ranged weapon is single-shot: aim, fire, recover, and reload,
with no magazines or alternate fire modes.
Firing requires the weapon drawn,
and an empty chamber reloads on either the Reload control or attacking while empty,
spending one pouch from the bag on completion.
Dodging, holstering, or swapping away cancels an in-progress reload and leaves the chamber empty.
Inventory Load and Unload actions take the full Agility-scaled reload time,
so the live menu offers no shortcut around reloading.

## Loaded state and swapping

Loaded state belongs to each individual weapon copy,
preserved across inventory storage, chests, weapon racks, and checkpoints.
Carrying several loaded weapons to fire and swap in real time —
the pirate's answer to a slow reload — is intentional.
Its counterweight is exposure: the equipment menu does not pause the world.
If swapping ever proves too strong, draw and holster time scaled by weapon speed
is the named future lever to introduce.

## Aiming and hip fire

Aiming is a property of the player's hands:
holding the off-hand control aims whenever the off hand holds no second weapon or shield.
A two-handed weapon is always aimable;
a one-handed ranged weapon is aimable alone (held two-handed while aiming)
and hip-fired when dual wielded or paired with a shield.

While aiming, the camera tightens over the shoulder with a crosshair,
spread narrows to the weapon's aimed spread,
and movement drops to a slower dedicated aim speed with sprinting and dodging disabled.
Conditional perks may narrow spread or slow aim movement while active
without mutating the weapon's base profile.
Hip fire is always available while drawn and loaded,
using full hip-fire spread with no camera shift or speed penalty.

## Agility and weapon speed

Agility's weapon-speed multiplier scales reload duration,
post-fire recovery, and reload animation playback together.
Marksmanship owns damage and equip gates,
Agility owns cycle speed,
and Endurance owns stamina and the carry capacity needed to haul pouches.

## Weapon roles and balance anchors

- **Methane musket** (two-handed): the hardest single hit available,
  with a slow, deliberate cycle and a low equip minimum so any player can try ranged combat.
  Aiming eliminates its hip-fire spread completely.
  One musket shot kills the weakest enemies outright (such as a roach or worm),
  while tougher creatures like a Hushcap survive with enough health
  to demand a second shot or a melee finish during the reload.
- **Scatter pistol** (one-handed): fires a short-range cone of crystal shards
  with a faster reload than the musket.
  Each pellet rolls spread independently and receives the Marksmanship multiplier,
  making a full point-blank cone devastating — stronger than a musket shot —
  while distance naturally wastes pellets through geometry rather than a falloff formula.
  It also exercises dual wielding, off-hand firing, and loaded swapping.

There is no distance damage falloff in the base design;
falloff is the named future tuning lever if the musket proves too strong at long range.

## Implementation

Weapon profiles, damage, spread, and reload values live in the item catalog
(`data/items/catalog.item.ron`),
and enemy health lives in the enemy catalog.
The firing cycle, aiming, projectiles, and reload state live in
[`crates/plutonian-game/src/ranged/`](../../crates/plutonian-game/src/ranged/mod.rs),
with Marksmanship and weapon-speed derivations in [`crates/plutonian-game/src/attributes.rs`](../../crates/plutonian-game/src/attributes.rs).
