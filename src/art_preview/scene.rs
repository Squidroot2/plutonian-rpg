use super::{
    fail, ground,
    pose::SampledPose,
    recipe::{ACTOR_ORIGIN, Effect, Mount, Pose, Shot, model_path},
};
use crate::{
    loading::{CHARACTER_MODEL, OUTPOST_COLLISION_MODEL, OUTPOST_MODEL, PendingScene, scene_ready},
    storage::{RACK_POSITION, rack_display_transform},
};
use bevy::{
    asset::{AssetPath, LoadState, RecursiveDependencyLoadState},
    gltf::Gltf,
    prelude::*,
    world_serialization::WorldInstanceReady,
};

#[derive(Resource)]
pub(super) struct LoadQueue(Vec<(Scene, Placement)>);

enum Placement {
    Fixed(Transform),
    Under(Entity, Transform),
    Floor,
}

impl LoadQueue {
    pub(super) fn new(
        server: &AssetServer,
        model: &str,
        shot: Shot,
        ground_anchor: Option<Entity>,
    ) -> Result<Self, String> {
        // An Interior shot stages only its own model, at the identity,
        // with no Outpost visuals or collision floor behind it.
        let interior = matches!(shot.mount, Mount::Interior);
        let mut roots = if interior {
            vec![(
                Scene::load(server, model_path(model)?, None),
                Placement::Fixed(Transform::IDENTITY),
            )]
        } else {
            vec![(
                Scene::load(server, OUTPOST_MODEL, None),
                Placement::Fixed(Transform::IDENTITY),
            )]
        };
        if !interior && ground_anchor.is_some() {
            roots.push((
                Scene::load(server, OUTPOST_COLLISION_MODEL, None),
                Placement::Floor,
            ));
        }
        let gear = |effects| {
            (!shot.hide_model)
                .then(|| Scene::from_recipe(server, model, None, effects))
                .transpose()
        };
        match shot.mount {
            Mount::Actor => {
                let mut actor = Scene::load(server, CHARACTER_MODEL, shot.pose);
                actor.attach_effects(server, shot.effects)?;
                roots.push((
                    actor,
                    Placement::Fixed(Transform::from_translation(ACTOR_ORIGIN)),
                ));
            }
            Mount::Rack => {
                if let Some(gear) = gear(shot.effects)? {
                    let mount =
                        Transform::from_translation(RACK_POSITION) * rack_display_transform(0);
                    roots.push((gear, Placement::Fixed(mount)));
                }
            }
            Mount::Socket(socket) => {
                let mut actor = Scene::load(server, CHARACTER_MODEL, shot.pose);
                if let Some(gear) = gear(shot.effects)? {
                    actor
                        .mounts
                        .extend(shot.extra_sockets.into_iter().map(|socket| Attachment {
                            socket,
                            transform: Transform::IDENTITY,
                            scene: Scene {
                                model: gear.model.clone(),
                                pose: None,
                                mounts: Vec::new(),
                            },
                        }));
                    actor.mounts.push(Attachment {
                        socket,
                        transform: Transform::IDENTITY,
                        scene: gear,
                    });
                }
                roots.push((
                    actor,
                    Placement::Fixed(Transform::from_translation(ACTOR_ORIGIN)),
                ));
            }
            Mount::Ground => {
                if let Some(gear) = gear(shot.effects)? {
                    let anchor = ground_anchor.expect("a Ground shot has a placement anchor");
                    roots.push((gear, Placement::Under(anchor, Transform::IDENTITY)));
                }
            }
            Mount::Creature => {
                let creature = Scene::from_recipe(server, model, shot.pose, shot.effects)?;
                let anchor = ground_anchor.expect("a Creature shot has a placement anchor");
                let height = shot.framing.unwrap_or_default().origin_height_m;
                let transform = Transform::from_translation(Vec3::Y * height);
                roots.push((creature, Placement::Under(anchor, transform)));
            }
            // The interior root above is the whole shot.
            Mount::Interior => {}
        }
        Ok(Self(roots))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Component)]
struct Scene {
    model: Handle<Gltf>,
    pose: Option<Pose>,
    mounts: Vec<Attachment>,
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
            mounts: Vec::new(),
        }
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
            self.mounts.push(Attachment {
                transform: effect.transform()?,
                socket: effect.socket,
                scene: Self::load(
                    server,
                    model_path(&effect.model)?,
                    effect.pose.map(Pose::from),
                ),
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
                let (transform, parent) = match placement {
                    Placement::Fixed(transform) => (transform, None),
                    Placement::Under(anchor, transform) => (transform, Some(anchor)),
                    Placement::Floor => (Transform::IDENTITY, None),
                };
                match scene.spawn(&mut commands, &models, transform, parent) {
                    Ok(entity) if matches!(placement, Placement::Floor) => {
                        ground::mark_floor(&mut commands, entity);
                    }
                    Ok(_) => (),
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

fn attach_and_pose(
    ready: On<WorldInstanceReady>,
    mut scenes: Query<&mut Scene>,
    children: Query<&Children>,
    names: Query<&Name>,
    models: Res<Assets<Gltf>>,
    clips: Res<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut players: Query<&mut AnimationPlayer>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(mut scene) = scenes.get_mut(ready.entity) else {
        return;
    };
    let descendants =
        || std::iter::once(ready.entity).chain(children.iter_descendants(ready.entity));
    if let Some(pose) = scene.pose.take()
        && let Err(error) = pose_scene(
            &scene,
            &pose,
            descendants(),
            &models,
            &clips,
            &mut graphs,
            &mut players,
            &mut commands,
        )
    {
        fail(&mut exit, error);
        return;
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
    descendants: impl Iterator<Item = Entity>,
    models: &Assets<Gltf>,
    clips: &Assets<AnimationClip>,
    graphs: &mut Assets<AnimationGraph>,
    players: &mut Query<&mut AnimationPlayer>,
    commands: &mut Commands,
) -> Result<(), String> {
    let model = models
        .get(&scene.model)
        .expect("the posed scene's glTF remains loaded while it is mounted");
    let sampled = SampledPose::new(pose, model, &scene.label(), clips)?;
    let graph = graphs.add(sampled.graph);
    let mut posed = false;
    for entity in descendants {
        if let Ok(mut player) = players.get_mut(entity) {
            for (node, time) in std::iter::once(sampled.base).chain(sampled.overlay) {
                player.play(node).pause().set_seek_time(time);
            }
            commands
                .entity(entity)
                .insert(AnimationGraphHandle(graph.clone()));
            posed = true;
        }
    }
    if !posed {
        return Err(format!(
            "The scene in {} has no animation player",
            scene.label()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{art_preview::recipe, headless, terrain::walkable_height, weapon::ATTACK_CLIP_FPS};
    use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
    use bevy::{animation::graph::AnimationNodeType, ecs::system::RunSystemOnce, gltf::GltfNode};

    #[test]
    fn creature_mount_samples_its_own_clip_at_the_requested_height() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/contributing/previews/ice-worm.ron"
        );
        let (model, shot, _) =
            recipe::select([path, "bite"].map(Into::into)).expect("checked-in ice worm bite shot");
        let pose = shot.pose.as_ref().expect("bite shot has a pose");
        let (clip, frame) = (pose.clip.clone(), pose.frame);
        let origin_height = shot
            .framing
            .expect("bite shot sets an origin height")
            .origin_height_m;

        let mut app = headless::app();
        app.init_asset::<StandardMaterial>();
        let anchor = ground::stage(&mut app, &shot.mount).expect("creature uses a floor anchor");
        let queue = LoadQueue::new(
            app.world().resource::<AssetServer>(),
            &model,
            shot,
            Some(anchor),
        )
        .expect("ice worm preview loads");
        app.insert_resource(queue)
            .add_systems(Update, spawn_loaded_scenes);
        app.finish();
        app.cleanup();
        headless::step_until(&mut app, 10_000, |world| {
            world.resource::<LoadQueue>().is_empty()
                && world.get::<ground::PendingGround>(anchor).is_none()
                && world
                    .query_filtered::<Entity, With<PendingScene>>()
                    .iter(world)
                    .next()
                    .is_none()
        });
        app.update();

        let anchor_position = app
            .world()
            .get::<GlobalTransform>(anchor)
            .expect("floor anchor has a world position")
            .translation();
        let floor_height = app
            .world_mut()
            .run_system_once(move |spatial: SpatialQuery| {
                walkable_height(
                    &spatial,
                    &SpatialQueryFilter::default(),
                    anchor_position + Vec3::Y,
                    2.0,
                    0.0,
                )
            })
            .expect("floor probe can run")
            .expect("courtyard has walkable floor");

        let mut children = app.world_mut().query::<&Children>();
        let world = app.world();
        let children = children.query(world);
        let [creature] = &**children.get(anchor).expect("anchor has a staged model") else {
            panic!("the standalone preview should stage one model on the floor anchor");
        };
        let position = world
            .get::<GlobalTransform>(*creature)
            .expect("staged creature has a world position")
            .translation();
        assert!((position.y - (floor_height + origin_height)).abs() < 1e-5);
        assert_creature_pose(world, *creature, &children, &clip, frame);
    }

    fn assert_creature_pose(
        world: &World,
        creature: Entity,
        children: &Query<&Children>,
        clip: &str,
        frame: u16,
    ) {
        let scene = world
            .get::<Scene>(creature)
            .expect("creature is a preview scene");
        let model = world
            .resource::<Assets<Gltf>>()
            .get(&scene.model)
            .expect("the preview GLB is loaded");
        let (player, graph) = children
            .iter_descendants(creature)
            .find_map(|entity| {
                Some((
                    world.get::<AnimationPlayer>(entity)?,
                    world.get::<AnimationGraphHandle>(entity)?,
                ))
            })
            .expect("creature animation player has a sampled graph");
        let (node, animation) = player
            .playing_animations()
            .next()
            .expect("the creature has an active pose");
        let graph = world
            .resource::<Assets<AnimationGraph>>()
            .get(&graph.0)
            .expect("sampled graph is loaded");
        assert!(
            matches!(&graph.get(*node).expect("active node is in the graph").node_type,
            AnimationNodeType::Clip(handle) if handle == &model.named_animations[clip])
        );
        assert!(animation.is_paused());
        assert_eq!(animation.seek_time(), f32::from(frame) / ATTACK_CLIP_FPS);

        let bind_head = world
            .resource::<Assets<GltfNode>>()
            .get(&model.named_nodes["Head"])
            .expect("ice worm GLB has a head node");
        let head = children
            .iter_descendants(creature)
            .find(|entity| {
                world
                    .get::<Name>(*entity)
                    .is_some_and(|name| name.as_str() == "Head")
            })
            .expect("ice worm head is staged");
        let posed_head = world
            .get::<Transform>(head)
            .expect("staged head has a local transform");
        assert!(
            !posed_head
                .to_matrix()
                .abs_diff_eq(bind_head.transform.to_matrix(), 1e-5)
        );
    }

    #[test]
    fn interior_mount_loads_only_the_recipe_model_at_the_identity() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/contributing/previews/worm-nest-interior.ron"
        );
        for name in ["gallery-north", "gallery-south"] {
            let (model, shot, _) =
                recipe::select([path, name].map(Into::into)).expect("checked-in interior shot");
            let mut app = headless::app();
            let anchor = ground::stage(&mut app, &shot.mount);
            assert!(anchor.is_none(), "an interior shot stages no floor anchor");
            let queue = LoadQueue::new(app.world().resource::<AssetServer>(), &model, shot, anchor)
                .expect("interior preview loads");
            assert_eq!(queue.0.len(), 1, "an interior shot queues one root");
            let (scene, placement) = &queue.0[0];
            assert!(
                scene.label().contains("worm_nest_interior"),
                "the sole queued root is the recipe model, not the Outpost"
            );
            assert!(
                matches!(placement, Placement::Fixed(transform) if *transform == Transform::IDENTITY),
                "the interior model sits at the identity"
            );
        }
    }

    #[test]
    fn shield_layer_replaces_only_the_off_arm_at_its_own_frame() {
        assert_layered_shot(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/docs/contributing/previews/carapace-shield.ron"
            ),
            "block-walk",
            &["arm1", "forearm1", "sword_grip_left"],
            &["leg-1", "leg1", "arm-1", "spine"],
        );
    }

    #[test]
    fn power_cast_layer_replaces_both_arms_over_walk() {
        assert_layered_shot(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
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

    #[test]
    fn scatter_pistol_hip_fire_layer_replaces_only_the_main_arm() {
        assert_layered_shot(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/docs/contributing/previews/scatter-pistol.ron"
            ),
            "shot",
            &["arm-1", "forearm-1", "sword_grip_right"],
            &[
                "arm1",
                "forearm1",
                "sword_grip_left",
                "leg-1",
                "leg1",
                "spine",
            ],
        );
    }

    fn assert_layered_shot(
        recipe_path: &str,
        shot_name: &str,
        overlay_bones: &[&str],
        base_bones: &[&str],
    ) {
        let (_, shot, _) = recipe::select([recipe_path, shot_name].map(Into::into))
            .expect("checked-in layered shot");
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

        let mut app = headless::app();
        app.init_asset::<StandardMaterial>();
        app.finish();
        app.cleanup();
        let character: Handle<Gltf> = app.world().resource::<AssetServer>().load(CHARACTER_MODEL);
        headless::step_until(&mut app, 10_000, |world| {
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
                        mounts: Vec::new(),
                    }
                    .spawn(&mut world.commands(), &models, Transform::IDENTITY, None)
                    .expect("character scene can be spawned")
                })
            });
        app.world_mut().flush();
        headless::step_until(&mut app, 20, |world| {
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
