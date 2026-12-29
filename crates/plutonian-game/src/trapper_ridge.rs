//! Authored layout contract and residency wiring for the Trapper's Ridge
//! (`trapper_ridge.glb`) and the Nivalis Basin side of its pass (`trapper_pass.glb`).
//!
//! All `*_LOCAL` coordinates are in Bevy-local meters relative to [`ORIGIN`]
//! and match `scripts/blender/trapper_ridge.py`. The arrival cutting faces east
//! (`+X`), so the whole Area continues the way the player was already walking.

use crate::{
    dialogue::NoticeId,
    dungeon::{PortalMouth, ShippedMouth},
    loading::GameAssets,
    save::{CheckpointBed, TRAPPER_CAMP_BED},
    world::{AreaId, SessionEntity, SpawnAreaContent, WorldLayout, sky::NightSky},
};
use bevy::{gltf::Gltf, prelude::*};

/// Visual scene for the approach, camp, haul trail, and snare site.
pub const TRAPPER_RIDGE_MODEL: &str = "models/trapper_ridge.glb";
/// Visual scene for the pass mouth east of the Crossing Inn, in world coordinates.
pub const TRAPPER_PASS_MODEL: &str = "models/trapper_pass.glb";

/// Foot of the fallen slab in the Nivalis Basin cutting, east of the Crossing Inn.
pub const PASS_MOUTH: Vec3 = Vec3::new(-64.4, -1.46, 481.0);
/// Safe Nivalis Basin landing west of [`PASS_MOUTH`], facing back toward the inn.
pub const PASS_RETURN: Vec3 = Vec3::new(-69.0, -1.46, 481.0);

/// World-space origin of the Area. It lies east of the Nivalis Basin cutting, where the
/// ridge would stand if the terrain ran on.
pub const ORIGIN: Vec3 = Vec3::new(-47.0, 0.0, 481.0);

/// Player landing in the arrival cutting, facing east up the ridge.
pub const PASS_LANDING_LOCAL: Vec3 = Vec3::ZERO;
/// Return-prompt anchor under the arrival slab.
pub const PASS_EXIT_LOCAL: Vec3 = Vec3::new(-5.4, 0.0, 0.0);
/// Middle of the Trapper's camp.
pub const CAMP_LOCAL: Vec3 = Vec3::new(98.0, 7.0, -14.0);
/// Interaction anchor over the open cot in the camp's lean-to.
pub const CAMP_COT_LOCAL: Vec3 = Vec3::new(88.8, 7.64, -26.0);
/// Floor under the camp's crafting station.
pub const CAMP_BENCH_LOCAL: Vec3 = Vec3::new(101.6, 7.0, -26.0);
/// Threshold of the Tholin Burrow's closed exterior mouth.
pub const BURROW_MOUTH_LOCAL: Vec3 = Vec3::new(119.0, 6.0, -50.6);
/// Shared anchor of both snare rig states, on the basin floor under the core.
pub const SNARE_RIG_LOCAL: Vec3 = Vec3::new(190.0, 1.0, 46.0);

/// Where the player wakes: the clear groundsheet on the cot's east side.
const CAMP_COT_ARRIVAL_OFFSET: Vec3 = Vec3::new(1.2, 0.6, 0.6);
/// The horizon follows the middle of the walkable ground.
const SKY_CENTER_LOCAL: Vec3 = Vec3::new(100.0, 0.0, 15.0);

/// Where a checkpoint at the camp cot returns the player.
pub(crate) fn camp_cot_arrival() -> Vec3 {
    ORIGIN + CAMP_COT_LOCAL + CAMP_COT_ARRIVAL_OFFSET
}

/// Which of the rig's two authored visuals is on show. Both stand on the same
/// footings, so their collision does not change.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnareRig {
    #[default]
    Intact,
    /// Nothing breaks the rig in play until #1140 lands; captures show this state.
    Shattered,
}

impl SnareRig {
    /// The model node holding this state's visuals and lights.
    pub const fn node_name(self) -> &'static str {
        match self {
            Self::Intact => "Snare rig intact",
            Self::Shattered => "Snare rig shattered",
        }
    }
}

/// Marks an imported model node as the visuals of one rig state.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnareRigVisual(pub SnareRig);

pub struct TrapperRidgePlugin;

impl Plugin for TrapperRidgePlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_surface_pass)
            .add_observer(spawn_ridge)
            .add_systems(Update, (bind_rig_visuals, show_rig_state).chain());
    }
}

fn spawn_surface_pass(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    mut commands: Commands,
) {
    if event.area != AreaId::NivalisBasin || assets.area_scenes(AreaId::NivalisBasin).is_none() {
        return;
    }
    commands.spawn((
        SessionEntity,
        PortalMouth::new(
            ShippedMouth::TRAPPER_PASS_ENTRANCE,
            NoticeId::TrapperPassObstructed,
            "Take the sled cutting",
        ),
        Name::new("Trapper pass"),
        Transform::from_translation(PASS_MOUTH),
    ));
}

fn spawn_ridge(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    sky: NightSky,
    layout: Res<WorldLayout>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area != AreaId::TrapperRidge || *layout != WorldLayout::Campaign {
        return;
    }
    let (Some(_scenes), Some(outpost)) = (
        assets.area_scenes(AreaId::TrapperRidge),
        assets.backdrop(AreaId::TrapperRidge),
    ) else {
        return;
    };
    sky.spawn(&mut commands, &models, outpost, ORIGIN + SKY_CENTER_LOCAL);
    crate::world::spawn_sky_lights(&mut commands);
    crate::crafting::stations::spawn_benches(
        &mut commands,
        &mut meshes,
        &mut materials,
        &[ORIGIN + CAMP_BENCH_LOCAL],
    );
    commands.spawn((
        SessionEntity,
        PortalMouth::new(
            ShippedMouth::TRAPPER_PASS_EXIT,
            NoticeId::TrapperPassObstructed,
            "Return to the Flats",
        ),
        Name::new("Trapper pass return"),
        Transform::from_translation(ORIGIN + PASS_EXIT_LOCAL),
    ));
    commands.spawn((
        SessionEntity,
        CheckpointBed(TRAPPER_CAMP_BED),
        Name::new("Trapper camp cot"),
        Transform::from_translation(ORIGIN + CAMP_COT_LOCAL),
    ));
    commands.spawn((
        SessionEntity,
        SnareRig::default(),
        Name::new("Snare rig"),
        Transform::from_translation(ORIGIN + SNARE_RIG_LOCAL),
    ));
}

/// Bind each state's visuals to the imported nodes so they follow placement edits
/// and despawn with the Area.
fn bind_rig_visuals(nodes: Query<(Entity, &Name), Added<Name>>, mut commands: Commands) {
    for (node, name) in &nodes {
        for state in [SnareRig::Intact, SnareRig::Shattered] {
            if name.as_str() == state.node_name() {
                commands.entity(node).insert(SnareRigVisual(state));
            }
        }
    }
}

fn show_rig_state(
    rigs: Query<Ref<SnareRig>>,
    mut visuals: Query<(Ref<SnareRigVisual>, &mut Visibility)>,
) {
    let Ok(rig) = rigs.single() else {
        return;
    };
    for (visual, mut visibility) in &mut visuals {
        if rig.is_changed() || visual.is_added() {
            visibility.set_if_neq(if visual.0 == *rig {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}
