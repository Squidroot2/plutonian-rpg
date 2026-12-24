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
    quest::{QuestAction, QuestJournal},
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
/// Top of a standing speaker above the body centre their transform marks.
const HEAD_ABOVE_CENTRE_M: f32 = 1.5;
/// How far above the middle of the view the head sits, per metre of distance.
/// Looking that far under it keeps the speaker clear of the lower-screen panel.
const HEAD_RISE_PER_M: f32 = 0.27;
/// The shot orbits the upper chest, which clears counters the waist would not.
const PIVOT_ABOVE_CENTRE_M: f32 = 0.5;
/// Swings off the speaker-to-player line, most preferred first.
/// Each leaves the player beside the speaker rather than in front.
const SWINGS_RAD: [f32; 3] = [1.15, 1.55, 2.0];

/// The conversation shot and how far the camera has moved into it.
#[derive(Resource, Default)]
pub(crate) struct ConversationFraming {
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
    #[cfg(feature = "smoke")]
    pub(crate) fn is_at_rest(&self) -> bool {
        self.weight == 0.0 || self.weight == 1.0
    }

    /// Whether the camera has fully arrived at the speaker's shot,
    /// as opposed to easing or keeping the player's own view.
    #[cfg(feature = "smoke")]
    pub(crate) fn is_on_speaker(&self) -> bool {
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
fn shot_yaw(centre: Vec3, player: Vec3, swing: f32) -> f32 {
    let back = player - centre;
    back.x.atan2(back.z) + swing
}

/// The speaker's shot from `distance` away, looking further down the body
/// from afar than from close so the head stays in the same place on screen.
fn shot_rig(centre: Vec3, yaw: f32, pitch: f32, distance: f32) -> Rig {
    Rig {
        pivot: centre + Vec3::Y * PIVOT_ABOVE_CENTRE_M,
        yaw,
        pitch,
        distance,
        look_drop: PIVOT_ABOVE_CENTRE_M - HEAD_ABOVE_CENTRE_M + HEAD_RISE_PER_M * distance,
    }
}

/// Candidate angles, most preferred first.
/// Each swing takes the side nearer the current yaw first
/// so the camera travels no further than it has to.
fn angles(centre: Vec3, player: Vec3, current_yaw: f32) -> impl Iterator<Item = Angle> {
    PITCHES_RAD.into_iter().flat_map(move |pitch| {
        SWINGS_RAD.into_iter().flat_map(move |swing| {
            let turn = |swing| angle_between(current_yaw, shot_yaw(centre, player, swing)).abs();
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
    speakers: Query<&Transform, With<Speaker>>,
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
    let centre = speakers
        .get(speaker)
        .ok()
        .map(|transform| transform.translation);
    // The shot at this angle, as far back as the surroundings allow.
    let fit = |centre: Vec3, angle: Angle| {
        let yaw = shot_yaw(centre, position, angle.swing);
        let full = shot_rig(centre, yaw, angle.pitch, DISTANCE_M);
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
        (distance >= MIN_DISTANCE_M).then(|| shot_rig(centre, yaw, angle.pitch, distance))
    };
    if framing
        .shot
        .as_ref()
        .is_none_or(|shot| shot.speaker != speaker)
    {
        // The overlook arrival composes its own shot before speaking.
        let arrival = profile == NpcId::Auditor && journal.expects(QuestAction::SpokeToAuditor);
        let angle = centre.filter(|_| !arrival).and_then(|centre| {
            let candidates = || angles(centre, position, orbit.yaw);
            candidates()
                .find(|angle| {
                    fit(centre, *angle).is_some_and(|rig| rig.distance >= ROOMY_DISTANCE_M)
                })
                .or_else(|| candidates().find(|angle| fit(centre, *angle).is_some()))
        });
        framing.shot = Some(Shot { speaker, angle });
    }
    let framed = framing
        .shot
        .as_ref()
        .and_then(|shot| shot.angle)
        .zip(centre)
        .and_then(|(angle, centre)| fit(centre, angle));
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
    use crate::{dialogue::test_catalog, world::Area};
    use std::time::Duration;

    const STEP_S: f32 = 0.05;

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
                Speaker::new(NpcId::Nemi, Area::Surface, 0.35),
                Transform::from_xyz(0.0, 1.0, -2.0),
                RigidBody::Static,
                Collider::capsule(0.4, 1.0),
            ))
            .id();
        (app, speaker)
    }

    fn talk(app: &mut App, entity: Entity) {
        let catalog = test_catalog();
        let profile = catalog.profile(NpcId::Nemi).expect("shipped Nemi profile");
        let speaker = Speaker::new(NpcId::Nemi, Area::Surface, 0.35);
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
        let focus = Vec3::new(0.0, 1.35, -2.0);
        assert!(
            framed.forward().angle_between(focus - framed.translation) < 0.3,
            "the speaker is near the middle of the view"
        );
        assert!(
            framed
                .rotation
                .inverse()
                .mul_vec3(focus - framed.translation)
                .y
                > 0.0,
            "the speaker sits above centre, clear of the panel"
        );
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

    #[test]
    fn overlook_arrival_keeps_its_scripted_shot() {
        let (mut app, speaker) = framing_app();
        let mut journal = crate::quest::test_journal();
        journal.record(QuestAction::DiscoveredOverlook);
        app.insert_resource(journal);
        let own = settle(&mut app);
        let catalog = test_catalog();
        let profile = catalog
            .profile(NpcId::Auditor)
            .expect("shipped Auditor profile");
        app.world_mut().resource_mut::<Dialogue>().start(
            speaker,
            &Speaker::new(NpcId::Auditor, Area::Surface, 0.35),
            profile,
            None,
        );
        assert_eq!(settle(&mut app), own);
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
