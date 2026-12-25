# System interactions and schedules

[`src/lib.rs`](../../src/lib.rs) registers the game plugins.
Each plugin owns its systems and declares the cross-feature dependencies its consumers need.
Read arrows below as execution dependencies;
unrelated systems may run concurrently or in either order.
A shared resource conflict prevents simultaneous access but does not establish order.
Observers run when their events are triggered,
including when queued commands are applied,
and do not form an independent frame stage.

## Frame schedules

| Schedule | Game work | Why it runs here |
| --- | --- | --- |
| [`Startup`](#startup-and-world-construction) | Camera, UI, combat audio and feedback, level-up burst assets, and projectile setup. | Create persistent resources before state-specific work begins. |
| [`PreUpdate`](#input-before-simulation) | Title and save-picker input, pause and settings navigation, player movement input, camera look, casting, drinking, ranged aim and firing cycle. | Read Bevy's current input before fixed simulation and frame combat. |
| [`FixedUpdate`](#fixed-step-movement-and-timers) | Gates, player motion, enemy and guard AI and movement, caravan arrival, homeward and fleeing NPC movement, combat and status timers. | Run movement, AI and gameplay timers on the fixed clock. |
| [`Update`](#interactions-combat-and-progression) | Boot and loading checks, interaction, combat, progression, saving and renewal, modal and in-game UI, animation and feedback, scene presentation. | Process frame-based actions and let their explicit consumers see the results in the same frame. |
| [`PostUpdate`](#postupdate-and-last) | Camera follow, combat feedback facing, worm mouth fade, Keybinds scrolling, developer HUD readouts. | Use the updated camera before transform propagation, the current death animation before asset events, and current UI bounds for scrolling. |
| [`Last`](#postupdate-and-last) | Menu and dialogue dismissal, inventory prompt and warning dismissal, and action maintenance (casting, drinking, ranged aim). | Keep closing input captured through the frame and let action maintenance see dialogue opened in `Update`. |

## System sets

This index lists the cross-feature `SystemSet` boundaries,
their owning modules,
and the consumers that order against them.
Each owning file defines its internal system chain.

| Set | Schedule and owning module | Ordered consumers |
| --- | --- | --- |
| `PauseInputSystems` | `PreUpdate`: pause and player-menu shortcuts. The set is owned by [`src/pause.rs`](../../src/pause.rs) and [`src/ui/ui.rs`](../../src/ui/ui.rs) registers `pause` in it. | Player movement input, camera look, casting, drinking, ranged input, Powers menu navigation, Settings and pause-menu navigation follow the set; developer console toggling and scripted input precede it. |
| `TitleInput` | `PreUpdate`: title navigation in [`src/ui/title/title.rs`](../../src/ui/title/title.rs). | Settings navigation; save-picker keyboard input feeds title navigation from before the set. |
| `CaravanArrivalSystems` | `FixedUpdate`: gate lift, caravan staging and movement, villager settlement, auditor placement, and auditor door sync in [`src/crossing/crossing.rs`](../../src/crossing/crossing.rs). | Guard action planning follows the set; villager homeward walk follows auditor placement. |
| `InteractionSystems` | `Update`: dialogue input, target selection, and interaction dispatch in [`src/interaction/interaction.rs`](../../src/interaction/interaction.rs). | Player facing and blocking, `CombatSystems::Detect` producers, experience, quest effects, save processing, cursor, and HUD/dialogue UI. |
<| `AttributeUpdates` | `Update`: capability sync, player tuning sync, focus sync, and passive skill modifier derivation in [`src/attributes.rs`](../../src/attributes.rs) and [`src/skills.rs`](../../src/skills.rs). | `CombatSystems::Detect`, character UI, inventory UI, and powers UI. |
| `CombatSystems::Detect` | `Update`: melee attacks, guard strikes, player shots, and enemy spit in [`src/weapon.rs`](../../src/weapon.rs), [`src/guard.rs`](../../src/guard.rs), [`src/ranged/ranged.rs`](../../src/ranged/ranged.rs), and [`src/enemy/ranged.rs`](../../src/enemy/ranged.rs). | Player defense sync, worn equipment sync, and `CombatSystems::Resolve`; [`src/combat/combat.rs`](../../src/combat/combat.rs) chains the combat sets. |
| `CombatSystems::Resolve` | `Update`: hit resolution, recovery delay, death marking, collider release, hit reactions, and corpse fade in [`src/combat/combat.rs`](../../src/combat/combat.rs). | Status clearing and application, reactions, animations, audio and visual feedback, defeated-shot cleanup, corpse loot, quest credit, experience, save processing, and HUDs. |
| `CombatSystems::Engagement` | `Update` after damage resolution and guard alarms. [Combat engagement](../../src/combat/engagement.rs) derives `CombatState` from living threats. | [Music](../../src/music.rs) reads the same-frame result and owns its own delay after disengagement; bed interaction ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs)) and both sleep commit systems (`save_at_bed`, `sleep_without_saving` in [`src/save/systems.rs`](../../src/save/systems.rs)/[`src/save/plugin.rs`](../../src/save/plugin.rs)) order after the set so a same-frame alarm or final death decides whether a bed request opens the menu or is refused with a notice. |
| `StatusSystems::Advance` | `FixedUpdate`: gameplay-time status duration and cooldown countdowns in [`src/statuses/statuses.rs`](../../src/statuses/statuses.rs). | Runs before shared ground movement and fleeing-actor movement so expired deadlines release before new movement decisions; advances actor status deadlines on the fixed clock while `Playing` and dialogue is closed. |
| `StatusSystems::Apply` | `Update`: confirmed-hit routing, defeated-actor status clearing, and confirmed status event application in [`src/statuses/statuses.rs`](../../src/statuses/statuses.rs). | Ordered after `CombatSystems::Resolve` so consequences settle before grants apply and defeated actors clear without revoking grants already given to others; the Power and status HUD refreshes and the Powers menu refresh follow the set so same-frame grants and clearings show immediately. |
| `ExperienceUpdates` | `Update`: experience notice aging and XP awards in [`src/experience/experience.rs`](../../src/experience/experience.rs). | Save processing, experience notice, overlook encounter, compass pins, and Character, Quest and Map tabs. |
| `SleepFadeSet` | `Update`: sleep fade progression. The set is owned by [`src/save/types.rs`](../../src/save/types.rs) and [`src/ui/sleep.rs`](../../src/ui/sleep.rs) registers the fade in it. | `BedSaveSet` and `SleepEffectsSet` read its requests. |
| `BedSaveSet` | `Update`: checkpoint save and sleep effects in [`src/save/systems.rs`](../../src/save/systems.rs). | Encounter and pickup renewal, HUD, status bars, prompts, and ranged/power/consumable/tracked-quest/status HUDs. |
| `SleepEffectsSet` | `Update`: non-saving sleep effects in [`src/save/systems.rs`](../../src/save/systems.rs). | Encounter and pickup renewal. |

The game also orders against Bevy's `InputSystems` in `PreUpdate`
and `AnimationSystems`, `TransformSystems::Propagate`, `AssetEventSystems` and `UiSystems::Layout` in `PostUpdate`.
The registering files and direction of those edges are below.

## State transitions

[`GameState`](../../src/lib.rs) is set to `Boot` by the desktop entry point.
`NextState` requests take effect during Bevy's state transition processing,
not at the point of the request.
Most simulation is gated on `Playing`;
the player menu and dialogue are separate from `GameState`.
[`PlayerMenu`](../../src/player_menu.rs) records which menu tab is open
and [`PlayerMenuPlugin`](../../src/ui/menu_ui.rs) shows it.
The world can continue with the player menu open,
while open dialogue suppresses systems that pause or clamp behavior during conversation.

[`PlayerPlugin`](../../src/player/player.rs) registers `freeze` on entry to the states marked below
and `resume` on exit.
`freeze` clears movement input and pauses animation players;
`resume` resumes their playback.
Other states can stop gameplay through the `Playing` gate without calling `freeze`.
The bed-save column describes where bed saving is scheduled to accept a valid request;
the normal UI sends that request only from `Sleeping`.

| State | Entry and gated work | Exit and cleanup | Freeze / bed-save |
| --- | --- | --- | --- |
| `Boot` | Desktop launch. `ContentPlugin` requests, validates, and inserts the catalogs as resources ([`src/content/content.rs`](../../src/content/content.rs)). | Requests `Title` on success or `Failed` on error; no exit hook. | No / No |
| `Title` | Successful boot, pause's Quit to Title, or a rejected checkpoint during loading. `TitlePlugin` builds the screen on entry and enables title, name, profession, save-picker UI, and ambient backdrop animation ([`src/ui/title/title.rs`](../../src/ui/title/title.rs), [`src/ui/title/backdrop.rs`](../../src/ui/title/backdrop.rs), [`src/ui/title/profession.rs`](../../src/ui/title/profession.rs), [`src/ui/title/picker.rs`](../../src/ui/title/picker.rs)). | Confirming a new character or loading a selected save requests `Loading`; title entities despawn on exit. | No / No |
| `Loading` | New game, save picked in `Title` or `Paused`, or Continue from `GameOver`. `LoadingPlugin` waits for assets, scenes, collision and navigation readiness ([`src/loading.rs`](../../src/loading.rs)). | Requests `Playing` when ready, `Failed` on load error, or `Title` for a rejected checkpoint. Grounding and successful restoration are described [below](#startup-and-world-construction). | No / No |
| `Playing` | Successful loading, finishing an Area transfer, closing or cancelling a modal, or finishing the sleep fade. Enables gameplay input, simulation, interactions, combat, progression and the player menu. | Cancels active attacks, blocking, petting, and combat effects, and hides the player menu on exit ([`src/weapon.rs`](../../src/weapon.rs), [`src/blocking.rs`](../../src/blocking.rs), [`src/player/petting.rs`](../../src/player/petting.rs), [`src/combat_feedback.rs`](../../src/combat_feedback.rs), [`src/ui/menu_ui.rs`](../../src/ui/menu_ui.rs)). | No / Yes, if a valid request exists and no transition is pending |
| `Transferring` | An accepted portal or interior fall request starts after the departure frame's gameplay consequences settle. An Area fades out while the player and session stay resident ([`src/world/transfer.rs`](../../src/world/transfer.rs)). | Returns to `Playing` after the destination commits or the source is restored. A failed source recovery offers retry or an explicit return to `Loading`. | Yes / No |
| `GameOver` | `SavePlugin` schedules `request_game_over`, which detects a newly dead player; `DeathScreenPlugin` spawns and fades in the death UI ([`src/player/player.rs`](../../src/player/player.rs), [`src/save/plugin.rs`](../../src/save/plugin.rs), [`src/ui/death_screen.rs`](../../src/ui/death_screen.rs)). | After the fade, Continue requests `Loading`; the death screen despawns on exit. | No / No |
| `Console` | Backtick during unobstructed play. Commands run while gameplay is paused. | Escape or backtick requests `Playing` and restores enabled readouts. | Yes / No |
| `Paused` | Pause input in `Playing`. `GameUiPlugin` resets selection and enables pause UI; settings and the save picker can open here ([`src/ui/ui.rs`](../../src/ui/ui.rs), [`src/ui/settings/settings.rs`](../../src/ui/settings/settings.rs), [`src/ui/title/picker.rs`](../../src/ui/title/picker.rs)). | Resume requests `Playing`, loading a save requests `Loading`, and Quit to Title requests `Title`. Cleans up confirmation and picker screens on exit. | Yes / No |
| `Looting` | Corpse interaction. `LootUiPlugin` opens the modal for the active `LootTarget` ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs), [`src/ui/loot_ui.rs`](../../src/ui/loot_ui.rs)). | Closing or finding an invalid target returns to `Playing`; the modal despawns and `LootTarget` is cleared. | Yes / No |
| `Storage` | Chest or weapon-rack interaction. `StorageUiPlugin` opens, refreshes, navigates and scrolls the panel ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs), [`src/ui/storage_ui.rs`](../../src/ui/storage_ui.rs)). | Close or an invalid target returns to `Playing`; the modal despawns and `ActiveChest` and `ActiveRack` are cleared. | Yes / No |
| `Trading` | Dialogue selects Trade for an available merchant. `TradeUiPlugin` resets, opens and updates the trade panel ([`src/dialogue/dialogue.rs`](../../src/dialogue/dialogue.rs), [`src/ui/trade_ui.rs`](../../src/ui/trade_ui.rs)). | Close or an invalid merchant returns to `Playing`; the modal despawns and `ActiveMerchant` is cleared. | Yes / No |
| `Crafting` | Cooking-pot or crafting-station interaction. `CraftingUiPlugin` opens the station's known recipe list ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs), [`src/ui/crafting_ui.rs`](../../src/ui/crafting_ui.rs)). | Closing or losing reach returns to `Playing`; the modal despawns and `ActiveCraftingStation` is cleared. | Yes / No |
| `SleepMenu` | Bed interaction. `SleepPlugin` resets selection, opens the modal and handles sleep choices ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs), [`src/ui/sleep.rs`](../../src/ui/sleep.rs)). Choosing a sleep action first validates the bed and projects the rest; a positive balance in either projected budget opens the allocation step inside `SleepMenu` instead of requesting `Sleeping`. | Cancel requests `Playing`; cancelling the allocation returns to the bed choices; Confirm and Spend Later request `Sleeping`. The modal despawns on exit. | Yes / No |
| `Sleeping` | Either sleep choice from `SleepMenu`, directly or through the allocation step. `SleepPlugin` starts the fade; the fade sends the confirmed allocation (when any) with the sleep or save request, and the commit systems revalidate it against a fresh projection before anything applies ([`src/ui/sleep.rs`](../../src/ui/sleep.rs), [`src/save/systems.rs`](../../src/save/systems.rs)). | Fade completion requests `Playing`; the fade overlay despawns. The `SleepMenu` → `Sleeping` transition resumes on exit from the former and freezes on entry to the latter. | Yes / Yes, for Sleep and Save |
| `Failed` | Catalog or world-loading failure. Displays the error prompt; normal gameplay stays gated out ([`src/content/content.rs`](../../src/content/content.rs), [`src/loading.rs`](../../src/loading.rs), [`src/ui/ui.rs`](../../src/ui/ui.rs)). | No in-game exit transition or exit hook; the prompt calls for a restart. | No / No |

## Startup and world construction

`Startup` initializes the camera ([`src/camera/camera.rs`](../../src/camera/camera.rs)),
HUD, ranged HUD and settings ([`src/ui/ui.rs`](../../src/ui/ui.rs), [`src/ui/ranged_hud.rs`](../../src/ui/ranged_hud.rs), [`src/ui/settings/settings.rs`](../../src/ui/settings/settings.rs)),
combat audio and feedback ([`src/combat_audio.rs`](../../src/combat_audio.rs), [`src/combat_feedback.rs`](../../src/combat_feedback.rs)),
level-up burst assets ([`src/level_up.rs`](../../src/level_up.rs)),
and player-shot and enemy-spit resources ([`src/ranged/ranged.rs`](../../src/ranged/ranged.rs), [`src/enemy/ranged.rs`](../../src/enemy/ranged.rs)).

On entering `Loading`, session reset runs before loading checks
so world construction sees the newly selected session ([`src/loading.rs`](../../src/loading.rs), [`src/save/systems.rs`](../../src/save/systems.rs)).
Session reset triggers `SessionReset` synchronously,
so UI plugins reset the per-session state they own
before it returns, with no frame showing the previous session's UI state.
Once assets and catalogs are ready, `SpawnWorld` creates the player at the checkpoint bed's arrival pose
and builds that bed's Area (the Surface for a fresh run).
Each Area dispatches `SpawnAreaContent` to the feature observers that populate it.
The smoke arena uses the same Surface builder with its alternative layout.
Shared handles stay in `GameAssets` while Area instances come and go
([`src/world/world.rs`](../../src/world/world.rs), [`src/world/instances.rs`](../../src/world/instances.rs)).

Scene callbacks bind animation and equipment sockets.
Each instance waits for its own scenes and physics registration,
then runs `GroundArea` to place its actors and fixtures against local collision.
Initial grounding also places the player.
A live rebuild restores its records after grounding
and waits for any scenes those records add.
An instance also waits for its [navigation meshes](navigation.md):
`NavigationPlugin` requests them in `Update` once the terrain colliders are registered
([`src/navigation/mesh.rs`](../../src/navigation/mesh.rs)),
Recast generates them on the async compute pool,
and Landmass builds their query data in `PostUpdate`.
Cached meshes make this step immediate on a later visit.
Startup waits for the startup Area instance and the player scene before requesting `Playing`,
and a failed mesh takes the loading-failure path to `Failed`.
A failed mesh during a transfer rebuilds the source Area like any other failed build.

The `Loading` → `Playing` transition restores resident checkpoint actor state,
syncs dead NPCs and credited inn defeats into the journal,
and updates journal presentation
([`src/save/systems.rs`](../../src/save/systems.rs), [`src/quest.rs`](../../src/quest.rs), [`src/crossing/caravan.rs`](../../src/crossing/caravan.rs)).
Checkpoint records for absent Areas are initialized during session reset
and applied when those Areas are first built.
During a transfer, fixed gameplay systems stay gated
while Avian registers destination colliders on its normal schedule.
`WorldPlugin` configures scene lighting in `Update` as sky meshes and local light fixtures arrive
([`src/world/world.rs`](../../src/world/world.rs)).
It binds [ambient motion](../../src/world/ambient.rs) to scene nodes as they arrive in every state,
and advances the ambient clock before the systems that read it only in `Playing`,
so modals, pauses and transfers hold the motion still.
`GulletMothPlugin` anchors renewed moths in `Playing` `Update` before ground-enemy encounter grounding,
runs moth planning and movement after player movement in `FixedUpdate` when dialogue is closed,
and starts corpse falls after `CombatSystems::Resolve`.
`SawjawPlugin` anchors ceiling roosts in `GroundArea` and renewed bats in `Playing` `Update` before ground-enemy encounter grounding,
runs Sawjaw planning and movement after player movement in `FixedUpdate` when dialogue is closed,
and after `CombatSystems::Resolve` wakes roosting bats on `ConfirmedHit`, updates poses before `enemy::animate`,
and starts corpse falls before `EnemyPlugin`'s shared `advance_corpse_drop` ([`src/sawjaw.rs`](../../src/sawjaw.rs)).
`ChargerPlugin` plans Charger pursuit and rushes in `FixedUpdate` after `snapshot_crowd` and before shared ground movement,
and updates Charger poses in `Update` after `CombatSystems::Resolve` and before `enemy::animate` ([`src/charger_roach.rs`](../../src/charger_roach.rs)).
`SpitterPlugin` plans Spitter repositioning and locked-aim volleys in `FixedUpdate` after `snapshot_crowd` and before shared ground movement when dialogue is closed,
and updates Spitter poses in `Update` after `CombatSystems::Resolve` and before `enemy::animate` ([`src/spitter_roach.rs`](../../src/spitter_roach.rs)).
`EnemyPlugin` grounds encounters added later in `Playing` `Update`
and advances shared `CorpseDrop` falls after `CombatSystems::Resolve` ([`src/enemy/enemy.rs`](../../src/enemy/enemy.rs)).

## Input before simulation

- The [console](../../src/ui/console/plugin.rs) handles its toggle after `InputSystems` and before pause input.
  It clears gameplay button state while typing and on both transition frames.
- `InputSystems` makes current input available to pause handling and pause-menu input ([`src/ui/ui.rs`](../../src/ui/ui.rs)).
  Player movement input and camera look follow pause handling in `Playing` ([`src/player/player.rs`](../../src/player/player.rs), [`src/camera/camera.rs`](../../src/camera/camera.rs)).
  Transfer input gating ([`src/world/transfer.rs`](../../src/world/transfer.rs)) suppresses pause, movement input, camera look, casting, drinking, and ranged input
  while `Transferring` is pending,
  because `PreUpdate` runs before Bevy applies the transition.
  Powers UI navigation also follows pause handling so tab-switch and close shortcuts take effect before row navigation;
  keyboard and pointer selection both request `SelectPower` so the observer updates the player before the menu and HUD refresh ([`src/ui/powers_ui.rs`](../../src/ui/powers_ui.rs), [`src/powers.rs`](../../src/powers.rs)).
- Save-picker keyboard input runs after `InputSystems` and before `TitleInput` in `Title` or `Paused` ([`src/ui/title/picker.rs`](../../src/ui/title/picker.rs)).
  `TitlePlugin` runs title navigation inside `TitleInput` after `InputSystems` ([`src/ui/title/title.rs`](../../src/ui/title/title.rs)).
  `SettingsPlugin` runs settings navigation after `InputSystems`, `TitleInput` and pause handling ([`src/ui/settings/settings.rs`](../../src/ui/settings/settings.rs)).
- `PowersPlugin`, `ConsumablesPlugin`, and the player `RangedPlugin` each run their active input/action cycles after pause handling
  ([`src/powers.rs`](../../src/powers.rs), [`src/consumables.rs`](../../src/consumables.rs), [`src/ranged/ranged.rs`](../../src/ranged/ranged.rs), [`src/ranged/handling.rs`](../../src/ranged/handling.rs)).
  Completed casts, drinks, shots, and chamber transfers apply their effects via observers in `PreUpdate`,
  so equipment and inventory writes happen before frame combat reads actor state.
  All three cycles require `Playing` and no open dialogue;
  there is no explicit order among them.

## Fixed-step movement and timers

- Dungeon relay gate updates run before player movement
  so the player moves against the updated gate ([`src/dungeon.rs`](../../src/dungeon.rs), [`src/player/player.rs`](../../src/player/player.rs)).
  After player movement, [`snapshot_crowd`](../../src/enemy/pursuit.rs) records living enemy positions and collider dimensions
  before ground, guard, moth, Sawjaw and Charger planners run.
  Each enemy mover follows its planner.
  Ground melee, Charger, Spitter and guard planners all run before `follow_return_paths`,
  which turns a walk home into the next path corner before shared ground movement
  ([`src/enemy/returning.rs`](../../src/enemy/returning.rs)).
  Guard action planning follows player movement and `CaravanArrivalSystems` and runs before `follow_return_paths`;
  guard gait sync follows shared ground movement ([`src/guard.rs`](../../src/guard.rs)).
- `CrossingPlugin` chains gate lift, staging, caravan movement, villager settlement, auditor placement and auditor door sync in `CaravanArrivalSystems`
  so the caravan parks before villagers start heading home ([`src/crossing/crossing.rs`](../../src/crossing/crossing.rs)).
  Villager homeward movement follows auditor placement and precedes ground-enemy movement;
  homeward animation follows shared ground movement and precedes fleeing-actor movement ([`src/crossing/village.rs`](../../src/crossing/village.rs)),
  which also follows player movement ([`src/nemi/nemi.rs`](../../src/nemi/nemi.rs)).
- `CombatPlugin` schedules protection, health/uumma recovery, recovery-wait timers, and corpse expiration on the fixed clock ([`src/combat/combat.rs`](../../src/combat/combat.rs)).
- `StatusesPlugin` advances active status durations and source cooldowns in `StatusSystems::Advance` on the fixed clock,
  before shared ground movement and fleeing-actor movement evaluate movement factors ([`src/statuses/statuses.rs`](../../src/statuses/statuses.rs)).
- Orren's *Find Your Footing* crediting runs in `FixedUpdate` after player movement ([`src/footing_drill.rs`](../../src/footing_drill.rs)):
  each tick it reads the gait, grounded state, dodge state, and position movement just published,
  and records the journal action when the tick completes the current exercise.
  A landing therefore credits before the same frame's `Update` journal reactions and bed-save capture see the journal,
  while the attempt state itself is transient and is dropped on a miss, a transfer, a load, death, or guard hostility —
  the shared `OutpostSecurity` alarm is sampled directly alongside the journal mirror,
  so an attempt drops on the alarm itself.
  All fixed-step work above is gated on `Playing`.
  Open dialogue pauses enemy planning/movement, guard planning, homeward movement (idling homeward gait), and combat timers.

## Interactions, combat and progression

```mermaid
flowchart TD
    Speaker["Speaker sync (Nemi)"] --> Interaction["InteractionSystems"]
    Interaction --> Stance["Player facing & blocking"]
    Stance --> Detect
    Attributes["AttributeUpdates"] --> Detect

    subgraph Detect["CombatSystems::Detect"]
        Melee["Melee & guard strikes"]
        PlayerShots["Player shots"]
        Spit["Enemy spit"]
    end

    Interaction --> Melee
    Interaction --> PlayerShots
    Interaction --> Spit
    Detect -->|Hit| Resolve["CombatSystems::Resolve"]
    Detect --> Defense["Defense sync"] --> Resolve

    Resolve --> Feedback["Animation, audio, feedback,<br/>and defeated-shot cleanup"]
    Resolve --> QuestCredit["Quest & cavern defeat credit"]
    Resolve --> Nemi["Nemi hit reaction"]
    Resolve --> Experience["ExperienceUpdates"]
    Interaction --> Experience
    QuestCredit --> Experience
    Nemi --> Experience
    Experience --> SaveProcessing["SavePlugin Playing chain"] --> BedSave["BedSaveSet"]
    Resolve --> Loot["Guard reactions & corpse loot"] --> BedSave
```

Boxes with multiple systems group parallel branches unless an arrow orders them.

`NemiPlugin` synchronizes speaker availability before `InteractionSystems` ([`src/nemi/nemi.rs`](../../src/nemi/nemi.rs)).
`InteractionPlugin` sequences dialogue input, target selection and interaction inside `InteractionSystems` ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs)),
so the press that opens a conversation cannot also choose a topic.
Interaction dispatches requests for speakers, pickups, quest and dungeon targets,
chests, corpses, weapon racks, crafting stations, cooking pots, beds, and parked caravan Vellik petting.
Quest effects follow `InteractionSystems` and rerun only when the `QuestJournal` revision changes,
and cursor visibility follows quest effects to observe the resulting UI state
([`src/quest.rs`](../../src/quest.rs), [`src/camera/camera.rs`](../../src/camera/camera.rs)).
There is no general ordering from every journal writer to quest effects in `Update`;
some writes may be observed on the next frame.

Player petting advancement, facing, and shield blocking run after `InteractionSystems` and before `CombatSystems::Detect`,
so detection sees current facing and shield stance while `advance_petting` locks or cancels the `Petting` timeline on the same frame.
`caravan::animate` runs after `advance_petting` so the selected Vellik’s crown lean reads the same elapsed time as the player’s `PetVellik` animation.
Clearing `Petting` also runs on `OnExit(GameState::Playing)` so leaving play restores the prior weapon stance cleanly.
Defense sync runs between `CombatSystems::Detect` and `CombatSystems::Resolve` when `Items` is available,
so resolution sees the resulting defense state ([`src/player/player.rs`](../../src/player/player.rs), [`src/blocking.rs`](../../src/blocking.rs)).
[Console commands](../../src/ui/console/commands.rs) apply edits in `Console`.
Derived attributes synchronize when play resumes.
`AttributesPlugin` puts `AttributeUpdates` before `CombatSystems::Detect` so combat reads synchronized capabilities
([`src/attributes.rs`](../../src/attributes.rs)),
including pool bonuses when the day's meal changes.
`SkillsPlugin` also refreshes player-owned `SkillModifiers` on `OnEnter(GameState::Playing)`
and inside `AttributeUpdates` whenever confirmed `SkillRanks` change
([`src/skills.rs`](../../src/skills.rs)),
so restored or newly confirmed ranks are compiled before the first input or combat check.

`CombatSystems::Detect` producers (melee attacks, guard strikes, player shots, and enemy spit) run after `InteractionSystems`;
projectile paths skip flight while dialogue is open, and enemy spit advances existing shots before planning new ones.
Contacts and strikes feed `Hit` to `CombatSystems::Resolve`,
which produces `ConfirmedHit` and `ActorDefeated` for downstream consumers ([`src/combat/combat.rs`](../../src/combat/combat.rs)).

After `CombatSystems::Resolve`, animation, reactions and presentation use confirmed outcomes from the same frame:

- `StatusesPlugin` routes confirmed hits to movement slows, clears defeated actors' status state, and processes confirmed status events in `StatusSystems::Apply` ([`src/statuses/statuses.rs`](../../src/statuses/statuses.rs)).
- Player, enemy, and practice-dummy animation and hit reactions ([`src/player/player.rs`](../../src/player/player.rs), [`src/enemy/enemy.rs`](../../src/enemy/enemy.rs), [`src/practice_dummy.rs`](../../src/practice_dummy.rs)).
- Nemi's hit reaction, guard provocation, the *Find Your Footing* drill's hostility failure, armed loot, and corpse loot before `BedSaveSet` ([`src/nemi/nemi.rs`](../../src/nemi/nemi.rs), [`src/guard.rs`](../../src/guard.rs), [`src/quest.rs`](../../src/quest.rs), [`src/enemy/enemy.rs`](../../src/enemy/enemy.rs)).
- Defeated-shooter projectile cleanup and enemy charge lighting ([`src/ranged/ranged.rs`](../../src/ranged/ranged.rs), [`src/enemy/ranged.rs`](../../src/enemy/ranged.rs)).
- Combat audio, visual feedback, and death animations ([`src/combat_audio.rs`](../../src/combat_audio.rs), [`src/combat_feedback.rs`](../../src/combat_feedback.rs)).

`ExperiencePlugin` orders `ExperienceUpdates` after `CombatSystems::Resolve`, `InteractionSystems`, and Nemi's confirmed-hit reaction ([`src/experience/experience.rs`](../../src/experience/experience.rs)).
Quest death reactions, cavern defeat recording, inn infestation defeat recording, and worm-nest broodmother tracking run between `CombatSystems::Resolve` and `ExperienceUpdates`
so their journal credit is available for the reward pass
([`src/quest.rs`](../../src/quest.rs), [`src/cave.rs`](../../src/cave.rs), [`src/crossing/caravan.rs`](../../src/crossing/caravan.rs), [`src/worm_nest.rs`](../../src/worm_nest.rs)).
`ExperienceUpdates` also records location discoveries for the Map tab, compass pins, and campaign/quest discoveries,
while loading checks restore checkpoint discoveries without repaying discovery XP
([`src/experience/experience.rs`](../../src/experience/experience.rs), [`src/loading.rs`](../../src/loading.rs)).
After `ExperienceUpdates`,
[the overlook encounter](../../src/crossing/overlook.rs) checks sightlines,
replays the player’s movement in the second light and directs the auditor's ground movement.
Opening dialogue after interaction keeps the triggering frame's input out of the new conversation.

`ExperienceUpdates` triggers `LevelGained` only when the award advances the player,
driving the level-up banner, burst, and chime
([`src/level_up.rs`](../../src/level_up.rs), [`src/combat_audio.rs`](../../src/combat_audio.rs)).
A rest-earned level instead celebrates at most once from the sleep commit in `Sleeping`,
which drains the queued rest XP so the award is never counted twice.
See [Combat](combat.md), [Shields](shields.md), [Ranged weapons](ranged-weapons.md), [Powers](powers.md),
[Experience](experience.md) and [Locations](locations.md) for mechanics.

## Saving, sleep and renewal

In `Playing`, [`src/save/plugin.rs`](../../src/save/plugin.rs) chains
sleep-mask clearing, disposable-death recording, notice aging, and game-over detection
after `InteractionSystems`, `CombatSystems::Resolve`, `ExperienceUpdates`, Nemi's reaction, and guard provocation.
`BedSaveSet` follows those same producers as well as game-over detection and `SleepFadeSet`.
This lets capture see the relevant quest, combat and progression results,
and prevents a bed save while a state transition is pending.
The drill's hostility reaction in [`src/quest.rs`](../../src/quest.rs)
runs after `react_to_npc_deaths` and `guard::react_to_player_hit` and before `BedSaveSet`,
so a hostile checkpoint never captures an active *Find Your Footing* the alarm has already ended.

The diagram below traces the current sleep requests.
Choosing a sleep action validates the bed and projects the rest
on copies of the journal and progression ([`src/save/systems.rs`](../../src/save/systems.rs));
either projected balance positive opens the allocation step once,
while both balances at zero proceed directly.
Cancelling that draft returns to the bed choices.
Confirm and Spend Later carry the allocation outcome into the selected sleep action,
which the fade attaches to the sleep or save request.
Only a successful rest commits progression and clears active statuses.

```mermaid
flowchart TD
    Bed["Bed interaction in Playing"] --> Engaged{"Player engaged<br/>in combat?"}
    Engaged -->|Yes| Blocked["Combat notice<br/>Stay in Playing"]
    Engaged -->|No| Menu["SleepMenu"]
    Menu -->|Cancel| Playing["Return to Playing"]
    Menu -->|Sleep or Sleep and Save| Project["Validate & project the rest"]
    Project -->|Either projected balance has points| Allocation["Sleep allocation step"]
    Allocation -->|Cancel| Menu
    Allocation -->|Confirm or Spend Later| Sleeping["Sleeping: begin fade"]
    Project -->|Both projected balances are zero| Sleeping
    Sleeping --> Fade["SleepFadeSet"]
    Fade -->|Sleep| Effects["SleepEffectsSet: apply sleep effects"]
    Fade -->|Sleep and Save| Save["BedSaveSet: commit snapshot and apply sleep effects"]
    Effects --> Renewal["Encounter & pickup renewal"]
    Save --> Renewal
    Fade -->|When the fade finishes| Playing
```

1. Bed interaction queues a request until after `CombatSystems::Engagement`.
   Combat blocks both sleep actions and shows a brief notice without pausing play.
   Otherwise the request records the active bed and opens `SleepMenu` ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs)).
   `SleepPlugin` opens the modal on entry; Cancel returns to `Playing`.
   Choosing **Sleep** or **Sleep and Save** validates the selected bed for that action
   and projects the rest's quest completion, XP, levels, and both point balances
   without changing live state ([`src/ui/sleep.rs`](../../src/ui/sleep.rs), [`src/save/systems.rs`](../../src/save/systems.rs)).
   A positive balance in either projected budget opens the allocation step for the chosen action
   inside `SleepMenu`; confirming or spending later continues into `Sleeping`,
   while cancelling returns to the bed choices with nothing changed.
   Both balances at zero request `Sleeping` directly, as before.
2. Entering `Sleeping` starts the fade; while dark, `SleepFadeSet` sends the selected sleep or save request
   together with the allocation resolved for that action, when one was offered
   ([`src/ui/sleep.rs`](../../src/ui/sleep.rs)).
3. Only checkpoint beds offer **Sleep and Save**.
   Both commit systems first reproject the rest from the still-live journal and progression
   and revalidate any confirmed allocation against that fresh projection;
   a refused bed or a mismatched allocation applies nothing.
   `BedSaveSet` accepts the request only when the bed's authored Area is the player's current Area,
   commits the snapshot assembled from resident capture plus absent Area records
   — capturing the confirmed ranks, banked remainder, projected XP and level, and journal —
   and applies sleep effects and the same live commit only after a successful write.
   `SleepEffectsSet` applies sleep effects without saving when the bed belongs to the current Area.
   Both paths commit the projected rest exactly once (the queued completion XP is drained,
   never re-awarded, and a rest-earned level celebrates at most once),
   clear the day's meal, and recompute morning pools from the confirmed ranks as they advance the clock.
   Encounter and pickup renewal consume `RenewArea` after both sets in `Playing` or `Sleeping`
   ([`src/save/plugin.rs`](../../src/save/plugin.rs), [`src/content/placements.rs`](../../src/content/placements.rs),
   [`src/inventory/inventory.rs`](../../src/inventory/inventory.rs)).
4. When the fade finishes, `SleepFadeSet` requests `Playing`;
   exiting `Sleeping` removes the overlay and resumes animation playback
   ([`src/ui/sleep.rs`](../../src/ui/sleep.rs), [`src/player/player.rs`](../../src/player/player.rs)).

Death recovery goes through `Loading` to reconstruct the world from the checkpoint
or start fresh when there is none.
See [Saves](saves.md) for the persistence contract
and [Respawning](respawning.md) and [Shops](shops.md) for sleep's effects.

## UI and equipment dependencies

- `PlayerMenuPlugin` orders menu layout and scrolling before refreshing open tabs in `Update` ([`src/ui/menu_ui.rs`](../../src/ui/menu_ui.rs)):
  Map and Quest tabs follow `ExperienceUpdates`,
  and Powers tab follows `AttributeUpdates` ([`src/ui/powers_ui.rs`](../../src/ui/powers_ui.rs)).
- `CharacterUiPlugin` refreshes the Character tab after both `AttributeUpdates` and `ExperienceUpdates`
  ([`src/ui/character_ui.rs`](../../src/ui/character_ui.rs)).
  Character tab navigation runs in `Update` after `OrbitUiPlugin`'s keyboard navigation,
  so the press that opens or closes the skill tree never also moves the graph.
  Subtab and tree visibility, the learned skill list,
  and the read-only skill tree, which takes input only while open,
  sync after that navigation.
  `pause` closes an open skill tree on Escape before it would close the menu.
- `InventoryUiPlugin` and the item popup follow `AttributeUpdates` when `Items` is available,
  flushing spawn commands before refreshing labels and previews ([`src/ui/inventory_ui/inventory_ui.rs`](../../src/ui/inventory_ui/inventory_ui.rs), [`src/ui/inventory_ui/item_popup/item_popup.rs`](../../src/ui/inventory_ui/item_popup/item_popup.rs)).
  Inventory and equipment observers handle requests;
  `EquipmentPlugin` syncs worn attachments after `CombatSystems::Detect` when `GameAssets` exists ([`src/inventory/inventory.rs`](../../src/inventory/inventory.rs), [`src/equipment.rs`](../../src/equipment.rs)).
  `AppearancePlugin` reconciles head growths and body markings between the two, so a helmet's growth is hidden before the helmet appears ([`src/appearance.rs`](../../src/appearance.rs)).
- `GameUiPlugin`, `PowerHudPlugin`, `StatusHudPlugin`, `ConsumableHudPlugin`, `QuestHudPlugin`, and `RangedHudPlugin` order their HUD refreshes after `InteractionSystems`, `CombatSystems::Resolve`, and `BedSaveSet`
  (with experience notice also following `ExperienceUpdates`;
  the compass pins follow `ExperienceUpdates` too, so a new discovery pins in the same frame;
  the Power and status HUD refreshes also follow `StatusSystems::Apply`,
  since both read `ActorStatuses` for their quoted price and displayed rows),
  so HUDs reflect same-frame combat, interaction, status-application, and sleep/save outcomes
  ([`src/ui/ui.rs`](../../src/ui/ui.rs), [`src/ui/power_hud.rs`](../../src/ui/power_hud.rs), [`src/ui/status_hud.rs`](../../src/ui/status_hud.rs), [`src/ui/consumable_hud.rs`](../../src/ui/consumable_hud.rs), [`src/ui/quest_hud.rs`](../../src/ui/quest_hud.rs), [`src/ui/ranged_hud.rs`](../../src/ui/ranged_hud.rs)).
  The tracked quest HUD follows the same ordering,
  shows tracked quests newest first as quest/objective title pairs,
  and recomputes those pairs from the `QuestJournal` every frame
  instead of gating on the journal revision,
  so a replacement journal (such as a restored checkpoint,
  which starts at the initial revision) refreshes the display
  even when its revision matches the previous journal
  ([`src/ui/quest_hud.rs`](../../src/ui/quest_hud.rs)).
- `TutorialPlugin` advances the contextual-tip lifecycle in `Update`
  in `TutorialSystems` after `InteractionSystems`, `CombatSystems::Resolve`,
  `ExperienceUpdates`, and `BedSaveSet`
  ([`src/ui/tutorial.rs`](../../src/ui/tutorial.rs)).
  `SleepPlugin` syncs the *Rest Before the Relay* tip request before `TutorialSystems`
  and after those same producers ([`src/ui/sleep.rs`](../../src/ui/sleep.rs)),
  so same-frame beacon restorations, sleep completions, and failed saves update eligibility immediately.
  `FootingDrillPlugin` syncs the current *Find Your Footing* exercise tip
  in the same position ([`src/footing_drill.rs`](../../src/footing_drill.rs)):
  requests, withdrawals, and recovery advice derive from the journal objective,
  the campaign `Surface` area, and the stamina pool
  (with the practice or takeoff zone used only to re-arm a timed-out tip on entry),
  nothing is requested while dialogue is open,
  guard hostility clears every drill tip immediately that frame,
  and drill completion retires them with the visible tip finishing its minimum hold.
  `SettingsPlugin` applies `TutorialsEnabled` changes to `TutorialTips`
  before `TutorialSystems` in `Update`
  ([`src/ui/settings/settings.rs`](../../src/ui/settings/settings.rs)),
  so turning tutorials off clears active and waiting tips on the same frame
  before arbitration and popup refresh run.
  Movement runs earlier in `FixedUpdate`,
  so movement-derived requests and journal credit from the same
  frame are already settled when tips arbitrate;
  a request submitted after the tick shows on the next frame.
  A tip bound to a journal objective retires immediately when waiting or obscured
  once that objective is no longer current,
  while a currently visible tip finishes `TIP_MIN_VISIBLE_SECONDS` before retiring
  (and `choose_visible` preserves an in-progress hold across obscured pauses).
  `Loading`, death, and the tutorials preference
  clear every request rather than hiding it.
  Display timers run only while a tip is visible in `Playing`
  with no menu, dialogue, settings, or level-up banner open,
  so obscured tips keep their remaining reading time;
  `tutorial_popup::refresh` chains immediately after this tick
  to render the visible tip with current bindings
  ([`src/ui/tutorial_popup.rs`](../../src/ui/tutorial_popup.rs)).
- `DialogueUiPlugin` orders hover selection and rendering after `InteractionSystems` and Nemi's reaction
  so it displays the current conversation or interruption without respawning the panel on hover-only changes,
  and gates journal-driven refreshes on the `QuestJournal` revision
  ([`src/ui/dialogue_ui.rs`](../../src/ui/dialogue_ui.rs)).
  Settings hover styling also follows `InteractionSystems` ([`src/ui/settings/settings.rs`](../../src/ui/settings/settings.rs)).
- Modal UIs (`TradeUiPlugin`, `StorageUiPlugin`, `CraftingUiPlugin`, `ProfessionPlugin`, `SavePickerPlugin`)
  process input and flush deferred spawns before refreshing views and styles in their respective states,
  and apply gameplay mutations via observers
  ([`src/ui/trade_ui.rs`](../../src/ui/trade_ui.rs), [`src/trading.rs`](../../src/trading.rs), [`src/ui/storage_ui.rs`](../../src/ui/storage_ui.rs), [`src/storage.rs`](../../src/storage.rs), [`src/ui/crafting_ui.rs`](../../src/ui/crafting_ui.rs), [`src/crafting/crafting.rs`](../../src/crafting/crafting.rs), [`src/ui/title/profession.rs`](../../src/ui/title/profession.rs), [`src/ui/title/picker.rs`](../../src/ui/title/picker.rs)).

## PostUpdate and Last

During play, the [developer HUD](../../src/ui/console/hud.rs) refreshes enabled readouts after `Update`.

`FollowCameraPlugin` syncs gameplay bloom in `Startup` and `PostUpdate`,
in the same chain as SSAO and anti-aliasing and before `TransformSystems::Propagate`.
`Boot`, `Title`, `Loading`, and `Failed` remove `Bloom` from `FollowCamera`,
so the first rendered frame skips the bloom pass;
every other state resolves the selected gameplay quality through `resolve_bloom`
scaled by the active location's bloom multiplier
([`src/camera/camera.rs`](../../src/camera/camera.rs)).

In `Playing`:

- [Location and Surface lighting](../../src/world/lighting.rs) updates `FollowCamera`'s environment map,
  ambient fill, distance fog, color grading, and bloom multiplier after follow and before `apply_bloom`,
  using the active Area, Surface region, shelter raycast from [`src/world/sky.rs`](../../src/world/sky.rs),
  and Crossing Inn fixture proximity.
  The Crossing Inn approach keeps the trail lighting preset while still selecting `InnThreshold` for wind exposure;
  once sheltered at the inn, interior lighting and sky light mix by signed horizontal distance to the placed doorway fixture
  (falling back to the `inn` location) from the porch canopy edge into the common room,
  with brief smoothing applied on top of that position-based target.
  Other walkable boundaries use the timed exponential blend,
  updates freeze during transfer fade-out and construction,
  and destination lighting snaps once readiness starts revealing.
- `FollowCameraPlugin` updates camera follow before `TransformSystems::Propagate`,
  and `CombatFeedbackPlugin` faces feedback toward the camera after follow and before propagation
  ([`src/camera/camera.rs`](../../src/camera/camera.rs), [`src/combat_feedback.rs`](../../src/combat_feedback.rs)).
  Conversation framing runs immediately before follow ([`src/camera/conversation.rs`](../../src/camera/conversation.rs)).
- `DialogueUiPlugin` brings a keyboard-selected topic into view and then syncs the panel's scrollbar after `UiSystems::PostLayout`,
  using current pane and button bounds ([`src/ui/dialogue_ui.rs`](../../src/ui/dialogue_ui.rs)).
- `WormPlugin` fades worm mouths after `AnimationSystems` and before `AssetEventSystems`,
  using the current death animation to update mouth materials ([`src/worm.rs`](../../src/worm.rs)).
- `SettingsPlugin` syncs the Keybinds scrollbar and scrolls the pane after `UiSystems::Layout`
  so it can show or hide the scrollbar, clamp the stored scroll position to the current range,
  and bring the selected binding into view using current pane and button bounds ([`src/ui/settings/settings.rs`](../../src/ui/settings/settings.rs), [`src/ui/menu_ui.rs`](../../src/ui/menu_ui.rs)).

In `SleepMenu`:

- Choosing a sleep with points to spend starts a fade to black in `SleepMenuStage::Blackout`, which follows allocation input,
  and the allocation screen opens when it completes;
  bed choices take no input meanwhile ([`src/ui/sleep.rs`](../../src/ui/sleep.rs)).
- `SleepMenuStage::SyncUi` runs before `OrbitUiSystems`
  so the sleep allocation screen flushes spawns/despawns and pushes draft and input flags
  before Orbit handles graph input or rebuilds its canvas
  ([`src/ui/sleep_allocation.rs`](../../src/ui/sleep_allocation.rs), [`src/ui/orbit_ui/orbit_ui.rs`](../../src/ui/orbit_ui/orbit_ui.rs)).
  Selection mirroring, text refresh, and control styling run immediately after `OrbitUiSystems`
  so the Skills action strip and Buy/Undo states stay in sync on the same frame.
- `SleepPlugin` scrolls the sleep allocation attribute list, preview, and compact Skills Orbit panes after `UiSystems::Layout`
  so focused attribute rows and the stacked Orbit view stay reachable on compact layouts ([`src/ui/sleep_allocation.rs`](../../src/ui/sleep_allocation.rs)).

In `Last`:

- Menu and dialogue dismissal finalize after other systems have had a chance to respect the open UI
  ([`src/ui/menu_ui.rs`](../../src/ui/menu_ui.rs), [`src/interaction/interaction.rs`](../../src/interaction/interaction.rs)).
  Inventory prompt/warning dismissal and item-popup cleanup follow menu dismissal
  so the view and preview scene are gone when the menu closes
  ([`src/ui/inventory_ui/inventory_ui.rs`](../../src/ui/inventory_ui/inventory_ui.rs), [`src/ui/inventory_ui/item_popup/item_popup.rs`](../../src/ui/inventory_ui/item_popup/item_popup.rs)).
- `SleepPlugin` clears the sleep allocation screen's opening, closing, and SkillGraph-focus input latches in `Last`
  so the input that opens, cancels, or focuses a step cannot activate an adjacent step on the same frame
  ([`src/ui/sleep_allocation.rs`](../../src/ui/sleep_allocation.rs)).
- In `Playing`, casting, drinking, and ranged-aim maintenance cancel active actions when dialogue is open
  ([`src/powers.rs`](../../src/powers.rs), [`src/consumables.rs`](../../src/consumables.rs), [`src/ranged/ranged.rs`](../../src/ranged/ranged.rs)).

## Registration scope

`DialoguePlugin` registers assets and resources rather than schedule ordering ([`src/dialogue/dialogue.rs`](../../src/dialogue/dialogue.rs)).
Bevy's `DefaultPlugins`, Avian's `PhysicsPlugins`, the material plugins and frame diagnostics supply engine services;
only the game-owned ordering against those services is covered here.
The optional smoke plugins add synthetic inputs and assertions only to smoke runs ([`src/smoke/`](../../src/smoke/)).
The screenshot and art-preview tools add their own ordering in their tool apps
([`src/shots/shots.rs`](../../src/shots/shots.rs), [`crates/plutonian-art-preview/src/art_preview/art_preview.rs`](../../crates/plutonian-art-preview/src/art_preview/art_preview.rs));
they add no edge to the normal game.

## Maintaining this document

Update this document only when frame-schedule placement, `GameState` transitions,
or cross-feature `SystemSet` contracts change —
following the [design-doc heuristic](../contributing/design_docs.md):
*would changing this be considered a design change?*
Leave intra-module system names, local `.before`/`.after` chains, and `run_if` predicates in code.
