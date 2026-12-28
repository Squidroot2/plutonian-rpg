# Shops, Scrip, and Charm

Merchants turn hunting loot into progression:
selling loot earns scrip, and scrip buys supplies hunting cannot provide,
especially the methane pouches ranged weapons consume.
**Charm**, the seventh attribute, governs the social half of the game:
merchant prices and gated dialogue options.

See [content authoring](content-authoring.md) for shop identity and Tovan’s unlock transaction.

## Charm

Charm shares the same attribute-point pool and multiplier curve
as the combat attributes (see [attributes.md](attributes.md)).
Because Charm has no combat effect in a zero-sum pool,
it deliberately dominates its own domain so it is never a trap pick.

Dialogue options may require a minimum Charm rank.
Qualifying options always succeed with no random rolls,
matching the deterministic multiplier-and-gate grammar used everywhere else.

## Scrip and pricing

Scrip is a tracked currency counter alongside XP;
it has no inventory slot or weight and cannot be dropped.

Every tradable item carries a base value in the item catalog.
Merchants sell above base value and buy at a fraction of it.
Charm moves both sides in the player's favour —
lowering buy prices and raising sell prices —
with baseline rank yielding neutral standard terms.
Prices are whole scrip with a minimum of one,
and a merchant's sell price always exceeds their buyback price by at least one
so buy-sell arbitrage is never possible.

## Finite stock, purses, and restock

A merchant's trade screen exposes finite stock and a finite scrip purse.
Buying from a merchant refills their purse;
a merchant who cannot afford an item cannot buy it until their purse replenishes.

Stock and purse refresh together as a produced batch
on a per-merchant sleep timer,
sharing the same quiet-days rhythm as area [respawning](respawning.md).
One cadence governs renewable populations, loot income, and shop shelves.

## Tovan and the pouch economy

Tovan, the caravan craftsman, is the first merchant,
opening his workshop once the player brings him Hushcap Mycelium.
His shop supplies renewable methane pouches and their buyable components,
while deliberately never stocking Mycelium — keeping hunting tied to supply.

The economy follows one tuning rule:
a finished methane pouch costs more to buy than the sum of its buyable ingredients
plus Mycelium's sell value.
That margin represents Tovan's labour,
ensuring players who know the pouch recipe save scrip by crafting (see [crafting.md](crafting.md)),
while others buy finished pouches directly.

## Permanent consequences

Anyone in the world can be attacked,
and consequential NPCs never respawn.
Killing a merchant permanently removes their services and any quests depending on them
(see [quests.md](quests.md)).
For Tovan, there is no substitute merchant or fallback station;
the loss is permanent for that run.

## Implementation

Pricing curves, trade rules, and restock constants live in
[`crates/plutonian-game/src/trading.rs`](../../crates/plutonian-game/src/trading.rs).
Item base values live in `data/items/catalog.item.ron`,
and merchant inventories and purses live in `data/shops/catalog.shop.ron` (the `Shops` catalog).
