//! Authored layout contract and residency wiring for the Trapper's Ridge
//! (`trapper_ridge.glb`) and the Nivalis Basin side of its pass (`trapper_pass.glb`).
//!
//! All `*_LOCAL` coordinates are in Bevy-local meters relative to the Area
//! definition's origin and match `scripts/blender/trapper_ridge.py`. The cutting faces east
//! (`+X`), so the whole Area continues the way the player was already walking.

use crate::{
    GameState,
    combat::Dead,
    content::{Areas, area_local, world_point},
    crossing::{STRANGE_LIGHT_INTENSITY, strange_light_visuals},
    dialogue::Dialogue,
    loading::GameAssets,
    player::Player,
    player_menu::PlayerMenu,
    quest::{FactId, QuestJournal},
    save::BedSaveSet,
    world::{AreaId, SessionEntity, SpawnAreaContent, WorldLayout},
};
use bevy::prelude::*;

pub use plutonian_asset_contracts::models::{TRAPPER_PASS_MODEL, TRAPPER_RIDGE_MODEL};

/// Authored fact recording that the player triggered the one-time strange-light
/// sighting above the Trapper's camp.
pub const SAW_TRAPPER_CAMP_LIGHT: FactId = FactId::new("saw_trapper_camp_light");

/// Player landing in the arrival cutting, facing east up the ridge.
pub const PASS_LANDING_LOCAL: Vec3 = Vec3::ZERO;
/// Return-prompt anchor under the arrival slab.
pub const PASS_EXIT_LOCAL: Vec3 = Vec3::new(-5.4, 0.0, 0.0);
/// Middle of the Trapper's camp.
pub const CAMP_LOCAL: Vec3 = Vec3::new(98.0, 7.0, -14.0);
/// Threshold of the Tholin Burrow's closed exterior mouth.
pub const BURROW_MOUTH_LOCAL: Vec3 = Vec3::new(119.0, 6.0, -50.6);
/// Shared anchor of both snare rig states, on the basin floor under the core.
pub const SNARE_RIG_LOCAL: Vec3 = Vec3::new(190.0, 1.0, 46.0);

/// Offset from [`CAMP_LOCAL`] where the strange light hovers above the camp,
/// clearing the lamp masts so it reads cleanly from the outer approach ridge.
const CAMP_LIGHT_HOVER_OFFSET: Vec3 = Vec3::new(0.0, 6.5, -2.5);
/// Ridge-local hover site above the Trapper's camp.
pub const CAMP_LIGHT_HOVER_LOCAL: Vec3 = Vec3::new(
    CAMP_LOCAL.x + CAMP_LIGHT_HOVER_OFFSET.x,
    CAMP_LOCAL.y + CAMP_LIGHT_HOVER_OFFSET.y,
    CAMP_LOCAL.z + CAMP_LIGHT_HOVER_OFFSET.z,
);
/// Horizontal closing distance along the ridge that startles the light away.
/// Kept closer than the outer approach sightline so players see it hovering first.
pub const CAMP_LIGHT_TRIGGER_DISTANCE_M: f32 = 30.0;
/// Midpoint offset (relative to [`CAMP_LIGHT_HOVER_LOCAL`]) lifting north-northeast
/// across the camp skyline so the dart is unmistakable from the approach ridge.
const CAMP_LIGHT_ESCAPE_MID_OFFSET: Vec3 = Vec3::new(3.5, 1.8, -10.5);
/// Endpoint offset (relative to [`CAMP_LIGHT_HOVER_LOCAL`]) tucked behind the tall
/// ice fin and north cliff rim behind the camp, out of sight from the ridge.
const CAMP_LIGHT_ESCAPE_END_OFFSET: Vec3 = Vec3::new(6.0, -2.0, -20.5);
/// Duration of the dart-away flight before despawning behind cover.
pub const CAMP_LIGHT_ESCAPE_DURATION_S: f32 = 1.35;
const CAMP_LIGHT_BOB_AMPLITUDE_M: f32 = 0.22;
const CAMP_LIGHT_BOB_SPEED_RAD: f32 = 1.6;
const CAMP_LIGHT_FADE_START: f32 = 0.70;
const CAMP_LIGHT_EASE_EXPONENT: f32 = 1.35;

/// One-time strange light hovering above the Trapper's camp until the player
/// closes in along the approach ridge.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum TrapperCampLight {
    Hovering { elapsed: f32 },
    Fleeing { start_local: Vec3, elapsed: f32 },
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
        app.add_observer(spawn_ridge).add_systems(
            Update,
            (
                (bind_rig_visuals, show_rig_state).chain(),
                update_camp_light
                    .before(BedSaveSet)
                    .run_if(in_state(GameState::Playing))
                    .run_if(crate::world::transfer::input_unlocked),
            ),
        );
    }
}

fn spawn_ridge(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    (layout, areas, journal): (Res<WorldLayout>, Res<Areas>, Res<QuestJournal>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area != AreaId::TrapperRidge || *layout != WorldLayout::Campaign {
        return;
    }
    if assets.area_scenes(AreaId::TrapperRidge).is_none() {
        return;
    }
    commands.spawn((
        SessionEntity,
        SnareRig::default(),
        Name::new("Snare rig"),
        Transform::from_translation(world_point(&areas, AreaId::TrapperRidge, SNARE_RIG_LOCAL)),
    ));
    if !journal.has_fact(SAW_TRAPPER_CAMP_LIGHT) {
        commands.spawn((
            SessionEntity,
            Name::new("Trapper camp light"),
            TrapperCampLight::Hovering { elapsed: 0.0 },
            strange_light_visuals(&mut meshes, &mut materials),
            Transform::from_translation(world_point(
                &areas,
                AreaId::TrapperRidge,
                CAMP_LIGHT_HOVER_LOCAL,
            )),
        ));
    }
}

/// Whether a Ridge-local player position is within closing range of the
/// hovering light above the Trapper's camp.
pub(crate) fn camp_light_in_trigger_range(player_local: Vec3) -> bool {
    player_local
        .xz()
        .distance_squared(CAMP_LIGHT_HOVER_LOCAL.xz())
        <= CAMP_LIGHT_TRIGGER_DISTANCE_M * CAMP_LIGHT_TRIGGER_DISTANCE_M
}

/// Ridge-local position of the light while hovering quietly above the camp.
fn camp_light_hover_local(elapsed: f32) -> Vec3 {
    let bob = (elapsed * CAMP_LIGHT_BOB_SPEED_RAD).sin() * CAMP_LIGHT_BOB_AMPLITUDE_M;
    CAMP_LIGHT_HOVER_LOCAL + Vec3::Y * bob
}

/// Ridge-local position along the quadratic escape arc behind the north ridge cover.
fn camp_light_escape_local(start_local: Vec3, progress: f32) -> Vec3 {
    let t = progress.clamp(0.0, 1.0).powf(CAMP_LIGHT_EASE_EXPONENT);
    let control = CAMP_LIGHT_HOVER_LOCAL + CAMP_LIGHT_ESCAPE_MID_OFFSET;
    let end = CAMP_LIGHT_HOVER_LOCAL + CAMP_LIGHT_ESCAPE_END_OFFSET;
    let inv = 1.0 - t;
    start_local * (inv * inv) + control * (2.0 * inv * t) + end * (t * t)
}

/// Point-light intensity during the escape flight, fading smoothly once behind cover.
fn camp_light_escape_intensity(base_intensity: f32, progress: f32) -> f32 {
    if progress <= CAMP_LIGHT_FADE_START {
        return base_intensity;
    }
    let fade = ((progress - CAMP_LIGHT_FADE_START) / (1.0 - CAMP_LIGHT_FADE_START)).clamp(0.0, 1.0);
    base_intensity * (1.0 - fade)
}

fn update_camp_light(
    mut commands: Commands,
    time: Res<Time>,
    areas: Res<Areas>,
    mut journal: ResMut<QuestJournal>,
    dialogue: Option<Res<Dialogue>>,
    menu: Option<Res<PlayerMenu>>,
    players: Query<(&Player, &Transform), Without<Dead>>,
    mut lights: Query<
        (
            Entity,
            &mut TrapperCampLight,
            &mut Transform,
            &mut PointLight,
        ),
        Without<Player>,
    >,
) {
    let Ok((entity, mut state, mut transform, mut point_light)) = lights.single_mut() else {
        return;
    };
    if dialogue.is_some_and(|dialogue| dialogue.is_open())
        || menu.is_some_and(|menu| menu.is_open())
    {
        return;
    }
    let Ok((player, pose)) = players.single() else {
        return;
    };
    if player.area != AreaId::TrapperRidge {
        return;
    }
    let Some(player_local) = area_local(&areas, AreaId::TrapperRidge, pose.translation) else {
        return;
    };
    let dt = time.delta_secs();
    match *state {
        TrapperCampLight::Hovering { mut elapsed } => {
            if camp_light_in_trigger_range(player_local) {
                let start_local = camp_light_hover_local(elapsed);
                journal.record_fact(SAW_TRAPPER_CAMP_LIGHT);
                *state = TrapperCampLight::Fleeing {
                    start_local,
                    elapsed: 0.0,
                };
                transform.translation = world_point(&areas, AreaId::TrapperRidge, start_local);
            } else {
                elapsed += dt;
                *state = TrapperCampLight::Hovering { elapsed };
                transform.translation = world_point(
                    &areas,
                    AreaId::TrapperRidge,
                    camp_light_hover_local(elapsed),
                );
            }
        }
        TrapperCampLight::Fleeing {
            start_local,
            mut elapsed,
        } => {
            elapsed += dt;
            let progress = elapsed / CAMP_LIGHT_ESCAPE_DURATION_S;
            if progress >= 1.0 {
                commands.entity(entity).despawn();
                return;
            }
            *state = TrapperCampLight::Fleeing {
                start_local,
                elapsed,
            };
            transform.translation = world_point(
                &areas,
                AreaId::TrapperRidge,
                camp_light_escape_local(start_local, progress),
            );
            point_light.intensity = camp_light_escape_intensity(STRANGE_LIGHT_INTENSITY, progress);
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifted_ridge_keeps_hover_trigger_and_escape_path_relative() {
        let delta = Vec3::new(-140.0, 22.0, 310.0);
        let base = crate::content::test_areas();
        let mut shifted = crate::content::test_areas();
        crate::content::shift_area_origin(&mut shifted, AreaId::TrapperRidge, delta);

        let outer_ridge = Vec3::new(24.0, 5.0, -3.5);
        let approach_sightline = Vec3::new(62.0, 9.0, -10.0);
        let closing_in =
            CAMP_LIGHT_HOVER_LOCAL + Vec3::new(-CAMP_LIGHT_TRIGGER_DISTANCE_M + 2.0, -6.0, 0.0);

        for local in [outer_ridge, approach_sightline, closing_in] {
            let world = world_point(&shifted, AreaId::TrapperRidge, local);
            assert_eq!(
                world,
                world_point(&base, AreaId::TrapperRidge, local) + delta
            );
            let resolved = area_local(&shifted, AreaId::TrapperRidge, world)
                .expect("finite Ridge world point");
            assert_eq!(resolved, local);
            assert_eq!(
                camp_light_in_trigger_range(resolved),
                camp_light_in_trigger_range(local)
            );
        }
        assert!(!camp_light_in_trigger_range(outer_ridge));
        assert!(!camp_light_in_trigger_range(approach_sightline));
        assert!(camp_light_in_trigger_range(closing_in));

        for progress in [0.0, 0.5, 1.0] {
            let escape_local = camp_light_escape_local(CAMP_LIGHT_HOVER_LOCAL, progress);
            assert_eq!(
                world_point(&shifted, AreaId::TrapperRidge, escape_local),
                world_point(&base, AreaId::TrapperRidge, escape_local) + delta
            );
        }
        assert_eq!(
            camp_light_escape_local(CAMP_LIGHT_HOVER_LOCAL, 0.0),
            CAMP_LIGHT_HOVER_LOCAL
        );
        assert_eq!(
            camp_light_escape_local(CAMP_LIGHT_HOVER_LOCAL, 1.0),
            CAMP_LIGHT_HOVER_LOCAL + CAMP_LIGHT_ESCAPE_END_OFFSET
        );
        assert_eq!(
            camp_light_escape_intensity(STRANGE_LIGHT_INTENSITY, 0.0),
            STRANGE_LIGHT_INTENSITY
        );
        assert_eq!(
            camp_light_escape_intensity(STRANGE_LIGHT_INTENSITY, 1.0),
            0.0
        );
    }
}
