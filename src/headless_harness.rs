//! Shared headless Bevy app harness for tests and scripted golden-save captures.

use crate::world::{WorldLayout, WorldSite};
use std::time::Duration;

#[cfg(test)]
use crate::quest::{
    CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, FactId, QuestAction, QuestJournal,
    QuestStatus, test_facts, test_relay_journal,
};
use crate::{
    content::{ContentId, PlacedPickup},
    experience::LevelGained,
    interaction::{
        CorpseLoot, InteractionTarget, LootSelection, LootTarget, Nearby, TakeCorpseLoot,
        pointer_click,
    },
    inventory::Pickup,
    player::{NewPlayerName, PLAYER_GROUND_OFFSET, Player, PlayerWorldExt},
    save::{CheckpointBed, EncounterId, RespawnClock, STARTING_TENT_BED, SaveAtBed, SaveNotice},
    ui::sleep_allocation::{AllocationControl, SleepAllocation},
    world::{AreaId, transfer::Transfer},
};
use bevy::prelude::*;

pub use crate::test_app::{app, step_until};

/// The player name a headless session spawns with unless the caller set
/// `NewPlayerName` first. Only `load_session` fills this in; the real
/// title-screen flow keeps its empty default until a name is entered.
pub(crate) const DEFAULT_PLAYER_NAME: &str = "Smoke";

pub(crate) fn game() -> App {
    boot_game(app())
}

/// [`game`] reading its catalogs beneath `data`.
#[cfg(test)]
pub(crate) fn game_with_data(data: &std::path::Path) -> App {
    boot_game(crate::test_app::app_with_data(
        data.to_str().expect("temp data roots are UTF-8"),
    ))
}

fn boot_game(mut app: App) -> App {
    app.init_asset::<Font>()
        .init_asset::<StandardMaterial>()
        .register_asset_reflect::<StandardMaterial>()
        .register_type::<MeshMaterial3d<StandardMaterial>>()
        .init_asset::<bevy::shader::Shader>()
        .init_asset::<AudioSource>()
        .init_asset_loader::<bevy::audio::AudioLoader>()
        .add_plugins(bevy::state::app::StatesPlugin)
        .insert_state(crate::GameState::Boot);
    app.world_mut()
        .resource_mut::<bevy::gltf::extensions::GltfExtensionHandlers>()
        .0
        .write_blocking()
        .push(Box::new(HeadlessPbrGltfMaterials));
    // Audio playback needs an AudioOutput, which a headless app does not create.
    crate::add_game_plugins(
        &mut app,
        crate::save::SavePlugin {
            smoke: true,
            directory: None,
        },
        crate::ui::settings::SettingsPlugin::load(true, None, false, None),
        crate::CombatAudio::Disabled,
    );
    app.finish();
    app.cleanup();
    #[cfg(all(test, feature = "schedule-shuffle"))]
    if let Some(cfg) = schedule_debug::active_config() {
        schedule_debug::configure_game_schedules(&mut app, cfg);
    }
    app
}

#[derive(Default, Clone)]
struct HeadlessPbrGltfMaterials;

impl bevy::gltf::extensions::GltfExtensionHandler for HeadlessPbrGltfMaterials {
    fn dyn_clone(&self) -> Box<dyn bevy::gltf::extensions::ErasedGltfExtensionHandler> {
        Box::new(self.clone())
    }

    fn on_root(
        &mut self,
        load_context: &mut bevy::asset::LoadContext<'_>,
        _gltf: &bevy::gltf::gltf::Gltf,
        _settings: &bevy::gltf::GltfLoaderSettings,
    ) {
        let std_label = format!("{}/std", bevy::gltf::GltfAssetLabel::DefaultMaterial);
        load_context.add_labeled_asset(
            std_label,
            bevy::pbr::gltf::standard_material_from_gltf_material(
                &bevy::gltf::GltfMaterial::default(),
            ),
        );
    }

    fn on_material(
        &mut self,
        load_context: &mut bevy::asset::LoadContext<'_>,
        _gltf_material: &bevy::gltf::gltf::Material,
        _material: Handle<bevy::gltf::GltfMaterial>,
        material_asset: &bevy::gltf::GltfMaterial,
        material_label: &str,
    ) {
        let std_label = format!("{material_label}/std");
        load_context.add_labeled_asset(
            std_label,
            bevy::pbr::gltf::standard_material_from_gltf_material(material_asset),
        );
    }

    fn on_spawn_mesh_and_material(
        &mut self,
        load_context: &mut bevy::asset::LoadContext<'_>,
        _primitive: &bevy::gltf::gltf::Primitive,
        _mesh: &bevy::gltf::gltf::Mesh,
        _material: &bevy::gltf::gltf::Material,
        entity: &mut EntityWorldMut,
        material_label: &str,
    ) {
        let std_label = format!("{material_label}/std");
        let handle = load_context.get_label_handle::<StandardMaterial>(std_label);
        entity.insert(MeshMaterial3d(handle));
    }
}

pub(crate) fn load_session(app: &mut App) {
    let world = app.world_mut();
    // A fresh spawn takes `NewPlayerName`, whose real-game default is
    // empty, so give headless sessions a valid name unless the caller
    // set one explicitly. A checkpoint reload ignores this resource
    // and restores the checkpoint's saved name instead.
    {
        let mut new_name = world.resource_mut::<NewPlayerName>();
        if new_name.0.is_empty() {
            new_name.0 = DEFAULT_PLAYER_NAME.into();
        }
    }
    world
        .resource_mut::<NextState<crate::GameState>>()
        .set(crate::GameState::Loading);
    step_until(app, 20_000, |world| {
        let state = *world.resource::<State<crate::GameState>>().get();
        assert_ne!(
            state,
            crate::GameState::Failed,
            "loading failed: {:?}",
            world.resource::<crate::loading::LoadStatus>().error
        );
        state == crate::GameState::Playing
    });
}

/// A ready collider or new player Area alone does not mean input has unlocked.
///
/// The bounds are generous because a cold Area may first have to generate
/// its navigation meshes while sibling tests saturate the runner,
/// which takes far longer than the transfer itself.
pub(crate) fn wait_for_playable_area(app: &mut App, area: AreaId) {
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    step_until(app, 100_000, |world| {
        assert!(
            std::time::Instant::now() < deadline,
            "transfer to {area:?} timed out"
        );
        let player = world.actor_data::<Player>();
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Playing
            && !world.resource::<Transfer>().busy()
            && player.area == area
            && player.grounded
    });
}

/// Tap a key through the keyboard events the headless app reads each frame.
pub(crate) fn tap_key(app: &mut App, key_code: KeyCode, character: &str) {
    use bevy::input::ButtonState;

    for state in [ButtonState::Pressed, ButtonState::Released] {
        queue_key(app, key_code, character, state);
        app.update();
    }
}

pub(crate) fn queue_key(
    app: &mut App,
    key_code: KeyCode,
    character: &str,
    state: bevy::input::ButtonState,
) {
    use bevy::input::keyboard::{Key, KeyboardInput};

    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Character(character.into()),
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

/// Offer the archive report on a relay-complete journal, then
/// optionally credit every cavern defeat placement outright.
#[cfg(test)]
fn offer_archive_report_and_defeat(journal: &mut QuestJournal, defeat: bool) {
    journal.offer_cavern_report();
    journal
        .record_declared_fact(&test_facts(), FactId::new("reported_archive_hushcap"))
        .expect("shipped fact");
    if defeat {
        let placements = journal
            .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
            .expect("cavern defeat requirement")
            .placements;
        for id in placements {
            journal.record_defeat(id);
        }
    }
    assert_eq!(
        journal.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active),
        "the cavern hunt is active at its defeat objective"
    );
}

/// Drive a journal through the relay story to the cavern defeat
/// objective, leaving the named Hushcaps to the scenario under test.
#[cfg(test)]
pub(crate) fn seed_cavern_defeat_objective(journal: &mut QuestJournal) {
    journal
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    journal.record(QuestAction::RecoveredCore);
    journal
        .record_declared_fact(&test_facts(), FactId::new("returned_beacon_core"))
        .expect("shipped fact");
    for action in [
        QuestAction::EnteredRelay,
        QuestAction::OpenedArchiveGate,
        QuestAction::ReadSurveyLog,
    ] {
        journal.record(action);
    }
    offer_archive_report_and_defeat(journal, false);
}

/// A journal driven through the relay story with the cavern defeat
/// requirement satisfied, for tests that seed an open southwest gate.
#[cfg(test)]
pub(crate) fn journal_with_cavern_gate_open() -> QuestJournal {
    let mut journal = test_relay_journal();
    offer_archive_report_and_defeat(&mut journal, true);
    journal
}

pub(crate) fn encounter(world: &mut World, wanted: EncounterId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == wanted).then_some(entity))
        .expect("shipped encounter must be spawned")
}

/// A campaign fixture point resolved through the running world's catalog.
pub(crate) fn campaign_site(world: &World, site: WorldSite) -> Vec3 {
    WorldLayout::Campaign.spawn_point(world.resource(), site)
}

pub(crate) fn place_player(app: &mut App, point: Vec3) {
    app.world_mut().actor_data_mut::<Transform>().translation = point;
    step_until(app, 100, |world| world.actor_data::<Player>().grounded);
    app.update();
}

/// The inn cellar hatch anchor in world space, resolved live from the
/// `inn_cellar_entrance` mouth in Nivalis Basin.
#[cfg(test)]
pub(crate) fn inn_cellar_hatch_anchor(areas: &crate::content::Areas) -> Vec3 {
    crate::campaign_sites::inn_cellar_hatch_anchor(areas)
}

/// The downward probe origin for the return from the inn cellar to
/// Nivalis Basin, resolved live from the cellar exit route. The probe
/// starts above the storeroom floor; it is not itself a floor position.
pub(crate) fn inn_cellar_return_probe(areas: &crate::content::Areas) -> Vec3 {
    crate::campaign_sites::inn_cellar_return_probe(areas)
}

/// The walkable storeroom floor below [`inn_cellar_return_probe`]:
/// the ground the probe lands on, before any player or camera offset.
pub(crate) fn inn_cellar_return_floor(app: &mut App) -> Vec3 {
    let probe = inn_cellar_return_probe(app.world().resource::<crate::content::Areas>());
    walkable_floor_below(app, probe, "inn return")
}

/// The walkable Nivalis Basin return ledge below
/// [`crate::campaign_sites::worm_nest_return_probe`], before any player offset.
pub(crate) fn worm_nest_return_floor(app: &mut App) -> Vec3 {
    let probe = crate::campaign_sites::worm_nest_return_probe(app.world().resource());
    walkable_floor_below(app, probe, "worm nest return")
}

fn walkable_floor_below(app: &mut App, probe: Vec3, site: &'static str) -> Vec3 {
    use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
    use bevy::ecs::system::RunSystemOnce;

    const RETURN_PROBE_RANGE_M: f32 = 4.0;

    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery, player: Single<Entity, With<Player>>| {
                let filter = SpatialQueryFilter::from_excluded_entities([*player]);
                plutonian_game::terrain::walkable_height(
                    &spatial,
                    &filter,
                    probe,
                    RETURN_PROBE_RANGE_M,
                    0.0,
                )
                .map(|y| probe.with_y(y))
                .unwrap_or_else(|| panic!("no walkable floor below the {site} probe {probe}"))
            },
        )
        .expect("the return floor probe must run")
}

/// Take the corpse reward stack at `index` through the gameplay request.
///
/// The player must already be Looting `corpse`.
/// The selection is built fresh from the corpse's live stacks,
/// so callers re-read the remaining stacks between consecutive takes.
pub(crate) fn take_corpse_stack(app: &mut App, corpse: Entity, index: usize) {
    let world = app.world_mut();
    assert_eq!(
        *world.resource::<State<crate::GameState>>().get(),
        crate::GameState::Looting,
        "taking corpse loot requires the Looting state"
    );
    assert_eq!(
        world.resource::<LootTarget>().0,
        Some(corpse),
        "the looted corpse must be the active loot target"
    );
    let selection = {
        let loot = world
            .get::<CorpseLoot>(corpse)
            .expect("the loot target carries corpse loot");
        LootSelection::stack(loot, index)
            .unwrap_or_else(|| panic!("corpse has no reward stack at index {index}"))
    };
    world.trigger(TakeCorpseLoot { corpse, selection });
    world.flush();
}

/// Take the live corpse stack holding `item`, wherever it currently sits.
pub(crate) fn take_corpse_item(app: &mut App, corpse: Entity, item: crate::inventory::ItemKind) {
    let index = app
        .world()
        .get::<CorpseLoot>(corpse)
        .expect("the corpse carries loot")
        .stacks
        .iter()
        .position(|stack| stack.item == item)
        .unwrap_or_else(|| panic!("corpse holds no {item:?} stack"));
    take_corpse_stack(app, corpse, index);
}

/// The live chest or rack behind the open storage screen.
#[cfg(test)]
fn active_storage_destination(world: &mut World) -> crate::storage::StorageDestination {
    assert_eq!(
        *world.resource::<State<crate::GameState>>().get(),
        crate::GameState::Storage,
        "storage transfers require the Storage state"
    );
    let active_chest = world.resource::<crate::interaction::ActiveChest>().0;
    let active_rack = world.resource::<crate::interaction::ActiveRack>().0;
    let mut chests = world.query::<&crate::storage::ChestId>();
    let mut racks = world.query_filtered::<(), With<crate::storage::WeaponRack>>();
    crate::storage::resolve_active_destination(
        active_chest,
        active_rack,
        &chests.query(world),
        &racks.query(world),
    )
    .expect("the open storage screen has one live destination")
}

/// Move one `item` from the backpack into the active chest or rack.
#[cfg(test)]
pub(crate) fn deposit_to_storage(app: &mut App, item: crate::inventory::ItemKind) {
    use crate::storage::{
        ChestMove, RackMove, StorageDestination, StorageTransfer, TransferAmount,
    };

    let world = app.world_mut();
    let destination = active_storage_destination(world);
    let key = world
        .actor_data::<crate::inventory::Inventory>()
        .entries_of(item)
        .next()
        .unwrap_or_else(|| panic!("the backpack holds no {item:?} to store"))
        .key;
    let request = match destination {
        StorageDestination::Chest { entity, id } => StorageTransfer::Chest {
            entity,
            id,
            operation: ChestMove::Deposit {
                key,
                item,
                amount: TransferAmount::One,
            },
        },
        StorageDestination::Rack { entity } => StorageTransfer::Rack {
            entity,
            operation: RackMove::Deposit { key, item },
        },
    };
    world.trigger(request);
    world.flush();
}

/// Move one `item` from the active chest or rack into the backpack.
#[cfg(test)]
pub(crate) fn withdraw_from_storage(app: &mut App, item: crate::inventory::ItemKind) {
    use crate::storage::{
        ChestMove, ChestStorage, RackMove, StorageDestination, StorageTransfer, TransferAmount,
        WeaponRackStorage,
    };

    let world = app.world_mut();
    let destination = active_storage_destination(world);
    let request = match destination {
        StorageDestination::Chest { entity, id } => {
            let key = world
                .resource::<ChestStorage>()
                .get(id)
                .entries_of(item)
                .next()
                .unwrap_or_else(|| panic!("{id:?} holds no {item:?} to retrieve"))
                .key;
            StorageTransfer::Chest {
                entity,
                id,
                operation: ChestMove::Withdraw {
                    key,
                    item,
                    amount: TransferAmount::One,
                },
            }
        }
        StorageDestination::Rack { entity } => {
            let rack = world.resource::<WeaponRackStorage>();
            let (slot, loaded) = (0..rack.slots.len())
                .find_map(|slot| {
                    rack.get(slot)
                        .filter(|&(stored, _)| stored == item)
                        .map(|(_, loaded)| (slot, loaded))
                })
                .unwrap_or_else(|| panic!("the rack holds no {item:?} to retrieve"));
            StorageTransfer::Rack {
                entity,
                operation: RackMove::Withdraw { slot, item, loaded },
            }
        }
    };
    world.trigger(request);
    world.flush();
}

/// The placed pickups currently in the world, as (placement, stack, position).
pub(crate) fn placed_pickups(world: &mut World) -> Vec<(PlacedPickup, Pickup, Vec3)> {
    let mut query = world.query::<(&PlacedPickup, &Pickup, &Transform)>();
    query
        .iter(world)
        .map(|(placement, stack, pose)| (*placement, *stack, pose.translation))
        .collect()
}

/// Stand the player beside a placed pickup and gather it with the interact key.
pub(crate) fn gather_pickup(app: &mut App, id: ContentId, horizontal_offset_m: f32) {
    let world = app.world_mut();
    let (_, _, position) = placed_pickups(world)
        .into_iter()
        .find(|(placement, ..)| placement.id == id)
        .unwrap_or_else(|| panic!("{id} must be placed in the world"));
    let player = world.player_entity();
    world
        .get_mut::<Transform>(player)
        .expect("player transform")
        .translation = position
        + Vec3::new(
            horizontal_offset_m,
            PLAYER_GROUND_OFFSET - crate::inventory::PICKUP_GROUND_CLEARANCE_M,
            0.0,
        );
    app.update();
    app.update();
    tap_key(app, KeyCode::KeyE, "e");
    assert!(
        !placed_pickups(app.world_mut())
            .iter()
            .any(|(placement, ..)| placement.id == id),
        "{id} must be gathered"
    );
}

/// The starting tent's checkpoint bed entity. The shipped world has
/// other checkpoint beds too, so callers that mean the tent bed must
/// select it by its stable identity rather than assuming it is alone.
pub(crate) fn tent_bed(world: &mut World) -> Entity {
    world
        .query::<(Entity, &CheckpointBed)>()
        .iter(world)
        .find_map(|(entity, bed)| (bed.0 == STARTING_TENT_BED).then_some(entity))
        .expect("starting tent bed")
}

/// Request a checkpoint save at the outpost bed without opening the sleep
/// menu or entering `Sleeping`. Tests that need the menu itself use
/// [`sleep_through_menu`] instead.
pub(crate) fn save_at_checkpoint_bed(app: &mut App) {
    let world = app.world_mut();
    let bed = tent_bed(world);
    world.write_message(SaveAtBed::new(bed));
    app.update();
}

/// Which choice to confirm in the sleep menu.
#[allow(dead_code, reason = "used by headless unit tests")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SleepMenuChoice {
    Sleep,
    SleepAndSave,
}

impl SleepMenuChoice {
    #[allow(dead_code, reason = "used by headless unit tests")]
    fn label(self) -> &'static str {
        match self {
            Self::Sleep => "Sleep",
            Self::SleepAndSave => "Sleep and Save",
        }
    }
}

/// Place the player at `approach`, assert a bed is the nearby interaction,
/// and open its sleep menu with the interact key.
///
/// Returns the respawn day before sleeping, for [`confirm_sleep_choice`]
/// to assert the day advanced by exactly one.
#[allow(dead_code, reason = "used by headless unit tests")]
pub(crate) fn open_sleep_menu(app: &mut App, approach: Vec3, bed: &str) -> u32 {
    let before = app.world().resource::<RespawnClock>().day();
    place_player(app, approach);
    let nearby = app.world().resource::<Nearby>().0;
    assert!(
        matches!(nearby, Some((_, InteractionTarget::Bed))),
        "the {bed} must be reachable from its approach at {approach:?}: {nearby:?}"
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        *app.world().resource::<State<crate::GameState>>().get(),
        crate::GameState::SleepMenu,
        "interacting with the {bed} from {approach:?} must open the sleep menu"
    );
    before
}

#[allow(dead_code, reason = "used by headless unit tests")]
fn sleep_menu_offers(app: &mut App, label: &str) -> bool {
    let world = app.world_mut();
    let mut texts = world.query::<&Text>();
    texts.iter(world).any(|text| text.0 == label)
}

/// Confirm `choice` in a sleep menu opened by [`open_sleep_menu`], pass
/// through the allocation screen with Spend Later when one is offered,
/// wait through `Sleeping` back to `Playing`, and assert the respawn day
/// advanced by exactly one from `day_before`.
///
/// Checkpoint beds preselect Sleep and Save; other beds preselect Sleep
/// and offer no Sleep and Save option, so requesting it there fails
/// loudly naming the choice and the bed.
#[allow(dead_code, reason = "used by headless unit tests")]
pub(crate) fn confirm_sleep_choice(
    app: &mut App,
    bed: &str,
    choice: SleepMenuChoice,
    day_before: u32,
) {
    let offers_save = sleep_menu_offers(app, SleepMenuChoice::SleepAndSave.label());
    match choice {
        SleepMenuChoice::SleepAndSave if !offers_save => {
            panic!(
                "{} is not offered at the {bed}: its menu offers only Sleep and Cancel",
                choice.label()
            );
        }
        // The checkpoint menu preselects Sleep and Save, so plain Sleep is
        // one step up; the plain-bed menu already preselects Sleep.
        SleepMenuChoice::Sleep if offers_save => tap_key(app, KeyCode::ArrowUp, ""),
        _ => {}
    }
    tap_key(app, KeyCode::Enter, "");
    // The allocation screen opens only once the screen has faded to black.
    step_until(app, 50, |world| {
        world
            .resource::<crate::ui::sleep_allocation::SleepAllocation>()
            .is_open()
            || *world.resource::<State<crate::GameState>>().get() != crate::GameState::SleepMenu
    });
    // A positive balance in either projected budget offers the allocation screen once for
    // the chosen action instead of entering Sleeping directly. Spend
    // Later is its initial focus, so one more Enter continues the chosen
    // sleep with every point banked, exactly as the direct path did.
    if app
        .world()
        .resource::<crate::ui::sleep_allocation::SleepAllocation>()
        .is_open()
    {
        app.update();
        tap_key(app, KeyCode::Enter, "");
    }
    assert_eq!(
        *app.world().resource::<State<crate::GameState>>().get(),
        crate::GameState::Sleeping,
        "confirming {} at the {bed} must enter Sleeping",
        choice.label()
    );
    step_until(app, 250, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Playing
    });
    match choice {
        SleepMenuChoice::SleepAndSave => assert_eq!(
            app.world().resource::<RespawnClock>().day(),
            day_before + 1,
            "sleep must save a new checkpoint at the {bed}: {:?}",
            app.world().resource::<SaveNotice>().text,
        ),
        SleepMenuChoice::Sleep => assert_eq!(
            app.world().resource::<RespawnClock>().day(),
            day_before + 1,
            "sleep at the {bed} must advance the day by exactly one"
        ),
    }
}

/// Drive the real sleep menu at the bed approached from `approach`:
/// place the player, open the menu, confirm `choice`, and assert the
/// respawn day advanced by exactly one on return to `Playing`.
#[allow(dead_code, reason = "used by headless unit tests")]
pub(crate) fn sleep_through_menu(
    app: &mut App,
    approach: Vec3,
    bed: &str,
    choice: SleepMenuChoice,
) {
    let day_before = open_sleep_menu(app, approach, bed);
    confirm_sleep_choice(app, bed, choice, day_before);
}

/// Level gains observed since [`record_level_gains`] was installed.
#[allow(dead_code, reason = "used by headless unit tests")]
#[derive(Resource, Default)]
pub(crate) struct LevelGains(pub(crate) Vec<LevelGained>);

/// Record every `LevelGained` event into a [`LevelGains`] resource.
#[allow(dead_code, reason = "used by headless unit tests")]
pub(crate) fn record_level_gains(app: &mut App) {
    app.init_resource::<LevelGains>();
    app.add_observer(|gain: On<LevelGained>, mut gains: ResMut<LevelGains>| gains.0.push(*gain));
}

/// Open the sleep menu at the bed approached from `approach`, choose
/// `choice`, and wait for the allocation screen the projected balance
/// offers. Returns the respawn day before sleeping.
#[allow(dead_code, reason = "used by headless unit tests")]
pub(crate) fn open_allocation_at_bed(
    app: &mut App,
    approach: Vec3,
    bed: &str,
    choice: SleepMenuChoice,
) -> u32 {
    let day_before = open_sleep_menu(app, approach, bed);
    if choice == SleepMenuChoice::Sleep {
        tap_key(app, KeyCode::ArrowUp, "");
    }
    tap_key(app, KeyCode::Enter, "");
    step_until(app, 50, |world| {
        world.resource::<SleepAllocation>().is_open()
    });
    app.update();
    day_before
}

/// Click the sleep allocation control `control` through real pointer picking.
#[allow(dead_code, reason = "used by headless unit tests")]
pub(crate) fn click_allocation_control(app: &mut App, control: AllocationControl) {
    let entity = {
        let world = app.world_mut();
        let mut controls = world.query::<(Entity, &AllocationControl)>();
        controls
            .iter(world)
            .find_map(|(entity, &found)| (found == control).then_some(entity))
            .unwrap_or_else(|| panic!("missing allocation control {control:?}"))
    };
    app.world_mut().trigger(pointer_click(entity));
    app.update();
}

#[cfg(all(test, feature = "schedule-shuffle"))]
pub(crate) mod schedule_debug {
    use std::{
        cell::Cell,
        collections::HashSet,
        sync::{Mutex, OnceLock},
    };

    use bevy::{
        ecs::schedule::{LogLevel, ScheduleLabel, SingleThreadedExecutor},
        prelude::*,
    };

    /// Fixed seed set exercised by the opt-in schedule-shuffle runner tests.
    pub(crate) const SCHEDULE_SHUFFLE_SEEDS: [u64; 5] = [1, 7, 42, 1337, 9001];

    /// Environment variable enabling ambiguity diagnostics and seeded shuffling for a test run.
    pub(crate) const SHUFFLE_SEED_ENV: &str = "PLUTONIAN_SHUFFLE_SEED";

    /// Environment variable switching configured schedules to `SingleThreadedExecutor`.
    pub(crate) const SINGLE_THREADED_ENV: &str = "PLUTONIAN_SCHEDULE_SINGLE_THREADED";

    thread_local! {
        static CONFIG_OVERRIDE: Cell<Option<ScheduleDebugConfig>> = const { Cell::new(None) };
    }

    static REPORTED_SCHEDULES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct ScheduleDebugConfig {
        pub(crate) seed: u64,
        pub(crate) single_threaded: bool,
    }

    impl ScheduleDebugConfig {
        pub(crate) fn mode_label(self) -> &'static str {
            if self.single_threaded {
                "single-threaded"
            } else {
                "multi-threaded"
            }
        }
    }

    pub(crate) fn single_threaded_from_env() -> bool {
        match std::env::var(SINGLE_THREADED_ENV) {
            Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" => true,
                "0" | "false" | "no" | "" => false,
                other => panic!("{SINGLE_THREADED_ENV} must be 1/true or 0/false, got {other:?}"),
            },
            Err(std::env::VarError::NotPresent) => false,
            Err(err) => panic!("failed to read {SINGLE_THREADED_ENV}: {err}"),
        }
    }

    pub(crate) fn active_config() -> Option<ScheduleDebugConfig> {
        if let Some(cfg) = CONFIG_OVERRIDE.with(Cell::get) {
            return Some(cfg);
        }
        match std::env::var(SHUFFLE_SEED_ENV) {
            Ok(raw) => {
                let seed = raw.trim().parse::<u64>().unwrap_or_else(|err| {
                    panic!(
                        "{SHUFFLE_SEED_ENV} must be an unsigned 64-bit integer, got {raw:?}: {err}"
                    )
                });
                Some(ScheduleDebugConfig {
                    seed,
                    single_threaded: single_threaded_from_env(),
                })
            }
            Err(std::env::VarError::NotPresent) => None,
            Err(err) => panic!("failed to read {SHUFFLE_SEED_ENV}: {err}"),
        }
    }

    struct ConfigGuard(Option<ScheduleDebugConfig>);

    impl Drop for ConfigGuard {
        fn drop(&mut self) {
            CONFIG_OVERRIDE.with(|cell| cell.set(self.0));
        }
    }

    /// Run `f` with a thread-local schedule-debug configuration, restoring any prior override.
    pub(crate) fn with_config<R>(cfg: ScheduleDebugConfig, f: impl FnOnce() -> R) -> R {
        let previous = CONFIG_OVERRIDE.with(|cell| cell.replace(Some(cfg)));
        let _guard = ConfigGuard(previous);
        f()
    }

    /// Configure gameplay schedules before their first execution, preserving existing settings
    /// such as `auto_insert_apply_deferred`.
    pub(crate) fn configure_game_schedules(app: &mut App, cfg: ScheduleDebugConfig) {
        let world = app.world_mut();
        for label in [PreUpdate.intern(), FixedUpdate.intern(), Update.intern()] {
            let summary = configure_and_initialize_schedule(world, label, cfg);
            report_ambiguities(&summary);
        }
    }

    struct ScheduleAmbiguitySummary {
        label: String,
        seed: u64,
        mode: &'static str,
        warnings: Vec<String>,
    }

    fn format_ambiguities(schedule: &Schedule, world: &World) -> Vec<String> {
        let conflicting = &schedule.graph().conflicting_systems().0;
        if conflicting.is_empty() {
            return Vec::new();
        }
        let names: std::collections::HashMap<_, String> = schedule
            .systems()
            .expect("schedule must be initialized before reading system names")
            .map(|(key, system)| (key, system.name().to_string()))
            .collect();
        let components = world.components();
        conflicting
            .iter()
            .map(|(a, b, ids)| {
                let name_a = names.get(a).map_or("<unknown>", String::as_str);
                let name_b = names.get(b).map_or("<unknown>", String::as_str);
                let conflicts = if ids.is_empty() {
                    "World".to_owned()
                } else {
                    ids.iter()
                        .filter_map(|id| components.get_name(*id))
                        .map(|name| name.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                format!(" -- {name_a} and {name_b}\n    conflict on: [{conflicts}]")
            })
            .collect()
    }

    fn configure_and_initialize_schedule(
        world: &mut World,
        label: bevy::ecs::intern::Interned<dyn ScheduleLabel>,
        cfg: ScheduleDebugConfig,
    ) -> ScheduleAmbiguitySummary {
        let label_name = format!("{label:?}");
        let Some(mut schedule) = world.resource_mut::<Schedules>().remove(label) else {
            return ScheduleAmbiguitySummary {
                label: label_name,
                seed: cfg.seed,
                mode: cfg.mode_label(),
                warnings: Vec::new(),
            };
        };
        let mut settings = schedule.get_build_settings();
        settings.ambiguity_detection = LogLevel::Warn;
        settings.shuffle_seed = Some(cfg.seed);
        schedule.set_build_settings(settings);
        if cfg.single_threaded {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
        schedule.initialize(world).unwrap_or_else(|err| {
            panic!(
                "schedule {label_name} failed to build with {SHUFFLE_SEED_ENV}={} ({}): {}",
                cfg.seed,
                cfg.mode_label(),
                err.to_string(schedule.graph(), world)
            )
        });
        let warnings = format_ambiguities(&schedule, world);
        world.resource_mut::<Schedules>().insert(schedule);
        ScheduleAmbiguitySummary {
            label: label_name,
            seed: cfg.seed,
            mode: cfg.mode_label(),
            warnings,
        }
    }

    fn report_ambiguities(summary: &ScheduleAmbiguitySummary) {
        if summary.warnings.is_empty() {
            return;
        }
        let reported = REPORTED_SCHEDULES.get_or_init(|| Mutex::new(HashSet::new()));
        let first_time = reported
            .lock()
            .expect("reported-schedules mutex must not be poisoned")
            .insert(summary.label.clone());
        if first_time {
            eprintln!(
                "[schedule-shuffle] {} ({} warning(s), seed={}, mode={}):",
                summary.label,
                summary.warnings.len(),
                summary.seed,
                summary.mode,
            );
            for warning in &summary.warnings {
                eprintln!("{warning}");
            }
        }
    }

    #[test]
    fn isolated_schedule_reports_ambiguity_shuffles_and_preserves_dependency() {
        #[derive(Resource, Default)]
        struct Trace(Vec<&'static str>);

        fn alpha(mut trace: ResMut<Trace>) {
            trace.0.push("alpha");
        }

        fn beta(mut trace: ResMut<Trace>) {
            trace.0.push("beta");
        }

        fn after_alpha(mut trace: ResMut<Trace>) {
            trace.0.push("after_alpha");
        }

        let mut saw_alpha_before_beta = false;
        let mut saw_beta_before_alpha = false;
        let mut saw_ambiguity = false;

        for seed in 0..16_u64 {
            let mut world = World::new();
            world.init_resource::<Trace>();
            let mut schedule = Schedule::default();
            let mut settings = schedule.get_build_settings();
            settings.ambiguity_detection = LogLevel::Warn;
            settings.shuffle_seed = Some(seed);
            schedule.set_build_settings(settings);
            schedule.set_executor(SingleThreadedExecutor::new());
            schedule.add_systems((alpha, beta, after_alpha.after(alpha)));

            schedule
                .initialize(&mut world)
                .expect("isolated schedule must build without errors")
                .expect("fresh schedule must return build metadata");

            let rendered = format_ambiguities(&schedule, &world);
            assert!(
                !rendered.is_empty(),
                "unordered conflicting pair must produce an ambiguity diagnostic on seed {seed}"
            );
            let combined = rendered.join("\n");
            assert!(
                combined.contains("alpha") && combined.contains("beta"),
                "diagnostic must name conflicting systems alpha and beta, got:\n{combined}"
            );
            assert!(
                !rendered
                    .iter()
                    .any(|line| line.contains("::alpha ") && line.contains("::after_alpha")),
                "ordered pair alpha -> after_alpha must not be reported ambiguous, got:\n{combined}"
            );
            assert!(
                !rendered
                    .iter()
                    .any(|line| line.contains("::after_alpha ") && line.contains("::alpha\n")),
                "ordered pair after_alpha -> alpha must not be reported ambiguous, got:\n{combined}"
            );
            saw_ambiguity = true;

            schedule.run(&mut world);
            let order = &world.resource::<Trace>().0;
            let pos = |name: &str| {
                order
                    .iter()
                    .position(|entry| *entry == name)
                    .unwrap_or_else(|| panic!("system {name} must run, order={order:?}"))
            };
            assert!(
                pos("alpha") < pos("after_alpha"),
                "explicit dependency alpha -> after_alpha must hold on seed {seed}, order={order:?}"
            );
            if pos("alpha") < pos("beta") {
                saw_alpha_before_beta = true;
            } else {
                saw_beta_before_alpha = true;
            }
        }

        assert!(saw_ambiguity, "ambiguity diagnostic must be emitted");
        assert!(
            saw_alpha_before_beta && saw_beta_before_alpha,
            "different seeds must exercise both valid orders (alpha<beta={saw_alpha_before_beta}, beta<alpha={saw_beta_before_alpha})"
        );
    }
}
