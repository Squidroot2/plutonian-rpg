# Controls

The game opens in borderless fullscreen.
  Run `cargo run --locked -- --windowed` to open it in a window.
  Open **Settings** from the title screen or pause menu to browse **Display**, **Gameplay**, **Sound**, and **Controls**, or choose **Back** to return.
  Selecting a category opens its titled page with focus on the first control;
  **Back** or Esc returns to the previous page with focus restored to the category you just left.
  Under **Display**, switch display modes during the current session.
  The **FPS counter** setting cycles through the four screen corners and Off.
  It starts in the top left.
  The **VSync** setting paces frames to the display refresh when on
  and uncaps frame pacing when off;
  the choice applies immediately and is remembered between sessions.
  The **Anti-aliasing** setting cycles between **Off**, **MSAA 4×**, **SMAA** (High preset), and **TAA**.
  It defaults to **MSAA 4×**,
  applies immediately without restarting,
  and is remembered between sessions.
  While **SSAO** is active on the gameplay camera,
  **MSAA 4×** is unavailable and temporarily falls back to **SMAA**;
  Settings explains the fallback,
  turning **SSAO** off restores **MSAA 4×** unless you explicitly choose another mode,
  and explicit **Off**, **SMAA**, or **TAA** selections stay unchanged.
  The **Bloom** setting cycles between **Off**, **Low**, and **High**.
  It defaults to **High**, the tuned world appearance,
  applies immediately without restarting,
  and is remembered between sessions.
  **Low** keeps the same glow strength
  but reduces the resolution of the glow around bright objects,
  and **Off** turns the glow off entirely.
  The **Directional shadows** setting cycles between **Off**, **Low**, and **High**.
  It defaults to **High**, the current sunlight shadow configuration,
  applies immediately without restarting,
  and is remembered between sessions.
  **Low** shortens the distance at which sunlight casts shadows,
  keeping shadows near you at lower cost.
  **Off** turns sunlight shadow maps and contact shadows off entirely,
  while the sunlight itself stays just as bright.
  The **Screen-space ambient occlusion (SSAO)** setting under **Display** turns that shading on or off.
  On adds contact shading and depth around objects at higher GPU cost;
  Off saves that cost.
  It applies immediately without restarting
  and is remembered between sessions.
  On hardware without the storage-texture support SSAO requires,
  Settings shows **SSAO** as unavailable and keeps it off
  rather than reporting it as active.
  The **Auto-track new quests** setting under **Gameplay** checks each quest as it starts when on
  and leaves new quests unchecked when off;
  it applies only to quests that start afterwards,
  never alters currently tracked quests,
  leaves active Quest Log checkboxes usable either way,
  and is remembered between sessions.
  Up to three active quests can be tracked on the HUD at once,
  with a fourth replacing the oldest tracked quest.
  The **Tutorials** setting under **Gameplay** shows contextual control popups during lessons when on
  and hides them when off;
  it defaults to on,
  applies immediately,
  and is remembered between sessions.
  Turning it off clears active tutorial popups without changing quest progress,
  tracked quests, rewards, interaction prompts, or keybindings,
  and turning it back on shows only help relevant to the current exercise.

In menus where moving the mouse selects a row,
you can keep navigating with the keyboard while the pointer rests over a control.
Resizing the window or scrolling a different row under the pointer keeps your keyboard selection.
Move the pointer over a control or click it to select it with the mouse.

**Settings → Sound** has **Master volume**, **Music volume**, and **Effects volume** sliders,
each from **0%** to **100%**.
  All three start at **100%**.
  Master scales both of the others:
  music plays at Music × Master, and sound effects at Effects × Master,
  so Master at **0%** silences everything without changing the other two levels.
  Use Menu Left and Menu Right to step by 5%,
  or click or drag a slider.
  Changes apply immediately, including to sounds already playing,
  and are remembered between sessions.
  While no music plays, a note explains that the Music level is saved for future playback.

**Mouse sensitivity** under **Controls** sets how far the camera turns for the same mouse movement,
both horizontally and vertically,
from **10%** to **300%**.
  It starts at **100%**.
  Use Menu Left and Menu Right to step by 5%,
  or click or drag the slider.
  It does not change scroll zoom or the menu pointer,
  and is remembered between sessions.

Under **Controls → Keybinds**, each gameplay action, menu control, or menu shortcut has a primary and a secondary binding column.
  Use the mouse wheel or the menu navigation keys to reach rows farther down the list.
  When the whole list does not fit on screen,
  a scrollbar appears beside it:
  drag its thumb to scroll,
  or click the track above or below the thumb to move one page.
  The scrollbar hides itself on tall enough windows,
  where every row fits without scrolling.
  Select either binding button and press its new key.
  All gameplay actions also accept mouse buttons in either slot;
  menu controls and menu shortcuts remain keyboard-only.
  While capturing a secondary binding, press Delete to clear it back to "None".
  The primary binding cannot be cleared.
  Press Esc to cancel capturing.
  Choosing **Restore defaults** opens a prompt asking you to confirm,
  with **Cancel** selected first,
  so one extra press of Menu Action cannot lose your bindings.
  Choose **Restore defaults** in the prompt to reset every binding,
  or **Cancel** or Esc to leave them unchanged and return to the list.
  **Restore defaults** and **Back** stay visible below the list at any scroll position.
  Changes apply immediately for the current session.
  **Menu Action** and gameplay **Interact** can be rebound independently;
  **Interact** defaults to E,
  and **Menu Action** defaults to E with Enter as its secondary binding,
  so either key activates menus out of the box.
  A stored **Menu Action** entry keeps its recorded bindings.
  An existing menu binding to E takes priority over the new default.
  If an older config already uses U, H, or P,
  the corresponding new shortcut stays unbound until you bind it or restore defaults.

Choose **Start Game** on the title screen to begin a fresh run in Nivalis, or **Load Game** to choose a bed save.
  Click a button or select it with the Menu Up and Menu Down keys (W and S by default, with the arrow keys as secondary bindings) or Tab and activate it with Menu Action.

| Control | Action |
| --- | --- |
| W / S | Move forward / backward in play. Move selection up / down in Inventory, Powers, and sleep allocation, or scroll the Character tab. |
| A / D | Strafe left / right in play. Add / undo a draft attribute increase (Menu Right / Menu Left) on the sleep allocation screen, or move between its footer buttons. |
| Mouse | Orbit camera and turn to face its horizontal look direction |
| Scroll | Adjust camera distance |
| Caps Lock | Toggle between walking and running |
| Left Shift | Sprint (hold). With weapons or fists drawn, sprint engages only while moving straight forward (Forward alone, no strafe or backward). Holstered, sprint engages in any movement direction, including strafing and backpedalling. Grounded only; drains stamina. Aiming, blocking, casting, and drinking suppress sprint and the run toggle |
| Left click | Attack with the main-hand weapon, or punch with the main fist when fists are drawn |
| Right click | Attack with the off-hand weapon, or punch with the off fist when fists are drawn |
| X | Holster or draw all equipped weapons; with both hands empty, holster or draw your fists |
| R | Reload every empty ranged weapon you have drawn |
| Space | Jump (grounded only) |
| Left Ctrl | Dodge hop in the WASD direction, or backward with no movement input (grounded only) |
| E (Interact) | Interact with a nearby target during gameplay: pick up items, loot corpses, open chests and crafting stations, use the bed |
| E / Enter (Menu Action) | Activate the highlighted menu action; open the selected Inventory item's actions; add a draft rank on a focused sleep allocation attribute; select a dialogue topic or continue past a reply or notice; talk, use quest targets, and use dungeon entrances in play |
| Enter | Confirm the name on the character creation screen. Name entry ignores keybinds, so E stays typable whatever Menu Action is bound to |
| W / S | Move between dialogue topics, or scroll a long reply (Menu Up / Menu Down) |
| Mouse hover / Left click | Highlight a dialogue topic, or select it; click to continue past a reply, refusal, or notice |
| I | Open or switch to Inventory / close the player menu from Inventory |
| L | Open or switch to Quest / close the player menu from Quest |
| Left click (Quest Log checkbox) | Track or untrack an active quest on the HUD without changing the selected quest details |
| M | Open or switch to Map / close the player menu from Map |
| U | Open or switch to Equipment / close the player menu from Equipment |
| H | Open or switch to Character / close the player menu from Character |
| P | Open or switch to Powers / close the player menu from Powers |
| Q | Cast the active Power in play, or open the selected item's drop prompt in Inventory. Counted stacks let you choose a quantity. |
| F | Drink the equipped consumable in play. |
| Tab | Open the last player-menu tab / close the menu |
| Ctrl+Tab / Ctrl+Shift+Tab | Cycle forward / backward through the open player menu's tabs |
| Escape | Close the item actions popup, cancel the drop prompt, return from sleep allocation to the bed choices, close the current menu or panel, dismiss dialogue, or pause / resume |

The pause menu also has Resume, Load Game, Settings, Quit to Start, and Quit to desktop buttons.
  Load Game opens the saved game list; choosing a save replaces the current run.
  Quit to Start returns to the title screen, discarding progress since the last bed save.
  Losing window focus pauses the game.
  Emergency fall recovery returns you to the outpost and preserves current progress.

## Find Your Footing bindings and hints

Orren's optional drill behind the Barracks uses four gameplay bindings,
all rebindable under **Settings → Controls → Keybinds → Gameplay**:

| Drill step | Default binding | Behaviour |
| --- | --- | --- |
| Run to the beacon | Caps Lock (Toggle walk / run) | Toggles between walking and running while you move. |
| Sprint to the dummy | Left Shift (Sprint, hold) | Forward only with weapons or fists drawn; any direction holstered. |
| Dodge beside the dummy | Left Ctrl (Dodge) | Dodge hop in the WASD direction, or backward with no movement input. Grounded only. |
| Jump the fissure crossings | Space (Jump) | Grounded only. The wide crossing needs a grounded sprint before takeoff. |

Sprinting drains the stamina pool,
and a jump or dodge spends its tick-marked cost.
If sprinting empties the pool,
you are exhausted:
release Sprint, walk or stand while stamina recovers,
then hold Sprint again.
Walking back to a place where stamina has recovered always works,
and a missed crossing costs no health.
Turning the guards hostile fails an active drill immediately,
even after the last jump and before reporting to Orren.

With **Tutorials** on,
a brief popup for the current exercise appears
only inside that exercise's practice zone,
names your current bindings in use order,
times out on its own,
and stays hidden while dialogue, menus, or pause are open.
A control rebound in Settings
is named by the popup the next time it shows or resumes
after Settings closes.
If stamina cannot fund the current exercise,
a recovery tip (Hold Forward to walk until stamina recovers)
temporarily replaces the movement tip.
With **Tutorials** off,
no drill popups appear,
and the drill, its Quest Log directions, tracked titles,
interaction prompts, and rewards are unaffected:
the exercises credit and complete either way.
Turning tutorials back on shows only the tip for the step you are on.
The Quest Log and tracked HUD titles never name bindings;
untracking *Find Your Footing* changes nothing about crediting.

## Character and sleep allocation

The **Character** tab (H by default) is read-only:
it opens on the **Attributes** subtab,
where every attribute shows what it governs, its current effects, and its next rank
(Menu Up / Menu Down or the mouse wheel scrolls).
Press Menu Left or Menu Right, or click a subtab, to switch between **Attributes** and **Skills**.
**Skills** lists the skills you have learned.
Press Menu Action or click **Open Skill Tree** for the full-size tree,
then use the menu directions or click a perk node to inspect confirmed ranks,
next-rank effects, attribute requirements, and missing connections.
Menu Action, Escape, or **Close** returns to the list.
No input there spends points.

When you choose **Sleep** or **Sleep and Save** at an eligible bed with unspent points in either balance
(including points from a level earned by *Rest Before the Relay* that night),
the sleep allocation screen opens with focus on **Spend Later**.
Switch between the **Attributes** and **Skills** tabs with Ctrl+Tab or by clicking a tab;
Tab cycles focus between the tab bar, the active tab, and the footer buttons.
Use Menu Up / Menu Down or click a row to inspect before-and-after effects;
use Menu Right / Menu Left (D / A by default) or Menu Action on a focused row,
or click a row's **+** / **-** buttons,
to add or undo draft increases before confirmation.
On the **Skills** tab, click a perk node (or navigate with the menu directions
while the graph has focus) to select it,
then Menu Action or **Buy Rank** buys one proposed rank
and Backspace or **Undo Rank** undoes one rank proposed tonight;
proposed attributes count toward perk requirements that same night,
and edits that would invalidate a proposed perk are rejected by name.
Draft edits never alter your live character until you confirm.
Choose **Reset All** to discard all draft edits on both tabs,
**Cancel** or Escape to return to the bed choices without sleeping or saving,
**Confirm** to apply both tabs' drafts together and bank any remaining points,
or **Spend Later** to discard draft edits and continue sleeping with every point in both balances banked
(works the same with **Tutorials** on or off).
Ranks confirmed on a previous night are permanent and cannot be undone here.
Only **Sleep and Save** preserves confirmed allocations across **Load Game** and **Continue** after defeat;
ordinary **Sleep** changes the live run only and rolls back on reload or death.

## Developer console

Press **backtick** (`` ` ``) during play to pause and open the console.
Close any player menu or dialogue first.
Press **Escape** or **backtick** to resume.

Type `help` to see the commands or `help movement.set` for one command.
**Tab** cycles suggestions.
**Enter** accepts a highlighted suggestion or executes a completed command.
**Up/Down** recall commands from this session.

For example, type `give scr`, press **Tab**, then **Enter** to complete `give scrap`.
Press **Enter** again to add one scrap.

| Command | Effect |
| --- | --- |
| `god` | Toggle protection from defeat. You still take damage. Turning it off at zero health allows normal defeat when you resume. |
| `attribute` | List all base ranks. Use `attribute strength` to check one or `attribute strength 20` to set it without changing your points. |
| `items` | Browse item IDs and names. Try `items armor` to filter the list. |
| `give <item_id>` | Add one item. Unique items still have a limit of one. |
| `skill.list [filter]` | List perk IDs, names and ranks with your point balances and bypass settings. |
| `skill.status` | Show your point balances and bypass settings. |
| `skill.grant <amount>` | Add unspent skill points without changing your level or attribute points. |
| `skill.set <id> <rank>` | Set a perk's rank, or `0` to remove it. Press **Tab** to complete the ID. Missing points are granted. |
| `skill.max_all` | Master every perk, even at low level. |
| `skill.clear` | Remove every perk and refund its points. |
| `skill.ignore_attributes` | Toggle whether `skill.set` skips attribute requirements. |
| `skill.ignore_paths` | Toggle whether `skill.set` skips the connected-path rule. |
| `position` | Print your area and X, Y, Z coordinates. |
| `hud.position` | Toggle live coordinates during play. |
| `hud.movement` | Toggle live speed, gait, stamina, drain, recovery and trial settings during play. |
| `ssao` | Toggle gameplay screen-space ambient occlusion. Reports when the GPU lacks required storage textures. |
| `movement` | Show current movement settings. |
| `movement.preset <name>` | Select `shipped`, `speeds`, `flat` or `efficiency`. |
| `movement.set <field> <value>` | Set a value directly or use `+` or `-` to adjust by one step. |
| `movement.gait <gait>` | Start moving at a `walk` or `run`. |
| `movement.reset` | Restore shipped settings and start at a walk. |

Append `on` or `off` to `god`, `hud.position`, `hud.movement`, `ssao`
or either `skill.ignore_` command to set an explicit state.

Perk edits apply when you resume and are saved with your next **Sleep and Save**,
including granted points and perks bought with a bypass.
Both bypass switches turn off when you load or return to the title.

### Movement fields

- `walk`, `run` and `sprint` set speed in m/s.
  Each step changes speed by 0.5 m/s.
- `drain` sets base sprint cost in stamina per second.
  Each step changes the cost by one.
- `walk_refill` and `stand_refill` set seconds to refill the stamina bar.
  A `+` step raises recovery by shortening refill time by half a second.
  A `-` step lengthens it by half a second.

Try `movement.preset efficiency`, `movement.set run 5.5` and `hud.movement on`,
then resume and sprint.
**FREE** means sprinting costs no stamina at your current Endurance.
**EXHAUSTED** means you must recover and press sprint again.

Item and attribute changes follow normal save rules.
Movement trials and live readouts clear when starting a run, loading or returning to the title.
God mode switches off when you load a character.
