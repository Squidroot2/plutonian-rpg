//! The second light and the auditor's first approach on the Listening Flats.
use super::{caravan::AuditorPlacement, village};
use crate::{
    GameState,
    camera::{FollowCamera, Orbit},
    combat::Dead,
    content::NpcId,
    dialogue::{Dialogue, DialogueCatalog},
    enemy::{GroundMovement, clear_path},
    experience::ExperienceUpdates,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    loading::GameAssets,
    nemi::FleeState,
    player::{NpcGait, Player},
    quest::{AUDITOR_MEETING, QuestAction, QuestJournal, QuestStatus},
    terrain::{ground_heading, walkable_height},
    ui::menu_ui::PlayerMenu,
    world::{Area, SessionEntity, SpawnAreaContent, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{
    audio::{SpatialScale, Volume},
    prelude::*,
};

const VALLEY_EAST_X: f32 = -85.0;
const VALLEY_LIP_Z: f32 = 65.0;
const LIGHT_X: f32 = -109.0;
const CLIMB_PER_M: f32 = 0.65;
const LIGHT_RADIUS_M: f32 = 0.56;
const LIGHT_LEAD_M: f32 = 52.0;
const FAR_WALL_Z: f32 = -24.0;
const LIGHT_HEIGHT_M: f32 = 6.5;
const LOOK_ANGLE_DEG: f32 = 17.0;
const ECHO_COUNT: u8 = 3;
const ECHO_VOLUME: f32 = 0.36;
const ECHO_SCALE: f32 = 0.014;
const ARRIVAL_M: f32 = 1.85;
const APPROACH_M: f32 = 4.0;
const APPROACH_HEIGHT_TOLERANCE_M: f32 = 0.45;
const OVERLOOK_APPROACH_Z: f32 = 76.0;
const RETRY_AFTER_S: f32 = 5.0;
const TALK_PITCH: f32 = 0.26;
// Keep the auditor beside the player's silhouette in the third-person view.
const TALK_OFFSET_RAD: f32 = 0.52;

#[derive(Component, Default)]
enum Encounter {
    #[default]
    Waiting,
    Echoes {
        remaining: u8,
        delay: f32,
        interval: f32,
    },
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

fn spawn_light(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area != Area::Surface || *layout != WorldLayout::Campaign {
        return;
    }
    commands.spawn((
        Name::new("Second light"),
        SessionEntity,
        Encounter::default(),
        Mesh3d(meshes.add(Sphere::new(LIGHT_RADIUS_M))),
        MeshMaterial3d(materials.add(StandardMaterial {
            emissive: LinearRgba::rgb(6.0, 28.0, 32.0),
            fog_enabled: false,
            ..default()
        })),
        PointLight {
            color: Color::srgb(0.42, 0.94, 1.0),
            intensity: 180_000.0,
            range: 14.0,
            ..default()
        },
        Visibility::Hidden,
    ));
}

/// A jump down either side of the markers can miss the discovery circle entirely.
pub(crate) fn in_valley(position: Vec3) -> bool {
    position.x < VALLEY_EAST_X && position.z < VALLEY_LIP_Z
}

fn light_position(player: Vec3) -> Vec3 {
    // The ice ends here. Carry the remaining retreat up the sheer wall.
    let lead = player.z - LIGHT_LEAD_M;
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

fn encounter(
    mut commands: Commands,
    time: Res<Time>,
    spatial: SpatialQuery,
    assets: Res<GameAssets>,
    journal: Res<QuestJournal>,
    catalog: Res<DialogueCatalog>,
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
    if controller.area != Area::Surface || !journal.has_occurred(QuestAction::DiscoveredOverlook) {
        return;
    }
    let position = pose.translation;
    let eye = position + Vec3::Y * INTERACT_HEIGHT;
    let active = journal.status(AUDITOR_MEETING) == Some(QuestStatus::Active);
    let nearby = position.x < VALLEY_EAST_X && position.z < OVERLOOK_APPROACH_Z;
    if journal.is_complete(AUDITOR_MEETING) {
        if !dialogue.is_open() {
            visibility.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    if !nearby && matches!(*scene, Encounter::Waiting | Encounter::Talking) {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    }
    visibility.set_if_neq(Visibility::Inherited);
    light.translation = light_position(position);
    if dialogue.is_open() || menu.is_some_and(|menu| menu.is_open()) {
        return;
    }
    match scene.as_mut() {
        Encounter::Waiting => {
            if sees_light(&spatial, camera, eye, light.translation, player) {
                let interval = controller.pace.footstep_interval();
                *scene = Encounter::Echoes {
                    remaining: ECHO_COUNT,
                    delay: interval,
                    interval,
                };
            }
            return;
        }
        Encounter::Echoes {
            remaining,
            delay,
            interval,
        } => {
            if !echo(
                &mut commands,
                &assets,
                light.translation,
                time.delta_secs(),
                remaining,
                delay,
                *interval,
            ) {
                return;
            }
        }
        Encounter::Talking => return,
        Encounter::Approach { .. } => {}
    }
    let Ok((auditor, mut traveler, mut visible, mut walk, mut gait, flee)) = auditors.single_mut()
    else {
        return;
    };
    if !active || !flee.can_talk() {
        walk.destination = None;
        return;
    }
    if matches!(*scene, Encounter::Echoes { .. }) {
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
    let speaker = village::speaker(NpcId::Auditor);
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
        dialogue.start(auditor, &speaker, profile, profile.topic(AUDITOR_MEETING));
        commands.entity(auditor).insert(speaker);
        *scene = Encounter::Talking;
    } else if *elapsed >= RETRY_AFTER_S {
        // A player can jump into the valley during the walk-in.
        walk.destination = None;
        *visible = Visibility::Hidden;
        traveler.translation = super::caravan::OFFSTAGE;
        *scene = Encounter::Echoes {
            remaining: 0,
            delay: 0.0,
            interval: 0.0,
        };
    } else {
        walk.destination = Some(position);
        if walk.moving {
            *gait = NpcGait::Walk(walk.speed);
        }
    }
}

/// Return true after the last echo has had one stride to decay.
fn echo(
    commands: &mut Commands,
    assets: &GameAssets,
    position: Vec3,
    dt: f32,
    remaining: &mut u8,
    delay: &mut f32,
    interval: f32,
) -> bool {
    *delay -= dt;
    if *delay > 0.0 {
        return false;
    }
    if *remaining == 0 {
        return true;
    }
    commands.spawn((
        AudioPlayer::new(assets.footstep_sound.clone()),
        PlaybackSettings::DESPAWN
            .with_spatial(true)
            .with_spatial_scale(SpatialScale::new(ECHO_SCALE))
            .with_volume(Volume::Linear(ECHO_VOLUME)),
        Transform::from_translation(position),
    ));
    *remaining -= 1;
    *delay += interval;
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_retreats_then_climbs_out_of_reach() {
        let lip = light_position(Vec3::new(LIGHT_X, 15.0, VALLEY_LIP_Z));
        let floor = light_position(Vec3::new(LIGHT_X, 0.0, 40.0));
        let wall = light_position(Vec3::new(LIGHT_X, 0.0, FAR_WALL_Z));
        assert!(floor.z < lip.z && wall.z < floor.z);
        assert!(wall.y > lip.y && wall.y > floor.y);
    }
}
