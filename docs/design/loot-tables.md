# Loot Tables

## Independent-entry model

Each enemy's loot table is a list of entries in `data/enemies/catalog.enemy.ron`,
each naming a typed reward (`Item("...")` or `Scrip`), a quantity range, and a drop chance.
Entries roll **independently** using two samples `(chance, quantity)` per entry:
each entry performs its own roll, so a kill can yield multiple stacks, scrip, a single reward, or nothing.
Successful `Scrip` entries combine into a single corpse scrip balance.
A guaranteed drop is simply an entry with full chance,
a fixed quantity is a range whose minimum equals its maximum,
and an enemy with an empty table drops nothing.

Independent entries were chosen over weighted single-pick tables
because mixed drops ("always meat, sometimes a rarer material") read naturally
and guaranteed drops require no special-case flag.

## Rolling at death and corpse presence

Loot is rolled **once, at death**, on the shared death path —
regardless of whether the player, another NPC, or the environment landed the killing blow.
Rolled stacks and scrip sit on the corpse and can be taken individually;
a partially looted corpse remains interactive until emptied,
at which point it fades out and despawns.

The player receives no automatic scrip credit on death.
A kill that yields neither item stacks nor scrip never becomes a lootable corpse:
it plays its death animation and fades out immediately with no interaction prompt.
Corpse presence is therefore a reliable signal that loot remains,
never an empty body the player has to open and close just to dismiss.

## Clan scrip tuning

Clan Casters (`8..=16` scrip at `0.7`, expected `~8.4`)
and Clan Hunters (`6..=14` scrip at `0.7`, expected `~7.0`)
carry modest pocket scrip alongside their practical supplies and reagents.
These values are comparable to selling a couple of common salvaged items
(base values of `10`–`22`, selling at `0.35x` before Charm),
keeping Clan camps rewarding to loot without eclipsing trade or quest payouts.
Casters carry slightly more than Hunters to reflect their higher XP reward (`140` vs `120`),
and the `0.7` chance leaves room for supply-only kills as well as mixed drops.

## Corpses and sleep

Sleep drives world turnover (advancing the day, healing, and evaluating renewal)
and also clears disposable corpses, using the same actor classification as [respawning.md](respawning.md)
(declared per placement in `data/world/catalog.placement.ron`):

- **Disposable actors** (population enemies) have their corpses cleared on sleep:
  unlooted drops are lost and the emptied husk is removed,
  while the defeat record stays until area renewal so loading a save never resurrects them early.
  This enforces a clear player-facing rule — loot your kills before sleeping —
  bounds corpse accumulation, prevents renewed enemies from spawning onto old piles,
  and keeps disposable corpse loot out of the save format entirely.
- **Consequential actors** (named NPCs, guards, bosses, and permanent quest infestations)
  keep their corpses and remaining loot (stacks and uncollected scrip) across sleep
  and in [bed checkpoints](saves.md) until fully looted,
  keyed by stable encounter ID.
  A unique or boss drop is never lost just because a player slept before looting it.
