use crate::{
    GameState,
    combat::Dead,
    combat_feedback::DeathAnimation,
    content::EnemyDefinition,
    enemy::{self, EnemyAnimations, EnemyClip, EnemyModel},
    loading::EnemyVisuals,
    world::{Area, SessionEntity, SpawnAreaContent, WorldLayout},
};
use avian3d::prelude::Collider;
use bevy::{
    animation::graph::AnimationNodeType, app::AnimationSystems, asset::AssetEventSystems,
    color::Mix, gltf::GltfMaterialName, prelude::*, world_serialization::WorldInstanceReady,
};

const NEST_FILL_LIGHT_POS: Vec3 = Vec3::new(-47.0, 4.5, -66.5);
const NEST_FILL_LIGHT_COLOR: Color = Color::srgb(0.28, 0.48, 0.74);
const NEST_FILL_LIGHT_LUMENS: f32 = 35_000.0;
const NEST_FILL_LIGHT_RANGE_M: f32 = 24.0;
const NEST_LANTERN_POS: Vec3 = Vec3::new(-54.85, 0.85, -67.25);
const NEST_LANTERN_COLOR: Color = Color::srgb(1.0, 0.52, 0.20);
const NEST_LANTERN_LUMENS: f32 = 8_000.0;
const NEST_LANTERN_RANGE_M: f32 = 7.0;

pub(crate) const MODEL: EnemyModel = EnemyModel {
    path: "models/ice_worm.glb",
    clips: [
        EnemyClip::new("WormIdle", 2.0),
        EnemyClip::new("WormBite", 1.4),
        EnemyClip::new("WormDeath", 0.7),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("WormCrawl", 0.9)),
    extra_clips: &[],
};
pub(crate) const GROUND_OFFSET: f32 = 0.56;
// Material names from the ice worm model.
pub(crate) const MOUTH_MATERIAL: &str = "Warm throat";
const CAVITY_MATERIAL: &str = "Mouth cavity";
#[derive(Component, Default)]
pub(crate) struct WarmThroat;

/// Brightens `Warm throat` material emission proportionally through a windup attack.
#[derive(Component, Clone, Copy)]
pub(crate) struct WindupThroatFlare {
    pub(crate) boost: f32,
}

impl WindupThroatFlare {
    pub(crate) const fn new(boost: f32) -> Self {
        Self { boost }
    }
}

#[derive(Component)]
#[require(WarmThroat)]
pub(crate) struct Worm;

/// The jaws and inner mouth share a material copy local to this worm.
#[derive(Component)]
pub(crate) struct WormMouth {
    pub(crate) material: Handle<StandardMaterial>,
    lit_color: LinearRgba,
    lit_emission: LinearRgba,
    dark_color: LinearRgba,
}

impl WormMouth {
    fn new(
        source: &Handle<StandardMaterial>,
        dark_color: LinearRgba,
        materials: &mut Assets<StandardMaterial>,
    ) -> Option<Self> {
        let material = materials.get(source)?.clone();
        Some(Self {
            lit_color: material.base_color.to_linear(),
            lit_emission: material.emissive,
            dark_color,
            material: materials.add(material),
        })
    }
}

pub(crate) struct WormPlugin;

impl Plugin for WormPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(bind_mouth)
            .add_observer(spawn_nest_lights)
            .add_systems(
                PostUpdate,
                (brighten_windup_mouths, fade_mouths)
                    .after(AnimationSystems)
                    .before(AssetEventSystems)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn spawn_nest_lights(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    mut commands: Commands,
) {
    if event.area != crate::world::Area::Surface {
        return;
    }
    if *layout != WorldLayout::Campaign {
        return;
    }
    for (name, position, color, intensity, range) in [
        (
            "Worm nest fill light",
            NEST_FILL_LIGHT_POS,
            NEST_FILL_LIGHT_COLOR,
            NEST_FILL_LIGHT_LUMENS,
            NEST_FILL_LIGHT_RANGE_M,
        ),
        (
            "Worm nest scout lantern",
            NEST_LANTERN_POS,
            NEST_LANTERN_COLOR,
            NEST_LANTERN_LUMENS,
            NEST_LANTERN_RANGE_M,
        ),
    ] {
        commands.spawn((
            SessionEntity,
            Name::new(name),
            PointLight {
                color,
                intensity,
                range,
                ..default()
            },
            Transform::from_translation(position),
        ));
    }
}

fn bind_mouth(
    ready: On<WorldInstanceReady>,
    parents: Query<&ChildOf>,
    throats: Query<(), With<WarmThroat>>,
    children: Query<&Children>,
    mut parts: Query<(&GltfMaterialName, &mut MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let Ok(parent) = parents.get(ready.entity) else {
        return;
    };
    let owner = parent.parent();
    if !throats.contains(owner) {
        return;
    }

    let mut mouth_parts = Vec::new();
    let mut source = None;
    let mut dark_color = None;
    for child in children.iter_descendants(ready.entity) {
        let Ok((name, material)) = parts.get(child) else {
            continue;
        };
        match name.0.as_str() {
            MOUTH_MATERIAL => {
                source.get_or_insert_with(|| material.0.clone());
                mouth_parts.push(child);
            }
            CAVITY_MATERIAL => {
                dark_color = materials
                    .get(&material.0)
                    .map(|mat| mat.base_color.to_linear());
            }
            _ => {}
        }
    }
    let Some(mouth) = source
        .zip(dark_color)
        .and_then(|(source, dark_color)| WormMouth::new(&source, dark_color, &mut materials))
    else {
        warn!("Ice worm scene is missing its mouth materials");
        return;
    };
    for child in mouth_parts {
        let (_, mut material) = parts
            .get_mut(child)
            .expect("a mouth mesh collected from this query must still have its material");
        material.0 = mouth.material.clone();
    }
    commands.entity(owner).insert(mouth);
}

fn brighten_windup_mouths(
    flares: Query<
        (
            &WormMouth,
            Option<&crate::enemy::MeleePursuit>,
            Option<&crate::gullet_moth::BoundedFlight>,
            &WindupThroatFlare,
        ),
        Without<Dead>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (mouth, pursuit, flight, flare) in &flares {
        let progress = pursuit
            .map(crate::enemy::MeleePursuit::windup_progress)
            .or_else(|| flight.map(crate::gullet_moth::BoundedFlight::windup_progress))
            .unwrap_or(0.0);
        let scale = 1.0 + progress * flare.boost;
        let lit = mouth.lit_emission;
        let emissive = LinearRgba::rgb(lit.red * scale, lit.green * scale, lit.blue * scale);
        // Check read-only before calling get_mut so idle worms do not emit AssetEvent::Modified.
        if materials
            .get(&mouth.material)
            .is_none_or(|material| material.emissive == emissive)
        {
            continue;
        }
        if let Some(mut material) = materials.get_mut(&mouth.material) {
            material.emissive = emissive;
        }
    }
}

fn fade_mouths(
    worms: Query<(Entity, &WormMouth, &DeathAnimation, &EnemyAnimations), With<Dead>>,
    players: Query<&AnimationPlayer>,
    graphs: Res<Assets<AnimationGraph>>,
    clips: Res<Assets<AnimationClip>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    for (worm, mouth, death, animations) in &worms {
        let Some(animation) = death
            .players
            .iter()
            .find_map(|&player| players.get(player).ok()?.animation(death.clip))
        else {
            continue;
        };
        let Some(node) = graphs
            .get(&animations.graph)
            .and_then(|graph| graph.get(death.clip))
        else {
            continue;
        };
        let AnimationNodeType::Clip(clip) = &node.node_type else {
            continue;
        };
        let Some(clip) = clips.get(clip) else {
            continue;
        };
        // Follow the collapse even when animation playback pauses.
        let progress = if animation.is_finished() || clip.duration() <= 0.0 {
            1.0
        } else {
            (animation.seek_time() / clip.duration()).clamp(0.0, 1.0)
        };
        let base_color = Color::from(mouth.lit_color.mix(&mouth.dark_color, progress));
        let emissive = mouth.lit_emission.mix(&LinearRgba::BLACK, progress);
        if materials.get(&mouth.material).is_some_and(|material| {
            material.base_color != base_color || material.emissive != emissive
        }) && let Some(mut material) = materials.get_mut(&mouth.material)
        {
            material.base_color = base_color;
            material.emissive = emissive;
        }
        if progress == 1.0 {
            commands.entity(worm).remove::<WormMouth>();
        }
    }
}

pub(crate) fn spawn(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: Area,
    class: enemy::EncounterClass,
) -> Entity {
    let body = Collider::compound(vec![
        (
            Vec3::new(0.0, 0.0, 0.30),
            Quat::IDENTITY,
            Collider::sphere(0.47),
        ),
        (
            Vec3::new(0.0, -0.14, -0.33),
            Quat::IDENTITY,
            Collider::sphere(0.39),
        ),
        (
            Vec3::new(0.0, -0.32, -0.75),
            Quat::IDENTITY,
            Collider::sphere(0.23),
        ),
    ]);
    enemy::spawn_ground_melee(
        commands,
        Worm,
        visuals.get(&MODEL),
        home,
        area,
        class,
        definition.melee(GROUND_OFFSET),
        body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn nest_lights_illuminate_the_hollow_and_scout_lantern_only_in_outpost() {
        for (layout, expected) in [(WorldLayout::Campaign, 2), (WorldLayout::SmokeArena, 0)] {
            let mut world = World::new();
            world.insert_resource(layout);
            world.add_observer(spawn_nest_lights);
            world.trigger(SpawnAreaContent {
                area: crate::world::Area::Surface,
                seed_pickups: true,
            });
            world.flush();
            assert_eq!(
                world
                    .query::<(&PointLight, &Transform)>()
                    .iter(&world)
                    .count(),
                expected
            );
        }
    }

    #[test]
    fn the_mouth_fades_with_death_playback_only_for_the_defeated_worm() {
        let mut world = World::new();
        let mut materials = Assets::<StandardMaterial>::default();
        let lit_emission = LinearRgba::rgb(4.0, 1.0, 0.2);
        let lit_color = LinearRgba::rgb(1.0, 0.25, 0.05);
        let dark_color = LinearRgba::rgb(0.03, 0.01, 0.02);
        let source = materials.add(StandardMaterial {
            base_color: lit_color.into(),
            emissive: lit_emission,
            ..default()
        });
        let dead_mouth = WormMouth::new(&source, dark_color, &mut materials).expect("dead mouth");
        let live_mouth = WormMouth::new(&source, dark_color, &mut materials).expect("live mouth");
        let dead_material = dead_mouth.material.clone();
        let live_material = live_mouth.material.clone();
        world.insert_resource(materials);

        let mut clips = Assets::<AnimationClip>::default();
        let mut clip = AnimationClip::default();
        clip.set_duration(0.7);
        let (graph, death) = AnimationGraph::from_clip(clips.add(clip));
        let mut graphs = Assets::<AnimationGraph>::default();
        let animations = EnemyAnimations {
            graph: graphs.add(graph),
            nodes: [death; 3],
            locomotion: None,
            extra: Vec::new(),
        };
        world.insert_resource(clips);
        world.insert_resource(graphs);

        let mut player = AnimationPlayer::default();
        player.play(death).set_seek_time(0.35);
        let player = world.spawn(player).id();
        let worm = world
            .spawn((
                Dead,
                dead_mouth,
                animations.clone(),
                DeathAnimation {
                    players: vec![player],
                    clip: death,
                },
            ))
            .id();
        world.spawn((
            live_mouth,
            animations,
            DeathAnimation {
                players: vec![player],
                clip: death,
            },
        ));

        world.run_system_once(fade_mouths).expect("apply midpoint");
        let materials = world.resource::<Assets<StandardMaterial>>();
        let midpoint = materials.get(&dead_material).expect("midpoint material");
        assert_eq!(midpoint.emissive, lit_emission.mix(&LinearRgba::BLACK, 0.5));
        assert_eq!(midpoint.base_color, lit_color.mix(&dark_color, 0.5).into());

        world
            .get_mut::<AnimationPlayer>(player)
            .expect("death animation player")
            .animation_mut(death)
            .expect("active death clip")
            .set_seek_time(0.75);
        world.run_system_once(fade_mouths).expect("complete fade");
        let materials = world.resource::<Assets<StandardMaterial>>();
        let dark = materials.get(&dead_material).expect("corpse material");
        assert_eq!(dark.emissive, LinearRgba::BLACK);
        assert_eq!(dark.base_color, dark_color.into());
        assert!(world.get::<WormMouth>(worm).is_none());
        for handle in [source, live_material] {
            let lit = materials.get(&handle).expect("living mouth material");
            assert_eq!(lit.emissive, lit_emission);
            assert_eq!(lit.base_color, lit_color.into());
        }
    }

    #[test]
    fn idle_windup_mouths_do_not_emit_modified_asset_events() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::asset::AssetPlugin::default(),
        ))
        .init_asset::<StandardMaterial>()
        .init_asset::<AnimationGraph>()
        .init_asset::<AnimationClip>()
        .insert_state(GameState::Playing)
        .add_plugins(WormPlugin);

        let lit_emission = LinearRgba::rgb(2.0, 0.5, 0.1);
        let dark_color = LinearRgba::rgb(0.03, 0.01, 0.02);
        let (mouth, mouth_handle) = {
            let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
            let source = materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.25, 0.05),
                emissive: lit_emission,
                ..default()
            });
            let mouth =
                WormMouth::new(&source, dark_color, &mut materials).expect("mouth material");
            let handle = mouth.material.clone();
            (mouth, handle)
        };

        let visuals = EnemyVisuals::test_stub(&MODEL);
        let definition = crate::content::test_enemies()
            .get(crate::content::EnemyArchetype::Worm.id())
            .expect("worm enemy definition");
        let worm = {
            let world = app.world_mut();
            let mut commands = world.commands();
            let worm = spawn(
                &mut commands,
                &visuals,
                definition,
                Transform::default(),
                Area::Surface,
                enemy::EncounterClass::Disposable,
            );
            world.flush();
            worm
        };
        app.world_mut()
            .entity_mut(worm)
            .insert((mouth, WindupThroatFlare::new(2.0)));

        // Flush Added event from WormMouth::new before testing steady-state frames.
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<StandardMaterial>>>()
            .clear();

        app.update();
        let idle_modified = app
            .world()
            .resource::<Messages<AssetEvent<StandardMaterial>>>()
            .iter_current_update_messages()
            .any(|event| matches!(event, AssetEvent::Modified { id } if *id == mouth_handle.id()));
        assert!(!idle_modified, "steady idle worm must not mutate material");

        // Halfway through the catalog windup, so progress is mid-windup at any tuning.
        let remaining = definition.melee(GROUND_OFFSET).bite.windup * 0.5;
        app.world_mut()
            .get_mut::<enemy::MeleePursuit>(worm)
            .expect("melee pursuit")
            .phase = enemy::MeleePhase::Windup(remaining);
        app.update();
        let windup_modified = app
            .world()
            .resource::<Messages<AssetEvent<StandardMaterial>>>()
            .iter_current_update_messages()
            .any(|event| matches!(event, AssetEvent::Modified { id } if *id == mouth_handle.id()));
        assert!(windup_modified, "windup progress must update material");
        let updated = app
            .world()
            .resource::<Assets<StandardMaterial>>()
            .get(&mouth_handle)
            .expect("updated mouth material");
        assert!(updated.emissive.red > lit_emission.red);
    }
}
