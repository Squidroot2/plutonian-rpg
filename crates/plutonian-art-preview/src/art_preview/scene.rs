use super::{
    fail, ground,
    pose::{SampledPose, filmstrip_times},
    recipe::{ACTOR_ORIGIN, Companion, Effect, Filmstrip, Mount, Pose, Shot, model_path},
};
use bevy::{
    asset::{AssetPath, LoadState, RecursiveDependencyLoadState},
    gltf::Gltf,
    mesh::morph::MorphWeights,
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use plutonian_rpg::runtime::{
    body_build,
    content::{BARE_MARKING_FIT, BodyBuild, marking_fit},
    inventory::PICKUP_GROUND_CLEARANCE_M,
    loading::{CHARACTER_MODEL, OUTPOST_COLLISION_MODEL, OUTPOST_MODEL, PendingScene, scene_ready},
    storage::{RACK_POSITION, rack_display_transform},
};
use std::collections::BTreeMap;

/// Marker on transient per-shot entities despawned between jobs in a multi-shot run.
#[derive(Component)]
pub(super) struct ShotEntity;

/// Marker on the persistent Outpost visual scene root so lighting presets can toggle its visibility.
#[derive(Component)]
pub(super) struct OutpostVisual;

/// Scrubbed animation targets for an active filmstrip capture.
#[derive(Resource, Default)]
pub(super) struct FilmstripPlayback {
    pub players: Vec<Entity>,
    pub node: Option<AnimationNodeIndex>,
    pub times: Vec<f32>,
}

impl FilmstripPlayback {
    pub(super) fn clear(&mut self) {
        self.players.clear();
        self.node = None;
        self.times.clear();
    }
}

/// Seek every recorded filmstrip animation player to the requested frame index.
pub(super) fn seek_filmstrip(
    playback: &FilmstripPlayback,
    frame_index: usize,
    players: &mut Query<&mut AnimationPlayer>,
) {
    let Some(node) = playback.node else {
        return;
    };
    let Some(&time) = playback.times.get(frame_index) else {
        return;
    };
    for &entity in &playback.players {
        if let Ok(mut player) = players.get_mut(entity) {
            player.play(node).pause().set_seek_time(time);
        }
    }
}

#[derive(Resource, Default)]
pub(super) struct LoadQueue(Vec<(Scene, Placement)>);

enum Placement {
    OutpostVisual,
    Floor,
    ShotFixed(Transform),
    ShotUnder(Entity, Transform),
}

impl LoadQueue {
    /// Queue persistent Outpost environment roots once per boot.
    pub(super) fn new_environment(
        server: &AssetServer,
        needs_outpost: bool,
        needs_floor: bool,
    ) -> Self {
        let mut roots = Vec::new();
        if needs_outpost {
            roots.push((
                Scene::load(server, OUTPOST_MODEL, None),
                Placement::OutpostVisual,
            ));
        }
        if needs_floor {
            roots.push((
                Scene::load(server, OUTPOST_COLLISION_MODEL, None),
                Placement::Floor,
            ));
        }
        Self(roots)
    }

    /// Queue the subject and companion scenes for one shot.
    pub(super) fn enqueue_shot(
        &mut self,
        server: &AssetServer,
        model: &str,
        shot: Shot,
        filmstrip: Option<Filmstrip>,
        ground_anchor: Option<Entity>,
    ) -> Result<(), String> {
        let gear = |effects| {
            (!shot.hide_model)
                .then(|| Scene::from_recipe(server, model, None, effects))
                .transpose()
        };
        match shot.mount {
            Mount::Interior => {
                self.0.push((
                    Scene::load(server, model_path(model)?, None),
                    Placement::ShotFixed(Transform::IDENTITY),
                ));
            }
            Mount::Actor => {
                let mut actor = Scene::load(server, CHARACTER_MODEL, shot.pose);
                actor.build = shot.build;
                actor.filmstrip = filmstrip;
                actor.attach_effects(server, shot.effects)?;
                self.0.push((
                    actor,
                    Placement::ShotFixed(Transform::from_translation(ACTOR_ORIGIN)),
                ));
            }
            Mount::Rack => {
                if let Some(gear) = gear(shot.effects)? {
                    let mount =
                        Transform::from_translation(RACK_POSITION) * rack_display_transform(0);
                    self.0.push((gear, Placement::ShotFixed(mount)));
                }
            }
            Mount::Socket(socket) => {
                let mut actor = Scene::load(server, CHARACTER_MODEL, shot.pose);
                actor.build = shot.build;
                actor.filmstrip = filmstrip;
                if let Some(gear) = gear(shot.effects)? {
                    actor
                        .mounts
                        .extend(shot.extra_sockets.into_iter().map(|socket| Attachment {
                            socket,
                            transform: Transform::IDENTITY,
                            scene: Scene {
                                model: gear.model.clone(),
                                pose: None,
                                filmstrip: None,
                                build: BodyBuild::Neutral,
                                fit: None,
                                mounts: Vec::new(),
                                node_rotations: BTreeMap::new(),
                            },
                        }));
                    actor.mounts.push(Attachment {
                        socket,
                        transform: Transform::IDENTITY,
                        scene: gear,
                    });
                }
                self.0.push((
                    actor,
                    Placement::ShotFixed(Transform::from_translation(ACTOR_ORIGIN)),
                ));
            }
            Mount::Ground => {
                if let Some(gear) = gear(shot.effects)? {
                    let anchor = ground_anchor.expect("a Ground shot has a placement anchor");
                    let transform =
                        Transform::from_translation(Vec3::Y * PICKUP_GROUND_CLEARANCE_M);
                    self.0.push((gear, Placement::ShotUnder(anchor, transform)));
                }
            }
            Mount::Creature => {
                let mut creature = Scene::from_recipe(server, model, shot.pose, shot.effects)?;
                creature.filmstrip = filmstrip;
                let anchor = ground_anchor.expect("a Creature shot has a placement anchor");
                let height = shot.framing.unwrap_or_default().origin_height_m;
                let transform = Transform::from_translation(Vec3::Y * height);
                self.0
                    .push((creature, Placement::ShotUnder(anchor, transform)));
            }
        }
        for companion in shot.companions {
            let transform = companion.transform();
            let scene = Scene::from_companion(server, companion)?;
            self.0.push((scene, Placement::ShotFixed(transform)));
        }
        Ok(())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Component)]
struct Scene {
    model: Handle<Gltf>,
    pose: Option<Pose>,
    filmstrip: Option<Filmstrip>,
    build: BodyBuild,
    fit: Option<String>,
    mounts: Vec<Attachment>,
    node_rotations: BTreeMap<String, [f32; 3]>,
}

struct Attachment {
    socket: String,
    transform: Transform,
    scene: Scene,
}

impl Scene {
    fn load(server: &AssetServer, path: impl Into<AssetPath<'static>>, pose: Option<Pose>) -> Self {
        Self {
            model: server.load(path),
            pose,
            filmstrip: None,
            build: BodyBuild::Neutral,
            fit: None,
            mounts: Vec::new(),
            node_rotations: BTreeMap::new(),
        }
    }

    fn from_companion(server: &AssetServer, companion: Companion) -> Result<Self, String> {
        let mut scene = Self::load(
            server,
            model_path(&companion.model)?,
            companion.pose.map(Pose::from),
        );
        scene.build = companion.build;
        scene.node_rotations = companion.node_rotations;
        scene.attach_effects(server, companion.effects)?;
        Ok(scene)
    }

    fn from_recipe(
        server: &AssetServer,
        model: &str,
        pose: Option<Pose>,
        effects: Vec<Effect>,
    ) -> Result<Self, String> {
        let mut scene = Self::load(server, model_path(model)?, pose);
        scene.attach_effects(server, effects)?;
        Ok(scene)
    }

    fn attach_effects(&mut self, server: &AssetServer, effects: Vec<Effect>) -> Result<(), String> {
        for effect in effects {
            let transform = effect.transform()?;
            let mut scene = Self::load(
                server,
                model_path(&effect.model)?,
                effect.pose.map(Pose::from),
            );
            scene.fit = effect.fit;
            self.mounts.push(Attachment {
                transform,
                socket: effect.socket,
                scene,
            });
        }
        Ok(())
    }

    fn ready(&self, server: &AssetServer) -> Result<bool, String> {
        let id = self.model.id();
        if let LoadState::Failed(error) = server.load_state(id) {
            return Err(format!("Could not load {}: {error}", self.label()));
        }
        if let RecursiveDependencyLoadState::Failed(error) =
            server.recursive_dependency_load_state(id)
        {
            return Err(format!(
                "Could not load dependencies of {}: {error}",
                self.label()
            ));
        }
        self.mounts
            .iter()
            .try_fold(server.is_loaded_with_dependencies(id), |ready, mount| {
                Ok(mount.scene.ready(server)? && ready)
            })
    }

    fn label(&self) -> String {
        self.model
            .path()
            .map_or_else(|| "GLB".into(), ToString::to_string)
    }

    fn spawn(
        self,
        commands: &mut Commands,
        models: &Assets<Gltf>,
        transform: Transform,
        parent: Option<Entity>,
    ) -> Result<Entity, String> {
        let world = models
            .get(&self.model)
            .and_then(|model| {
                model
                    .default_scene
                    .as_ref()
                    .or_else(|| model.scenes.first())
            })
            .ok_or_else(|| format!("{} has no scene", self.label()))?;
        let mut entity =
            commands.spawn((WorldAssetRoot(world.clone()), transform, PendingScene, self));
        if let Some(parent) = parent {
            entity.insert(ChildOf(parent));
        }
        entity.observe(attach_and_pose).observe(scene_ready);
        Ok(entity.id())
    }
}

pub(super) fn spawn_loaded_scenes(
    mut queue: ResMut<LoadQueue>,
    server: Res<AssetServer>,
    models: Res<Assets<Gltf>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    if queue.is_empty() {
        return;
    }
    let ready = queue.0.iter().try_fold(true, |ready, (scene, _)| {
        Ok::<_, String>(scene.ready(&server)? && ready)
    });
    match ready {
        Ok(true) => {
            for (scene, placement) in queue.0.drain(..) {
                let (transform, parent, kind) = match placement {
                    Placement::OutpostVisual => (Transform::IDENTITY, None, RootKind::Outpost),
                    Placement::Floor => (Transform::IDENTITY, None, RootKind::Floor),
                    Placement::ShotFixed(transform) => (transform, None, RootKind::Shot),
                    Placement::ShotUnder(anchor, transform) => {
                        (transform, Some(anchor), RootKind::Shot)
                    }
                };
                match scene.spawn(&mut commands, &models, transform, parent) {
                    Ok(entity) => match kind {
                        RootKind::Outpost => {
                            commands.entity(entity).insert(OutpostVisual);
                        }
                        RootKind::Floor => ground::mark_floor(&mut commands, entity),
                        RootKind::Shot => {
                            commands.entity(entity).insert(ShotEntity);
                        }
                    },
                    Err(error) => {
                        fail(&mut exit, error);
                        return;
                    }
                }
            }
        }
        Ok(false) => (),
        Err(error) => fail(&mut exit, error),
    }
}

enum RootKind {
    Outpost,
    Floor,
    Shot,
}

fn attach_and_pose(
    ready: On<WorldInstanceReady>,
    mut scenes: Query<&mut Scene>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut transforms: Query<&mut Transform>,
    models: Res<Assets<Gltf>>,
    clips: Res<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut players: Query<&mut AnimationPlayer>,
    mut morphs: Query<&mut MorphWeights>,
    meshes: Res<Assets<Mesh>>,
    mut playback: Option<ResMut<FilmstripPlayback>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(mut scene) = scenes.get_mut(ready.entity) else {
        return;
    };
    let descendants =
        || std::iter::once(ready.entity).chain(children.iter_descendants(ready.entity));
    let filmstrip = scene.filmstrip.take();
    if let Some(pose) = scene.pose.take()
        && let Err(error) = pose_scene(
            &scene,
            &pose,
            filmstrip,
            descendants(),
            &models,
            &clips,
            &mut graphs,
            &mut players,
            playback.as_deref_mut(),
            &mut commands,
        )
    {
        fail(&mut exit, error);
        return;
    }
    if scene.build != BodyBuild::Neutral
        && !body_build::apply(scene.build, descendants(), &mut morphs, &meshes)
    {
        fail(
            &mut exit,
            format_args!("{} has no body builds", scene.label()),
        );
        return;
    }
    if let Err(error) = apply_node_rotations(&scene, descendants(), &names, &mut transforms) {
        fail(&mut exit, error);
        return;
    }
    let worn = scene.fit.as_deref().unwrap_or(BARE_MARKING_FIT);
    for entity in descendants() {
        if names
            .get(entity)
            .is_ok_and(|name| marking_fit(name).is_some_and(|fit| fit != worn))
        {
            commands.entity(entity).insert(Visibility::Hidden);
        }
    }
    for attachment in std::mem::take(&mut scene.mounts) {
        let Some(socket) = descendants().find(|entity| {
            names
                .get(*entity)
                .is_ok_and(|name| name.as_str() == attachment.socket)
        }) else {
            fail(
                &mut exit,
                format_args!("{} has no socket {:?}", scene.label(), attachment.socket),
            );
            return;
        };
        if let Err(error) =
            attachment
                .scene
                .spawn(&mut commands, &models, attachment.transform, Some(socket))
        {
            fail(&mut exit, error);
            return;
        }
    }
}

fn pose_scene(
    scene: &Scene,
    pose: &Pose,
    filmstrip: Option<Filmstrip>,
    descendants: impl Iterator<Item = Entity>,
    models: &Assets<Gltf>,
    clips: &Assets<AnimationClip>,
    graphs: &mut Assets<AnimationGraph>,
    players: &mut Query<&mut AnimationPlayer>,
    playback: Option<&mut FilmstripPlayback>,
    commands: &mut Commands,
) -> Result<(), String> {
    let model = models
        .get(&scene.model)
        .expect("the posed scene's glTF remains loaded while it is mounted");
    let sampled = SampledPose::new(pose, model, &scene.label(), clips)?;
    let strip_times = filmstrip
        .map(|strip| filmstrip_times(sampled.scrub_duration, strip))
        .transpose()?;
    let graph = graphs.add(sampled.graph);
    let mut posed_players = Vec::new();
    for entity in descendants {
        if let Ok(mut player) = players.get_mut(entity) {
            for (node, time) in std::iter::once(sampled.base).chain(sampled.overlay) {
                let seek_time = if node == sampled.scrub_node
                    && let Some(times) = &strip_times
                {
                    times[0]
                } else {
                    time
                };
                player.play(node).pause().set_seek_time(seek_time);
            }
            commands
                .entity(entity)
                .insert(AnimationGraphHandle(graph.clone()));
            posed_players.push(entity);
        }
    }
    if posed_players.is_empty() {
        return Err(format!(
            "The scene in {} has no animation player",
            scene.label()
        ));
    }
    if let (Some(times), Some(playback)) = (strip_times, playback) {
        playback.players = posed_players;
        playback.node = Some(sampled.scrub_node);
        playback.times = times;
    }
    Ok(())
}

/// Replace each named node's local rotation with its Euler `XYZ` degrees.
/// Runs in the `WorldInstanceReady` observer, so the rotation is in place
/// before `PendingScene` clears and the capture settles.
fn apply_node_rotations(
    scene: &Scene,
    descendants: impl Iterator<Item = Entity>,
    names: &Query<&Name>,
    transforms: &mut Query<&mut Transform>,
) -> Result<(), String> {
    if scene.node_rotations.is_empty() {
        return Ok(());
    }
    let descendants: Vec<Entity> = descendants.collect();
    for (node, euler) in &scene.node_rotations {
        let Some(entity) = descendants.iter().find(|entity| {
            names
                .get(**entity)
                .is_ok_and(|name| name.as_str() == node.as_str())
        }) else {
            return Err(format!("{} has no node {node:?}", scene.label()));
        };
        let mut transform = transforms
            .get_mut(*entity)
            .map_err(|_| format!("{} node {node:?} has no transform", scene.label()))?;
        let [x, y, z] = *euler;
        transform.rotation = Quat::from_euler(
            EulerRot::XYZ,
            x.to_radians(),
            y.to_radians(),
            z.to_radians(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art_preview::recipe;
    use plutonian_game::test_app;

    fn plan_single(path: &str, name: &str) -> (String, Shot) {
        let mut preview = recipe::plan([path, name].map(Into::into)).expect("checked-in shot");
        let job = preview.jobs.remove(0);
        (job.model, job.shot)
    }

    #[test]
    fn interior_mount_loads_only_the_recipe_model_at_the_identity() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../..",
            "/docs/contributing/previews/worm-nest-interior.ron"
        );
        for name in ["gallery-north", "gallery-south"] {
            let preview = recipe::plan([path, name].map(Into::into)).expect("checked-in interior");
            assert!(!preview.needs_outpost());
            assert!(!preview.needs_floor());
            let (model, shot) = plan_single(path, name);
            let mut app = test_app::app();
            let anchor = ground::stage(&mut app, false);
            assert!(anchor.is_none(), "an interior shot stages no floor anchor");
            let mut queue =
                LoadQueue::new_environment(app.world().resource::<AssetServer>(), false, false);
            queue
                .enqueue_shot(
                    app.world().resource::<AssetServer>(),
                    &model,
                    shot,
                    None,
                    anchor,
                )
                .expect("interior preview loads");
            assert_eq!(queue.0.len(), 1, "an interior shot queues one root");
            let (scene, placement) = &queue.0[0];
            assert!(
                scene.label().contains("worm_nest_interior"),
                "the sole queued root is the recipe model, not the Outpost"
            );
            assert!(
                matches!(placement, Placement::ShotFixed(transform) if *transform == Transform::IDENTITY),
                "the interior model sits at the identity"
            );
        }
    }

    #[test]
    fn actor_companion_is_queued_relative_to_the_actor_origin() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../..",
            "/docs/contributing/previews/pet-vellik.ron"
        );
        let (_, expected_shot) = plan_single(path, "contact");
        let expected = expected_shot
            .companions
            .first()
            .expect("the petting shot stages a companion");
        let expected_transform = expected.transform();
        let expected_rotations = expected.node_rotations.clone();
        let (model, shot) = plan_single(path, "contact");
        let mut app = test_app::app();
        let anchor = ground::stage(&mut app, false);
        assert!(anchor.is_none(), "an actor shot stages no floor anchor");
        let mut queue =
            LoadQueue::new_environment(app.world().resource::<AssetServer>(), true, false);
        queue
            .enqueue_shot(
                app.world().resource::<AssetServer>(),
                &model,
                shot,
                None,
                anchor,
            )
            .expect("petting preview loads");
        let (scene, _) = queue
            .0
            .iter()
            .find(|(_, placement)| {
                matches!(placement, Placement::ShotFixed(transform) if *transform == expected_transform)
            })
            .expect("the companion is queued at its recipe transform");
        assert_eq!(
            scene.node_rotations, expected_rotations,
            "the companion node rotations are queued for the ready scene"
        );

        let posed_recipe = "#![enable(implicit_some)] (mount: Actor, companions: [(model: \"plutonian\", offset: (1.0, 0.0, 0.0), pose: (clip: \"Idle\", frame: 3))])";
        let expected_shot: Shot =
            ron::from_str(posed_recipe).expect("syntactically valid posed companion shot");
        let expected = expected_shot
            .companions
            .first()
            .expect("the posed fixture stages a companion");
        let expected_transform = expected.transform();
        let expected_pose = expected
            .pose
            .as_ref()
            .expect("the posed fixture names a clip");
        let (expected_clip, expected_frame) = (expected_pose.clip.clone(), expected_pose.frame);
        let posed: Shot =
            ron::from_str(posed_recipe).expect("syntactically valid posed companion shot");
        let mut queue = LoadQueue::default();
        queue
            .enqueue_shot(
                app.world().resource::<AssetServer>(),
                &model,
                posed,
                None,
                None,
            )
            .expect("posed companion preview loads");
        let (scene, _) = queue
            .0
            .iter()
            .find(|(_, placement)| {
                matches!(placement, Placement::ShotFixed(transform) if *transform == expected_transform)
            })
            .expect("the posed companion is queued at its recipe transform");
        let pose = scene.pose.as_ref().expect("the companion pose is queued");
        assert_eq!(pose.clip, expected_clip);
        assert_eq!(pose.frame, expected_frame);
    }

    #[test]
    fn companion_node_rotation_leans_the_named_node_after_scene_ready() {
        let mut app = test_app::app();
        app.init_asset::<StandardMaterial>();
        app.finish();
        app.cleanup();
        let vellik: Handle<Gltf> = app
            .world()
            .resource::<AssetServer>()
            .load("models/vellik.glb");
        test_app::step_until(&mut app, 10_000, |world| {
            world
                .resource::<AssetServer>()
                .is_loaded_with_dependencies(&vellik)
        });
        let root = app
            .world_mut()
            .resource_scope(|world, models: Mut<Assets<Gltf>>| {
                Scene {
                    model: vellik.clone(),
                    pose: None,
                    filmstrip: None,
                    build: BodyBuild::Neutral,
                    fit: None,
                    mounts: Vec::new(),
                    node_rotations: BTreeMap::from([("Vellik Crown".to_owned(), [15.0, 0.0, 0.0])]),
                }
                .spawn(&mut world.commands(), &models, Transform::IDENTITY, None)
                .expect("vellik scene can be spawned")
            });
        app.world_mut().flush();
        test_app::step_until(&mut app, 20, |world| {
            world.get::<PendingScene>(root).is_none()
        });
        app.update();

        let mut children = app.world_mut().query::<&Children>();
        let world = app.world();
        let children = children.query(world);
        let crown_entity = children
            .iter_descendants(root)
            .find(|entity| {
                world
                    .get::<Name>(*entity)
                    .is_some_and(|name| name.as_str() == "Vellik Crown")
            })
            .expect("the spawned vellik has a crown node");
        let crown = *world
            .get::<Transform>(crown_entity)
            .expect("the crown node has a local transform");
        let expected = Quat::from_rotation_x(15.0_f32.to_radians()) * Vec3::Y;
        assert!(
            (crown.rotation * Vec3::Y).abs_diff_eq(expected, 1e-5),
            "the crown top tilts toward the vellik's local +Z"
        );
    }

    #[test]
    fn filmstrip_seeking_advances_rig_bone_transforms_across_sampled_frames() {
        let mut app = test_app::app();
        app.init_asset::<StandardMaterial>()
            .init_resource::<FilmstripPlayback>();
        app.finish();
        app.cleanup();
        let character: Handle<Gltf> = app.world().resource::<AssetServer>().load(CHARACTER_MODEL);
        test_app::step_until(&mut app, 10_000, |world| {
            world
                .resource::<AssetServer>()
                .is_loaded_with_dependencies(&character)
        });
        let root = app
            .world_mut()
            .resource_scope(|world, models: Mut<Assets<Gltf>>| {
                Scene {
                    model: character.clone(),
                    pose: Some(Pose {
                        clip: "Walk".to_owned(),
                        frame: 0,
                        overlay: None,
                    }),
                    filmstrip: Some(Filmstrip {
                        frames: 5,
                        start_frame: None,
                        end_frame: None,
                    }),
                    build: BodyBuild::Neutral,
                    fit: None,
                    mounts: Vec::new(),
                    node_rotations: BTreeMap::new(),
                }
                .spawn(&mut world.commands(), &models, Transform::IDENTITY, None)
                .expect("character scene spawns")
            });
        app.world_mut().flush();
        test_app::step_until(&mut app, 20, |world| {
            world.get::<PendingScene>(root).is_none()
        });
        app.update();

        let leg_matrix = |app: &mut App| {
            let mut children = app.world_mut().query::<&Children>();
            let world = app.world();
            let children = children.query(world);
            let leg = children
                .iter_descendants(root)
                .find(|entity| {
                    world
                        .get::<Name>(*entity)
                        .is_some_and(|name| name.as_str() == "leg-1")
                })
                .expect("character rig has leg-1");
            world
                .get::<Transform>(leg)
                .expect("leg-1 has transform")
                .to_matrix()
        };

        let frame_zero = leg_matrix(&mut app);
        assert_eq!(app.world().resource::<FilmstripPlayback>().times.len(), 5);

        app.world_mut()
            .resource_scope(|world, playback: Mut<FilmstripPlayback>| {
                let mut players = world.query::<&mut AnimationPlayer>();
                let mut query = players.query_mut(world);
                seek_filmstrip(&playback, 1, &mut query);
            });
        app.update();
        let frame_one = leg_matrix(&mut app);
        assert!(
            !frame_zero.abs_diff_eq(frame_one, 1e-4),
            "seeking to the next filmstrip frame must advance the posed bone transform"
        );
    }

    #[test]
    fn power_cast_layer_replaces_both_arms_over_walk() {
        assert_layered_shot(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../..",
                "/docs/contributing/previews/powers.ron"
            ),
            "cast-walk",
            &[
                "arm-1",
                "forearm-1",
                "sword_grip_right",
                "arm1",
                "forearm1",
                "sword_grip_left",
            ],
            &["leg-1", "leg1", "spine"],
        );
    }

    fn assert_layered_shot(
        recipe_path: &str,
        shot_name: &str,
        overlay_bones: &[&str],
        base_bones: &[&str],
    ) {
        let (_, shot) = plan_single(recipe_path, shot_name);
        let layered_pose = shot.pose.expect("layered actor pose");
        let base_pose = Pose {
            clip: layered_pose.clip.clone(),
            frame: layered_pose.frame,
            overlay: None,
        };
        let overlay_sample = layered_pose.overlay.as_ref().expect("overlay clip sample");
        let overlay_pose = Pose {
            clip: overlay_sample.clip.clone(),
            frame: overlay_sample.frame,
            overlay: None,
        };

        let mut app = test_app::app();
        app.init_asset::<StandardMaterial>();
        app.finish();
        app.cleanup();
        let character: Handle<Gltf> = app.world().resource::<AssetServer>().load(CHARACTER_MODEL);
        test_app::step_until(&mut app, 10_000, |world| {
            world
                .resource::<AssetServer>()
                .is_loaded_with_dependencies(&character)
        });
        let roots = app
            .world_mut()
            .resource_scope(|world, models: Mut<Assets<Gltf>>| {
                [base_pose, overlay_pose, layered_pose].map(|pose| {
                    Scene {
                        model: character.clone(),
                        pose: Some(pose),
                        filmstrip: None,
                        build: BodyBuild::Neutral,
                        fit: None,
                        mounts: Vec::new(),
                        node_rotations: BTreeMap::new(),
                    }
                    .spawn(&mut world.commands(), &models, Transform::IDENTITY, None)
                    .expect("character scene can be spawned")
                })
            });
        app.world_mut().flush();
        test_app::step_until(&mut app, 20, |world| {
            roots
                .iter()
                .all(|root| world.get::<PendingScene>(*root).is_none())
        });
        app.update();

        let mut children = app.world_mut().query::<&Children>();
        let world = app.world();
        let children = children.query(world);
        let transforms = |name| {
            roots.map(|root| {
                let entity = children
                    .iter_descendants(root)
                    .find(|entity| {
                        world
                            .get::<Name>(*entity)
                            .is_some_and(|n| n.as_str() == name)
                    })
                    .expect("the rig has the named bone");
                world
                    .get::<Transform>(entity)
                    .expect("the bone has a local transform")
                    .to_matrix()
            })
        };
        for &name in overlay_bones {
            let [base, overlay, layered] = transforms(name);
            assert!(layered.abs_diff_eq(overlay, 1e-5), "{name} follows overlay");
            assert!(!layered.abs_diff_eq(base, 1e-5), "{name} discards gait");
        }
        for &name in base_bones {
            let [base, _, layered] = transforms(name);
            assert!(layered.abs_diff_eq(base, 1e-5), "{name} follows gait");
        }
    }
}
