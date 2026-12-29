//! Ambient motion: wind-blown ice, spores, exhaust, lamp dust, the aurora's
//! shimmer and the slow pulse of Nest growths.
//!
//! Every effect is a function of [`AmbientClock`]. The vertex shader places a
//! fixed set of motes from that clock, so nothing spawns or expires during
//! play. Sources belong to the scene nodes they decorate and leave with their
//! Area.

use super::{
    SessionEntity, SpawnAreaContent, WorldLayout,
    lighting::{LightingProfileId, LightingState},
};
use crate::{GameState, player::Player};
use bevy::{
    asset::RenderAssetUsages,
    camera::{
        primitives::{Aabb, MeshAabb},
        visibility::{NoAutoAabb, NoFrustumCulling, VisibilityRange},
    },
    ecs::entity::EntityHashSet,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    pbr::MaterialPlugin,
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use std::{f32::consts::TAU, time::Duration};

/// Whole cycles before the animation phase wraps. Shader terms repeat every
/// eighth of a cycle or a whole multiple of it, so the wrap is seamless.
const CYCLE_WRAP: u32 = 256;

/// Shared wind heading. It crosses the northern trail, so drifting ice passes
/// the player instead of flying at them.
const WIND: Vec3 = Vec3::new(0.94, 0.0, 0.34);
/// Rate (1/s) at which the wind rises and dies as the player crosses a threshold.
const WIND_BLEND_PER_S: f32 = 2.5;
const WIND_HIDDEN_STRENGTH: f32 = 0.01;

const AURORA_CYCLE: Duration = Duration::from_secs(52);
const AURORA_GAIN: f32 = 0.7;

const PULSE_CYCLE: Duration = Duration::from_millis(7_500);
/// Fraction of the authored glow by which a growth swells and dims.
const PULSE_DEPTH: f32 = 0.28;
const PULSE_PHASE_PER_M: f32 = 0.13;

/// Time spent in `Playing`, frozen in every other state.
#[derive(Resource, Default)]
pub struct AmbientClock(pub Duration);

impl AmbientClock {
    /// Cycles of `period` elapsed, wrapped so a long session keeps its precision.
    fn cycle(&self, period: Duration) -> f32 {
        let wrap = period * CYCLE_WRAP;
        let wrapped = u64::try_from(self.0.as_nanos() % wrap.as_nanos())
            .expect("a wrapped cycle lasts minutes, far below u64 nanoseconds");
        Duration::from_nanos(wrapped).div_duration_f32(period)
    }
}

/// One reusable mote effect. Its sources share a mesh and a material.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoteEffect {
    WindIce,
    Spores,
    Exhaust,
    LampDust,
}

struct MoteStyle {
    count: u16,
    lifetime: Duration,
    color: LinearRgba,
    half_extents_m: Vec3,
    offset_y_m: f32,
    drift_m: Vec3,
    wobble_m: f32,
    half_width_m: f32,
    half_length_m: f32,
    growth: f32,
    /// Motes fade out within this distance of the camera.
    near_fade_m: f32,
    range_m: f32,
}

impl MoteEffect {
    const ALL: [Self; 4] = [Self::WindIce, Self::Spores, Self::Exhaust, Self::LampDust];

    fn style(self) -> MoteStyle {
        match self {
            // One lifetime carries a grain once across the box.
            Self::WindIce => MoteStyle {
                count: 440,
                lifetime: Duration::from_millis(10000),
                color: LinearRgba::new(0.42, 0.52, 0.62, 0.34),
                half_extents_m: Vec3::new(15.0, 2.6, 15.0),
                offset_y_m: 1.1,
                drift_m: WIND,
                wobble_m: 0.18,
                half_width_m: 0.009,
                half_length_m: 0.045,
                growth: 1.0,
                near_fade_m: 2.5,
                range_m: 17.0,
            },
            Self::Spores => MoteStyle {
                count: 5,
                lifetime: Duration::from_millis(11000),
                color: LinearRgba::new(0.16, 0.85, 0.52, 0.55),
                half_extents_m: Vec3::new(0.55, 0.12, 0.55),
                offset_y_m: 0.15,
                drift_m: Vec3::new(0.12, 0.95, -0.08),
                wobble_m: 0.13,
                half_width_m: 0.014,
                half_length_m: 0.014,
                growth: 0.7,
                near_fade_m: 1.2,
                range_m: 26.0,
            },
            Self::Exhaust => MoteStyle {
                count: 14,
                lifetime: Duration::from_millis(5500),
                color: LinearRgba::new(0.10, 0.105, 0.12, 0.17),
                half_extents_m: Vec3::new(0.16, 0.04, 0.16),
                offset_y_m: 0.12,
                drift_m: Vec3::new(1.5, 2.1, 0.55),
                wobble_m: 0.10,
                half_width_m: 0.24,
                half_length_m: 0.24,
                growth: 3.2,
                near_fade_m: 2.0,
                range_m: 60.0,
            },
            Self::LampDust => MoteStyle {
                count: 16,
                lifetime: Duration::from_millis(16000),
                color: LinearRgba::new(0.42, 0.50, 0.52, 0.30),
                half_extents_m: Vec3::new(1.3, 0.95, 1.3),
                offset_y_m: -1.05,
                drift_m: Vec3::new(0.14, -0.35, 0.10),
                wobble_m: 0.12,
                half_width_m: 0.008,
                half_length_m: 0.008,
                growth: 1.0,
                near_fade_m: 1.0,
                range_m: 14.0,
            },
        }
    }
}

impl MoteStyle {
    fn uniform(&self) -> Motes {
        Motes {
            color: self.color.to_vec4(),
            extent_offset: self.half_extents_m.extend(self.offset_y_m),
            drift_wobble: self.drift_m.extend(self.wobble_m),
            shape: Vec4::new(
                self.half_width_m,
                self.half_length_m,
                self.growth,
                self.near_fade_m,
            ),
            state: Vec4::new(self.range_m, 1.0, 0.0, 0.0),
            anchor: Vec4::ZERO,
        }
    }

    /// Bounds around a source that hold its motes for their whole lifetime,
    /// whatever the rotation of the node they are attached to.
    fn bounds(&self) -> Aabb {
        let reach = self.half_extents_m.length()
            + self.offset_y_m.abs()
            + self.drift_m.length()
            + self.wobble_m
            + self.half_length_m.max(self.half_width_m) * self.growth.max(1.0) * 2.0;
        Aabb::from_min_max(Vec3::splat(-reach), Vec3::splat(reach))
    }
}

/// Mirrors `Motes` in `shaders/ambient_motes.wesl`.
#[derive(ShaderType, Clone)]
struct Motes {
    color: Vec4,
    extent_offset: Vec4,
    drift_wobble: Vec4,
    shape: Vec4,
    state: Vec4,
    anchor: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
struct MoteMaterial {
    #[uniform(0)]
    motes: Motes,
}

impl Material for MoteMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/ambient_motes.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/ambient_motes.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_shadows() -> bool {
        false
    }

    fn enable_prepass() -> bool {
        false
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Light added over the baked aurora. The panorama itself stays fixed.
#[derive(Asset, AsBindGroup, TypePath, Clone)]
struct AuroraMaterial {
    #[uniform(0)]
    cycle_gain: Vec4,
}

impl Material for AuroraMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/aurora_shimmer.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn enable_shadows() -> bool {
        false
    }

    fn enable_prepass() -> bool {
        false
    }
}

struct MoteAssets {
    mesh: Handle<Mesh>,
    material: Handle<MoteMaterial>,
}

#[derive(Resource)]
struct AmbientAssets {
    motes: HashMap<MoteEffect, MoteAssets>,
    aurora: Handle<AuroraMaterial>,
}

/// The wind around the player, from `0.0` in shelter to `1.0` on open ice.
#[derive(Component, Default)]
struct Wind {
    strength: f32,
}

#[derive(Component)]
pub struct AuroraShimmer;

/// A growth whose own copy of the authored material swells and dims.
#[derive(Component)]
pub struct GrowthPulse {
    glow: LinearRgba,
    phase: f32,
}

/// Marks a scene node that already carries its effect, since a node with
/// several materials imports as several meshes.
#[derive(Component)]
struct AmbientSourceBound;

pub(super) fn install(app: &mut App) {
    app.add_plugins((
        MaterialPlugin::<MoteMaterial>::default(),
        MaterialPlugin::<AuroraMaterial>::default(),
    ))
    .init_resource::<AmbientClock>()
    .add_systems(Startup, prepare_assets)
    .add_observer(spawn_wind)
    .add_systems(
        Update,
        (
            bind_sources,
            (advance_clock, (blow_wind, animate_materials, pulse_growths))
                .chain()
                .run_if(in_state(GameState::Playing)),
        ),
    );
}

fn prepare_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<MoteMaterial>>,
    mut auroras: ResMut<Assets<AuroraMaterial>>,
) {
    let motes = MoteEffect::ALL
        .into_iter()
        .map(|effect| {
            let style = effect.style();
            let assets = MoteAssets {
                mesh: meshes.add(mote_mesh(style.count)),
                material: materials.add(MoteMaterial {
                    motes: style.uniform(),
                }),
            };
            (effect, assets)
        })
        .collect();
    commands.insert_resource(AmbientAssets {
        motes,
        aurora: auroras.add(AuroraMaterial {
            cycle_gain: Vec4::new(0.0, AURORA_GAIN, 0.0, 0.0),
        }),
    });
}

/// One quad per mote. The position holds a seed in the unit cube instead of a
/// location, and the second UV set holds the mote's rate and phase. The seeds
/// are a fixed sequence, so ambience never draws on gameplay randomness.
fn mote_mesh(count: u16) -> Mesh {
    // Reciprocal powers of the root of x^5 = x + 1 spread points evenly in 4D.
    const STEP: [f32; 4] = [0.856_675, 0.733_892, 0.628_707, 0.538_598];
    const CORNERS: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    const RATE_EIGHTHS: [f32; 5] = [8.0, 6.0, 9.0, 7.0, 10.0];

    let mut seeds = Vec::new();
    let mut corners = Vec::new();
    let mut rates = Vec::new();
    let mut indices = Vec::new();
    for (mote, eighths) in (0..count).zip(RATE_EIGHTHS.into_iter().cycle()) {
        let [x, y, z, phase] = STEP.map(|step| (0.5 + f32::from(mote) * step).fract());
        for corner in CORNERS {
            seeds.push([x, y, z]);
            corners.push(corner);
            rates.push([eighths / 8.0, phase]);
        }
        let first = u32::from(mote) * 4;
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, seeds)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, rates)
    .with_inserted_indices(Indices::U32(indices))
}

fn spawn_wind(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    areas: Res<crate::content::Areas>,
    assets: Option<Res<AmbientAssets>>,
    mut commands: Commands,
) {
    if !areas.is_outdoor(event.area) || *layout != WorldLayout::Campaign {
        return;
    }
    let Some(ice) = assets
        .as_ref()
        .and_then(|assets| assets.motes.get(&MoteEffect::WindIce))
    else {
        return;
    };
    commands.spawn((
        SessionEntity,
        Name::new("Wind-driven ice"),
        MoteEffect::WindIce,
        Wind::default(),
        Mesh3d(ice.mesh.clone()),
        MeshMaterial3d(ice.material.clone()),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
        NotShadowCaster,
    ));
}

/// What a scene node contributes to the ambience, by its Blender name.
#[derive(Clone, Copy, Debug, PartialEq)]
enum AmbientSource {
    Motes { effect: MoteEffect, scale: f32 },
    Aurora,
    Growth,
}

fn ambient_source(name: &str) -> Option<AmbientSource> {
    const GUIDE_CAP_SCALE: f32 = 2.6;
    // Blender numbers repeated objects with a .001 suffix.
    let motes = |effect, scale| Some(AmbientSource::Motes { effect, scale });
    match name.split('.').next()? {
        "Phosphorescent cup" => motes(MoteEffect::Spores, 1.0),
        "Guide mushroom cap" => motes(MoteEffect::Spores, GUIDE_CAP_SCALE),
        "Village trim Workshop Vent" | "Village solid Orla Hearth hood" => {
            motes(MoteEffect::Exhaust, 1.0)
        }
        "Relay lamp tube" | "Inn hall lamp" => motes(MoteEffect::LampDust, 1.0),
        "Polar night" => Some(AmbientSource::Aurora),
        growth if growth.starts_with("Worm nest interior trim brood amber cluster") => {
            Some(AmbientSource::Growth)
        }
        _ => None,
    }
}

/// Attach effects to imported nodes, so they follow placement edits and
/// despawn with their Area.
fn bind_sources(
    meshes: Query<(Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>, &ChildOf), Added<Mesh3d>>,
    nodes: Query<(&Name, &Transform)>,
    bound: Query<(), With<AmbientSourceBound>>,
    assets: Option<Res<AmbientAssets>>,
    mesh_assets: Res<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut newly_bound: Local<EntityHashSet>,
    mut commands: Commands,
) {
    let Some(assets) = assets else {
        return;
    };
    newly_bound.clear();
    for (entity, mesh, material, parent) in &meshes {
        let node = parent.parent();
        let Ok((name, pose)) = nodes.get(node) else {
            continue;
        };
        let Some(source) = ambient_source(name) else {
            continue;
        };
        if bound.contains(node) || !newly_bound.insert(node) {
            continue;
        }
        commands.entity(node).insert(AmbientSourceBound);
        match source {
            AmbientSource::Motes { effect, scale } => {
                let Some(motes) = assets.motes.get(&effect) else {
                    continue;
                };
                // Some nodes keep their geometry away from their origin.
                let center = mesh_assets
                    .get(&mesh.0)
                    .and_then(MeshAabb::get_aabb)
                    .map_or(Vec3::ZERO, |bounds| Vec3::from(bounds.center));
                let style = effect.style();
                commands.spawn((
                    ChildOf(node),
                    effect,
                    Mesh3d(motes.mesh.clone()),
                    MeshMaterial3d(motes.material.clone()),
                    Transform::from_translation(center).with_scale(Vec3::splat(scale)),
                    style.bounds(),
                    NoAutoAabb,
                    VisibilityRange::abrupt(0.0, style.range_m + style.bounds().half_extents.x),
                    NotShadowCaster,
                ));
            }
            AmbientSource::Aurora => {
                // Just inside the panorama, on the same UVs.
                const SHELL_SCALE: f32 = 0.995;
                commands.spawn((
                    ChildOf(node),
                    AuroraShimmer,
                    mesh.clone(),
                    MeshMaterial3d(assets.aurora.clone()),
                    Transform::from_scale(Vec3::splat(SHELL_SCALE)),
                    NotShadowCaster,
                ));
            }
            AmbientSource::Growth => {
                // A copy per growth lets neighbours drift out of step and
                // leaves the authored glow intact for the next visit.
                let Some(copy) = materials.get(&material.0).cloned() else {
                    continue;
                };
                let glow = copy.emissive;
                commands.entity(entity).insert((
                    MeshMaterial3d(materials.add(copy)),
                    GrowthPulse {
                        glow,
                        phase: pose.translation.x * PULSE_PHASE_PER_M,
                    },
                ));
            }
        }
    }
}

fn advance_clock(time: Res<Time>, mut clock: ResMut<AmbientClock>) {
    clock.0 += time.delta();
}

/// How much wind reaches the player: full on open ice, less behind a
/// settlement's walls, none under a roof or underground.
fn wind_exposure(profile: LightingProfileId) -> f32 {
    const SETTLEMENT: f32 = 0.5;
    match profile {
        LightingProfileId::SurfaceTrail
        | LightingProfileId::HighIce
        | LightingProfileId::FracturedIce => 1.0,
        LightingProfileId::NivalisCourtyard | LightingProfileId::InnThreshold => SETTLEMENT,
        LightingProfileId::NivalisShelter
        | LightingProfileId::InnInterior
        | LightingProfileId::AbbeyInterior
        | LightingProfileId::SurfaceCavern
        | LightingProfileId::SawjawCave
        | LightingProfileId::HushcapCaverns
        | LightingProfileId::OldRelay
        | LightingProfileId::WormNest
        | LightingProfileId::InnCellar
        | LightingProfileId::SmokeArena => 0.0,
    }
}

/// The wind writes its own material because it appears by gameplay state:
/// `ViewVisibility` still reads hidden on the frame that reveals it, and the
/// ice would be drawn once around the world origin.
fn blow_wind(
    time: Res<Time>,
    clock: Res<AmbientClock>,
    lighting: Res<LightingState>,
    players: Query<&GlobalTransform, With<Player>>,
    mut winds: Query<(&mut Wind, &mut Visibility, &MeshMaterial3d<MoteMaterial>)>,
    mut motes: ResMut<Assets<MoteMaterial>>,
) {
    let blend = 1.0 - (-WIND_BLEND_PER_S * time.delta_secs()).exp();
    for (mut wind, mut visibility, material) in &mut winds {
        wind.strength = wind
            .strength
            .lerp(wind_exposure(lighting.target_profile), blend);
        let blows = wind.strength > WIND_HIDDEN_STRENGTH;
        visibility.set_if_neq(if blows {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if blows
            && let Ok(player) = players.single()
            && let Some(mut material) = motes.get_mut(&material.0)
        {
            let cycle = clock.cycle(MoteEffect::WindIce.style().lifetime);
            material.motes.state.y = wind.strength;
            material.motes.state.z = cycle;
            material.motes.state.w = 1.0;
            material.motes.anchor = player.translation().extend(0.0);
        }
    }
}

/// Write the clock into each material with something on screen, except the
/// wind's. Touching an asset re-uploads it, so effects out of view are left
/// alone.
fn animate_materials(
    clock: Res<AmbientClock>,
    assets: Res<AmbientAssets>,
    sources: Query<(&MoteEffect, &ViewVisibility)>,
    auroras: Query<&ViewVisibility, With<AuroraShimmer>>,
    mut motes: ResMut<Assets<MoteMaterial>>,
    mut shimmers: ResMut<Assets<AuroraMaterial>>,
) {
    for (effect, shared) in &assets.motes {
        if *effect == MoteEffect::WindIce
            || !sources
                .iter()
                .any(|(source, visibility)| source == effect && visibility.get())
        {
            continue;
        }
        let Some(mut material) = motes.get_mut(&shared.material) else {
            continue;
        };
        material.motes.state.z = clock.cycle(effect.style().lifetime);
    }
    if auroras.iter().any(|visibility| visibility.get())
        && let Some(mut shimmer) = shimmers.get_mut(&assets.aurora)
    {
        shimmer.cycle_gain.x = clock.cycle(AURORA_CYCLE);
    }
}

fn pulse_gain(cycle: f32, phase: f32) -> f32 {
    1.0 + PULSE_DEPTH * (TAU * (cycle + phase)).sin()
}

fn pulse_growths(
    clock: Res<AmbientClock>,
    growths: Query<(
        &GrowthPulse,
        &MeshMaterial3d<StandardMaterial>,
        &ViewVisibility,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cycle = clock.cycle(PULSE_CYCLE);
    for (growth, material, visibility) in &growths {
        if visibility.get()
            && let Some(mut material) = materials.get_mut(&material.0)
        {
            material.emissive = growth.glow * pulse_gain(cycle, growth.phase);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shader repeats every eighth of a cycle or a multiple of it, so a
    /// long session must wrap on a whole cycle without a jump or lost precision.
    #[test]
    fn long_sessions_wrap_the_cycle_without_a_visible_jump() {
        let period = Duration::from_secs(10);
        let frame = Duration::from_millis(16);
        let wrap = period * CYCLE_WRAP;
        let step = frame.div_duration_f32(period);
        let whole = Duration::from_secs(CYCLE_WRAP.into()).as_secs_f32();
        for start in [Duration::ZERO, wrap - frame, wrap * 1_000 - frame] {
            let before = AmbientClock(start).cycle(period);
            let after = AmbientClock(start + frame).cycle(period);
            let advanced = (after - before).rem_euclid(whole);
            assert!(
                (advanced - step).abs() < step * 0.05,
                "a frame after {start:?} advanced the cycle by {advanced}, not {step}"
            );
        }
    }

    /// The frame that reveals the wind must already draw it around the player.
    #[test]
    fn wind_first_appears_around_the_player() {
        let mut world = World::new();
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_millis(16));
        world.insert_resource(time);
        world.insert_resource(AmbientClock(Duration::from_secs(3)));
        world.init_resource::<LightingState>();
        world.resource_mut::<LightingState>().target_profile = LightingProfileId::SurfaceTrail;
        let mut materials = Assets::<MoteMaterial>::default();
        let ice = materials.add(MoteMaterial {
            motes: MoteEffect::WindIce.style().uniform(),
        });
        world.insert_resource(materials);
        let player = Vec3::new(4.0, 2.0, -30.0);
        world.spawn((Player::default(), GlobalTransform::from_translation(player)));
        let wind = world
            .spawn((
                Wind::default(),
                Visibility::Hidden,
                MeshMaterial3d(ice.clone()),
            ))
            .id();

        world
            .run_system_cached(blow_wind)
            .expect("the wind system runs on this world");

        assert_ne!(world.get::<Visibility>(wind), Some(&Visibility::Hidden));
        let strength = world
            .get::<Wind>(wind)
            .expect("the wind entity keeps its state")
            .strength;
        let motes = &world
            .resource::<Assets<MoteMaterial>>()
            .get(&ice)
            .expect("the ice material stays loaded")
            .motes;
        assert_eq!(motes.anchor.truncate(), player);
        assert_eq!(motes.state.y, strength);
    }
}
