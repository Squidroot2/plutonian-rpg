//! The second light and the auditor's first approach on the Listening Flats.
use super::{caravan::AuditorPlacement, village};
use crate::{
    GameState,
    camera::{FollowCamera, Orbit},
    combat::Dead,
    content::{Areas, NpcId, Npcs, basin_local},
    dialogue::{Dialogue, DialogueCatalog, Speaker},
    enemy::{GroundMovement, clear_path},
    experience::ExperienceUpdates,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    npc_flight::FleeState,
    player::{NpcGait, Player},
    player_menu::PlayerMenu,
    quest::{AUDITOR_MEETING, QuestJournal, QuestStatus},
    terrain::{ground_heading, walkable_height},
    world::{AreaId, SessionEntity, SpawnAreaContent, WorldLayout},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::VecDeque;

// Valley and light-path bounds below are Basin-local metres; the Basin
// origin is subtracted once at the encounter boundary.
const VALLEY_EAST_X: f32 = -85.0;
const VALLEY_LIP_Z: f32 = 65.0;
// Inside the north rim, short of the worm canyon that runs behind it.
const VALLEY_NORTH_Z: f32 = -45.0;
const LIGHT_X: f32 = -109.0;
const CLIMB_PER_M: f32 = 0.65;
const LIGHT_RADIUS_M: f32 = 0.56;
pub(crate) const STRANGE_LIGHT_INTENSITY: f32 = 180_000.0;
const STRANGE_LIGHT_RANGE_M: f32 = 14.0;
const LIGHT_LEAD_M: f32 = 52.0;
const FAR_WALL_Z: f32 = -24.0;
const LIGHT_HEIGHT_M: f32 = 6.5;
const LOOK_ANGLE_DEG: f32 = 17.0;
const RESPONSE_S: [f32; 3] = [0.85, 0.38, 0.0];
const TURN_M: f32 = 0.45;
const SYNC_PAUSE_S: f32 = 0.65;
const STILL_S: f32 = 4.5;
const WATCH_LIMIT_S: f32 = 12.0;
const INDEPENDENT_STEP_M: f32 = 3.0;
const STEP_SPEED_MPS: f32 = 4.0;
const HOLD_S: f32 = 1.0;
const MAX_OFFSET_M: f32 = 12.0;
const ARRIVAL_M: f32 = 1.85;
const APPROACH_M: f32 = 4.0;
const APPROACH_HEIGHT_TOLERANCE_M: f32 = 0.45;
const OVERLOOK_APPROACH_Z: f32 = 90.0;
const RIDGE_Z: f32 = 69.5;
const RETRY_AFTER_S: f32 = 5.0;
const TALK_PITCH: f32 = 0.26;
// Keep the auditor beside the player's silhouette in the third-person view.
const TALK_OFFSET_RAD: f32 = 0.52;

#[derive(Component, Default)]
enum Encounter {
    #[default]
    Waiting,
    Learning(Imitation),
    Ready,
    Approach {
        elapsed: f32,
    },
    Talking,
}

pub(super) fn register(app: &mut App) {
    app.add_observer(spawn_light).add_systems(
        Update,
        encounter
            .after(ExperienceUpdates)
            .run_if(in_state(GameState::Playing))
            .run_if(crate::world::transfer::input_unlocked),
    );
}

/// Shared visual components for the strange light phenomenon so sightings
/// across Areas read as the same light.
pub(crate) fn strange_light_visuals(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> (Mesh3d, MeshMaterial3d<StandardMaterial>, PointLight) {
    (
        Mesh3d(meshes.add(Sphere::new(LIGHT_RADIUS_M))),
        MeshMaterial3d(materials.add(StandardMaterial {
            emissive: LinearRgba::rgb(6.0, 28.0, 32.0),
            fog_enabled: false,
            ..default()
        })),
        PointLight {
            color: Color::srgb(0.42, 0.94, 1.0),
            intensity: STRANGE_LIGHT_INTENSITY,
            range: STRANGE_LIGHT_RANGE_M,
            ..default()
        },
    )
}

fn spawn_light(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area != AreaId::NivalisBasin || *layout != WorldLayout::Campaign {
        return;
    }
    commands.spawn((
        Name::new("Second light"),
        SessionEntity,
        Encounter::default(),
        strange_light_visuals(&mut meshes, &mut materials),
        Visibility::Hidden,
    ));
}

/// Whether a Basin-local point lies in the valley below the overlook.
/// A jump down either side of the markers can miss the discovery circle entirely.
pub(crate) fn in_valley_local(position_local: Vec3) -> bool {
    position_local.x < VALLEY_EAST_X && (VALLEY_NORTH_Z..VALLEY_LIP_Z).contains(&position_local.z)
}

/// The wider Basin-local window (past the lip, up to the approach ridge)
/// in which the encounter is live.
fn in_approach_window_local(position_local: Vec3) -> bool {
    position_local.x < VALLEY_EAST_X
        && (VALLEY_NORTH_Z..OVERLOOK_APPROACH_Z).contains(&position_local.z)
}

/// The Basin-local light target, keeping the reached local X past Waiting.
fn light_target_local(player_local: Vec3, previous_local_x: Option<f32>) -> Vec3 {
    let mut target = light_position_local(player_local);
    if let Some(x) = previous_local_x {
        target.x = x;
    }
    target
}

/// The second light's target for a Basin-local player position.
fn light_position_local(player_local: Vec3) -> Vec3 {
    // The ice ends here. Carry the remaining retreat up the sheer wall.
    let lead = player_local.z.min(RIDGE_Z) - LIGHT_LEAD_M;
    let climb = (FAR_WALL_Z - lead).max(0.0);
    Vec3::new(
        LIGHT_X,
        LIGHT_HEIGHT_M + climb * CLIMB_PER_M,
        lead.max(FAR_WALL_Z),
    )
}

fn sees_light(
    spatial: &SpatialQuery,
    camera: &Transform,
    eye: Vec3,
    light: Vec3,
    player: Entity,
) -> bool {
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    let direction = (light - camera.translation).normalize_or_zero();
    camera.forward().dot(direction) >= LOOK_ANGLE_DEG.to_radians().cos()
        && clear_path(spatial, &filter, camera.translation, light)
        && clear_path(spatial, &filter, eye, light)
}

/// Try the rear arc in order so pillars and the cliff lip cannot strand a speaker.
fn approach_start(
    spatial: &SpatialQuery,
    player: Entity,
    auditor: Entity,
    eye: Vec3,
    behind: Vec3,
) -> Option<Vec3> {
    let filter = SpatialQueryFilter::from_excluded_entities([player, auditor]);
    for distance in [APPROACH_M, INTERACT_RANGE] {
        for angle in [0.0_f32, 35.0, -35.0, 70.0, -70.0] {
            let point = eye + Quat::from_rotation_y(angle.to_radians()) * behind * distance;
            let Some(y) = walkable_height(spatial, &filter, point + Vec3::Y, distance + 1.0, 0.0)
            else {
                continue;
            };
            let feet = point.with_y(y);
            let expected_y = eye.y - INTERACT_HEIGHT - crate::player::PLAYER_GROUND_OFFSET;
            if (feet.y - expected_y).abs() <= APPROACH_HEIGHT_TOLERANCE_M
                && clear_path(spatial, &filter, eye, feet + Vec3::Y)
            {
                return Some(feet);
            }
        }
    }
    None
}

/// Send the auditor offstage and hide him, as after a failed approach.
/// Offstage is an explicit placement state: hidden, silent, and recorded
/// on his placement so `place_auditor` does not undo the dismissal.
fn dismiss_auditor(
    commands: &mut Commands,
    entity: Entity,
    traveler: &mut Transform,
    visible: &mut Visibility,
    walk: &mut GroundMovement,
    placement: &mut AuditorPlacement,
    offstage: Vec3,
) {
    walk.destination = None;
    *visible = Visibility::Hidden;
    traveler.translation = offstage;
    placement.mark_offstage();
    commands.entity(entity).remove::<Speaker>();
}

fn encounter(
    mut commands: Commands,
    time: Res<Time>,
    spatial: SpatialQuery,
    journal: Res<QuestJournal>,
    areas: Res<Areas>,
    (catalog, npcs): (Res<DialogueCatalog>, Res<Npcs>),
    mut dialogue: ResMut<Dialogue>,
    menu: Option<Res<PlayerMenu>>,
    mut orbit: ResMut<Orbit>,
    players: Query<(Entity, &Player, &Transform), Without<Dead>>,
    cameras: Query<&Transform, (With<FollowCamera>, Without<Player>)>,
    mut lights: Query<
        (&mut Encounter, &mut Transform, &mut Visibility),
        (Without<Player>, Without<FollowCamera>),
    >,
    mut auditors: Query<
        (
            Entity,
            &mut Transform,
            &mut Visibility,
            &mut GroundMovement,
            &mut NpcGait,
            &FleeState,
            &mut AuditorPlacement,
        ),
        (
            With<AuditorPlacement>,
            Without<Dead>,
            Without<Encounter>,
            Without<Player>,
            Without<FollowCamera>,
        ),
    >,
) {
    let (Ok((player, controller, pose)), Ok(camera), Ok((mut scene, mut light, mut visibility))) =
        (players.single(), cameras.single(), lights.single_mut())
    else {
        return;
    };
    if controller.area != AreaId::NivalisBasin {
        return;
    }
    let position = pose.translation;
    // Valley limits and the light path are Basin-local; resolve the player
    // once here. Sight lines, approach rays and live motion stay world-space.
    let Some(local_position) = basin_local(&areas, position) else {
        return;
    };
    let eye = position + Vec3::Y * INTERACT_HEIGHT;
    let active = journal.status(AUDITOR_MEETING) == Some(QuestStatus::Active);
    let nearby = in_approach_window_local(local_position);
    if journal.is_complete(AUDITOR_MEETING) {
        if !dialogue.is_open() {
            visibility.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    if !nearby {
        visibility.set_if_neq(Visibility::Hidden);
        if matches!(*scene, Encounter::Talking) {
            return;
        }
        // Leaving the overlook cancels the lesson and any approach, so the
        // meeting can only happen here and in the valley below it.
        if matches!(*scene, Encounter::Approach { .. })
            && let Ok((entity, mut traveler, mut visible, mut walk, _, _, mut placement)) =
                auditors.single_mut()
        {
            dismiss_auditor(
                &mut commands,
                entity,
                &mut traveler,
                &mut visible,
                &mut walk,
                &mut placement,
                super::offstage_post(&areas),
            );
        }
        *scene = Encounter::Waiting;
        return;
    }
    visibility.set_if_neq(Visibility::Inherited);
    // The light path is Basin-local: fold the imitation's X-only replay into
    // the local target, keeping its reached local X, and resolve it once below.
    let previous_local_x = (!matches!(*scene, Encounter::Waiting))
        .then(|| basin_local(&areas, light.translation).map(|point| point.x))
        .flatten();
    let mut local_target = light_target_local(local_position, previous_local_x);
    if dialogue.is_open() || menu.is_some_and(|menu| menu.is_open()) {
        light.translation = super::basin_point(&areas, local_target);
        return;
    }
    let mut learning_pending = false;
    match scene.as_mut() {
        Encounter::Waiting => {
            light.translation = super::basin_point(&areas, local_target);
            if active
                && journal.is_location_discovered(crate::crossing::OVERLOOK_LOCATION_ID)
                && sees_light(&spatial, camera, eye, light.translation, player)
            {
                *scene = Encounter::Learning(Imitation::new(local_position.x));
            }
            return;
        }
        Encounter::Learning(motion) => {
            let done = motion.advance(local_position.x, time.delta_secs());
            local_target.x = LIGHT_X + motion.offset;
            learning_pending = !done;
            if done {
                *scene = Encounter::Ready;
            }
        }
        Encounter::Ready => {}
        Encounter::Talking => {
            light.translation = super::basin_point(&areas, local_target);
            return;
        }
        Encounter::Approach { .. } => {}
    }
    light.translation = super::basin_point(&areas, local_target);
    if learning_pending {
        return;
    }
    let Ok((auditor, mut traveler, mut visible, mut walk, mut gait, flee, mut placement)) =
        auditors.single_mut()
    else {
        return;
    };
    if !active || !flee.can_talk() {
        walk.destination = None;
        return;
    }
    if matches!(*scene, Encounter::Ready) {
        if !controller.grounded {
            return;
        }
        let behind = -crate::camera::orbit_forward(orbit.yaw);
        let Some(start) = approach_start(&spatial, player, auditor, eye, behind) else {
            return;
        };
        traveler.translation = start;
        traveler.rotation = ground_heading(position - start);
        *visible = Visibility::Inherited;
        *scene = Encounter::Approach { elapsed: 0.0 };
    }
    let Encounter::Approach { elapsed } = scene.as_mut() else {
        return;
    };
    *elapsed += time.delta_secs();
    let speaker = village::speaker(&npcs, NpcId::Auditor);
    let delta = speaker.point(&traveler) - eye;
    if controller.grounded
        && delta.xz().length() <= ARRIVAL_M
        && delta.length() < INTERACT_RANGE
        && unobstructed(&spatial, eye, delta, delta.length(), player, auditor)
    {
        let profile = catalog
            .profile(speaker.profile)
            .expect("validated auditor profile");
        walk.destination = None;
        *gait = NpcGait::Idle;
        orbit.yaw = (-delta.x).atan2(-delta.z) + TALK_OFFSET_RAD;
        orbit.pitch = TALK_PITCH;
        dialogue.start(
            auditor,
            &speaker,
            profile,
            profile.topic(AUDITOR_MEETING.key()),
        );
        commands.entity(auditor).insert(speaker);
        *scene = Encounter::Talking;
    } else if *elapsed >= RETRY_AFTER_S {
        // A player can jump into the valley during the walk-in.
        dismiss_auditor(
            &mut commands,
            auditor,
            &mut traveler,
            &mut visible,
            &mut walk,
            &mut placement,
            super::offstage_post(&areas),
        );
        *scene = Encounter::Ready;
    } else {
        walk.destination = Some(position);
        if walk.moving {
            *gait = NpcGait::Walk(walk.speed);
        }
    }
}

/// Replay lateral travel along the ridge. Each deliberate reversal shortens
/// the replay delay. The final reversal belongs to the light alone.
#[derive(Default)]
struct Imitation {
    origin: f32,
    extreme: f32,
    direction: f32,
    turns: usize,
    delay: f32,
    elapsed: f32,
    still: f32,
    samples: VecDeque<(f32, f32)>,
    offset: f32,
    lead: Option<f32>,
    held: f32,
}

impl Imitation {
    fn new(x: f32) -> Self {
        Self {
            origin: x,
            delay: RESPONSE_S[0],
            extreme: x,
            ..default()
        }
    }

    fn advance(&mut self, x: f32, dt: f32) -> bool {
        if let Some(goal) = self.lead {
            let step = STEP_SPEED_MPS * dt;
            self.offset += (goal - self.offset).clamp(-step, step);
            if self.offset == goal {
                self.held += dt;
            }
            return self.held >= HOLD_S;
        }
        self.elapsed += dt;
        self.still += dt;
        let travel = x - self.extreme;
        if travel * self.direction > 0.0 {
            self.extreme = x;
            self.still = 0.0;
        } else if travel.abs() >= TURN_M {
            if self.direction != 0.0 {
                self.turns += 1;
            }
            self.direction = travel.signum();
            self.extreme = x;
            self.still = 0.0;
        }
        // Catch up at twice normal speed instead of jumping over the turn.
        let target = RESPONSE_S[self.turns.min(RESPONSE_S.len() - 1)];
        self.delay = (self.delay - dt).max(target);
        self.samples.push_back((
            self.elapsed,
            (x - self.origin).clamp(-MAX_OFFSET_M, MAX_OFFSET_M),
        ));
        while let Some(&(at, offset)) = self.samples.front() {
            if at > self.elapsed - self.delay {
                break;
            }
            self.offset = offset;
            self.samples.pop_front();
        }
        // A motionless observer must also see the light take the initiative.
        if (self.delay == 0.0 && self.still >= SYNC_PAUSE_S)
            || self.still >= STILL_S
            || self.elapsed >= WATCH_LIMIT_S
        {
            let direction = if self.direction == 0.0 {
                1.0
            } else {
                -self.direction
            };
            self.lead = Some(self.offset + direction * INDEPENDENT_STEP_M);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_lags_then_matches_then_reverses_without_the_player() {
        let mut light = Imitation::new(0.0);
        let dt = RESPONSE_S[0] / 20.0;
        let stride = TURN_M * 2.0;
        light.advance(stride, dt);
        assert_eq!(light.offset, 0.0);
        while light.elapsed < RESPONSE_S[0] + 2.0 * dt {
            light.advance(stride, dt);
        }
        assert_eq!(light.offset, stride);
        light.advance(0.0, dt);
        assert_eq!(light.offset, stride);
        let reversed_at = light.elapsed;
        while light.elapsed < reversed_at + RESPONSE_S[1] + dt * 2.0 {
            light.advance(0.0, dt);
        }
        assert_eq!(light.offset, 0.0);
        light.advance(stride, dt);
        let turned_at = light.elapsed;
        while light.elapsed < turned_at + RESPONSE_S[1] {
            light.advance(stride, dt);
        }
        light.advance(stride * 2.0, dt);
        assert_eq!(light.offset, stride * 2.0);
        let stopped_at = light.elapsed;
        while light.elapsed < stopped_at + SYNC_PAUSE_S && light.lead.is_none() {
            light.advance(stride * 2.0, dt);
        }
        light.advance(stride * 2.0, dt);
        light.advance(stride * 2.0, dt);
        assert!(light.offset < stride * 2.0);
    }

    #[test]
    fn shifted_basin_keeps_valley_approach_and_light_path_relative() {
        let delta = Vec3::new(120.0, 35.0, -240.0);
        let mut shifted = crate::content::test_areas();
        crate::content::shift_area_origin(&mut shifted, AreaId::NivalisBasin, delta);
        let base = crate::content::test_areas();

        // Approach on the ridge, valley bypass below the markers, retreat
        // past the lip inside the approach window, and east of the valley.
        let locals = [
            Vec3::new(-100.0, 15.0, 69.5),
            Vec3::new(-100.0, 0.0, 0.0),
            Vec3::new(-100.0, 5.0, OVERLOOK_APPROACH_Z - 1.0),
            Vec3::new(-80.0, 0.0, 0.0),
        ];
        for local in locals {
            let world = super::super::basin_point(&shifted, local);
            assert_eq!(
                world,
                super::super::basin_point(&base, local) + delta,
                "{local}"
            );
            let resolved_local = basin_local(&shifted, world).expect("finite world point");
            assert_eq!(resolved_local, local, "{local}");
            assert_eq!(
                in_valley_local(resolved_local),
                in_valley_local(local),
                "{local}"
            );
            assert_eq!(
                in_approach_window_local(resolved_local),
                in_approach_window_local(local),
                "{local}"
            );
            // Initial light placement: same local path, shifted in world.
            assert_eq!(
                super::super::basin_point(&shifted, light_position_local(resolved_local)),
                super::super::basin_point(&base, light_position_local(local)) + delta,
                "{local}"
            );
        }
        assert!(in_valley_local(locals[1]) && !in_valley_local(locals[2]));
        assert!(in_approach_window_local(locals[2]) && !in_approach_window_local(locals[3]));

        // Learning step: replaying lateral travel fed with the shifted
        // world's Basin-local X yields the same offsets, and the final
        // X-only target resolves to the same relative world position.
        let dt = RESPONSE_S[0] / 20.0;
        let stride = TURN_M * 2.0;
        let start_local_x = locals[0].x;
        let mut base_light = Imitation::new(start_local_x);
        let start_world = super::super::basin_point(&shifted, Vec3::new(start_local_x, 0.0, 0.0));
        let mut shifted_light = Imitation::new(
            basin_local(&shifted, start_world)
                .expect("finite world point")
                .x,
        );
        for _ in 0..40 {
            base_light.advance(start_local_x + stride, dt);
            let world_x =
                super::super::basin_point(&shifted, Vec3::new(start_local_x + stride, 0.0, 0.0));
            shifted_light.advance(
                basin_local(&shifted, world_x)
                    .expect("finite world point")
                    .x,
                dt,
            );
            assert_eq!(shifted_light.offset, base_light.offset);
        }
        assert!(base_light.offset > 0.0, "the replay must have moved");
        let base_target = Vec3::new(
            LIGHT_X + base_light.offset,
            light_position_local(locals[0]).y,
            light_position_local(locals[0]).z,
        );
        let shifted_target = Vec3::new(
            LIGHT_X + shifted_light.offset,
            light_position_local(locals[0]).y,
            light_position_local(locals[0]).z,
        );
        assert_eq!(
            super::super::basin_point(&shifted, shifted_target),
            super::super::basin_point(&base, base_target) + delta
        );
    }
}
