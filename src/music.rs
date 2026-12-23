use crate::{
    GameState,
    charger_roach::{ChargerPhase, ChargerPursuit},
    combat::{CombatSystems, Dead},
    enemy::{MeleePhase, MeleePursuit, ranged::RangedAttack},
    guard::{GuardPost, OutpostSecurity},
    gullet_moth::{BoundedFlight, FlightPhase},
    player::Player,
    sawjaw::{SawjawFlight, SawjawPhase},
    spitter_roach::{SpitterPhase, SpitterPursuit},
};
use bevy::ecs::system::SystemParam;
use bevy::{audio::Volume, prelude::*};
use std::time::Duration;

pub(crate) struct MusicPlugin;

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Track {
    Title,
    Exploration,
    Combat,
}

impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, select_music.after(CombatSystems::Resolve))
            .add_systems(
                PostUpdate,
                sync_volume.run_if(resource_changed::<GlobalVolume>),
            );
    }
}

// Brief losses of sight between attacks should not restart either track.
const DISENGAGE_DELAY: Duration = Duration::from_secs(3);

#[derive(SystemParam)]
struct Threats<'w, 's> {
    melee: Query<'w, 's, &'static MeleePursuit, Without<Dead>>,
    chargers: Query<'w, 's, &'static ChargerPursuit, Without<Dead>>,
    spitters: Query<'w, 's, &'static SpitterPursuit, Without<Dead>>,
    rooted: Query<'w, 's, &'static RangedAttack, Without<Dead>>,
    moths: Query<'w, 's, &'static BoundedFlight, Without<Dead>>,
    sawjaws: Query<'w, 's, &'static SawjawFlight, Without<Dead>>,
    guards: Query<'w, 's, (), (With<GuardPost>, Without<Dead>)>,
    security: Option<Res<'w, OutpostSecurity>>,
    player: Query<'w, 's, &'static Transform, With<Player>>,
}

impl Threats<'_, '_> {
    fn engaged(&self) -> bool {
        self.melee
            .iter()
            .any(|e| !matches!(e.phase, MeleePhase::Waiting | MeleePhase::Returning))
            || self
                .chargers
                .iter()
                .any(|e| !matches!(e.phase, ChargerPhase::Waiting | ChargerPhase::Returning))
            || self
                .spitters
                .iter()
                .any(|e| !matches!(e.phase, SpitterPhase::Waiting | SpitterPhase::Returning))
            || self.rooted.iter().any(RangedAttack::engaged)
            || self
                .moths
                .iter()
                .any(|e| !matches!(e.phase, FlightPhase::Patrol | FlightPhase::Returning))
            || self
                .sawjaws
                .iter()
                .any(|e| !matches!(e.phase, SawjawPhase::Roosting | SawjawPhase::Returning))
            || (!self.guards.is_empty()
                && self.security.as_ref().is_some_and(|security| {
                    self.player
                        .single()
                        .is_ok_and(|pose| security.defends(pose.translation))
                }))
    }
}

fn select_music(
    threats: Threats,
    time: Res<Time>,
    mut remaining: Local<Duration>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    state: Res<State<GameState>>,
    music: Query<(Entity, &Track)>,
) {
    if state.is_changed()
        && matches!(
            state.get(),
            GameState::Title
                | GameState::Loading
                | GameState::GameOver
                | GameState::Transferring
                | GameState::Sleeping
                | GameState::Failed
        )
    {
        *remaining = Duration::ZERO;
    }
    let next = match state.get() {
        GameState::Title => Some(Track::Title),
        GameState::Playing => {
            *remaining = if threats.engaged() {
                DISENGAGE_DELAY
            } else {
                remaining.saturating_sub(time.delta())
            };
            Some(if remaining.is_zero() {
                Track::Exploration
            } else {
                Track::Combat
            })
        }
        GameState::Boot | GameState::Loading | GameState::Failed | GameState::GameOver => None,
        // Temporary menus and area transfers keep the current playback position.
        _ => return,
    };
    for (entity, track) in &music {
        if Some(*track) == next {
            return;
        }
        commands.entity(entity).despawn();
    }
    if let Some(track) = next {
        let (path, gain) = match track {
            Track::Title => ("music/ashes-of-the-old-world.ogg", 0.5),
            Track::Combat => ("music/the-iron-vow.ogg", 0.35),
            Track::Exploration => ("music/the-long-road.ogg", 0.35),
        };
        commands.spawn((
            track,
            AudioPlayer::new(assets.load(path)),
            PlaybackSettings::LOOP.with_volume(Volume::Linear(gain)),
        ));
    }
}

// Bevy applies GlobalVolume only when creating a sink.
fn sync_volume(
    global: Res<GlobalVolume>,
    mut music: Query<(&PlaybackSettings, &mut AudioSink), With<Track>>,
) {
    for (settings, mut sink) in &mut music {
        sink.set_volume(settings.volume * global.volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{asset::AssetPlugin, state::app::StatesPlugin};

    fn music_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<AudioSource>()
            .init_resource::<GlobalVolume>()
            .init_state::<GameState>()
            .add_plugins(MusicPlugin);
        app
    }

    #[test]
    fn pursuit_starts_combat_music_until_the_last_living_threat_disengages() {
        use crate::enemy::Bite;
        let mut app = music_app();
        let step = Duration::from_millis(200);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(step));
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let mut enemy = MeleePursuit::new(
            Transform::default(),
            Bite {
                range: 1.,
                windup: 1.,
                recovery: 1.,
                damage: 1,
            },
        );
        enemy.phase = MeleePhase::Pursuing;
        let id = app.world_mut().spawn(enemy).id();
        app.update();
        let track = |app: &mut App| {
            let world = app.world_mut();
            *world.query::<&Track>().single(world).expect("one track")
        };
        assert_eq!(track(&mut app), Track::Combat);
        app.world_mut().entity_mut(id).insert(Dead);
        app.update();
        assert_eq!(track(&mut app), Track::Combat);
        let mut elapsed = step;
        while elapsed < DISENGAGE_DELAY {
            app.update();
            elapsed += step;
        }
        assert_eq!(track(&mut app), Track::Exploration);
    }

    #[test]
    fn music_follows_the_run_without_restarting_after_menus_or_transfers() {
        use GameState::*;
        let mut app = music_app();
        let mut previous = None;
        for (state, expected) in [
            (Title, Some(Track::Title)),
            (Loading, None),
            (Playing, Some(Track::Exploration)),
            (Paused, Some(Track::Exploration)),
            (Playing, Some(Track::Exploration)),
            (Transferring, Some(Track::Exploration)),
            (Playing, Some(Track::Exploration)),
            (GameOver, None),
            (Loading, None),
            (Playing, Some(Track::Exploration)),
            (Paused, Some(Track::Exploration)),
            (Title, Some(Track::Title)),
        ] {
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(state);
            app.update();
            let world = app.world_mut();
            let mut players = world.query_filtered::<(Entity, &Track), With<AudioPlayer>>();
            if let Some(track) = expected {
                let (entity, actual) = players.single(world).expect("one music player");
                assert_eq!(*actual, track);
                // Replacing the player would restart the song from the beginning.
                if let Some((last_track, player)) = previous
                    && last_track == track
                {
                    assert_eq!(entity, player);
                }
                previous = Some((track, entity));
            } else {
                assert!(players.iter(world).next().is_none());
                previous = None;
            }
        }
    }
}
