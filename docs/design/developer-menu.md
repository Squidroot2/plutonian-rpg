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

## Fixed keys are a developer exception

The overlay deliberately reads backtick, the arrow keys and Enter directly.
Ordinary menu navigation defaults to WASD and activation defaults to E.
Those keys still move the character and interact with the world here.
Using them for the overlay could change an attribute while walking
or toggle god mode while talking to someone.

The fixed shortcuts stay available across different tester configurations.
They do not reserve keys or consume gameplay input.
A custom binding can therefore trigger both actions on one press.
Keep this shortcut handling local to the developer overlay.
For player menus, use `Keybinds` with the appropriate `Control`
and render prompts with `menu_ui::binding_label`
so rebinding changes both the action and its label.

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
