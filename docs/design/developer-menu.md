# Developer menu

The developer menu lets someone walk to a proposed placement
and compare the live player position with the world catalog.
It is available in every build so a tester can reproduce a problem in the build where it occurred.
The overlay keeps movement and camera control active.
Enemies can still attack while it is open.
It closes when another menu or dialogue takes over
or when the game leaves play.

The readout pairs the current Area with the player's transform in catalog X, Y, Z order.
The height is the player's origin,
which can differ from a pickup's final height after grounding.

## Editing a character

God mode lets testers observe damage and recovery
while remaining able to act at zero health.
Combat checks for defeat separately from an empty health pool.
Disabling protection at zero therefore triggers normal death.
The flag belongs to the live player and is absent from checkpoints.

Rank edits change base attributes within the same bounds accepted by saves.
They bypass point spending so testers can compare builds at the same level.
The normal attribute systems recalculate derived capabilities.
The item picker follows catalog order and shows the ID alongside the name
so newly authored items are available without a UI change.
Grants use the normal inventory rules for stacks and unique items.
Both ranks and items persist through normal saves.

The [overlay](../../src/ui/developer.rs) translates keyboard choices into edits
that an observer applies to the living player.
See the [controls guide](../guide/controls.md#developer-menu) for shortcuts.
