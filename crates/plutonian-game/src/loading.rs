use crate::{
    GameState,
    appearance::AppearanceModels,
    consumables::{BOMB_BURST_MODELS, BombVisuals},
    content::{
        AppearancePiece, ContentId, Items, NpcId, Npcs, Placements, Recipes, Skills, WorldRules,
        composition::ModularCatalog,
    },
    crossing::CrossingAssets,
    dialogue::{DialogueCatalog, DialogueReferences},
    enemy::{ENEMY_MODELS, EnemyAnimations, EnemyModel, EnemyVisual},
    experience::DiscoveredLocations,
    inventory::ItemKind,
    player::{AnimationLibrary, CLIPS, add_weapon_animation_masks},
    powers::PowerVisuals,
    quest::{AutoTrackNewQuests, FactCatalog, QuestCatalog, QuestJournal, SavedJournal},
    save::{self, RunSave, SaveSlot},
    world::{
        AreaId, AreaInstance, AreaMember, AreaTerrain, PendingTerrain, SessionEntity, WorldLayout,
    },
};
use avian3d::prelude::{
    ColliderConstructor, ColliderConstructorHierarchy, ColliderConstructorHierarchyReady, RigidBody,
};
use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState},
    ecs::system::RunSystemOnce,
    gltf::{Gltf, GltfMesh},
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use std::{collections::BTreeMap, time::Instant};

const LOADING_TIMEOUT_SECONDS: u64 = 90;

pub const CHARACTER_MODEL: &str = "models/plutonian.glb";
pub const OUTPOST_MODEL: &str = "models/outpost.glb";
pub const OUTPOST_COLLISION_MODEL: &str = "models/outpost_collision.glb";
pub const RELAY_MODEL: &str = "models/old_relay.glb";
pub const SOUTH_BASIN_MODEL: &str = "models/south_basin.glb";
pub const WORM_NEST_INTERIOR_MODEL: &str = "models/worm_nest_interior.glb";
pub const CRYSTAL_BOLT_MODEL: &str = "models/crystal_bolt.glb";
pub const RIME_BOLT_MODEL: &str = "models/rime_bolt.glb";
pub const CRYSTAL_LANCE_MODEL: &str = "models/crystal_lance.glb";
pub const FROST_PULSE_MODEL: &str = "models/frost_pulse.glb";

/// The scene each outward Power throws into the world:
/// a projectile flying along `+Z`, or a pulse of one-metre radius.
const POWER_MODELS: [(ContentId, &str); 4] = [
    (ContentId::new("crystal_bolt"), CRYSTAL_BOLT_MODEL),
    (ContentId::new("rime_bolt"), RIME_BOLT_MODEL),
    (ContentId::new("crystal_lance"), CRYSTAL_LANCE_MODEL),
    (ContentId::new("frost_pulse"), FROST_PULSE_MODEL),
];

#[derive(Resource)]
pub struct EnemyVisuals(BTreeMap<&'static str, EnemyVisual>);

impl EnemyVisuals {
    pub fn get(&self, model: &EnemyModel) -> &EnemyVisual {
        self.0
            .get(model.path)
            .expect("enemy visuals must be prepared during loading")
    }
    #[cfg(test)]
    pub(crate) fn test_stub(model: &EnemyModel) -> Self {
        Self::test_stubs([model])
    }

    #[cfg(test)]
    pub(crate) fn test_all_stubs() -> Self {
        Self::test_stubs(crate::enemy::ENEMY_MODELS.iter())
    }

    #[cfg(test)]
    fn test_stubs<'a>(models: impl IntoIterator<Item = &'a EnemyModel>) -> Self {
        let graph = AnimationGraph::new();
        Self(
            models
                .into_iter()
                .map(|model| {
                    (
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
                    )
                })
                .collect(),
        )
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
    facts: Handle<FactCatalog>,
    dialogue: Handle<DialogueCatalog>,
    world_rules: Handle<WorldRules>,
    pub character: Handle<Gltf>,
    /// Catalog scene pairs loaded per Area, in catalog order.
    pub(crate) area_scenes: BTreeMap<AreaId, Vec<(Handle<Gltf>, Handle<Gltf>)>>,
    /// Catalog backdrop scene loaded per Area.
    pub(crate) area_backdrops: BTreeMap<AreaId, Handle<Gltf>>,
    pub(crate) crossing: Option<CrossingAssets>,
    pub core: Handle<Gltf>,
    pub dummy: Handle<Gltf>,
    powers: BTreeMap<ContentId, Handle<Gltf>>,
    bomb_bursts: BTreeMap<ItemKind, Handle<Gltf>>,
    enemies: BTreeMap<&'static str, Handle<Gltf>>,
    pub pickups: BTreeMap<ItemKind, Handle<Gltf>>,
    pub outcrops: BTreeMap<ItemKind, Handle<Gltf>>,
    pub worn: BTreeMap<ItemKind, Handle<Gltf>>,
    pub lantern_worn: Handle<Gltf>,
    pub footstep_sound: Handle<AudioSource>,
    pub equip_sound: Handle<AudioSource>,
    pub unequip_sound: Handle<AudioSource>,
}
impl GameAssets {
    /// The catalog scene pairs loaded for `area`, when requested.
    pub fn area_scenes(&self, area: AreaId) -> Option<&[(Handle<Gltf>, Handle<Gltf>)]> {
        self.area_scenes.get(&area).map(Vec::as_slice)
    }

    /// The catalog backdrop scene loaded for `area`, when requested.
    pub fn backdrop(&self, area: AreaId) -> Option<&Handle<Gltf>> {
        self.area_backdrops.get(&area)
    }

    /// Test-only: replace the loaded scene pairs for an Area.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_test_scenes(&mut self, area: AreaId, pairs: Vec<(Handle<Gltf>, Handle<Gltf>)>) {
        self.area_scenes.insert(area, pairs);
    }

    /// Test-only: install scene pairs for an Area without loading assets.
    #[cfg(any(test, feature = "test-support"))]
    pub fn insert_test_scenes(&mut self, area: AreaId, pair: (Handle<Gltf>, Handle<Gltf>)) {
        self.area_scenes.entry(area).or_default().push(pair);
    }

    /// Pin the active and incoming Areas. The last departure stays warm for
    /// a reversal until a different destination needs its slot.
    pub fn retain_areas(&mut self, keep: &[AreaId]) {
        self.area_scenes.retain(|area, _| keep.contains(area));
        self.area_backdrops.retain(|area, _| keep.contains(area));
        if !keep.contains(&AreaId::NivalisBasin) {
            self.crossing = None;
        }
    }

    /// Request the catalog scenes for `area` without invalidating any live
    /// or rollback handles. The Crossing fixture set loads with its home
    /// Area, which Rust mechanics single out.
    pub fn request_area(
        &mut self,
        areas: &crate::content::Areas,
        area: AreaId,
        server: &AssetServer,
    ) {
        let Some(definition) = areas.get(area) else {
            return;
        };
        self.area_scenes.entry(area).or_insert_with(|| {
            definition
                .scenes
                .iter()
                .map(|scene| (server.load(&scene.visual), server.load(&scene.collision)))
                .collect()
        });
        if let Some(backdrop) = &definition.backdrop {
            self.area_backdrops
                .entry(area)
                .or_insert_with(|| server.load(backdrop));
        }
        if area == AreaId::NivalisBasin {
            self.crossing
                .get_or_insert_with(|| CrossingAssets::load(server));
        }
    }

    /// Whether every model `area` spawns has loaded with a scene, including
    /// the appearance pieces any of its characters may wear.
    pub(crate) fn area_assets_ready(
        &self,
        areas: &crate::content::Areas,
        area: AreaId,
        pieces: &AppearanceModels,
        server: &AssetServer,
        models: &Assets<Gltf>,
    ) -> Result<bool, String> {
        let Some(definition) = areas.get(area) else {
            return Err(format!("Missing terrain for {area}"));
        };
        let terrain = self.area_scenes(area);
        let crossing = self
            .crossing
            .as_ref()
            .filter(|_| area == AreaId::NivalisBasin);
        let backdrop_missing =
            definition.backdrop.is_some() && !self.area_backdrops.contains_key(&area);
        if (area == AreaId::NivalisBasin && crossing.is_none())
            || backdrop_missing
            || terrain.is_none_or(|pairs| pairs.len() != definition.scenes.len())
        {
            return Err(format!("Missing terrain for {area}"));
        }
        let terrain = terrain.expect("length checked above");
        let mut ready = true;
        for handle in terrain
            .iter()
            .flat_map(|(visual, collision)| [visual, collision])
            .chain(crossing.into_iter().flat_map(CrossingAssets::handles))
            .chain(self.area_backdrops.get(&area))
            .chain(self.shared_models())
            .chain(pieces.handles())
        {
            if let Some(error) = model_error(server, handle) {
                return Err(error);
            }
            if !server.is_loaded_with_dependencies(handle.id()) {
                ready = false;
            } else if models
                .get(handle)
                .is_none_or(|model| model.scenes.is_empty())
            {
                return Err(format!("Missing scene in {:?}", handle.path()));
            }
        }
        Ok(ready)
    }

    /// The aligned (visual, collision) scenes that make up the Nivalis Basin terrain,
    /// for drivers that measure or scale it.
    pub fn surface_terrain(&self) -> impl Iterator<Item = &(Handle<Gltf>, Handle<Gltf>)> {
        self.area_scenes
            .get(&AreaId::NivalisBasin)
            .map(|pairs| pairs.iter())
            .into_iter()
            .flatten()
            .chain(self.crossing.iter().map(|crossing| &crossing.terrain))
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
            facts: Handle::default(),
            dialogue: Handle::default(),
            world_rules: Handle::default(),
            character: pickup_handle.clone(),
            area_scenes: BTreeMap::new(),
            area_backdrops: BTreeMap::new(),
            crossing: None,
            core: Handle::default(),
            dummy: Handle::default(),
            powers: BTreeMap::new(),
            bomb_bursts: BTreeMap::new(),
            enemies: BTreeMap::new(),
            pickups: items
                .ids()
                .map(|item| (item, pickup_handle.clone()))
                .collect(),
            outcrops: items
                .ids()
                .filter(|&item| items[item].outcrop_model().is_some())
                .map(|item| (item, pickup_handle.clone()))
                .collect(),
            worn: items
                .ids()
                .map(|item| (item, pickup_handle.clone()))
                .collect(),
            lantern_worn: pickup_handle,
            footstep_sound: Handle::default(),
            equip_sound: Handle::default(),
            unequip_sound: Handle::default(),
        }
    }

    fn shared_models(&self) -> impl Iterator<Item = &Handle<Gltf>> + Clone {
        [&self.character, &self.core, &self.dummy, &self.lantern_worn]
            .into_iter()
            .chain(self.powers.values())
            .chain(self.bomb_bursts.values())
            .chain(self.enemies.values())
            .chain(self.pickups.values())
            .chain(self.outcrops.values())
            .chain(self.worn.values())
    }

    fn model_handles(&self) -> impl Iterator<Item = &Handle<Gltf>> + Clone {
        self.shared_models()
            .chain(self.area_backdrops.values())
            .chain(
                self.area_scenes
                    .values()
                    .flat_map(|pairs| pairs.iter())
                    .flat_map(|(visuals, collision)| [visuals, collision]),
            )
            .chain(self.crossing.iter().flat_map(CrossingAssets::handles))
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

pub fn scene_ready(event: On<WorldInstanceReady>, mut commands: Commands) {
    commands.entity(event.entity).try_remove::<PendingScene>();
}

/// Instantiate aligned terrain scenes and track hierarchy completion on the collision root.
pub fn spawn_static_scenes(
    commands: &mut Commands,
    models: &Assets<Gltf>,
    handles: &(Handle<Gltf>, Handle<Gltf>),
    names: (impl Into<String>, impl Into<String>),
    origin: Vec3,
) {
    let names = (names.0.into(), names.1.into());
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

/// Spawn every catalog scene pair for `area` at its catalog origin, naming
/// each pair from its visual model stem. Called by Area construction after
/// `SpawnAreaContent` observers spawn their fixtures.
pub fn spawn_area_terrain_world(world: &mut World, area: AreaId) {
    let (pairs, origin, names) = {
        let (Some(areas), Some(assets)) = (
            world.get_resource::<crate::content::Areas>(),
            world.get_resource::<GameAssets>(),
        ) else {
            return;
        };
        let Some(definition) = areas.get(area) else {
            return;
        };
        let Some(pairs) = assets.area_scenes(area) else {
            return;
        };
        if pairs.len() != definition.scenes.len() {
            return;
        }
        let origin = Vec3::from_array(definition.origin);
        let pairs: Vec<(Handle<Gltf>, Handle<Gltf>)> = pairs.to_vec();
        let names: Vec<(String, String)> = definition
            .scenes
            .iter()
            .map(|scene| {
                let stem = scene
                    .visual
                    .rsplit('/')
                    .next()
                    .unwrap_or(&scene.visual)
                    .trim_end_matches(".glb");
                (format!("{stem} visuals"), format!("{stem} collision"))
            })
            .collect();
        (pairs, origin, names)
    };
    world
        .run_system_once(move |mut commands: Commands, models: Res<Assets<Gltf>>| {
            for (pair, names) in pairs.iter().zip(names.iter()) {
                spawn_static_scenes(
                    &mut commands,
                    &models,
                    pair,
                    (names.0.clone(), names.1.clone()),
                    origin,
                );
            }
        })
        .expect("terrain spawn needs Commands and loaded Gltf assets");
}

#[derive(Resource, Default)]
pub struct LoadStatus {
    pub error: Option<String>,
    pub spawning: bool,
    pub started: Option<Instant>,
}
fn load(
    run: Res<RunSave>,
    items: Res<Items>,
    areas: Res<crate::content::Areas>,
    mut commands: Commands,
    server: Res<AssetServer>,
    layout: Res<WorldLayout>,
    mut status: ResMut<LoadStatus>,
) {
    *status = LoadStatus::default();
    // The previous actors are gone. Release their variants and source materials together.
    commands.insert_resource(crate::appearance::AppearanceTintCache::default());
    let mut assets = GameAssets {
        quests: server.load(format!("data://{}", QuestCatalog::PATH)),
        facts: server.load(format!("data://{}", FactCatalog::PATH)),
        dialogue: server.load(format!("data://{}", DialogueCatalog::PATH)),
        world_rules: server.load(format!("data://{}", WorldRules::PATH)),
        character: server.load(CHARACTER_MODEL),
        area_scenes: BTreeMap::new(),
        area_backdrops: BTreeMap::new(),
        crossing: None,
        core: server.load(items[ItemKind::BeaconCore].pickup_model.clone()),
        dummy: server.load("models/practice_dummy.glb"),
        powers: POWER_MODELS
            .iter()
            .map(|&(power, path)| (power, server.load(path)))
            .collect(),
        bomb_bursts: BOMB_BURST_MODELS
            .iter()
            .map(|&(item, path)| (item, server.load(path)))
            .collect(),
        enemies: ENEMY_MODELS
            .iter()
            .map(|model| (model.path, server.load(model.path)))
            .collect(),
        pickups: items
            .ids()
            .filter(|&item| item != ItemKind::BeaconCore)
            .map(|item| (item, server.load(items[item].pickup_model.clone())))
            .collect(),
        outcrops: items
            .ids()
            .filter_map(|item| {
                items[item]
                    .outcrop_model()
                    .map(|path| (item, server.load(path.to_owned())))
            })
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
        lantern_worn: server.load(crate::lantern::LANTERN_WORN_MODEL),
        footstep_sound: server.load("sounds/footstep05.ogg"),
        equip_sound: server.load("sounds/cloth4.ogg"),
        unequip_sound: server.load("sounds/cloth3.ogg"),
    };
    // Must stay coupled to `WorldLayout::session_origin`: any layout whose spawn
    // origin needs Area assets has to request them here or terrain observers return early.
    if *layout == WorldLayout::Campaign {
        assets.request_area(&areas, layout.session_origin(&run).area, &server);
    }
    commands.insert_resource(assets);
}

/// Build the journal for a run, honoring the auto-tracking preference
/// before a fresh journal's SessionStart quests settle. Restoring never
/// auto-tracks: the preference is applied only after the load-time
/// discovery syncs settle, so quests started by reconciling an existing
/// save join untracked and only future activations honor it.
fn journal_for_run(
    catalog: QuestCatalog,
    layout: WorldLayout,
    checkpoint: Option<(&SavedJournal, &DiscoveredLocations)>,
    auto_track_new_quests: bool,
    npcs: &Npcs,
    facts: &FactCatalog,
    dead_npcs: &[NpcId],
    hostile: bool,
) -> Result<QuestJournal, String> {
    let Some((saved, discovered)) = checkpoint else {
        return Ok(QuestJournal::new_with_auto_track(
            catalog,
            layout,
            auto_track_new_quests,
        ));
    };
    let mut journal = QuestJournal::from_snapshot(catalog, layout, saved, npcs, facts)?;
    journal.set_auto_track_enabled(false);
    // Seed checkpoint hostility and deaths together before anything
    // settles: a restored journal defaults to friendly with no deaths
    // recorded, and settling either set first could start a quest
    // the other set blocks — a declared quest from its saved
    // acceptance fact (failed a frame later by the restored alarm),
    // or any quest whose dependency is already dead.
    journal.seed_hostility_and_dead_npcs(hostile, dead_npcs.iter().copied());
    journal.sync_discovered_locations(discovered.0.iter().copied());
    journal.set_auto_track_enabled(auto_track_new_quests);
    journal.clear_pending_transitions();
    Ok(journal)
}

fn model_error(server: &AssetServer, handle: &Handle<Gltf>) -> Option<String> {
    if let Some(LoadState::Failed(error)) = server.get_load_state(handle.id()) {
        return Some(format!("Could not load game assets: {error}"));
    }
    if let Some(RecursiveDependencyLoadState::Failed(error)) =
        server.get_recursive_dependency_load_state(handle.id())
    {
        return Some(format!("Could not load an asset dependency: {error}"));
    }
    None
}

fn check(
    mut commands: Commands,
    server: Res<AssetServer>,
    (assets, pieces): (Res<GameAssets>, Res<AppearanceModels>),
    (gltfs, gltf_meshes, mut meshes): (
        Res<Assets<Gltf>>,
        Res<Assets<GltfMesh>>,
        ResMut<Assets<Mesh>>,
    ),
    (catalogs, dialogue_catalogs, fact_catalogs, world_rule_catalogs): (
        Res<Assets<QuestCatalog>>,
        Res<Assets<DialogueCatalog>>,
        Res<Assets<FactCatalog>>,
        Res<Assets<WorldRules>>,
    ),
    (items, shops, recipes, skills, powers, npcs, placements, locations): (
        Res<Items>,
        Res<crate::content::Shops>,
        Res<Recipes>,
        Res<Skills>,
        Res<crate::content::Powers>,
        Res<Npcs>,
        Res<Placements>,
        Option<Res<crate::content::Locations>>,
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
    auto_track_new_quests: Option<Res<AutoTrackNewQuests>>,
) {
    let started = *status.started.get_or_insert_with(Instant::now);
    if started.elapsed().as_secs() > LOADING_TIMEOUT_SECONDS {
        status.error = Some("Timed out while loading or preparing the world".into());
    }
    let mut handles = assets.model_handles().chain(pieces.handles());
    for handle in handles.clone() {
        if let Some(error) = model_error(&server, handle) {
            status.error = Some(error);
        }
    }
    for (id, name) in [
        (assets.quests.id().untyped(), "quest"),
        (assets.dialogue.id().untyped(), "dialogue"),
        (assets.facts.id().untyped(), "fact"),
        (assets.world_rules.id().untyped(), "world rule"),
    ] {
        if let Some(LoadState::Failed(error)) = server.get_load_state(id) {
            status.error = Some(format!("Could not load the {name} catalog: {error}"));
        }
    }
    for handle in assets.audio_handles() {
        if let Some(LoadState::Failed(error)) = server.get_load_state(handle.id()) {
            status.error = Some(format!("Could not load game audio: {error}"));
        }
    }
    // Last, so a broken piece names itself and its profile, not only its file.
    if let Some(error) = piece_error(&npcs, |piece| {
        piece_problem(pieces.get(piece), &server, &gltfs)
    }) {
        status.error = Some(error);
    }
    if status.error.is_some() {
        next.set(GameState::Failed);
        return;
    }
    if status.spawning {
        if let Some(error) = areas.iter().find_map(AreaInstance::navigation_error) {
            status.error = Some(error.to_owned());
            next.set(GameState::Failed);
        } else if pending_session.is_empty()
            && !areas.is_empty()
            && areas.iter().all(AreaInstance::ready)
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
    let Some(facts) = fact_catalogs.get(&assets.facts) else {
        return;
    };
    let Some(world_rules) = world_rule_catalogs.get(&assets.world_rules) else {
        return;
    };
    if let Err(error) = validate_loaded_references(
        catalog,
        dialogue_catalog,
        world_rules,
        &npcs,
        &shops,
        &items,
        &recipes,
        &skills,
        &powers,
        facts,
        &placements,
        locations.as_deref(),
    ) {
        status.error = Some(error);
        next.set(GameState::Failed);
        return;
    }
    let auto_track =
        auto_track_new_quests.map_or(crate::config::DEFAULT_AUTO_TRACK_NEW_QUESTS, |pref| pref.0);
    let checkpoint = run.checkpoint();
    let dead_npcs = checkpoint.map_or_else(Vec::new, |save| save.all_dead_npcs(&placements));
    let hostile = checkpoint.is_some_and(|save| save.guards_hostile());
    let checkpoint = checkpoint.map(|save| (&save.journal, &save.discovered_locations));
    let journal = match journal_for_run(
        catalog.clone(),
        *layout,
        checkpoint,
        auto_track,
        &npcs,
        facts,
        &dead_npcs,
        hostile,
    ) {
        Ok(journal) => journal,
        Err(error) => {
            slot.reject(error);
            run.start_fresh();
            commands.remove_resource::<GameAssets>();
            next.set(GameState::Title);
            return;
        }
    };
    let character = gltfs
        .get(&assets.character)
        .expect("the character passed loading validation");
    let (player_animations, enemy_visuals) =
        match crate::body_build::prepare(character, &gltf_meshes, &mut meshes)
            .and_then(|()| prepare_animations(&assets, &gltfs, &clips, &mut graphs))
        {
            Ok(result) => result,
            Err(error) => {
                status.error = Some(error);
                next.set(GameState::Failed);
                return;
            }
        };
    commands.insert_resource(player_animations);
    commands.insert_resource(enemy_visuals);
    let power_scenes = assets.powers.iter().map(|(&power, model)| {
        let model = gltfs
            .get(model)
            .expect("Power models passed loading validation");
        (power, model.scenes[0].clone())
    });
    commands.insert_resource(PowerVisuals(power_scenes.collect()));
    commands.insert_resource(bomb_visuals(&assets, &gltfs));
    commands.insert_resource(journal);
    commands.insert_resource(dialogue_catalog.clone());
    commands.insert_resource(world_rules.clone());
    commands.insert_resource(facts.clone());
    status.spawning = true;
    commands.trigger(crate::world::SpawnWorld);
}

fn bomb_visuals(assets: &GameAssets, gltfs: &Assets<Gltf>) -> BombVisuals {
    let projectiles = BOMB_BURST_MODELS
        .iter()
        .filter_map(|&(item, _)| {
            assets
                .pickups
                .get(&item)
                .and_then(|handle| gltfs.get(handle))
                .map(|model| (item, model.scenes[0].clone()))
        })
        .collect();
    let bursts = assets
        .bomb_bursts
        .iter()
        .map(|(&item, model)| {
            let model = gltfs
                .get(model)
                .expect("Bomb burst models passed loading validation");
            (item, model.scenes[0].clone())
        })
        .collect();
    BombVisuals::new(projectiles, bursts)
}

/// Every cross-catalog reference the loaded quest, dialogue and world
/// rule catalogs borrow, checked in load order so the first broken
/// catalog names itself. A missing locations resource validates
/// location references against none.
fn validate_loaded_references(
    catalog: &QuestCatalog,
    dialogue_catalog: &DialogueCatalog,
    world_rules: &WorldRules,
    npcs: &Npcs,
    shops: &crate::content::Shops,
    items: &Items,
    recipes: &Recipes,
    skills: &Skills,
    powers: &crate::content::Powers,
    facts: &FactCatalog,
    placements: &Placements,
    locations: Option<&crate::content::Locations>,
) -> Result<(), String> {
    let empty = crate::content::Locations::default();
    let locations = locations.unwrap_or(&empty);
    catalog
        .validate_references(npcs, facts, items, placements, locations, powers)
        .map_err(|error| format!("Invalid quest catalog: {error}"))?;
    validate_references(
        catalog,
        dialogue_catalog,
        world_rules,
        npcs,
        shops,
        items,
        recipes,
        skills,
        powers,
        facts,
        locations,
        placements,
    )
}

/// Cross-catalog references the loaded dialogue and world rule catalogs
/// borrow, checked in load order so the first broken catalog names itself.
fn validate_references(
    quests: &QuestCatalog,
    dialogue_catalog: &DialogueCatalog,
    world_rules: &WorldRules,
    npcs: &Npcs,
    shops: &crate::content::Shops,
    items: &Items,
    recipes: &Recipes,
    skills: &Skills,
    powers: &crate::content::Powers,
    facts: &FactCatalog,
    locations: &crate::content::Locations,
    placements: &Placements,
) -> Result<(), String> {
    dialogue_catalog
        .validate_references(DialogueReferences {
            npcs,
            shops,
            items,
            recipes,
            skills,
            powers,
            quests,
            facts,
            locations,
            placements,
        })
        .map_err(|error| format!("Invalid dialogue catalogue: {error}"))?;
    world_rules
        .validate_references(quests, npcs, facts, locations, placements)
        .map_err(|error| format!("Invalid world rule catalog: {error}"))
}

/// Why an appearance model cannot be mounted, once that is known.
fn piece_problem(
    handle: &Handle<Gltf>,
    server: &AssetServer,
    gltfs: &Assets<Gltf>,
) -> Option<String> {
    if let Some(LoadState::Failed(error)) = server.get_load_state(handle.id()) {
        return Some(error.to_string());
    }
    if let Some(RecursiveDependencyLoadState::Failed(error)) =
        server.get_recursive_dependency_load_state(handle.id())
    {
        return Some(error.to_string());
    }
    (server.is_loaded_with_dependencies(handle.id())
        && gltfs
            .get(handle)
            .is_none_or(|model| model.scenes.is_empty()))
    .then(|| "the model is missing its scene".to_owned())
}

/// The first broken growth or marking, naming the asset and an NPC wearing it, if any.
fn piece_error(npcs: &Npcs, problem: impl Fn(AppearancePiece) -> Option<String>) -> Option<String> {
    AppearancePiece::all().find_map(|piece| {
        problem(piece).map(|reason| {
            let wearer = npcs
                .appearance_pieces()
                .find(|&(_, worn)| worn == piece)
                .map(|(id, _)| format!("NPC {} ", id.key()))
                .unwrap_or_default();
            format!(
                "{wearer}appearance {}: could not load {}: {reason}",
                piece.key(),
                piece.model_path()
            )
        })
    })
}

#[cfg(test)]
#[test]
fn a_broken_appearance_model_is_reported_with_its_asset_and_any_wearer() {
    let worn = crate::content::test_npcs();
    let mut unworn = worn.clone();
    unworn.clear_appearances();
    let (id, broken) = worn
        .appearance_pieces()
        .next()
        .expect("the catalog authors a piece");
    let report = |npcs: &Npcs| {
        piece_error(npcs, |piece| {
            (piece == broken).then(|| "missing".to_owned())
        })
        .expect("a broken model is an error")
    };
    assert!(report(&worn).contains(id.key()) && report(&worn).contains(broken.model_path()));
    assert!(!report(&unworn).contains("NPC") && report(&unworn).contains(broken.model_path()));
    assert_eq!(piece_error(&worn, |_| None), None);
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

#[cfg(test)]
fn shipped_quest_catalog() -> QuestCatalog {
    crate::content::composition::shipped()
}

#[cfg(test)]
#[test]
fn fresh_run_honors_auto_track_before_session_start_quests_settle() {
    let journal = journal_for_run(
        shipped_quest_catalog(),
        WorldLayout::Campaign,
        None,
        false,
        &crate::content::test_npcs(),
        &crate::content::composition::shipped(),
        &[],
        false,
    )
    .expect("fresh journal builds");
    assert!(!journal.auto_track_enabled());
    assert!(journal.status(crate::quest::LAST_LIGHT).is_some());
    assert!(
        journal.tracked_quests().is_empty(),
        "auto-track off before the run leaves session-start quests untracked"
    );

    let journal = journal_for_run(
        shipped_quest_catalog(),
        WorldLayout::Campaign,
        None,
        true,
        &crate::content::test_npcs(),
        &crate::content::composition::shipped(),
        &[],
        false,
    )
    .expect("fresh journal builds");
    assert!(journal.auto_track_enabled());
    assert!(
        journal.is_tracked(crate::quest::LAST_LIGHT),
        "session-start quests join the tracked list when auto-tracking is on"
    );
}

#[cfg(test)]
#[test]
fn restored_run_applies_auto_track_only_after_load_time_discovery_syncs() {
    let saved = crate::quest::test_journal().snapshot();
    let discovered = DiscoveredLocations(std::collections::BTreeSet::from([
        crate::worm_nest::LOCATION_ID,
    ]));
    for (preference, expected_flag) in [(true, true), (false, false)] {
        let mut journal = journal_for_run(
            shipped_quest_catalog(),
            WorldLayout::Campaign,
            Some((&saved, &discovered)),
            preference,
            &crate::content::test_npcs(),
            &crate::content::composition::shipped(),
            &[],
            false,
        )
        .expect("restored journal builds");
        assert_eq!(journal.auto_track_enabled(), expected_flag);
        assert!(
            journal.is_location_discovered(crate::worm_nest::LOCATION_ID),
            "the load-time discovery sync still mirrors the discovery"
        );
        assert!(
            journal
                .status(crate::quest::QuestId::new("worm_nest"))
                .is_some()
        );
        assert!(
            journal.is_tracked(crate::quest::LAST_LIGHT),
            "the saved tracked list survives loading"
        );
        assert!(
            !journal.is_tracked(crate::quest::QuestId::new("worm_nest")),
            "starting during restore must not auto-track the quest, tracked: {:?}",
            journal.tracked_quests()
        );
        journal.sync_discovered_locations([crate::content::ContentId::new("overlook")]);
        assert_eq!(
            journal.is_tracked(crate::quest::QuestId::new("auditor_meeting")),
            expected_flag,
            "only future activations after loading honor the preference"
        );
    }
}

/// Checkpoint deaths seed the restored journal before discoveries
/// settle, so a discovery cannot start a quest whose dependency is
/// already dead in the checkpoint.
#[cfg(test)]
#[test]
fn restored_discoveries_do_not_start_quests_whose_dependency_is_dead() {
    let saved = crate::quest::test_journal().snapshot();
    let discovered = DiscoveredLocations(std::collections::BTreeSet::from([
        crate::content::ContentId::new("overlook"),
    ]));
    let journal = journal_for_run(
        shipped_quest_catalog(),
        WorldLayout::Campaign,
        Some((&saved, &discovered)),
        true,
        &crate::content::test_npcs(),
        &crate::content::composition::shipped(),
        &[NpcId::Auditor],
        false,
    )
    .expect("restored journal builds");
    assert!(journal.is_npc_dead(NpcId::Auditor));
    assert!(
        journal.is_location_discovered(crate::content::ContentId::new("overlook")),
        "the discovery still mirrors on load"
    );
    assert_eq!(
        journal.status(crate::quest::QuestId::new("auditor_meeting")),
        None,
        "a quest depending on the dead auditor must not start from the discovery"
    );
}

/// Checkpoint hostility seeds the restored journal before deaths
/// and discoveries settle, so a declared quest whose acceptance
/// fact was recorded while hostile stays untaken through restore
/// settlement — and starts once, when the alarm clears.
#[cfg(test)]
#[test]
fn restored_hostile_checkpoint_keeps_declared_quest_untaken_until_clear() {
    let mut staged = crate::quest::test_journal();
    staged.sync_guard_hostility(true);
    staged.record_fact(crate::quest::FactId::new("accepted_find_your_footing"));
    assert_eq!(
        staged.status(crate::quest::FIND_YOUR_FOOTING),
        None,
        "acceptance while hostile stays untaken"
    );
    let saved = staged.snapshot();
    let discovered = DiscoveredLocations(std::collections::BTreeSet::from([
        crate::content::ContentId::new("nivalis"),
    ]));
    let mut journal = journal_for_run(
        shipped_quest_catalog(),
        WorldLayout::Campaign,
        Some((&saved, &discovered)),
        true,
        &crate::content::test_npcs(),
        &crate::content::composition::shipped(),
        &[],
        true,
    )
    .expect("restored journal builds");
    assert!(journal.guard_hostile());
    assert_eq!(
        journal.status(crate::quest::FIND_YOUR_FOOTING),
        None,
        "restore settlement must not start the declared quest while hostile"
    );
    journal.sync_guard_hostility(false);
    assert_eq!(
        journal.status(crate::quest::FIND_YOUR_FOOTING),
        Some(crate::quest::QuestStatus::Active),
        "clearing the alarm starts it exactly once"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{PowerTargeting, test_powers};

    /// A Power missing here would still hit, but invisibly.
    #[test]
    fn every_outward_power_has_a_model() {
        let powers = test_powers();
        for id in powers.ids() {
            let targeting = powers.get(id).expect("listed Power").targeting;
            let inward = matches!(
                targeting,
                PowerTargeting::SelfHeal { .. }
                    | PowerTargeting::SelfStamina { .. }
                    | PowerTargeting::SelfStatus { .. }
            );
            if !inward {
                assert!(POWER_MODELS.iter().any(|&(power, _)| power == id), "{id}");
            }
        }
    }
}
