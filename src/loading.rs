use crate::{
    GameState,
    content::Items,
    crossing::CrossingAssets,
    dialogue::{DialogueCatalog, DialogueRegistry},
    enemy::{ENEMY_MODELS, EnemyAnimations, EnemyModel, EnemyVisual},
    inventory::ItemKind,
    player::{AnimationLibrary, CLIPS, add_weapon_animation_masks},
    powers::CrystalBoltVisual,
    quest::{QuestCatalog, QuestJournal},
    save::{self, RunSave, SaveSlot},
    world::{
        Area, AreaInstance, AreaMember, AreaTerrain, PendingTerrain, SessionEntity, WorldLayout,
    },
};
use avian3d::prelude::{
    ColliderConstructor, ColliderConstructorHierarchy, ColliderConstructorHierarchyReady, RigidBody,
};
use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState},
    gltf::Gltf,
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use std::{collections::BTreeMap, time::Instant};

const LOADING_TIMEOUT_SECONDS: u64 = 90;

pub(crate) const CHARACTER_MODEL: &str = "models/plutonian.glb";
pub(crate) const OUTPOST_MODEL: &str = "models/outpost.glb";
pub(crate) const OUTPOST_COLLISION_MODEL: &str = "models/collision.glb";
pub(crate) const RELAY_MODEL: &str = "models/old_relay.glb";
pub(crate) const SOUTH_BASIN_MODEL: &str = "models/south_basin.glb";
pub(crate) const WORM_NEST_INTERIOR_MODEL: &str = "models/worm_nest_interior.glb";
pub(crate) const CRYSTAL_BOLT_MODEL: &str = "models/crystal_bolt.glb";

#[derive(Resource)]
pub(crate) struct EnemyVisuals(BTreeMap<&'static str, EnemyVisual>);

impl EnemyVisuals {
    pub(crate) fn get(&self, model: &EnemyModel) -> &EnemyVisual {
        self.0
            .get(model.path)
            .expect("enemy visuals must be prepared during loading")
    }
    #[cfg(test)]
    pub(crate) fn test_stub(model: &EnemyModel) -> Self {
        let graph = AnimationGraph::new();
        Self(BTreeMap::from([(
            model.path,
            EnemyVisual {
                scene: Handle::default(),
                animations: EnemyAnimations {
                    graph: Handle::default(),
                    nodes: [graph.root; 3],
                    locomotion: None,
                    extra: Vec::new(),
                },
                offset: model.visual_offset,
            },
        )]))
    }
}

pub struct LoadingPlugin;
impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LoadStatus>()
            .add_systems(OnEnter(GameState::Loading), load.after(save::reset_session))
            .add_systems(Update, check.run_if(in_state(GameState::Loading)));
    }
}
#[derive(Resource)]
pub struct GameAssets {
    quests: Handle<QuestCatalog>,
    dialogue: Handle<DialogueCatalog>,
    pub character: Handle<Gltf>,
    pub outpost: Option<(Handle<Gltf>, Handle<Gltf>)>,
    pub relay: Option<(Handle<Gltf>, Handle<Gltf>)>,
    pub south_basin: Option<(Handle<Gltf>, Handle<Gltf>)>,
    pub worm_nest_interior: Option<(Handle<Gltf>, Handle<Gltf>)>,
    pub(crate) crossing: Option<CrossingAssets>,
    pub core: Handle<Gltf>,
    pub dummy: Handle<Gltf>,
    crystal_bolt: Handle<Gltf>,
    enemies: BTreeMap<&'static str, Handle<Gltf>>,
    pub pickups: BTreeMap<ItemKind, Handle<Gltf>>,
    pub worn: BTreeMap<ItemKind, Handle<Gltf>>,
    pub footstep_sound: Handle<AudioSource>,
    pub equip_sound: Handle<AudioSource>,
    pub unequip_sound: Handle<AudioSource>,
}
impl GameAssets {
    pub(crate) fn area_assets_ready(
        &self,
        area: Area,
        server: &AssetServer,
        models: &Assets<Gltf>,
    ) -> bool {
        let terrain = match area {
            Area::Surface => [self.outpost.as_ref(), self.south_basin.as_ref()],
            Area::OldRelay => [self.relay.as_ref(), None],
            Area::WormNest => [self.worm_nest_interior.as_ref(), None],
        };
        let crossing = self.crossing.as_ref().filter(|_| area == Area::Surface);
        let surface_ready = area != Area::Surface || (terrain[1].is_some() && crossing.is_some());
        terrain[0].is_some()
            && surface_ready
            && terrain
                .into_iter()
                .flatten()
                .flat_map(|(visual, collision)| [visual, collision])
                .chain(crossing.into_iter().flat_map(CrossingAssets::handles))
                .chain(self.pickups.values())
                .chain(self.enemies.values())
                .chain([&self.character, &self.core, &self.dummy])
                .chain(self.worn.values())
                .all(|handle| {
                    server.is_loaded_with_dependencies(handle.id())
                        && models
                            .get(handle)
                            .is_some_and(|model| !model.scenes.is_empty())
                })
    }

    fn audio_handles(&self) -> [&Handle<AudioSource>; 3] {
        [&self.footstep_sound, &self.equip_sound, &self.unequip_sound]
    }

    /// Handles-only stub for headless tests: every pickup item maps to
    /// `pickup_handle`, under which [`test_gltf`] is inserted.
    #[cfg(test)]
    pub(crate) fn test_stub(items: &Items, pickup_handle: Handle<Gltf>) -> Self {
        Self {
            quests: Handle::default(),
            dialogue: Handle::default(),
            character: Handle::default(),
            outpost: None,
            relay: None,
            south_basin: None,
            worm_nest_interior: None,
            crossing: None,
            core: Handle::default(),
            dummy: Handle::default(),
            crystal_bolt: Handle::default(),
            enemies: BTreeMap::new(),
            pickups: items
                .ids()
                .map(|item| (item, pickup_handle.clone()))
                .collect(),
            worn: items
                .ids()
                .map(|item| (item, pickup_handle.clone()))
                .collect(),
            footstep_sound: Handle::default(),
            equip_sound: Handle::default(),
            unequip_sound: Handle::default(),
        }
    }

    fn model_handles(&self) -> impl Iterator<Item = &Handle<Gltf>> + Clone {
        [&self.character, &self.core, &self.dummy, &self.crystal_bolt]
            .into_iter()
            .chain(
                self.outpost
                    .iter()
                    .chain(self.relay.iter())
                    .chain(self.south_basin.iter())
                    .chain(self.worm_nest_interior.iter())
                    .flat_map(|(visuals, collision)| [visuals, collision]),
            )
            .chain(self.crossing.iter().flat_map(CrossingAssets::handles))
            .chain(self.enemies.values())
            .chain(self.pickups.values())
            .chain(self.worn.values())
    }
}

/// A minimal glTF asset with one empty scene, for headless tests that
/// spawn pickups without loading shipped models.
#[cfg(test)]
pub(crate) fn test_gltf() -> Gltf {
    Gltf {
        scenes: vec![Handle::default()],
        named_scenes: bevy::platform::collections::HashMap::default(),
        meshes: Vec::new(),
        named_meshes: bevy::platform::collections::HashMap::default(),
        materials: Vec::new(),
        named_materials: bevy::platform::collections::HashMap::default(),
        nodes: Vec::new(),
        named_nodes: bevy::platform::collections::HashMap::default(),
        skins: Vec::new(),
        named_skins: bevy::platform::collections::HashMap::default(),
        default_scene: None,
        animations: Vec::new(),
        named_animations: bevy::platform::collections::HashMap::default(),
        source: None,
    }
}

/// A scene root whose instantiated entities are still needed before play can begin.
#[derive(Component)]
pub struct PendingScene;

pub(crate) fn scene_ready(event: On<WorldInstanceReady>, mut commands: Commands) {
    commands.entity(event.entity).try_remove::<PendingScene>();
}

/// Instantiate aligned terrain scenes and track hierarchy completion on the collision root.
pub(crate) fn spawn_static_scenes(
    commands: &mut Commands,
    models: &Assets<Gltf>,
    handles: &(Handle<Gltf>, Handle<Gltf>),
    names: (&'static str, &'static str),
    origin: Vec3,
) {
    let scene = |handle| {
        WorldAssetRoot(
            models
                .get(handle)
                .expect("validated terrain models must remain loaded")
                .scenes[0]
                .clone(),
        )
    };
    commands
        .spawn((
            SessionEntity,
            Name::new(names.0),
            PendingScene,
            scene(&handles.0),
            Transform::from_translation(origin),
        ))
        .observe(scene_ready);
    commands
        .spawn((
            SessionEntity,
            Name::new(names.1),
            PendingScene,
            scene(&handles.1),
            Transform::from_translation(origin),
            RigidBody::Static,
            Visibility::Hidden,
            AreaTerrain,
            PendingTerrain,
            ColliderConstructorHierarchy::new(ColliderConstructor::TrimeshFromMesh),
        ))
        .observe(scene_ready)
        .observe(
            |event: On<ColliderConstructorHierarchyReady>, mut commands: Commands| {
                commands.entity(event.entity).try_remove::<PendingTerrain>();
            },
        );
}

#[derive(Resource, Default)]
pub struct LoadStatus {
    pub error: Option<String>,
    pub spawning: bool,
    pub started: Option<Instant>,
}
fn load(
    items: Res<Items>,
    mut commands: Commands,
    server: Res<AssetServer>,
    layout: Res<WorldLayout>,
    mut status: ResMut<LoadStatus>,
) {
    *status = LoadStatus::default();
    commands.insert_resource(GameAssets {
        quests: server.load(format!("data://{}", QuestCatalog::PATH)),
        dialogue: server.load("data://dialogue/catalog.dialogue.ron"),
        character: server.load(CHARACTER_MODEL),
        outpost: (*layout == WorldLayout::Campaign).then(|| {
            (
                server.load(OUTPOST_MODEL),
                server.load(OUTPOST_COLLISION_MODEL),
            )
        }),
        relay: (*layout == WorldLayout::Campaign).then(|| {
            (
                server.load(RELAY_MODEL),
                server.load("models/old_relay_collision.glb"),
            )
        }),
        south_basin: (*layout == WorldLayout::Campaign).then(|| {
            (
                server.load(SOUTH_BASIN_MODEL),
                server.load("models/south_basin_collision.glb"),
            )
        }),
        worm_nest_interior: (*layout == WorldLayout::Campaign).then(|| {
            (
                server.load(WORM_NEST_INTERIOR_MODEL),
                server.load("models/worm_nest_interior_collision.glb"),
            )
        }),
        crossing: (*layout == WorldLayout::Campaign).then(|| CrossingAssets::load(&server)),
        core: server.load(items[ItemKind::BeaconCore].pickup_model.clone()),
        dummy: server.load("models/practice_dummy.glb"),
        crystal_bolt: server.load(CRYSTAL_BOLT_MODEL),
        enemies: ENEMY_MODELS
            .iter()
            .map(|model| (model.path, server.load(model.path)))
            .collect(),
        pickups: items
            .ids()
            .filter(|&item| item != ItemKind::BeaconCore)
            .map(|item| (item, server.load(items[item].pickup_model.clone())))
            .collect(),
        worn: items
            .gear_ids()
            .map(|item| {
                (
                    item,
                    server.load(
                        items[item]
                            .worn_model()
                            .expect("gear must have a worn model")
                            .to_owned(),
                    ),
                )
            })
            .collect(),
        footstep_sound: server.load("sounds/footstep05.ogg"),
        equip_sound: server.load("sounds/cloth4.ogg"),
        unequip_sound: server.load("sounds/cloth3.ogg"),
    });
}
fn check(
    mut commands: Commands,
    server: Res<AssetServer>,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
    (catalogs, dialogue_catalogs, dialogue_handlers): (
        Res<Assets<QuestCatalog>>,
        Res<Assets<DialogueCatalog>>,
        Res<DialogueRegistry>,
    ),
    layout: Res<WorldLayout>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    clips: Res<Assets<AnimationClip>>,
    mut status: ResMut<LoadStatus>,
    mut next: ResMut<NextState<GameState>>,
    pending_session: Query<(), (With<PendingScene>, Without<AreaMember>)>,
    areas: Query<&AreaInstance>,
    mut run: ResMut<RunSave>,
    mut slot: ResMut<SaveSlot>,
) {
    let started = *status.started.get_or_insert_with(Instant::now);
    if started.elapsed().as_secs() > LOADING_TIMEOUT_SECONDS {
        status.error = Some("Timed out while loading or preparing the world".into());
    }
    let mut handles = assets.model_handles();
    for handle in handles.clone() {
        if let Some(LoadState::Failed(error)) = server.get_load_state(handle.id()) {
            status.error = Some(format!("Could not load game assets: {error}"));
        }
        if let Some(RecursiveDependencyLoadState::Failed(error)) =
            server.get_recursive_dependency_load_state(handle.id())
        {
            status.error = Some(format!("Could not load an asset dependency: {error}"));
        }
    }
    if let Some(LoadState::Failed(error)) = server.get_load_state(assets.quests.id()) {
        status.error = Some(format!("Could not load the quest catalog: {error}"));
    }
    if let Some(LoadState::Failed(error)) = server.get_load_state(assets.dialogue.id()) {
        status.error = Some(format!("Could not load the dialogue catalogue: {error}"));
    }
    for handle in assets.audio_handles() {
        if let Some(LoadState::Failed(error)) = server.get_load_state(handle.id()) {
            status.error = Some(format!("Could not load game audio: {error}"));
        }
    }
    if status.error.is_some() {
        next.set(GameState::Failed);
        return;
    }
    if status.spawning {
        if pending_session.is_empty() && !areas.is_empty() && areas.iter().all(AreaInstance::ready)
        {
            next.set(GameState::Playing);
        }
        return;
    }
    if !handles
        .clone()
        .all(|h| server.is_loaded_with_dependencies(h.id()))
        || !assets
            .audio_handles()
            .into_iter()
            .all(|h| server.is_loaded_with_dependencies(h.id()))
    {
        return;
    }
    if handles.any(|handle| {
        gltfs
            .get(handle)
            .is_none_or(|model| model.scenes.is_empty())
    }) {
        status.error = Some("A game model is missing its scene".into());
        next.set(GameState::Failed);
        return;
    }
    let Some(catalog) = catalogs.get(&assets.quests) else {
        return;
    };
    let Some(dialogue_catalog) = dialogue_catalogs.get(&assets.dialogue) else {
        return;
    };
    if let Err(error) = dialogue_catalog.validate_registry(&dialogue_handlers) {
        status.error = Some(format!("Invalid dialogue catalogue: {error}"));
        next.set(GameState::Failed);
        return;
    }
    let journal = if let Some(save) = run.checkpoint() {
        match QuestJournal::from_snapshot(catalog.clone(), *layout, &save.journal) {
            Ok(mut journal) => {
                crate::worm_nest::sync_discovery_quest(
                    &mut journal,
                    &save.discovered_locations,
                    *layout,
                );
                crate::crossing::sync_crossing_discoveries(
                    &mut journal,
                    &save.discovered_locations,
                    *layout,
                );
                journal
            }
            Err(error) => {
                slot.reject(error);
                run.start_fresh();
                commands.remove_resource::<GameAssets>();
                next.set(GameState::Title);
                return;
            }
        }
    } else {
        QuestJournal::new(catalog.clone(), *layout)
    };
    let (player_animations, enemy_visuals) =
        match prepare_animations(&assets, &gltfs, &clips, &mut graphs) {
            Ok(result) => result,
            Err(error) => {
                status.error = Some(error);
                next.set(GameState::Failed);
                return;
            }
        };
    commands.insert_resource(player_animations);
    commands.insert_resource(enemy_visuals);
    let bolt = gltfs
        .get(&assets.crystal_bolt)
        .expect("the Crystal Bolt model passed loading validation");
    commands.insert_resource(CrystalBoltVisual(bolt.scenes[0].clone()));
    commands.insert_resource(journal);
    commands.insert_resource(dialogue_catalog.clone());
    status.spawning = true;
    commands.trigger(crate::world::SpawnWorld);
}

fn prepare_animations(
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    clips: &Assets<AnimationClip>,
    graphs: &mut Assets<AnimationGraph>,
) -> Result<(AnimationLibrary, EnemyVisuals), String> {
    let model = gltfs.get(&assets.character).expect(
        "the character glTF must be present after all game models passed loading validation",
    );
    validate_equipment_bones(|bone| model.named_nodes.contains_key(bone))?;
    let (mut graph, nodes) = animation_graph(model, CLIPS, CHARACTER_MODEL)?;
    let handles = CLIPS.map(|name| model.named_animations[name].clone());
    let masks = add_weapon_animation_masks(&mut graph, &nodes, &handles, clips)?;
    let enemies = ENEMY_MODELS
        .iter()
        .map(|definition| {
            let model = gltfs
                .get(&assets.enemies[definition.path])
                .expect("enemy models must be present after loading validation");
            let (mut graph, nodes) = animation_graph(
                model,
                definition.clips.map(|clip| clip.name),
                definition.path,
            )?;
            let locomotion = definition
                .locomotion
                .map(|name| animation_node(&mut graph, model, name.name, definition.path))
                .transpose()?;
            let extra = definition
                .extra_clips
                .iter()
                .map(|clip| {
                    animation_node(&mut graph, model, clip.name, definition.path)
                        .map(|node| (clip.name, node))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok((
                definition.path,
                (
                    model.scenes[0].clone(),
                    graph,
                    nodes,
                    locomotion,
                    extra,
                    definition.visual_offset,
                ),
            ))
        })
        .collect::<Result<BTreeMap<_, _>, String>>()?;

    let player = AnimationLibrary::new(graphs.add(graph), nodes, masks);
    let enemies = EnemyVisuals(
        enemies
            .into_iter()
            .map(|(path, (scene, graph, nodes, locomotion, extra, offset))| {
                let animations = EnemyAnimations {
                    graph: graphs.add(graph),
                    nodes,
                    locomotion,
                    extra,
                };
                (
                    path,
                    EnemyVisual {
                        scene,
                        animations,
                        offset,
                    },
                )
            })
            .collect(),
    );
    Ok((player, enemies))
}

fn validate_equipment_bones(has_bone: impl Fn(&str) -> bool) -> Result<(), String> {
    for bone in crate::equipment::EQUIPMENT_SOCKETS
        .into_iter()
        .flat_map(|socket| {
            std::iter::once(socket.bone)
                .chain(socket.holster_bone)
                .chain(socket.gear_holster_bone)
                .chain(socket.profile_holsters.iter().map(|&(_, bone)| bone))
        })
        .chain([crate::equipment::HOLSTER_ROOT_BONE])
    {
        if !has_bone(bone) {
            return Err(format!(
                "The player rig is missing equipment attachment bone {bone}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn rig_validation_rejects_each_declared_holster_when_missing() {
    for name in crate::equipment::EQUIPMENT_SOCKETS
        .into_iter()
        .flat_map(|socket| {
            socket
                .holster_bone
                .into_iter()
                .chain(socket.gear_holster_bone)
                .chain(socket.profile_holsters.iter().map(|&(_, name)| name))
        })
    {
        let error = validate_equipment_bones(|bone| bone != name)
            .expect_err("each declared holster must be required");
        assert!(error.contains(name));
    }
    assert!(validate_equipment_bones(|_| true).is_ok());
}

fn animation_graph<const N: usize>(
    model: &Gltf,
    names: [&str; N],
    file: &str,
) -> Result<(AnimationGraph, [AnimationNodeIndex; N]), String> {
    let mut graph = AnimationGraph::new();
    let mut nodes = Vec::with_capacity(N);
    for name in names {
        nodes.push(animation_node(&mut graph, model, name, file)?);
    }
    let nodes = nodes
        .try_into()
        .expect("each registered clip must produce one animation graph node");
    Ok((graph, nodes))
}

fn animation_node(
    graph: &mut AnimationGraph,
    model: &Gltf,
    name: &str,
    file: &str,
) -> Result<AnimationNodeIndex, String> {
    let clip = model
        .named_animations
        .get(name)
        .ok_or_else(|| format!("{file} is missing animation {name}"))?;
    Ok(graph.add_clip(clip.clone(), 1.0, graph.root))
}
