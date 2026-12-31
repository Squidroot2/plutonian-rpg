//! The character creation preview: the chosen look on the real character,
//! idling on a turntable rendered into the screen.
//!
//! The screen loads only the character and appearance models itself, so
//! `GameAssets` stays deferred to Loading. The character wears the draft
//! through the shared appearance binder, the same path as every person in
//! the world, so the preview and the world cannot drift apart. It keeps its
//! chosen scale: the camera frames the tallest height instead of fitting
//! each one, so heights compare.
use super::{
    NameEntry, TitleCover,
    creation::{self, CharacterCreation},
    profession::ProfessionPicker,
};
use crate::{
    menu_input::MenuOwner,
    model_stage::{self, StageView},
};
use bevy::{
    app::{HierarchyPropagatePlugin, Propagate},
    asset::{LoadState, RecursiveDependencyLoadState},
    camera::visibility::RenderLayers,
    gltf::{Gltf, GltfMesh},
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use plutonian_game::{
    GameState,
    appearance::{AppearanceModels, RefreshAppearance, bind_actor_appearance},
    body_build,
    content::PlutonianAppearance,
    loading::CHARACTER_MODEL,
    player::{PlayerAppearance, idle_clip_name},
};
use std::borrow::Cow;

const TEXTURE_WIDTH_PX: u16 = 720;
const TEXTURE_HEIGHT_PX: u16 = 960;
/// Its own layer, apart from the world and the item popup's turntable.
const PREVIEW_LAYER: usize = 2;
/// Framed for the tallest height wearing the tallest growth, with room
/// under the feet, so no choice leaves the frame.
const CAMERA_EYE_M: Vec3 = Vec3::new(0.0, 1.45, 3.9);
const CAMERA_TARGET_M: Vec3 = Vec3::new(0.0, 1.12, 0.0);
const KEY_LIGHT_M: Vec3 = Vec3::new(-2.0, 3.2, 4.0);
const KEY_LIGHT_LUX: f32 = 5_000.0;
const AMBIENT_LIGHT: f32 = 420.0;
const BACKDROP: Color = Color::srgb(0.055, 0.085, 0.12);
/// How far a pointer drag across the preview turns it, per pixel.
const DRAG_RAD_PER_PX: f32 = 0.012;

pub(super) fn texture_size() -> UVec2 {
    UVec2::new(u32::from(TEXTURE_WIDTH_PX), u32::from(TEXTURE_HEIGHT_PX))
}

pub(super) fn aspect_ratio() -> f32 {
    f32::from(TEXTURE_WIDTH_PX) / f32::from(TEXTURE_HEIGHT_PX)
}

/// The preview's camera, light, and turntable, on their own layer.
#[derive(Component)]
pub struct CreationStage;

/// Turns the previewed character.
#[derive(Component)]
pub struct CreationTurntable;

/// The previewed character, wearing the draft.
#[derive(Component)]
pub struct CreationVisual;

/// The panel showing the preview's render target.
#[derive(Component)]
pub struct PreviewFrame;

/// The loading or error message over the preview.
#[derive(Component)]
pub struct PreviewStatus;

/// What the preview's models have come to.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewState {
    Loading,
    Ready {
        graph: Handle<AnimationGraph>,
        idle: AnimationNodeIndex,
    },
    Failed(String),
}

/// The character model this screen loads for itself, held through the
/// creation flow so going back and forward does not load it again.
#[derive(Resource)]
pub struct PreviewModels {
    character: Handle<Gltf>,
    state: PreviewState,
}

impl PreviewModels {
    pub fn state(&self) -> &PreviewState {
        &self.state
    }
}

pub(super) struct CreationPreviewPlugin;

impl Plugin for CreationPreviewPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<HierarchyPropagatePlugin<RenderLayers>>() {
            app.add_plugins(HierarchyPropagatePlugin::<RenderLayers>::new(PostUpdate));
        }
        app.add_systems(OnExit(GameState::Title), |mut commands: Commands| {
            commands.remove_resource::<PreviewModels>()
        });
    }
}

/// The preview's systems, in order.
pub(super) fn sync() -> impl IntoScheduleConfigs<bevy::ecs::system::ScheduleSystem, ()> {
    (
        track_models,
        prepare_models,
        show_character,
        wear_draft.before(RefreshAppearance),
        show_status,
    )
        .chain()
}

/// Load the character when the screen opens, and let it go once the flow
/// returns to the title menu. The appearance pieces come from the game's
/// [`AppearanceModels`], loaded for the whole app. An app without glTF
/// support (the UI's unit tests) has nothing to load, and its preview stays
/// loading.
fn track_models(
    mut commands: Commands,
    creation: Res<CharacterCreation>,
    entry: Res<NameEntry>,
    profession: Res<ProfessionPicker>,
    models: Option<Res<PreviewModels>>,
    gltfs: Option<Res<Assets<Gltf>>>,
    server: Res<AssetServer>,
) {
    let in_flow = creation.is_open() || entry.is_open() || profession.is_open();
    if !in_flow {
        if models.is_some() {
            commands.remove_resource::<PreviewModels>();
        }
        return;
    }
    if models.is_some() || !creation.is_open() || gltfs.is_none() {
        return;
    }
    commands.insert_resource(PreviewModels {
        character: server.load(CHARACTER_MODEL),
        state: PreviewState::Loading,
    });
}

/// Why one model cannot be used, once that is known.
fn load_problem(handle: &Handle<Gltf>, server: &AssetServer) -> Option<String> {
    match (
        server.get_load_state(handle.id()),
        server.get_recursive_dependency_load_state(handle.id()),
    ) {
        (Some(LoadState::Failed(error)), _)
        | (_, Some(RecursiveDependencyLoadState::Failed(error))) => Some(error.to_string()),
        _ => None,
    }
}

/// Wait for every model, then check the character the way Loading does and
/// build its idle animation.
fn prepare_models(
    models: Option<ResMut<PreviewModels>>,
    pieces: Option<Res<AppearanceModels>>,
    server: Res<AssetServer>,
    gltfs: Option<Res<Assets<Gltf>>>,
    gltf_meshes: Option<Res<Assets<GltfMesh>>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    graphs: Option<ResMut<Assets<AnimationGraph>>>,
) {
    let (
        Some(mut models),
        Some(pieces),
        Some(gltfs),
        Some(gltf_meshes),
        Some(mut meshes),
        Some(mut graphs),
    ) = (models, pieces, gltfs, gltf_meshes, meshes, graphs)
    else {
        return;
    };
    if models.state != PreviewState::Loading {
        return;
    }
    let character = models.character.clone();
    let handles = || std::iter::once(&character).chain(pieces.handles());
    if let Some(error) = handles().find_map(|handle| load_problem(handle, &server)) {
        models.state = PreviewState::Failed(error);
        return;
    }
    if !handles().all(|handle| server.is_loaded_with_dependencies(handle.id())) {
        return;
    }
    let state = match ready_state(&character, &pieces, &gltfs, &gltf_meshes, &mut meshes) {
        Ok(clip) => {
            let (graph, idle) = AnimationGraph::from_clip(clip);
            PreviewState::Ready {
                graph: graphs.add(graph),
                idle,
            }
        }
        Err(error) => PreviewState::Failed(error),
    };
    models.state = state;
}

/// The idle clip of a loaded, valid character, or why it cannot be shown.
fn ready_state(
    character: &Handle<Gltf>,
    pieces: &AppearanceModels,
    gltfs: &Assets<Gltf>,
    gltf_meshes: &Assets<GltfMesh>,
    meshes: &mut Assets<Mesh>,
) -> Result<Handle<AnimationClip>, String> {
    let missing = || format!("{CHARACTER_MODEL} is missing its scene");
    let model = gltfs.get(character).ok_or_else(missing)?;
    if model.scenes.is_empty() {
        return Err(missing());
    }
    if pieces
        .handles()
        .any(|piece| gltfs.get(piece).is_none_or(|piece| piece.scenes.is_empty()))
    {
        return Err("an appearance model is missing its scene".into());
    }
    body_build::prepare(model, gltf_meshes, meshes)?;
    model
        .named_animations
        .get(idle_clip_name())
        .cloned()
        .ok_or_else(|| {
            format!(
                "{CHARACTER_MODEL} is missing animation {}",
                idle_clip_name()
            )
        })
}

/// Spawn the stage for one visit. The screen shows `image`, and despawns
/// the stage when it closes.
pub(super) fn spawn_stage(commands: &mut Commands, image: &Handle<Image>) -> Entity {
    commands
        .spawn((
            CreationStage,
            Name::new("Character creation preview"),
            DespawnOnExit(GameState::Title),
            Transform::IDENTITY,
            Visibility::Inherited,
            Propagate(RenderLayers::layer(PREVIEW_LAYER)),
        ))
        .with_children(|stage| {
            model_stage::spawn_camera_and_light(
                stage,
                &StageView {
                    name: "Character creation preview",
                    layer: PREVIEW_LAYER,
                    camera: Transform::from_translation(CAMERA_EYE_M)
                        .looking_at(CAMERA_TARGET_M, Vec3::Y),
                    clear: BACKDROP,
                    ambient_brightness: AMBIENT_LIGHT,
                    key_light_lux: KEY_LIGHT_LUX,
                    key_light: Transform::from_translation(KEY_LIGHT_M)
                        .looking_at(CAMERA_TARGET_M, Vec3::Y),
                },
                image,
            );
            stage.spawn((
                CreationTurntable,
                Transform::IDENTITY,
                Visibility::Inherited,
            ));
        })
        .id()
}

fn draft_profile(creation: &CharacterCreation) -> PlutonianAppearance {
    PlayerAppearance::new(creation::finished(creation.draft()))
        .expect("every offered choice makes a valid player look")
        .profile()
        .clone()
}

/// Put the character on the turntable once its models are ready.
fn show_character(
    mut commands: Commands,
    models: Option<Res<PreviewModels>>,
    gltfs: Option<Res<Assets<Gltf>>>,
    creation: Res<CharacterCreation>,
    turntables: Query<Entity, With<CreationTurntable>>,
    visuals: Query<(), With<CreationVisual>>,
) {
    let (Some(models), Some(gltfs)) = (models, gltfs) else {
        return;
    };
    if !matches!(models.state, PreviewState::Ready { .. }) || !visuals.is_empty() {
        return;
    }
    let Ok(turntable) = turntables.single() else {
        return;
    };
    let scene = gltfs
        .get(&models.character)
        .expect("a ready preview keeps its character loaded")
        .scenes[0]
        .clone();
    let profile = draft_profile(&creation);
    commands
        .spawn((
            CreationVisual,
            Name::new("Character creation visual"),
            WorldAssetRoot(scene),
            Transform::from_scale(Vec3::splat(profile.scale())),
            Visibility::Inherited,
            profile,
            ChildOf(turntable),
        ))
        .observe(bind_actor_appearance)
        .observe(play_idle);
}

/// Every change to the draft reaches the character at once. The shared
/// binder reshapes, recolours, and remounts it in place.
fn wear_draft(
    creation: Res<CharacterCreation>,
    mut visuals: Query<&mut PlutonianAppearance, With<CreationVisual>>,
) {
    if !creation.is_changed() || visuals.is_empty() {
        return;
    }
    let profile = draft_profile(&creation);
    for mut worn in &mut visuals {
        worn.set_if_neq(profile.clone());
    }
}

fn play_idle(
    ready: On<WorldInstanceReady>,
    models: Option<Res<PreviewModels>>,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
    mut commands: Commands,
) {
    let Some(PreviewState::Ready { graph, idle }) = models.as_deref().map(PreviewModels::state)
    else {
        return;
    };
    for part in children.iter_descendants(ready.entity) {
        if let Ok(mut player) = players.get_mut(part) {
            player.play(*idle).repeat();
            commands
                .entity(part)
                .insert(AnimationGraphHandle(graph.clone()));
        }
    }
}

/// Show the preview's loading or error message over its frame.
/// This runs every title frame, so it builds nothing while the screen is
/// closed and writes the text only when the message changes.
fn show_status(
    models: Option<Res<PreviewModels>>,
    mut texts: Query<&mut Text, With<PreviewStatus>>,
) {
    if texts.is_empty() {
        return;
    }
    let message: Cow<'_, str> = match models.as_deref().map(PreviewModels::state) {
        None | Some(PreviewState::Loading) => "Loading the preview...".into(),
        Some(PreviewState::Failed(error)) => format!("Could not load the preview: {error}").into(),
        Some(PreviewState::Ready { .. }) => "".into(),
    };
    for mut text in &mut texts {
        if text.0 != *message {
            text.0.clear();
            text.0.push_str(&message);
        }
    }
}

/// Dragging across the preview turns the character.
pub(super) fn drag_turn(
    drag: On<PointerDrag>,
    mut turntables: Query<&mut Transform, With<CreationTurntable>>,
    creation: Res<CharacterCreation>,
    entry: Res<NameEntry>,
    profession: Res<ProfessionPicker>,
    cover: TitleCover,
    next: Res<NextState<GameState>>,
) {
    if cover.owner(&next, (&entry, &creation, &profession)) != MenuOwner::Creation {
        return;
    }
    for mut transform in &mut turntables {
        transform.rotate_y(drag.delta.x * DRAG_RAD_PER_PX);
    }
}
