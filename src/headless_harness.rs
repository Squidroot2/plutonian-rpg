//! Shared headless Bevy app harness for tests and scripted golden-save captures.

use std::time::Duration;

use crate::{
    content::{ContentId, PlacedPickup},
    experience::LevelGained,
    interaction::{InteractionTarget, Nearby, pointer_click},
    inventory::Pickup,
    player::{NewPlayerName, PLAYER_GROUND_OFFSET, Player, PlayerWorldExt},
    save::{CheckpointBed, EncounterId, RespawnClock, STARTING_TENT_BED, SaveAtBed, SaveNotice},
    ui::sleep_allocation::{AllocationControl, SleepAllocation},
    world::{Area, transfer::Transfer},
};
use bevy::{
    asset::{AssetApp, AssetPlugin, io::AssetSourceBuilder},
    gltf::GltfPlugin,
    image::ImagePlugin,
    mesh::MeshPlugin,
    prelude::*,
    time::TimeUpdateStrategy,
    transform::TransformPlugin,
    world_serialization::WorldSerializationPlugin,
};

pub(crate) const STEP: Duration = Duration::from_millis(20);

/// The player name a headless session spawns with unless the caller set
/// `NewPlayerName` first. Only `load_session` fills this in; the real
/// title-screen flow keeps its empty default until a name is entered.
pub(crate) const DEFAULT_PLAYER_NAME: &str = "Smoke";

pub(crate) fn app() -> App {
    let mut app = App::new();
    app.register_asset_source("data", AssetSourceBuilder::platform_default("data", None));
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        ImagePlugin::default(),
        MeshPlugin,
        WorldSerializationPlugin,
        GltfPlugin::default(),
        bevy::input::InputPlugin,
        bevy::animation::AnimationPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
    app
}

pub(crate) fn game() -> App {
    let mut app = app();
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
        None,
        crate::CombatAudio::Disabled,
        false,
        None,
    );
    app.finish();
    app.cleanup();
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

pub(crate) fn step_until(
    app: &mut App,
    budget: usize,
    mut condition: impl FnMut(&mut World) -> bool,
) {
    for _ in 0..budget {
        app.update();
        if condition(app.world_mut()) {
            return;
        }
        std::thread::yield_now();
    }
    panic!("condition did not hold within {budget} steps");
}

/// A ready collider or new player Area alone does not mean input has unlocked.
pub(crate) fn wait_for_playable_area(app: &mut App, area: Area) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    step_until(app, 10_000, |world| {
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

pub(crate) fn encounter(world: &mut World, wanted: EncounterId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == wanted).then_some(entity))
        .expect("shipped encounter must be spawned")
}

pub(crate) fn place_player(app: &mut App, point: Vec3) {
    app.world_mut().actor_data_mut::<Transform>().translation = point;
    step_until(app, 100, |world| world.actor_data::<Player>().grounded);
    app.update();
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
    // A positive balance in either projected budget offers the allocation screen once for
    // the chosen action instead of entering Sleeping directly. Spend
    // Later is its initial focus, so one more Enter continues the chosen
    // sleep with every point banked, exactly as the direct path did.
    if app
        .world()
        .resource::<crate::ui::sleep_allocation::SleepAllocation>()
        .is_open()
    {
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
