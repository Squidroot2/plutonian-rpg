# Gameplay Data

Items, enemies, and placements use the same `data://` Bevy asset source as dialogue and quests.
The game validates the catalogs before it opens the title screen and checks item models while loading the world.
Edit the files directly and restart the game to pick up changes.
After editing any catalog under `data/`, run
`cargo run --locked -p plutonian-validate` from the repository root.
This headless check validates the content and dialogue rules and parses the quest catalog;
it is also part of the regular verify loop and CI.
Use `--data-root <path>` to validate catalogs in another data directory.

- `data/items/catalog.item.ron` contains each item's display text, weight in hectograms, pickup model, and pickup dimensions in meters.
- `data/enemies/catalog.enemy.ron` contains each enemy's health, XP, loot stack, and archetype-specific movement and attack tuning.
- `data/npcs/catalog.npc.ron` contains Plutonian NPC ranks, worn gear, and starting bags.
- `data/world/catalog.placement.ron` contains starter chest stock, pickups, creature encounters, and Nivalis guard posts.
- `data/locations/catalog.location.ron` contains discovery positions, radii, XP rewards, location kinds (which pick the compass pin silhouette), charted map landmarks, and HUD Regions.
  Landmarks (`Beacon`, `Hatch`, `Escarpment`) are always shown on the map sheet;
  world-only waystone trails are not landmarks and do not belong in this catalog.
  Regions (`regions`) are evaluated in catalog order by `area`, optional vertical `min_y`/`max_y` bounds, and 2D `Box` or `Polygon` bounds;
  when no Region matches, the HUD falls back to the active `Area` display name.
- `data/recipes/catalog.recipe.ron` contains crafting stations, ingredients, and outputs.
- `data/skills/catalog.skill.ron` contains the Orbit skill graph:
  the free centre, entry perks, perk positions, links, and per-rank requirements and effects.
  See [Add an Orbit perk](#add-an-orbit-perk).
- `data/statuses/catalog.status.ron` contains shared temporary status groups and effect definitions:
  quantity, direction, units, combination and reapplication policies, capacity and magnitude bounds,
  trigger conditions, recipient and actor eligibility, required capabilities, lifetimes, and cooldowns.
  See [Shared status effects](status-effects.md).

Use stable IDs of up to 48 lowercase ASCII letters, digits, or underscores.
Start each ID with a letter.
Change the display name freely and preserve the ID when editing the same thing.
The order of the item definitions determines their order in inventory and storage.
Each catalog begins with the game's shipped values.

## Add a weapon and armor

Append entries inside the item catalog list.
Set `weight_hg` to a non-negative integer per item.
One hectogram is 0.1 kg, so `weight_hg: 21` means 2.1 kg.
The game adds weights in hectograms and displays them in kilograms.
These examples reuse shipped GLBs.
New GLBs can be referenced by paths relative to `assets/`.
Worn weapon models use the same grip orientation as their profile.
`Spear` and `Staff` use both hands, and `Shortsword` can be used in either hand.
A `Staff` is worn on the spear's grip socket,
holsters to `staff_holster`,
and plays the staff clips.
A profile determines the swing animation and impact frame.
Each entry supplies its own damage, reach, and contact radius.

```ron
(
    id: "relay_blade",
    name: "Relay blade",
    description: "A short blade made from salvaged relay alloy.",
    weight_hg: 21,
    pickup_model: "models/shortsword.glb",
    pickup_size_m: (0.26, 0.2, 0.9),
    kind: Weapon(
        profile: Shortsword,
        worn_model: "models/shortsword_worn.glb",
        melee: Some((
            minimum_strength: 3,
            stats: (damage: 11, reach_m: 1.5, contact_radius_m: 0.18),
        )),
        ranged: None,
    ),
),
(
    id: "relay_cuirass",
    name: "Relay cuirass",
    description: "Salvaged plates fitted over a field cuirass.",
    weight_hg: 60,
    pickup_model: "models/field_armor.glb",
    pickup_size_m: (0.86, 0.76, 0.8),
    kind: Armor(
        slot: Body,
        defense: 4,
        minimum_strength: 6,
        worn_model: "models/field_armor_worn.glb",
    ),
),
```

Use `Helmet` for head armor.
Copies with no state of their own can share a counted stack.
Equipment needs individual copies so the game can track which one is equipped
or which ranged weapon is loaded.
[`ItemDefinition::stacks` in `src/content/items.rs`](../../src/content/items.rs)
defines which item types stack.
The beacon core retains its quest interactions and cannot be placed as an ordinary pickup.

## Add food

Use `kind: Food(effects: (...))` for an edible ingredient or dish.
The `effects` record can set `health`, `stamina`, and `uumma`.
For each affected pool, use `Some(Fortify(points))` to add whole points to its maximum
or `Some(Quicken(rate))` to add recovery points per second,
substituting a positive, finite value for `points` or `rate`.
Omit unaffected pools and provide at least one bonus.
See the `worm_shroom_soup` entry in `data/items/catalog.item.ron` for a two-pool example
and the [food design](food.md) for how the daily meal works.

## Add a recipe

Append entries inside the recipe catalog list.
Each recipe names its stable `id`,
its `station` (`CookingPot` or `CraftingStation`),
one or more distinct `ingredients` with positive per-batch quantities,
and a single `output` stack.

```ron
(
    id: "relay_pouch",
    station: CraftingStation,
    ingredients: [(item: "scrap", quantity: 2)],
    output: (item: "methane_pouch", quantity: 1),
    requires_skill: Some((id: "batch_work", minimum_rank: 2)),
),
```

The optional `requires_skill` follows the shared `HasSkill` shape:
a stable skill ID and a minimum confirmed rank between 1 and that perk's rank cap.
Below the rank the recipe does not list at its station,
and crafting it consumes and credits nothing;
a rest draft proposing the rank does not unlock it.
Boot, save catalog loading and `plutonian-validate` reject
unknown skills and impossible minimum ranks across the two catalogs.
Leave `requires_skill` unset for recipes every build must reach —
in particular the tutorial recipes Tovan and Orla teach —
and never gate a required quest objective on a perk rank.

A `CraftingCost` perk conserves a percentage of each ingredient quantity,
rounded down to a minimum of one per batch,
so only quantities above one can shrink.
Author larger stacks for ingredients a crafting perk should discount,
and keep in mind the displayed need, the craftable-batch count,
and the amount consumed all come from that one effective calculation.
See [crafting](crafting.md) for the station rules.

## Add an enemy

Append an entry inside the enemy catalog list.
This example uses the roach model, collider, animations, and pursuit behavior.
`Worm`, `Centiworm`, `GulletMoth`, and `Broodmother` use the same bite fields.
`Broodmother` additionally carries `regeneration_delay_seconds` and `regeneration_health_per_second` for her natural health recovery;
other creatures omit recovery entirely.
`Hushcap` uses the spit fields shown in the shipped catalog.
`Guard` specifies pursuit speed and XP for the Nivalis guard posts.
The NPC catalog supplies each guard’s health, combat stats, defense, and weapon drop through the shared ranks and loadout.

```ron
(
    id: "relay_sentinel",
    name: "Relay sentinel",
    health: 55,
    xp: 50,
    loot: (item: "relay_blade", quantity: 1),
    behavior: Roach(
        speed_mps: 3.0,
        bite: (range_m: 1.7, windup_seconds: 0.5, recovery_seconds: 0.9, damage: 18),
    ),
),
```

## Edit Plutonian NPCs

Use the existing NPC’s ID to set their ranks, worn items, and starting bag.
Omitted ranks default to the baseline (see `attributes.md`).
The equipment list uses `Body`, `Helmet`, `MainHand`, and `OffHand`.
Every item must meet the same slot, Strength, and handedness rules as the player.
Guards require a main-hand melee weapon and drop it when defeated.
The guard role supplies pursuit speed and XP.
Remove `health`, `loot`, and the old defense and thrust fields from custom guard role definitions when switching to this format.

```ron
(
    id: sella,
    attributes: (vitality: 15, strength: 98),
    equipment: [
        (slot: Body, item: "reinforced_armor"),
        (slot: Helmet, item: "reinforced_helmet"),
        (slot: MainHand, item: "guard_polearm"),
    ],
    inventory: [(item: "battery", quantity: 1)],
),
```

The other NPC IDs are `orren`, `nemi`, `isera`, `vey`, `tovan`, and `orla`.

## Place variants

Add stacks to the existing `Lamp`, `Supply`, or `Gear` entry in `starter_stock`.
The contents of saved chests come from the checkpoint.
To place the examples directly, add these entries to the corresponding lists.

```ron
pickups: [
    (id: "relay_cuirass_cache", area: Surface, position: (5.5, 2.0, 3.0),
     stack: (item: "relay_cuirass", quantity: 1)),
],
encounters: [
    (id: "relay_sentinel_patrol", enemy: "relay_sentinel", area: OldRelay,
     position: (7.0, -8.8, -16.0), yaw_degrees: 180.0),
],
```

Positions are world coordinates in meters, including for `OldRelay`.
Place pickups and moving enemies just above traversable ground so their grounding probes can find the floor.
A pickup's authored height is only a probe start:
the pickup rests on the first surface below it.
Author an interior pickup below any ceiling over it,
or the probe starts inside the ceiling slab
and rests the pickup on the ceiling's underside instead of the floor.
Author a pickup above a roof when it should rest on that roof.
Place stationary Hushcaps at floor height.
Yaw is optional and defaults to zero.

Add `renews: true` to a pickup that should return after it is gathered
when its area renews,
as the tuber plants in South Basin do.
A pickup without it stays collected once gathered.

Locations use horizontal distance from their authored position.
Nivalis starts discovered, and discovered locations are restored from the last bed checkpoint.
Landmark polylines follow the authored terrain escarpments;
update them when that geometry changes.

Edit an encounter entry to change its enemy definition or position.
Add `consequential: true` to a placed individual
that should keep its defeated state, pose, corpse loot, and XP contribution through sleep and area renewal.
The field defaults to false,
so existing placements remain disposable population creatures.
Cavern quest credit follows the Hushcap encounter IDs declared in `src/quest.rs`;
keep those IDs and their Mycelium drops when editing quest encounters.
Crossing Inn infestation encounters in the Surface storeroom and `Area::InnCellar` set `consequential: true` and `group: Some(InnInfestation)`.
Boot validation and `plutonian-validate` verify that every `Area::InnCellar` encounter belongs to `InnInfestation`,
every member is consequential,
the Surface side places one ordinary `relay_roach`,
and the cellar uses roach-family archetypes only.
Adding, removing, or retuning `InnInfestation` entries in `data/world/catalog.placement.ron` automatically updates `Placements::inn_infestation_roster`.

### Edit Nivalis guard posts

The `guard_posts` list in `data/world/catalog.placement.ron` assigns Sella and Orren to distinct posts with the stable encounter IDs `guard_west` and `guard_east`.
Each entry specifies the NPC ID, world position in meters, a horizontal facing direction (`facing_xz`),
and the vertical offset of the dialogue interaction point (`interaction_height_m`).
Living guards spawn at these posts, return there after pursuit, and regroup there at full health on checkpoint load.
Dedicated NPC posts must set `consequential: true` in their placement entries.
This keeps a defeated guard's checkpoint pose and remaining weapon loot through sleep and area renewal.

## Add an Orbit perk

The skill catalog is one record with a `centre` position,
a `centre_links` list naming the entry perks that touch the centre,
a `modifier_groups` list defining combination rules for passive modifiers,
a `skills` list, and a `links` list of undirected connections.
Each link is authored once as `(from: "close_quarters", to: "skirmisher")`;
both endpoints then count as each other's neighbours,
regardless of positions or catalog order.
Every skill must be reachable from the centre through centre links and links,
so a ring of perks can be entered from either neighbouring branch.

Each entry in `modifier_groups` names a unique `id`,
one `target`,
a `policy` (`Additive`, `Multiplicative`, or `Strongest`),
and optional `min_percent` and `max_percent` caps within the modifier bounds.
Within a group, active modifiers combine under its policy before its caps apply;
`Strongest` keeps the largest magnitude and resolves exact opposite-sign ties to the positive value.
Distinct groups affecting the same target compose multiplicatively in group-ID order,
so catalog order never changes the derived result.
An inactive group contributes no modifier and is never clamped.

Each skill, called a perk in [`skill-trees.md`](skill-trees.md),
has a stable ID, a name, a description, a `position: (x:, y:)` in layout units,
and an ordered `ranks` list where the first entry is rank one.
Positions and the centre must be finite,
with each coordinate within the layout bound
(`MAX_LAYOUT_COORDINATE` in [`src/content/skills.rs`](../../src/content/skills.rs)),
and far enough apart that nodes do not overlap in the graph view
(`MIN_NODE_SEPARATION` in the same module).
Every rank — including the entry ranks that touch the centre —
needs a description,
at least one effect,
and at least one permanent attribute requirement
such as `(attribute: Strength, minimum: 10)`,
with each attribute named once per rank
and each minimum within the attribute rank range
(`MIN_RANK`/`MAX_RANK` in [`src/attributes.rs`](../../src/attributes.rs)).
Meeting a requirement checks the permanent rank without spending it.

A rank's `effects` list holds typed effects such as
`Modifier(target: MeleeDamage, group: "melee_damage", percent: 5)`,
where the sign that hurts depends on the target:
a negative percent on `MeleeDamage`, `MeleeReach`, `RangedDamage`,
or `MovementSpeed` is a drawback,
while a negative percent on `RangedSpread`, `PowerCost`,
or `CraftingCost` is a benefit (tighter spread or a cheaper cost),
and a positive percent on those three targets is the drawback.
Each modifier must name a declared `group` whose `target` matches its own.
The optional `conditions` list defaults to empty (unconditional)
and may require `Stationary`, `Aiming`, `WeaponHandedness(...)`, or `WeaponKind(...)`;
all listed conditions must hold,
and repeated or conflicting weapon conditions are rejected.
`CraftingCost` modifiers are the exception:
crafting evaluates no action facts,
so conditions on that target are rejected instead of being silently ignored.
The supported targets are `MeleeDamage`, `MeleeReach`, `RangedDamage`, `RangedSpread`, `PowerCost`, `MovementSpeed`, and `CraftingCost`;
a percent must be non-zero and within the modifier bounds
(`MIN_MODIFIER_PERCENT`/`MAX_MODIFIER_PERCENT`
in [`src/content/skills.rs`](../../src/content/skills.rs)).
Naming any other effect variant, target, policy, or condition,
or adding a field a variant does not declare, fails to load,
which is how unsupported effects are rejected.
Confirmed ranks derive typed passive modifier capabilities for the player,
while each owning mechanic applies them and keeps its own bounds.

```ron
(
    id: "footwork",
    name: "Footwork",
    description: "Melee entry perk. Steady movement speed for closing or retreating on the ice.",
    position: (x: 0.0, y: 4.8),
    ranks: [
        (
            description: "Move 5% faster.",
            requirements: [(attribute: Strength, minimum: 5)],
            effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 5)],
        ),
        (
            description: "Move 10% faster.",
            requirements: [(attribute: Strength, minimum: 10)],
            effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 10)],
        ),
        (
            description: "Move 15% faster.",
            requirements: [
                (attribute: Strength, minimum: 25),
                (attribute: Agility, minimum: 15),
            ],
            effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 15)],
        ),
    ],
),
```

Connect the new perk by adding undirected pairs to `links`,
and add its ID to `centre_links` only if it touches the centre directly.
Boot, save catalog loading and `plutonian-validate` all reject
duplicate IDs, duplicate or conflicting modifier groups,
invalid group references or target mismatches,
out-of-range group caps,
missing link or centre-link endpoints,
skills unreachable from the centre, invalid rank data,
unsupported effects or conditions, and invalid or overlapping positions.

## Checkpoints

Checkpoints look up items and encounters by ID.
Previously collected authored pickups stay collected,
except for those whose placement renews with its area,
which return with that renewal.
Uncollected authored pickups use their current entries, and newly added encounters start fresh.
Removed encounter placements disappear, including their pending XP contribution credit.
A consequential placement in a due area is still restored from the checkpoint.
Only disposables are rebuilt by that area's renewal.
A saved item still in the bag, equipped, in a chest, or on the ground needs its catalog definition to load.
See [Save and Recovery Design](saves.md) for how checkpoints handle format and balance changes.
