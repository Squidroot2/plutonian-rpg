# System interactions and schedules

[`src/lib.rs`](../../src/lib.rs) registers the game plugins.
Each plugin owns its systems and declares the dependencies its consumers need.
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
| [`FixedUpdate`](#fixed-step-movement-and-timers) | Gates, player motion, enemy and guard AI and movement, caravan arrival, homeward and fleeing NPC movement, combat timers. | Run movement, AI and gameplay timers on the fixed clock. |
| [`Update`](#interactions-combat-and-progression) | Boot and loading checks, interaction, combat, progression, saving and renewal, modal and in-game UI, animation and feedback, scene presentation. | Process frame-based actions and let their explicit consumers see the results in the same frame. |
| [`PostUpdate`](#postupdate-and-last) | Camera follow, combat feedback facing, worm mouth fade, Keybinds scrolling, developer menu readout. | Use the updated camera before transform propagation, the current death animation before asset events, and current UI bounds for scrolling. |
| [`Last`](#postupdate-and-last) | `menu_ui::close`, inventory prompt and warning dismissal, `dialogue::finish_close`, `powers::maintain`, `consumables::maintain`, `ranged::maintain`. | Keep closing input captured through the frame and let action maintenance see dialogue opened in `Update`. |

## System sets

This index lists the producers in each set and the consumers that order against it.
The linked files register the sets' members;
the sections below identify the files that register their incoming and outgoing edges.

| Set | Schedule and producers | Ordered consumers |
| --- | --- | --- |
| `TitleInput` | `PreUpdate`: `title::navigate` in [`src/ui/title/title.rs`](../../src/ui/title/title.rs). | `settings::navigate`; the save picker's `keyboard` feeds title navigation from before the set. |
| `CaravanArrivalSystems` | `FixedUpdate`: `lift_gate` → `caravan::stage_caravan` → `caravan::move_caravan` → `caravan::settle_villagers` → `caravan::place_auditor` in [`src/crossing/crossing.rs`](../../src/crossing/crossing.rs). | `plan_guard_actions` follows the set; `walk_home` follows its final member. |
| `InteractionSystems` | `Update`: `dialogue::handle_input` → `find_target` → `interact` in [`src/interaction/interaction.rs`](../../src/interaction/interaction.rs). | Player facing and blocking, individual Detect producers, experience, quest effects, save processing, cursor, dialogue UI, game HUD and prompts, ranged HUD, and settings hover styling. |
| `AttributeUpdates` | `Update`: `apply_spends` → `sync_capabilities` → `sync_focus` in [`src/attributes.rs`](../../src/attributes.rs). | `CombatSystems::Detect`, character UI, inventory UI. |
| `CombatSystems::Detect` | `Update`: `weapon::attack`, `guard::strike`, player `advance_shots`, and enemy `advance_spit` → `plan_shots` in [`src/weapon.rs`](../../src/weapon.rs), [`src/guard.rs`](../../src/guard.rs), [`src/ranged/ranged.rs`](../../src/ranged/ranged.rs), and [`src/enemy/ranged.rs`](../../src/enemy/ranged.rs). | `player::sync_defense`, `equipment::sync_worn`, and `CombatSystems::Resolve`; [`src/combat.rs`](../../src/combat.rs) chains the combat sets. |
| `CombatSystems::Resolve` | `Update`: `resolve_hits` → `delay_recovery_on_hit` → `mark_deaths` → `release_dead_colliders` → `update_hit_reactions` → `fade_looted_corpses` in [`src/combat.rs`](../../src/combat.rs). | Reactions, animations, audio and visual feedback, defeated-shot cleanup, corpse loot, quest credit, experience, save processing, and ranged HUD. |
| `ExperienceUpdates` | `Update`: `age_notice` → `award_experience` in [`src/experience/experience.rs`](../../src/experience/experience.rs). | Save processing, experience notice, and Character, Quest and Map tabs. |
| `SleepFadeSet` | `Update`: `advance_fade` in [`src/ui/sleep.rs`](../../src/ui/sleep.rs). | `BedSaveSet` and `SleepEffectsSet` read its requests. |
| `BedSaveSet` | `Update`: `save_at_bed` in [`src/save/systems.rs`](../../src/save/systems.rs). | `renew_encounters` and `renew_pickups`, HUD, status bars, prompts, and ranged HUD. |
| `SleepEffectsSet` | `Update`: `sleep_without_saving` in [`src/save/systems.rs`](../../src/save/systems.rs). | `renew_encounters` and `renew_pickups`. |

The game also orders against Bevy's `InputSystems` in `PreUpdate`
and `AnimationSystems`, `TransformSystems::Propagate`, `AssetEventSystems` and `UiSystems::Layout` in `PostUpdate`.
The registering files and direction of those edges are below.

## State transitions

[`GameState`](../../src/lib.rs) is set to `Boot` by the desktop entry point.
`NextState` requests take effect during Bevy's state transition processing,
not at the point of the request.
Most simulation is gated on `Playing`;
the player menu and dialogue are separate from `GameState`.
The world can continue with the player menu open,
while open dialogue suppresses the systems that explicitly check for it.

[`PlayerPlugin`](../../src/player/player.rs) registers `freeze` on entry to the states marked below
and `resume` on exit.
`freeze` clears movement input and pauses animation players;
`resume` resumes their playback.
Other states can stop gameplay through the `Playing` gate without calling `freeze`.
The bed-save column describes where `save_at_bed` is scheduled to accept a valid request;
the normal UI sends that request only from `Sleeping`.

| State | Entry and gated work | Exit and cleanup | Freeze / bed-save |
| --- | --- | --- | --- |
| `Boot` | Desktop launch. `ContentPlugin` requests the catalogs on entry; `prepare_catalogs` waits for them, validates them, and inserts them as resources ([`src/content/content.rs`](../../src/content/content.rs)). | Requests `Title` on success or `Failed` on error; no exit hook. | No / No |
| `Title` | Successful boot, pause's Quit to Title, or a rejected checkpoint during loading. `TitlePlugin` builds the screen on entry and enables title, name, profession, and save-picker UI ([`src/ui/title/title.rs`](../../src/ui/title/title.rs), [`src/ui/title/profession.rs`](../../src/ui/title/profession.rs), [`src/ui/title/picker.rs`](../../src/ui/title/picker.rs)). | Confirming a new character or loading a selected save requests `Loading`; title entities despawn on exit. | No / No |
| `Loading` | New game, save picked in `Title` or `Paused`, or Continue from `GameOver`. `LoadingPlugin` waits for assets, scenes and collision readiness ([`src/loading.rs`](../../src/loading.rs)). | Requests `Playing` when ready, `Failed` on load error, or `Title` for a rejected checkpoint. Grounding and successful restoration are described [below](#startup-and-world-construction). | No / No |
| `Playing` | Successful loading, finishing an Area transfer, closing or cancelling a modal, or finishing the sleep fade. Enables gameplay input, simulation, interactions, combat, progression and the player menu. | `cancel_attacks`, `cancel_blocking`, `clear_effects` and player-menu hiding run on exit ([`src/weapon.rs`](../../src/weapon.rs), [`src/blocking.rs`](../../src/blocking.rs), [`src/combat_feedback.rs`](../../src/combat_feedback.rs), [`src/ui/menu_ui.rs`](../../src/ui/menu_ui.rs)). | No / Yes, if a valid request exists and no transition is pending |
| `Transferring` | An accepted portal or interior fall request starts after the departure frame's gameplay consequences settle. An Area fades out while the player and session stay resident ([`src/world/transfer.rs`](../../src/world/transfer.rs)). | Returns to `Playing` after the destination commits or the source is restored. A failed source recovery offers retry or an explicit return to `Loading`. | Yes / No |
| `GameOver` | `SavePlugin` schedules `request_game_over` to detect a newly dead player; `DeathScreenPlugin` spawns and fades in the death UI ([`src/save/plugin.rs`](../../src/save/plugin.rs), [`src/ui/death_screen.rs`](../../src/ui/death_screen.rs)). | After the fade, Continue requests `Loading`; the death screen despawns on exit. | No / No |
| `Paused` | Pause input in `Playing`. `GameUiPlugin` resets selection and enables pause UI; settings and the save picker can open here ([`src/ui/ui.rs`](../../src/ui/ui.rs), [`src/ui/settings.rs`](../../src/ui/settings.rs), [`src/ui/title/picker.rs`](../../src/ui/title/picker.rs)). | Resume requests `Playing`, loading a save requests `Loading`, and Quit to Title requests `Title`. `close_pause_confirm` and `despawn_picker_screen` clean up on exit. | Yes / No |
| `Looting` | Corpse interaction. `LootUiPlugin` opens the modal for the active `LootTarget` ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs), [`src/ui/loot_ui.rs`](../../src/ui/loot_ui.rs)). | Closing or finding an invalid target returns to `Playing`; the modal despawns and `LootTarget` is cleared. | Yes / No |
| `Storage` | Chest or weapon-rack interaction. `StorageUiPlugin` opens, refreshes, navigates and scrolls the panel ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs), [`src/ui/storage_ui.rs`](../../src/ui/storage_ui.rs)). | Close or an invalid target returns to `Playing`; the modal despawns and `ActiveChest` and `ActiveRack` are cleared. | Yes / No |
| `Trading` | Dialogue selects Trade for an available merchant. `TradeUiPlugin` resets, opens and updates the trade panel ([`src/dialogue.rs`](../../src/dialogue.rs), [`src/ui/trade_ui.rs`](../../src/ui/trade_ui.rs)). | Close or an invalid merchant returns to `Playing`; the modal despawns and `ActiveMerchant` is cleared. | Yes / No |
| `Crafting` | Cooking-pot or crafting-station interaction. `CraftingUiPlugin` opens the station's known recipe list ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs), [`src/ui/crafting_ui.rs`](../../src/ui/crafting_ui.rs)). | Closing or losing reach returns to `Playing`; the modal despawns and `ActiveCraftingStation` is cleared. | Yes / No |
| `SleepMenu` | Bed interaction. `SleepPlugin` resets selection, opens the modal and handles sleep choices ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs), [`src/ui/sleep.rs`](../../src/ui/sleep.rs)). | Cancel requests `Playing`; either sleep action requests `Sleeping`. The modal despawns on exit. | Yes / No |
| `Sleeping` | Either sleep choice from `SleepMenu`. `SleepPlugin` starts the fade; the fade gates sleep effects and the optional checkpoint ([`src/ui/sleep.rs`](../../src/ui/sleep.rs), [`src/save/systems.rs`](../../src/save/systems.rs)). | Fade completion requests `Playing`; the fade overlay despawns. The `SleepMenu` → `Sleeping` transition resumes on exit from the former and freezes on entry to the latter. | Yes / Yes, for Sleep and Save |
| `Failed` | Catalog or world-loading failure. `refresh_prompt` displays the error; normal gameplay stays gated out ([`src/content/content.rs`](../../src/content/content.rs), [`src/loading.rs`](../../src/loading.rs), [`src/ui/ui.rs`](../../src/ui/ui.rs)). | No in-game exit transition or exit hook; the prompt calls for a restart. | No / No |

## Startup and world construction

`Startup` sets up the camera ([`src/camera.rs`](../../src/camera.rs)),
HUD, ranged HUD and settings ([`src/ui/ui.rs`](../../src/ui/ui.rs), [`src/ui/ranged_hud.rs`](../../src/ui/ranged_hud.rs), [`src/ui/settings.rs`](../../src/ui/settings.rs)),
`CombatAudioPlugin` and `CombatFeedbackPlugin` ([`src/combat_audio.rs`](../../src/combat_audio.rs), [`src/combat_feedback.rs`](../../src/combat_feedback.rs)),
the level-up burst meshes and shared material via `prepare_burst_assets` ([`src/level_up.rs`](../../src/level_up.rs)),
and the player-shot and enemy-spit resources ([`src/ranged/ranged.rs`](../../src/ranged/ranged.rs), [`src/enemy/ranged.rs`](../../src/enemy/ranged.rs)).

On entering `Loading`, `loading::load` runs after `save::reset_session`,
so world construction sees the newly selected session ([`src/loading.rs`](../../src/loading.rs), [`src/save/systems.rs`](../../src/save/systems.rs)).
`loading::check` triggers `SpawnWorld` once assets and catalogs are ready.
The session creates the player at the checkpoint bed's arrival pose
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
Startup waits for the startup Area instance and the player scene before requesting `Playing`.

The `Loading` → `Playing` transition runs `save::restore_actors` for resident checkpoint state
and `quest::sync_dead_npcs` → `quest::effects` for journal presentation
([`src/save/systems.rs`](../../src/save/systems.rs), [`src/quest.rs`](../../src/quest.rs)).
Only the quest pair is chained on that transition.
Checkpoint records for absent Areas are initialized during session reset
and applied when those Areas are first built.
During a transfer, fixed gameplay systems stay gated
while Avian registers destination colliders on its normal schedule.
`WorldPlugin` runs `configure_scene_lighting` in `Update` as sky meshes and local light fixtures arrive
([`src/world/world.rs`](../../src/world/world.rs)).
`GulletMothPlugin` anchors renewed moths in `Playing` `Update` before `enemy::ground_new_encounters`,
runs `plan_moth_actions` → `move_moths` after `player::movement` in `FixedUpdate` when dialogue is closed,
and settles defeated corpses onto walkable cavern floor after `CombatSystems::Resolve`.
`EnemyPlugin` grounds encounters added later with `ground_new_encounters` in `Playing` `Update` ([`src/enemy/enemy.rs`](../../src/enemy/enemy.rs)).

## Input before simulation

- `InputSystems` makes current input available to `ui::pause` and `ui::pause_menu_input`;
  the latter also follows `pause` ([`src/ui/ui.rs`](../../src/ui/ui.rs)).
  `player::input` and `camera::look` follow `pause` in `Playing` ([`src/player/player.rs`](../../src/player/player.rs), [`src/camera.rs`](../../src/camera.rs)).
  [`input_unlocked`](../../src/world/transfer.rs) gates pause, movement input, camera look, casting, drinking, and ranged input
  while `Transferring` is pending,
  because `PreUpdate` runs before Bevy applies the transition.
  `powers_ui::navigate` also follows `pause` so the tab switch and close shortcuts take effect before row navigation.
  Keyboard and pointer selection both request `SelectPower`;
  the observer updates the player before the menu and HUD refresh ([`src/ui/powers_ui.rs`](../../src/ui/powers_ui.rs), [`src/powers.rs`](../../src/powers.rs)).
- The save picker's `keyboard` runs after `InputSystems` and before `TitleInput` in `Title` or `Paused` ([`src/ui/title/picker.rs`](../../src/ui/title/picker.rs)).
  `TitlePlugin` puts `title::navigate` after `InputSystems` inside `TitleInput` ([`src/ui/title/title.rs`](../../src/ui/title/title.rs)).
  `SettingsPlugin` puts its `navigate` after `InputSystems`, `TitleInput` and `ui::pause` ([`src/ui/settings.rs`](../../src/ui/settings.rs)).
- `PowersPlugin` runs `cast` after `pause`;
  the `finish_cast` observer applies the completed cast's effect.
  Power projectiles enter the shared player-shot path below ([`src/powers.rs`](../../src/powers.rs)).
  `ConsumablesPlugin` runs its `drink` cycle after `pause` the same way;
  the `finish_drink` observer spends one bag item and applies the heal
  when a drink completes ([`src/consumables.rs`](../../src/consumables.rs)).
  The player `RangedPlugin` chains `aim` → `cycle` after `pause`.
   The cycle triggers `discharge_chamber` for a shot and `handling::finish` for a completed chamber transfer,
   so equipment and inventory writes happen before frame combat reads the actor state
   ([`src/ranged/ranged.rs`](../../src/ranged/ranged.rs), [`src/ranged/handling.rs`](../../src/ranged/handling.rs)).
   The inventory popup starts timed transfers through the `HandleChamber` observer.
  All three cycles require `Playing` and no open dialogue;
  there is no explicit order between `cast`, `drink`, and the ranged chain.

## Fixed-step movement and timers

- `dungeon::raise_gate` runs before `player::movement`,
  so the player moves against the updated relay gate ([`src/dungeon.rs`](../../src/dungeon.rs), [`src/player/player.rs`](../../src/player/player.rs)).
  `enemy::plan_actions` → `enemy::move_ground_enemies` follows player movement ([`src/enemy/enemy.rs`](../../src/enemy/enemy.rs)).
  `guard::plan_guard_actions` also follows player movement and `CaravanArrivalSystems`
  and runs before shared ground movement;
  `guard::sync_gait` follows shared ground movement ([`src/guard.rs`](../../src/guard.rs)).
- `CrossingPlugin` chains gate lift, staging, caravan movement, villager settlement and auditor placement in `CaravanArrivalSystems`,
  so the caravan parks before villagers start heading home ([`src/crossing/crossing.rs`](../../src/crossing/crossing.rs)).
  `walk_home` follows `caravan::place_auditor` and precedes `enemy::move_ground_enemies`.
  `animate_homeward` follows shared ground movement and precedes `nemi::move_fleeing_actors` ([`src/crossing/village.rs`](../../src/crossing/village.rs)),
  which also follows `player::movement` ([`src/nemi/nemi.rs`](../../src/nemi/nemi.rs)).
- `CombatPlugin` schedules `tick_protection`, the chain `recover_health` → `recover_uumma` → `tick_recovery_wait`, and `expire_corpses` on the fixed clock ([`src/combat.rs`](../../src/combat.rs)).
  All the fixed-step work above is gated on `Playing`.
  Open dialogue inhibits the enemy planning/movement chain, guard planning, homeward movement (while homeward gait sets idle), and combat timers.

## Interactions, combat and progression

```mermaid
flowchart TD
    Speaker["nemi::sync_speaker"] --> Interaction["InteractionSystems"]
    Interaction --> Stance["player::face_camera<br/>player_blocking"]
    Stance --> Detect
    Attributes["AttributeUpdates"] --> Detect

    subgraph Detect["CombatSystems::Detect"]
        Melee["weapon::attack<br/>guard::strike"]
        PlayerShots["advance_shots"]
        Spit["advance_spit"] --> PlanSpit["plan_shots"]
    end

    Interaction --> Melee
    Interaction --> PlayerShots
    Interaction --> Spit
    Interaction --> PlanSpit
    Detect -->|Hit| Resolve["CombatSystems::Resolve"]
    Detect --> Defense["player::sync_defense"] --> Resolve

    Resolve --> Feedback["Animation, audio, feedback,<br/>and defeated-shot cleanup"]
    Resolve --> QuestCredit["react_to_npc_deaths<br/>record_cavern_defeats<br/>worm_nest::record_broodmother_hit → sight_broodmother → record_broodmother_defeat"]
    Resolve --> Nemi["nemi::react_to_player_hit"]
    Resolve --> Experience["ExperienceUpdates"]
    Interaction --> Experience
    QuestCredit --> Experience
    Nemi --> Experience
    Experience --> SaveProcessing["SavePlugin's Playing chain"] --> BedSave["BedSaveSet"]
    Resolve --> Loot["Guard reactions<br/>roll_corpse_loot"] --> BedSave
```

Boxes with multiple systems group parallel branches unless an arrow orders them.

`NemiPlugin` synchronizes speaker availability before `InteractionSystems` ([`src/nemi/nemi.rs`](../../src/nemi/nemi.rs)).
`InteractionPlugin` chains dialogue input, target selection and interaction ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs)),
so the press that opens a conversation cannot also choose a topic.
Interaction dispatches requests for speakers, pickups, quest and dungeon targets,
chests, corpses, weapon racks, crafting stations, cooking pots, and beds.
`quest::effects` follows the interaction set
and reruns only when the `QuestJournal` revision changes,
and `camera::cursor` follows it to observe the resulting UI state
([`src/quest.rs`](../../src/quest.rs), [`src/camera.rs`](../../src/camera.rs)).
There is no general ordering from every journal writer to `effects` in `Update`;
some writes may be observed on the next frame.

`PlayerPlugin`'s `face_camera` and `BlockingPlugin`'s `player_blocking` both run after interaction and before Detect,
so detection sees current facing and shield stance.
`player::sync_defense` runs between Detect and Resolve when `Items` is available,
so resolution sees the resulting defense state ([`src/player/player.rs`](../../src/player/player.rs), [`src/blocking.rs`](../../src/blocking.rs)).
[Developer menu input](../../src/ui/developer.rs) applies edits before `AttributeUpdates`
so rank changes affect combat in the same frame.
`AttributesPlugin` puts `AttributeUpdates` before Detect so combat reads the synchronized capabilities
([`src/attributes.rs`](../../src/attributes.rs)).
The same pass applies pool bonuses when the day's meal changes.

Detect's melee producers, `WeaponPlugin`'s `attack` and `GuardPlugin`'s `strike`, run after interaction,
as do the player `advance_shots` and enemy `advance_spit` → `plan_shots` producers listed in the [set index](#system-sets).
The player and enemy projectile paths skip flight while dialogue is open.
Enemy spit advances existing shots before planning or releasing new ones.
Contacts and strikes feed `Hit` to the chained Resolve set,
which produces `ConfirmedHit` and `ActorDefeated` for downstream consumers ([`src/combat.rs`](../../src/combat.rs)).

After Resolve, animation, reactions and presentation can use confirmed outcomes from the same frame:

- `player::animate` ([`src/player/player.rs`](../../src/player/player.rs)),
  `pose_melee_enemies` → `enemy::animate` and the independently scheduled `light_hits` ([`src/enemy/enemy.rs`](../../src/enemy/enemy.rs)),
  and `practice_dummy::react` ([`src/practice_dummy.rs`](../../src/practice_dummy.rs)).
- `nemi::react_to_player_hit` updates flee behavior, dialogue and quest state ([`src/nemi/nemi.rs`](../../src/nemi/nemi.rs)).
  `guard::react_to_player_hit`, `resolve_armed_loot` and `enemy::roll_corpse_loot` run after Resolve and before `BedSaveSet`
  ([`src/guard.rs`](../../src/guard.rs), [`src/enemy/enemy.rs`](../../src/enemy/enemy.rs)).
- Player `clear_shots` and enemy `clear_defeated_shots` remove defeated shooters' projectiles;
  enemy `light_charge` also follows Resolve ([`src/ranged/ranged.rs`](../../src/ranged/ranged.rs), [`src/enemy/ranged.rs`](../../src/enemy/ranged.rs)).
- `combat_audio::play`, `age_effects` → `show_feedback`, and `play_death_animations` follow Resolve
  ([`src/combat_audio.rs`](../../src/combat_audio.rs), [`src/combat_feedback.rs`](../../src/combat_feedback.rs)).
  Player `footsteps` and `caravan::animate` are also frame-driven in `Playing`,
  with no explicit Resolve edge ([`src/player/player.rs`](../../src/player/player.rs), [`src/crossing/crossing.rs`](../../src/crossing/crossing.rs)).

`ExperiencePlugin` orders `ExperienceUpdates` after Resolve, interaction and Nemi's confirmed-hit reaction ([`src/experience/experience.rs`](../../src/experience/experience.rs)).
`quest::react_to_npc_deaths`, `cave::record_cavern_defeats`,
and `worm_nest::record_broodmother_hit` → `worm_nest::sight_broodmother` → `worm_nest::record_broodmother_defeat`
run between Resolve and `ExperienceUpdates`
so their journal credit is available for the reward pass
([`src/quest.rs`](../../src/quest.rs), [`src/cave.rs`](../../src/cave.rs), [`src/worm_nest.rs`](../../src/worm_nest.rs)).
`award_experience` also records location discoveries for the Map tab,
activates the Worm Nest quest once `worm_nest` is discovered,
and records the overlook discovery for The Second Light and the inn discovery for the debrief in Campaign runs,
while `loading::check` activates the Worm Nest quest and records any inn or overlook discoveries from the checkpoint,
without repaying discovery XP when loading a checkpoint where they were already discovered
([`src/experience/experience.rs`](../../src/experience/experience.rs), [`src/loading.rs`](../../src/loading.rs)).
After `ExperienceUpdates`,
[the overlook encounter](../../src/crossing/overlook.rs) checks sightlines,
plays spatial echoes and directs the auditor's ground movement.
Opening dialogue after interaction keeps the triggering frame's input out of the new conversation.
The fixed placement pass waits for dialogue to close before starting the auditor's walk to the courtyard,
and places the auditor at the inn station after any sleep past the meeting day.

The experience award triggers `LevelGained` only when the award advances the player,
driving the banner and burst in [`src/level_up.rs`](../../src/level_up.rs)
and the chime in [`src/combat_audio.rs`](../../src/combat_audio.rs).
See [Combat](combat.md), [Shields](shields.md), [Ranged weapons](ranged-weapons.md), [Powers](powers.md),
[Experience](experience.md) and [Locations](locations.md) for mechanics.

## Saving, sleep and renewal

In `Playing`, [`src/save/plugin.rs`](../../src/save/plugin.rs) chains
`clear_sleep_mask` → `record_disposable_deaths` → `age_notice` → `request_game_over`
after interaction, Resolve, `ExperienceUpdates`, Nemi's reaction and guard provocation.
`save_at_bed` follows those same producers as well as `request_game_over` and `SleepFadeSet`.
This lets capture see the relevant quest, combat and progression results,
and prevents a bed save while a state transition is pending.

```mermaid
flowchart TD
    Bed["Bed interaction in Playing"] --> Menu["SleepMenu"]
    Menu -->|Cancel| Playing["Return to Playing"]
    Menu -->|Sleep or Sleep and Save| Sleeping["Sleeping: begin_fade"]
    Sleeping --> Fade["SleepFadeSet: advance_fade"]
    Fade -->|Sleep: SleepWithoutSaving| Effects["SleepEffectsSet: apply sleep effects"]
    Fade -->|Sleep and Save: SaveAtBed| Save["BedSaveSet: commit snapshot and apply sleep effects"]
    Effects --> Renewal["renew_encounters, renew_pickups"]
    Save --> Renewal
    Fade -->|When the fade finishes| Playing
```

1. `interact` records the active bed and requests `SleepMenu` on bed use ([`src/interaction/interaction.rs`](../../src/interaction/interaction.rs)).
   `SleepPlugin` opens the modal on entry and chains `navigate` → `select_hovered_button` → `style_buttons` in `Update`.
   Cancel returns to `Playing`; **Sleep** and **Sleep and Save** both request `Sleeping` ([`src/ui/sleep.rs`](../../src/ui/sleep.rs)).
2. `begin_fade` runs on entry to `Sleeping`.
   While the screen is dark, `advance_fade` in `SleepFadeSet` sends the selected request ([`src/ui/sleep.rs`](../../src/ui/sleep.rs)).
3. Only checkpoint beds offer **Sleep and Save**
   (the starting tent and the crossing inn in shipped gameplay),
   which sends `SaveAtBed` for the active bed.
   `save_at_bed` in `BedSaveSet` accepts the request only when the bed's
   authored Area is the player's current Area,
   commits the snapshot assembled from resident capture plus absent Area records,
   and applies sleep effects after a successful write.
   **Sleep** sends `SleepWithoutSaving`;
   `sleep_without_saving` in `SleepEffectsSet` applies the effects without saving
   when the bed belongs to the player's current Area.
   Both paths clear the day's meal and recompute the player pools at the same time they advance the clock.
   `content::renew_encounters` and `inventory::renew_pickups` consume `RenewArea`
   after both sets in `Playing` or `Sleeping`
   ([`src/save/plugin.rs`](../../src/save/plugin.rs), [`src/content/placements.rs`](../../src/content/placements.rs),
   [`src/inventory/inventory.rs`](../../src/inventory/inventory.rs)).
4. `advance_fade` requests `Playing` when the fade finishes.
   Exiting `Sleeping` removes the overlay and resumes animation playback
   ([`src/ui/sleep.rs`](../../src/ui/sleep.rs), [`src/player/player.rs`](../../src/player/player.rs)).

Death recovery goes through `Loading` to reconstruct the world from the checkpoint
or start fresh when there is none.
See [Saves](saves.md) for the persistence contract
and [Respawning](respawning.md) and [Shops](shops.md) for sleep's effects.

## UI and equipment dependencies

- `PlayerMenuPlugin` chains `setup` → `visibility` → `scroll` before refreshing the Powers or Map tab in `Update`.
  Setup runs once `Items` is available;
  `map_ui::refresh.after(ExperienceUpdates)` runs only while the Map tab is open,
  so it reads current discoveries ([`src/ui/menu_ui.rs`](../../src/ui/menu_ui.rs)).
  `powers_ui::refresh` reads the current Power strength after `AttributeUpdates` when the Powers tab is open
  ([`src/ui/powers_ui.rs`](../../src/ui/powers_ui.rs)).
  With the Quest tab open, `QuestUiPlugin` chains `reset_on_open` → `cycle_subtab` → `sync` → `refresh_quest_counts` after `ExperienceUpdates`
  ([`src/ui/quest_ui.rs`](../../src/ui/quest_ui.rs)).
  `refresh_character` follows both `AttributeUpdates` and `ExperienceUpdates`
  ([`src/attributes.rs`](../../src/attributes.rs)).
- `InventoryUiPlugin` chains (`sync_inventory_rows`, `sync_slot_candidates`) → `navigate_items` → `edit_quantity` →
  `reconcile_selection` → (`refresh_controls`, `refresh_labels`) after `AttributeUpdates` when `Items` is available.
   The chain applies the picker spawn commands before `refresh_labels`,
   so new Equipment candidates get their labels in the same frame.
   The selection and refresh group runs when the inventory panel changes ([`src/ui/inventory_ui/inventory_ui.rs`](../../src/ui/inventory_ui/inventory_ui.rs)).
   The item popup's `keyboard` runs after `edit_quantity` and before `reconcile_selection`.
   After reconciliation, the popup chains `sync_view` → `refresh` → `preview::rotate`
   so it draws the current selection.
   `sync_view` updates the preview only when the displayed row changes,
   `refresh` updates the details and buttons when their inputs change,
   and `preview::rotate` runs while a preview `Turntable` exists
   ([`src/ui/inventory_ui/item_popup/item_popup.rs`](../../src/ui/inventory_ui/item_popup/item_popup.rs)).
  Inventory and equipment observers handle requests;
  `EquipmentPlugin`'s `sync_worn` runs after Detect when `GameAssets` exists,
  so attachments reflect draw and holster changes ([`src/inventory/inventory.rs`](../../src/inventory/inventory.rs), [`src/equipment.rs`](../../src/equipment.rs)).
- `GameUiPlugin` orders its `Update` group after `InteractionSystems`:
  `refresh_hud`, `refresh_status_bars` and `refresh_prompt` also follow `BedSaveSet`;
  `refresh_experience_notice` also follows `ExperienceUpdates`.
  The group includes `refresh_compass`, `refresh_pause`, `refresh_pause_confirm` and the chain
  `select_hovered_pause_button` → `style_pause_buttons` → `select_hovered_confirm_button` → `style_confirm_buttons`
  ([`src/ui/ui.rs`](../../src/ui/ui.rs)).
  `PowerHudPlugin` puts `power_hud::refresh`
  after `InteractionSystems`, `CombatSystems::Resolve` and `BedSaveSet`
  ([`src/ui/power_hud.rs`](../../src/ui/power_hud.rs)).
  `ConsumableHudPlugin` puts `consumable_hud::refresh`
  after `InteractionSystems`, `CombatSystems::Resolve` and `BedSaveSet`
  ([`src/ui/consumable_hud.rs`](../../src/ui/consumable_hud.rs)).
  A completed drink's consumption shows in the same frame
  because the drink spends in `PreUpdate` through its `finish_drink` observer,
  before this `Update` refresh runs;
  the `BedSaveSet` edge only orders the refresh with the other HUDs.
  `RangedHudPlugin` puts `ranged_hud::refresh` and `ranged_hud::refresh_crosshair_status`
  after `InteractionSystems`, `CombatSystems::Resolve` and `BedSaveSet`
  ([`src/ui/ranged_hud.rs`](../../src/ui/ranged_hud.rs)).
- `DialogueUiPlugin` chains `select_hovered` after interaction and before `dialogue_ui::render`,
  and `style_buttons` after `render`
  ([`src/ui/dialogue_ui.rs`](../../src/ui/dialogue_ui.rs)).
  `render` itself runs after interaction and Nemi's reaction
  so it can display the current conversation or its interruption.
  Hover writes the topic selection without marking `Dialogue` changed,
  so a selection-only change restyles the existing buttons in place
  instead of respawning the panel,
  which would drop a click pressed on the row just entered
  and reset the scroll pane;
  The panel spawns when a screen opens and despawns when it closes,
  syncing the speaker name, body text, and footer in place across pages.
  Only the scroll pane's children rebuild,
  when the page content changes or the topics signature
  (dialogue revision, available ids and charm eligibility, trade availability, charm rank) changes;
  a signature-identical refresh touches no entities,
  and the scroll offset resets only on fresh page content.
  Journal-driven refreshes gate on the `QuestJournal` revision
  (compared against a `Local` copy),
  not on Bevy change ticks,
  so idle frames that merely borrow the journal mutably do not touch the panel.
  The dialogue UI also schedules `scroll` in `Update` without an explicit render edge ([`src/ui/dialogue_ui.rs`](../../src/ui/dialogue_ui.rs)).
  Settings chains `select_hovered_target` → `style_selected_target` after interaction;
  its panel, labels, colors, FPS, volume, and VSync (`Window.present_mode`) updates have no explicit ordering edge in `Update`
  ([`src/ui/settings.rs`](../../src/ui/settings.rs)).
- `TradeUiPlugin` chains `reset_state` → `open` on entering `Trading`.
  While trading, it chains `reconcile_selection` → `navigate` → `ApplyDeferred` → `select_hovered` →
  `reconcile_selection` → `refresh_views` → `refresh_styles` → `scroll`.
  The deferred flush makes navigation's queued changes available before the remaining UI work;
  `TradingPlugin` applies buy and sell requests through `apply_buy` and `apply_sell` observers
  ([`src/ui/trade_ui.rs`](../../src/ui/trade_ui.rs), [`src/trading.rs`](../../src/trading.rs)).
  `StorageUiPlugin` chains `refresh` → `ApplyDeferred` → `reconcile_selection` → `navigate` →
  `select_hovered` → `reconcile_selection` → `scroll_selected_into_view` → `style_buttons` → `scroll`
  in `Storage`, resetting the selection as the panel opens.
  The deferred flush makes `refresh`'s queued row spawns queryable by `select_hovered` in the same frame,
  and pointer clicks and keyboard activation both send `StorageTransfer` requests
  that the `apply_storage_transfer` observer applies
  ([`src/ui/storage_ui.rs`](../../src/ui/storage_ui.rs)).
  `StoragePlugin` also runs `sync_rack_display` in `Update` without a modal-state gate
  ([`src/ui/storage_ui.rs`](../../src/ui/storage_ui.rs), [`src/storage.rs`](../../src/storage.rs)).
- `CraftingUiPlugin` processes keyboard actions before refreshing recipe counts and button styles.
  Both keyboard and pointer actions send a `CraftRequest`;
  the core observer rechecks station reach and recipe knowledge before updating the backpack
  ([`src/ui/crafting_ui.rs`](../../src/ui/crafting_ui.rs), [`src/crafting/crafting.rs`](../../src/crafting/crafting.rs)).
  A successful craft emits `Crafted`, which `QuestPlugin` observes to credit active crafting objectives
  ([`src/quest.rs`](../../src/quest.rs)).
- Title button styling and name-prompt refresh run in `Title`.
  `ProfessionPlugin` chains `process` → `render` → `select_hovered` →
  `style_profession` → `refresh_profession` in `Title`,
  and `SavePickerPlugin` chains `process` → `render` → `scroll` in `Title` or `Paused`,
  so input requests are processed before the corresponding views update
  ([`src/ui/title/title.rs`](../../src/ui/title/title.rs), [`src/ui/title/profession.rs`](../../src/ui/title/profession.rs), [`src/ui/title/picker.rs`](../../src/ui/title/picker.rs)).

## PostUpdate and Last

During play, [`developer::display`](../../src/ui/developer.rs) refreshes the open overlay
with the player position and character values after `Update`.

In `Playing`, `FollowCameraPlugin` puts `camera::follow` before `TransformSystems::Propagate`.
`CombatFeedbackPlugin` puts `combat_feedback::face_camera` after follow and before propagation,
so feedback uses the current view in the rendered frame
([`src/camera.rs`](../../src/camera.rs), [`src/combat_feedback.rs`](../../src/combat_feedback.rs)).
`WormPlugin` runs `fade_mouths` after `AnimationSystems` and before `AssetEventSystems` in `Playing`,
using the current death animation to update mouth materials ([`src/worm.rs`](../../src/worm.rs)).
`SettingsPlugin` runs `scroll_keybinds` after `UiSystems::Layout`
so it can bring the selected binding into view using the current pane and button bounds
([`src/ui/settings.rs`](../../src/ui/settings.rs)).

In `Last`, `menu_ui::close` and `dialogue::finish_close` finalize dismissal
after other systems have had a chance to respect the open UI
([`src/ui/menu_ui.rs`](../../src/ui/menu_ui.rs), [`src/interaction/interaction.rs`](../../src/interaction/interaction.rs)).
`dismiss_prompt`, `close_strength_warning` and `close_marksmanship_warning` explicitly follow `menu_ui::close`
([`src/ui/inventory_ui/inventory_ui.rs`](../../src/ui/inventory_ui/inventory_ui.rs)).
The item popup's `cleanup` follows `dismiss_prompt`
so the view and its preview scene are gone when the menu closes
([`src/ui/inventory_ui/item_popup/item_popup.rs`](../../src/ui/inventory_ui/item_popup/item_popup.rs)).
In `Playing`, `powers::maintain` cancels casting when dialogue is open,
`consumables::maintain` cancels drinking the same way,
and `ranged::maintain` clears aim and cancels the firing cycle when dialogue is open
([`src/powers.rs`](../../src/powers.rs), [`src/consumables.rs`](../../src/consumables.rs), [`src/ranged/ranged.rs`](../../src/ranged/ranged.rs)).
Those systems and dialogue dismissal have no explicit order relative to one another.

## Registration scope

`DialoguePlugin` registers assets and resources rather than schedule ordering ([`src/dialogue.rs`](../../src/dialogue.rs)).
Bevy's `DefaultPlugins`, Avian's `PhysicsPlugins`, the material plugins and frame diagnostics supply engine services;
only the game-owned ordering against those services is covered here.
The optional `SmokePlugin`, `SmokeInputPlugin`, `InventorySmokePlugin`, `SpearSmokePlugin` and `EquipmentSmokePlugin`
add synthetic inputs and assertions only to smoke runs ([`src/smoke/`](../../src/smoke/)).
Their `ScriptText` set and input injection order are test instrumentation ([`src/smoke/input.rs`](../../src/smoke/input.rs)).
The screenshot and art-preview tools add their own ordering in their tool apps
([`src/shots/shots.rs`](../../src/shots/shots.rs), [`src/art_preview/art_preview.rs`](../../src/art_preview/art_preview.rs));
they add no edge to the normal game.

## Maintaining this document

Update this document in the same change that adds or removes an ordering edge, system set or state transition.
Check each affected producer and consumer at its registration site;
express only the dependencies needed for same-frame results and preserve transition timing during refactors.
