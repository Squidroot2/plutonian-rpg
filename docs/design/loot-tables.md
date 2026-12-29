# Loot Tables

## Independent-entry model

Each enemy's loot table is a list of entries in `data/enemies/catalog.enemy.ron`,
each naming an item, a quantity range, and a drop chance.
Entries roll **independently**:
each entry performs its own roll, so a kill can yield multiple stacks, a single stack, or nothing.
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

A kill that yields neither item stacks nor scrip never becomes a lootable corpse:
it plays its death animation and fades out immediately with no interaction prompt.
Corpse presence is therefore a reliable signal that loot remains,
never an empty body the player has to open and close just to dismiss.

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
