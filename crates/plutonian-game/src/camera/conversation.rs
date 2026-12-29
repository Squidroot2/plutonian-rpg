//! Temporary framing of the speaker during a conversation.
//!
//! The framing never writes [`Orbit`]:
//! it blends the camera away from the player's own shot and back,
//! so dismissal restores that shot by construction.

use super::camera::{CAMERA_CUT_DISTANCE_M, CAMERA_PROBE_RADIUS_M, Orbit, Rig, angle_between};
use crate::{
    content::NpcId,
    dialogue::{Dialogue, Screen, Speaker},
    player::Player,
    quest::QuestJournal,
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// How long the camera takes to reach the speaker's shot, and to return.
const EASE_S: f32 = 0.4;
/// Camera distance from the speaker when nothing is in the way.
const DISTANCE_M: f32 = 4.8;
/// A tighter shot crowds the player against the speaker,
/// so it is taken only when no angle offers this much room.
const ROOMY_DISTANCE_M: f32 = 4.0;
/// A shot squeezed closer than this is obstructed.
const MIN_DISTANCE_M: f32 = 2.2;
/// Level first, then raised to look over counters and low walls.
const PITCHES_RAD: [f32; 2] = [0.2, 0.55];
/// How far above the middle of the view the head sits, per metre of distance.
/// Looking that far under it keeps the speaker clear of the lower-screen panel,
/// and leaves room above for ears and the compass.
const HEAD_RISE_PER_M: f32 = 0.24;
/// The shot orbits the upper chest, which clears counters the waist would not.
const PIVOT_BELOW_HEAD_M: f32 = 0.6;
/// Swings off the speaker-to-player line, most preferred first.
/// Each leaves the player beside the speaker rather than in front.
const SWINGS_RAD: [f32; 3] = [1.15, 1.55, 2.0];

/// The conversation shot and how far the camera has moved into it.
#[derive(Resource, Default)]
pub struct ConversationFraming {
    shot: Option<Shot>,
    /// The latest framed rig, kept so dismissal can ease out of it.
    held: Option<Rig>,
    /// Whose shot `held` is, outliving the conversation while easing out.
    framed: Option<Entity>,
    /// Linear blend from the player's shot (0) to the speaker's (1).
    weight: f32,
    player_at: Option<Vec3>,
}

/// The choice made for one conversation.
struct Shot {
    speaker: Entity,
    /// `None` keeps the player's own shot.
    angle: Option<Angle>,
}

/// Where a shot stands around the speaker.
#[derive(Clone, Copy)]
struct Angle {
    swing: f32,
    pitch: f32,
}

impl ConversationFraming {
    /// The rig the camera should use, given the player's own.
    pub(super) fn apply(&self, own: Rig) -> Rig {
        self.held.map_or(own, |held| {
            own.blend(held, self.weight * self.weight * (3.0 - 2.0 * self.weight))
        })
    }

    /// The speaker the shot orbits, which must not count as an obstruction:
    /// the pivot sits inside its collider.
    pub(super) fn speaker(&self) -> Option<Entity> {
        self.held.and(self.framed)
    }

    /// Whether the blend has arrived at either shot, so no ease is under way.
    /// A conversation just opened reads as at rest until the camera has run once.
    pub fn is_at_rest(&self) -> bool {
        self.weight == 0.0 || self.weight == 1.0
    }

    /// Whether the camera has fully arrived at the speaker's shot,
    /// as opposed to easing or keeping the player's own view.
    pub fn is_on_speaker(&self) -> bool {
        self.weight == 1.0
    }

    fn advance(&mut self, framed: Option<Rig>, delta_s: f32) {
        let step = delta_s / EASE_S;
        if let Some(rig) = framed {
            self.held = Some(rig);
            self.weight = (self.weight + step).min(1.0);
        } else {
            self.weight = (self.weight - step).max(0.0);
            if self.weight == 0.0 {
                self.held = None;
            }
        }
    }
}

/// The camera yaw at one swing off the speaker-to-player line.
fn shot_yaw(head: Vec3, player: Vec3, swing: f32) -> f32 {
    let back = player - head;
    back.x.atan2(back.z) + swing
}

/// The speaker's shot from `distance` away, looking further down the body
/// from afar than from close so the head stays in the same place on screen.
fn shot_rig(head: Vec3, yaw: f32, pitch: f32, distance: f32) -> Rig {
    Rig {
        pivot: head - Vec3::Y * PIVOT_BELOW_HEAD_M,
        yaw,
        pitch,
        distance,
        look_drop: HEAD_RISE_PER_M * distance - PIVOT_BELOW_HEAD_M,
    }
}

/// Candidate angles, most preferred first.
/// Each swing takes the side nearer the current yaw first
/// so the camera travels no further than it has to.
fn angles(head: Vec3, player: Vec3, current_yaw: f32) -> impl Iterator<Item = Angle> {
    PITCHES_RAD.into_iter().flat_map(move |pitch| {
        SWINGS_RAD.into_iter().flat_map(move |swing| {
            let turn = |swing| angle_between(current_yaw, shot_yaw(head, player, swing)).abs();
            let near = if turn(swing) <= turn(-swing) {
                swing
            } else {
                -swing
            };
            [near, -near].map(|swing| Angle { swing, pitch })
        })
    })
}

pub(super) fn frame_conversation(
    mut framing: ResMut<ConversationFraming>,
    time: Res<Time>,
    orbit: Res<Orbit>,
    dialogue: Res<Dialogue>,
    journal: Res<QuestJournal>,
    spatial: SpatialQuery,
    player: Query<(Entity, &Transform), With<Player>>,
    speakers: Query<(&Transform, &Collider), With<Speaker>>,
) {
    let Ok((player, transform)) = player.single() else {
        return;
    };
    let position = transform.translation;
    // A teleport within the Area, such as fall recovery, leaves nothing to ease out of.
    // Loads and transfers reset this resource themselves.
    if framing
        .player_at
        .is_some_and(|last| last.distance(position) > CAMERA_CUT_DISTANCE_M)
    {
        *framing = ConversationFraming::default();
    }
    if framing.player_at != Some(position) {
        framing.player_at = Some(position);
    }

    let conversation = match dialogue.screen() {
        Some(Screen::Conversation {
            speaker, profile, ..
        }) => Some((*speaker, *profile)),
        _ => None,
    };
    let Some((speaker, profile)) = conversation else {
        if framing.shot.is_some() || framing.held.is_some() {
            framing.shot = None;
            framing.advance(None, time.delta_secs());
        }
        return;
    };
    // The top of the speaker's body, wherever their origin is and however tall they are.
    let head = speakers.get(speaker).ok().map(|(transform, collider)| {
        let top = collider
            .aabb(transform.translation, transform.rotation, 0.0)
            .max
            .y;
        transform.translation.with_y(top)
    });
    // The shot at this angle, as far back as the surroundings allow.
    let fit = |head: Vec3, angle: Angle| {
        let yaw = shot_yaw(head, position, angle.swing);
        let full = shot_rig(head, yaw, angle.pitch, DISTANCE_M);
        let distance = spatial
            .cast_shape(
                &Collider::sphere(CAMERA_PROBE_RADIUS_M),
                full.pivot,
                Quat::IDENTITY,
                full.direction(),
                &ShapeCastConfig::from_max_distance(DISTANCE_M),
                &SpatialQueryFilter::from_excluded_entities([player, speaker]),
            )
            .map_or(DISTANCE_M, |hit| hit.distance);
        (distance >= MIN_DISTANCE_M).then(|| shot_rig(head, yaw, angle.pitch, distance))
    };
    if framing
        .shot
        .as_ref()
        .is_none_or(|shot| shot.speaker != speaker)
    {
        // The overlook arrival composes its own shot before speaking.
        let arrival =
            profile == NpcId::Auditor && journal.expects_fact(crate::quest::SPOKE_TO_AUDITOR);
        let angle = head.filter(|_| !arrival).and_then(|head| {
            let candidates = || angles(head, position, orbit.yaw);
            candidates()
                .find(|angle| fit(head, *angle).is_some_and(|rig| rig.distance >= ROOMY_DISTANCE_M))
                .or_else(|| candidates().find(|angle| fit(head, *angle).is_some()))
        });
        framing.shot = Some(Shot { speaker, angle });
    }
    let framed = framing
        .shot
        .as_ref()
        .and_then(|shot| shot.angle)
        .zip(head)
        .and_then(|(angle, head)| fit(head, angle));
    // An obstructed or missing speaker gives the view back for good,
    // rather than swinging to and fro as things move.
    if framed.is_none()
        && let Some(shot) = &mut framing.shot
    {
        shot.angle = None;
    }
    if framed.is_some() {
        framing.framed = Some(speaker);
    }
    framing.advance(framed, time.delta_secs());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{FollowCamera, follow};
    use crate::{dialogue::test_catalog, world::AreaId};
    use std::time::Duration;

    const STEP_S: f32 = 0.05;
    const SPEAKER_HEIGHT_M: f32 = 2.0;

    fn framing_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::transform::TransformPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f32(STEP_S),
        ))
        .init_resource::<Orbit>()
        .init_resource::<ConversationFraming>()
        .init_resource::<Dialogue>()
        .init_resource::<QuestJournal>()
        .add_systems(Update, (frame_conversation, follow).chain());
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.spawn((Player::default(), Transform::from_xyz(0.0, 1.0, 0.0)));
        world.spawn((
            FollowCamera,
            Transform::default(),
            Projection::Perspective(PerspectiveProjection::default()),
        ));
        let speaker = world
            .spawn((
                Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.35),
                Transform::from_xyz(0.0, 0.0, -2.0),
                RigidBody::Static,
                crate::crossing::villager_collider(SPEAKER_HEIGHT_M),
            ))
            .id();
        (app, speaker)
    }

    fn talk(app: &mut App, entity: Entity) {
        let catalog = test_catalog();
        let profile = catalog.profile(NpcId::Nemi).expect("shipped Nemi profile");
        let speaker = Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.35);
        app.world_mut()
            .resource_mut::<Dialogue>()
            .start(entity, &speaker, profile, None);
    }

    fn settle(app: &mut App) -> Transform {
        for _ in 0..20 {
            app.update();
        }
        camera(app)
    }

    fn camera(app: &mut App) -> Transform {
        *app.world_mut()
            .query_filtered::<&Transform, With<FollowCamera>>()
            .single(app.world())
            .expect("one follow camera")
    }

    #[test]
    fn conversation_eases_to_the_speaker_and_back_to_the_players_orbit() {
        let (mut app, speaker) = framing_app();
        let own = settle(&mut app);
        let orbit = app.world().resource::<Orbit>().yaw;

        talk(&mut app, speaker);
        app.update();
        let first = camera(&mut app);
        let framed = settle(&mut app);
        assert!(
            first.translation.distance(own.translation)
                < framed.translation.distance(own.translation),
            "the camera eases rather than cuts"
        );
        // Both the chest and the top of the head of a feet-origin speaker.
        for height in [1.3, SPEAKER_HEIGHT_M] {
            let point = Vec3::new(0.0, height, -2.0);
            let seen = framed.compute_affine().inverse().transform_point3(point);
            let half_fov = PerspectiveProjection::default().fov / 2.0;
            assert!(
                seen.y > 0.0,
                "the speaker sits above centre, clear of the panel"
            );
            assert!(
                seen.y / -seen.z < half_fov.tan() * 0.8,
                "the head is not cut off by the top of the view"
            );
        }
        assert_eq!(app.world().resource::<Orbit>().yaw, orbit);

        app.world_mut().resource_mut::<Dialogue>().clear();
        app.update();
        assert!(
            camera(&mut app).translation.distance(own.translation) > 0.01,
            "dismissal does not jump"
        );
        let returned = settle(&mut app);
        assert!(returned.translation.abs_diff_eq(own.translation, 1e-4));
    }

    /// Conversation framing stands down only while the meeting is
    /// pending (the scripted arrival shot stands): before it
    /// starts, after it completes live, after a checkpoint
    /// restore, and on a live repeat visit in the same session,
    /// the auditor frames like any other speaker.
    #[test]
    fn auditor_framing_is_suppressed_only_while_the_meeting_is_pending() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Case {
            Before,
            Pending,
            LiveCompleted,
            RestoredCompleted,
            LiveRepeat,
        }

        for case in [
            Case::Before,
            Case::Pending,
            Case::LiveCompleted,
            Case::RestoredCompleted,
            Case::LiveRepeat,
        ] {
            let (mut app, speaker) = framing_app();
            let mut journal = crate::quest::test_journal();
            match case {
                Case::Before => {}
                Case::Pending | Case::LiveRepeat => {
                    journal.sync_discovered_locations([crate::content::ContentId::new("overlook")]);
                }
                Case::LiveCompleted => {
                    journal.sync_discovered_locations([crate::content::ContentId::new("overlook")]);
                    journal.record_fact(crate::quest::SPOKE_TO_AUDITOR);
                }
                Case::RestoredCompleted => {
                    journal.sync_discovered_locations([crate::content::ContentId::new("overlook")]);
                    journal.record_fact(crate::quest::SPOKE_TO_AUDITOR);
                    let saved = journal.snapshot();
                    app.insert_resource(crate::quest::restore_test_journal(&saved));
                }
            }
            if case != Case::RestoredCompleted {
                app.insert_resource(journal);
            }
            let own = settle(&mut app);
            let start_auditor = |app: &mut App| {
                let catalog = test_catalog();
                let profile = catalog
                    .profile(NpcId::Auditor)
                    .expect("shipped Auditor profile");
                app.world_mut().resource_mut::<Dialogue>().start(
                    speaker,
                    &Speaker::new(NpcId::Auditor, AreaId::NivalisBasin, 0.35),
                    profile,
                    None,
                );
            };
            start_auditor(&mut app);
            match case {
                Case::Pending => {
                    assert_eq!(
                        settle(&mut app),
                        own,
                        "pending meeting keeps the scripted arrival shot"
                    );
                }
                Case::LiveRepeat => {
                    assert_eq!(
                        settle(&mut app),
                        own,
                        "first visit while pending keeps the scripted shot"
                    );
                    // Speak in this session, then visit again: the
                    // repeat conversation frames normally.
                    app.world_mut()
                        .resource_mut::<QuestJournal>()
                        .record_fact(crate::quest::SPOKE_TO_AUDITOR);
                    app.world_mut().resource_mut::<Dialogue>().clear();
                    app.update();
                    start_auditor(&mut app);
                    assert_ne!(
                        settle(&mut app),
                        own,
                        "live repeat visit after speaking frames normally"
                    );
                }
                engaged => {
                    assert_ne!(
                        settle(&mut app),
                        own,
                        "{engaged:?}: framing engages when no meeting is pending"
                    );
                }
            }
        }
    }

    #[test]
    fn missing_or_enclosed_speaker_keeps_the_players_shot() {
        let (mut app, speaker) = framing_app();
        let own = settle(&mut app);
        talk(&mut app, Entity::PLACEHOLDER);
        assert_eq!(settle(&mut app), own, "no speaker to frame");

        app.world_mut().resource_mut::<Dialogue>().clear();
        // Walls close around the speaker leave no room for any swing.
        for (x, z, size_x, size_z) in [
            (-0.7, -2.0, 0.1, 1.4),
            (0.7, -2.0, 0.1, 1.4),
            (0.0, -2.7, 1.4, 0.1),
            (0.0, -1.3, 1.4, 0.1),
        ] {
            app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(size_x, 4.0, size_z),
                Transform::from_xyz(x, 1.0, z),
            ));
        }
        let own = settle(&mut app);
        talk(&mut app, speaker);
        assert_eq!(settle(&mut app), own, "every swing is obstructed");
    }
}
