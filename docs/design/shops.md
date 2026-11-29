# Shops, Scrip, and Charm

## Purpose

Merchants turn loot into progression.
Kills yield tradable goods;
selling them earns scrip;
scrip buys supplies that hunting
cannot provide, above all the
methane pouches that ranged
weapons consume.
**Charm**, the seventh attribute,
governs the social half of the
game: merchant prices and gated
dialogue options.
The first merchant is Tovan,
the caravan's craftsman, and his
shop is the tutorial's third act.

## Charm

Charm joins the six existing
attributes on the shared pool of
attribute points (three per level,
spent in the Character tab).
Its derived multiplier follows
the house grammar, `(95 + rank)%`.

Charm has no combat effect.
That is deliberate: in a zero-sum
point pool, an attribute with no
combat verb must dominate its own
domain or it is a trap pick.
Its two uses are prices (below)
and dialogue.

Dialogue options can carry a
minimum Charm rank.
An option the player qualifies
for always succeeds when chosen;
there are no rolls.
The game's attributes are
deterministic everywhere else —
multipliers and gates — and
dialogue follows the same grammar.
Content for gated options is
authored per conversation;
this design supplies the mechanic,
not the lines.

## Prices

Every tradable item has a base
value in the item catalog.
Prices derive from the base value
and the player's Charm multiplier
`m = (95 + rank)%`:

- Buy price: `base × 1.5 / m`
- Sell price: `base × 0.35 × m`

Prices are whole scrip, rounded
to the nearest, with a minimum
of 1.
After rounding, a merchant's sell
price for an item always exceeds
what he pays for the same item
by at least 1, so a buy/sell loop
can never profit.

Rank 5 is exactly neutral
(`m = 1.00`): untrained terms are
the merchant's standard terms.
Per 100 base value:

| Charm rank | Buy | Sell |
| --- | ---: | ---: |
| 5 | 150 | 35 |
| 25 | 125 | 42 |
| 50 | 103 | 51 |
| 75 | 88 | 60 |
| 100 | 77 | 68 |

The markup (1.5) and the sell
fraction (0.35) are starting
values, expected to be tuned.

## Scrip

Scrip is the currency, held as a
tracked counter alongside XP.
It is not an inventory item:
it has no weight, no slot, and
cannot be dropped or lost.
Selling loot is its main source;
buying supplies is its main sink.

## Trading

A merchant offers one trade
screen supporting both buying
and selling, with his stock and
prices on one side, the player's
bag and sell values on the other,
and the scrip balance visible.
The screen follows the menu
system's existing design patterns.
Its visual design is deliberately
left open in this document;
the functional requirements above
are the contract.

Stock is finite: a merchant has
set quantities of each good.
His purse is also finite — he
pays for the player's goods out
of his own scrip, and the
player's purchases refill it.
A merchant whose purse cannot
cover an item cannot buy it
until the purse refills.
Tovan's purse is sized to absorb
tutorial-scale loot comfortably;
he is not rich, and exact figures
are tuning.

## Restock

Stock and purse refresh together
on a per-merchant six-day timer,
advanced by sleep — the same
shape as area respawn, which
renews a creature population
after six quiet days.
One rhythm governs every
renewable thing in the world:
populations, loot income, and
the merchant's shelf.
A restock is a produced batch,
not a nightly top-up.

## Tovan and the tutorial chain

The hushcap quest-line teaches
the economy in three acts:

1. *Contain the Hushcaps* asks
   only for the five cavern
   defeats.
   It no longer tells the player
   to collect Mycelium.
   The fifth defeat opens the
   southwest gate and the caravan
   comes in.
2. Tovan, the caravan's
   craftsman, has heard about
   the kills and hopes the player
   picked up the Mycelium the
   hushcaps dropped.
   That hope is the next quest:
   bring him five Mycelium.
   A player who looted as they
   went may already be carrying
   them; a player who did not
   returns to the caverns, whose
   hushcaps respawn.
3. He buys the five in the
   conversation — the examination
   becomes a buyer inspecting
   his goods — and offers his
   supplies for trade.
   The shop is open from then on,
   a permanent world flag, with a
   Trade option in his dialogue.
   His next quest teaches
   crafting, and is designed with
   the crafting system.

His stock is methane pouches,
scrap, and methane ice.
He does **not** stock Mycelium —
he has none, which is why he
asks for it.
The player is his only source,
and hushcap corpses in the
caverns are the player's.

## The pouch economy

A methane pouch is crafted from
scrap, Mycelium, and methane ice;
quantities belong to the crafting
design.
Two of the three ingredients are
buyable from Tovan; Mycelium must
always be hunted.
Tuning rule: a finished pouch
costs more than its buyable
ingredients plus Mycelium's sell
value.
The difference is his labour,
and it is what makes crafting
your own the cheaper route.

## Foundations: attacking anyone

Attacking and killing friendly
NPCs is intentional, inspired by
Morrowind.
Anyone in the world can be
attacked; consequential NPCs
never respawn, and their corpses
and remaining loot persist.
The consequences of a killing
are quest failure (see the quest
design's dependency rules) and
the permanent loss of whatever
that person did.

For Tovan this is absolute:
**if you kill Tovan, you kill
that part of the tutorial
quest-line** — the Mycelium
quest, the shop unlock, and the
crafting teaching.
There is no alternative examiner,
no substitute merchant, and no
workaround; the inspection-station
route that once allowed the
examination without him is
removed (issue #228).
How a player who killed him
might get back onto the main
quest line is a later decision,
deliberately not designed here.

## Saves

Scrip, the shop-unlock flag, and
each merchant's stock, purse,
and restock timing are saved
world state.
Charm ranks ride the existing
attribute map.
Expect one save version bump,
taken by the first implementation
issue that needs it.

## Out of scope

- The confrontation system —
  witnesses, guards, and
  accusations — which is Charm's
  future dialogue content, not
  this design.
- How victims fight or flee;
  that behaviour already exists
  and does not change.
- The crafting system itself
  (issue #174), including the
  pouch recipe's quantities and
  Tovan's teaching quest.
- A world source for methane
  ice; for now it exists in the
  catalog and in Tovan's stock.
- Additional merchants.
- The shop screen's visual
  design, beyond the functional
  requirements above.
- Named weekdays (issue #232),
  which will make the six-day
  rhythm visible to the player.
