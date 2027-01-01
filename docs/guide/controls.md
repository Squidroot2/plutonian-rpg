# Controls

The game opens in borderless fullscreen;
run `cargo run --locked -- --windowed` to open it in a window.
**Window size** on the Display page sets the size of that window and is remembered between launches;
only sizes that fit your monitor are offered,
and the row is inactive when there is no other size to choose.
Fullscreen always uses the desktop resolution, so the row is inactive there.
On Linux, some Wayland compositors, Hyprland among them, do not let a running game resize its window;
a new size then applies the next time you launch into a floating window.
Open **Settings** from the title screen or pause menu to adjust **Display** (mode, window size, FPS counter, VSync, anti-aliasing, bloom, directional shadows, SSAO), **Gameplay** (auto-track new quests, tutorials), **Sound** (Master, Music, Effects), and **Controls** (mouse sensitivity and primary/secondary keybinds).
All gameplay actions accept keyboard keys or mouse buttons;
menu controls and shortcuts are keyboard-only.
**Restore defaults** asks for confirmation (defaulting to **Cancel**) before resetting all keybinds.
Changes apply immediately and persist in your config file.

| Control | Action |
| --- | --- |
| W / S | Move forward / backward in play; navigate lists in menus and dialogue |
| A / D | Strafe left / right in play; adjust draft values or switch subtabs in menus |
| Mouse / Scroll | Orbit camera and turn; adjust camera distance |
| Caps Lock | Toggle between walking and running |
| Left Shift | Sprint (hold, grounded only, drains stamina; forward-only when weapons or fists are drawn, any direction when holstered) |
| Left click | Main-hand attack (or main fist when fists are drawn) |
| Right click | Off-hand attack, hold to aim a lone ranged weapon, or hold to block with a shield |
| X | Holster or draw equipped weapons (or fists when both hands are empty) |
| R | Reload drawn empty ranged weapons |
| Space | Jump (grounded only) |
| Left Ctrl | Dodge hop in the movement direction, or backward with no movement input (grounded only) |
| E | **Interact** in play (pick up, loot, chests, stations, beds, talk, doors) |
| E / Enter | **Menu Action** (activate highlighted buttons, item actions, dialogue topics) |
| I / L / M / U / H / P | Open or close Inventory, Quest, Map, Equipment, Character, or Powers |
| Q | Cast the active Power in play, or open the drop prompt in Inventory |
| F | Drink the equipped consumable |
| T | Toggle Ilo's belt lantern on or off once restored (works on foot and in combat) |
| Tab / Ctrl+Tab | Open or close the player menu / cycle its tabs (Shift reverses) |
| Escape | Cancel popups, close menus or dialogue, or pause / resume |

Escape dismisses one layer per press:
a popup, prompt, or Skill tree closes before the menu under it,
and a confirmation or submenu closes before the pause or title screen under it.
While one of those player-menu layers is open, Tab, Ctrl+Tab, and the menu shortcuts do nothing.
Loot, chest, rack, trade, and crafting screens close on either Escape or Tab.

The pause menu provides Resume, Load Game, Settings, Quit to Start, and Quit to desktop.
Emergency fall recovery returns you to where you entered the current Area
(a transition landing, a checkpoint bed, or the start of a new run)
without losing current progress.

## Developer console

Press **backtick** (`` ` ``) during unobstructed play to pause and open the console;
press **Escape** or **backtick** to resume.
Type `help` to list commands or `help <command>` for usage.
**Tab** cycles suggestions, **Enter** accepts or runs, and **Up/Down** recall session history.

| Command | Effect |
| --- | --- |
| `god [on\|off]` | Toggle defeat protection (still takes damage; clears on load) |
| `attribute [name [rank]]` | Inspect or set base attribute ranks |
| `items [filter]` | List item IDs and names |
| `give <item_id>` | Add one item to your backpack |
| `skill.list [filter]` / `skill.status` | Inspect perks, point balances, and bypass switches |
| `skill.grant <amount>` | Add unspent skill points |
| `skill.set <id> <rank>` / `skill.max_all` / `skill.clear` | Edit confirmed perk ranks |
| `skill.ignore_attributes` / `skill.ignore_paths` | Bypass attribute or path rules for `skill.set` (clears on load/title) |
| `position` / `hud.position` / `hud.movement` | Print coordinates or toggle live HUD readouts |
| `ssao [on\|off]` | Toggle gameplay SSAO for this session only (does not edit `config.toml`) |
| `movement` / `movement.preset` / `movement.set` / `movement.gait` / `movement.reset` | Run live movement tuning trials (`help movement.set` for fields and steps) |

Rank, item, and perk edits persist through **Sleep and Save** (including perks granted with a bypass).
God mode, SSAO toggles, live readouts, and movement trials are session-only and never modify saves or `config.toml`.
