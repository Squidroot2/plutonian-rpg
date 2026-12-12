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
The first merchant is Tovan, the caravan's craftsman.
His shop opens when he buys the player's samples in *Mycelium for the Workshop*.

## Charm

Charm joins the six existing
attributes on the shared pool of
attribute points (see
`attributes.md`).
Its derived multiplier follows
the same percentage curve as
the damage multipliers.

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
Buy prices sit above the base
value; sell prices return a
fraction of it.
Charm moves both in the
player's favour — the
multiplier divides the buy
price and multiplies the sell
price — so a high-Charm
character buys cheaper and
sells dearer, and the effect
is deliberately strong.
At the baseline rank the terms
are exactly the merchant's
standard terms: untrained
terms are neutral terms.

Prices are whole scrip, with
a minimum of 1.
A merchant's sell price for an
item always exceeds what he
pays for the same item by at
least 1, so a buy/sell loop
can never profit.

The markup and the sell
fraction are starting values,
expected to be tuned; they
live with the trading
implementation, and the base
values live in the item
catalog.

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
on a per-merchant timer,
advanced by sleep — the same
shape and rhythm as area
respawn (see `respawning.md`),
which renews a creature
population after a period of
quiet days.
One rhythm governs every
renewable thing in the world:
populations, loot income, and
the merchant's shelf.
A restock is a produced batch,
not a nightly top-up.

## Tovan and the tutorial chain

The caravan quest chain teaches the outpost economy
and prepares the player for the next outing.

1. *Contain the Hushcaps* asks for cavern defeats.
   The final defeat opens the southwest gate and the caravan comes in;
   reporting the five defeats back to Nemi completes the quest
   and starts *Greet the Caravan*.
2. Greeting Tovan starts *Mycelium for the Workshop*
   (and counts as Tovan's greeting for *Greet the Caravan*, whenever it happens),
   which asks the player to bring Tovan the Mycelium the Hushcaps drop.
   Players who need more can return to the caverns after the Hushcaps respawn.
   Tovan examines and buys the samples,
   then permanently opens his shop for trade.
3. *Learn to Craft* teaches the player how to make healing potions.
   Tovan refers the player to Orla once they report back.
4. *Learn to Cook* introduces the cooking pot and the daily meal.
   Orla teaches braised worm and asks the player to cook and eat it before reporting back.
   See [Crafting](crafting.md) for both lessons.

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
and it keeps crafting your own
the cheaper route for a player
who knows the recipe.
His tutorial does not teach it —
he teaches the healing potion
instead (see `crafting.md`) —
and Rogue and Trapper characters
know it from character creation,
so other players buy pouches
from the stock above.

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

