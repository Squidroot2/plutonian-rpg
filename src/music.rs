use crate::{
    GameState,
    audio_mix::{AudioCategory, CategorizedPlayback, MusicVolume, categorized},
    combat::{CombatState, CombatSystems},
};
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
        app.add_systems(Update, select_music.after(CombatSystems::Engagement));
    }
}

// Brief losses of sight between attacks should not restart either track.
const COMBAT_HOLD: Duration = Duration::from_secs(1);
const COMBAT_FADE: Duration = Duration::from_secs(2);
const DISENGAGE_DELAY: Duration = COMBAT_HOLD.saturating_add(COMBAT_FADE);
const COMBAT_GAIN: f32 = 0.35;

fn select_music(
    combat: Res<CombatState>,
    time: Res<Time<Real>>,
    music_volume: Option<Res<MusicVolume>>,
    mut remaining: Local<Duration>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    state: Res<State<GameState>>,
    mut music: Query<(Entity, &Track, &mut CategorizedPlayback)>,
) {
    if state.is_changed()
        && matches!(
            state.get(),
            GameState::Title | GameState::Loading | GameState::GameOver | GameState::Failed
        )
    {
        *remaining = Duration::ZERO;
    }
    let next = match state.get() {
        GameState::Title => Some(Track::Title),
        GameState::Boot | GameState::Loading | GameState::Failed | GameState::GameOver => None,
        GameState::Playing if *combat == CombatState::Engaged => {
            *remaining = DISENGAGE_DELAY;
            Some(Track::Combat)
        }
        // Audio keeps playing while gameplay is paused. Finish an active fade
        // without starting a new track in menus that have no music.
        state
            if !remaining.is_zero()
                && (*combat == CombatState::Clear
                    || matches!(state, GameState::Sleeping | GameState::Transferring)) =>
        {
            *remaining = remaining.saturating_sub(time.delta());
            Some(if remaining.is_zero() {
                Track::Exploration
            } else {
                Track::Combat
            })
        }
        GameState::Playing => Some(Track::Exploration),
        _ => return,
    };
    for (entity, track, mut categorized) in &mut music {
        if Some(*track) == next {
            if *track == Track::Combat {
                let fraction = remaining.div_duration_f32(COMBAT_FADE).min(1.);
                let source_gain = COMBAT_GAIN * fraction;
                if categorized.source_gain != source_gain {
                    categorized.source_gain = source_gain;
                }
            }
            return;
        }
        commands.entity(entity).despawn();
    }
    if let Some(track) = next {
        let (path, gain) = match track {
            Track::Title => ("music/ashes-of-the-old-world.ogg", 0.5),
            Track::Combat => ("music/the-iron-vow.ogg", COMBAT_GAIN),
            Track::Exploration => ("music/the-long-road.ogg", 0.35),
        };
        let music_level = music_volume.as_deref().map_or(1.0, |volume| volume.0);
        commands.spawn((
            track,
            AudioPlayer::new(assets.load(path)),
            categorized(
                AudioCategory::Music,
                PlaybackSettings::LOOP.with_volume(Volume::Linear(gain)),
                music_level,
            ),
        ));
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
            .init_resource::<crate::dialogue::Dialogue>()
            .add_plugins((
                crate::combat::CombatPlugin,
                crate::audio_mix::AudioMixPlugin,
                MusicPlugin,
            ));
        app
    }

    #[test]
    fn pursuit_starts_combat_music_until_the_last_living_threat_disengages() {
        use crate::{
            combat::Dead,
            enemy::{Bite, MeleePhase, MeleePursuit},
        };
        let mut app = music_app();
        app.insert_resource(MusicVolume(0.5));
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
        assert_eq!(*app.world().resource::<CombatState>(), CombatState::Engaged);
        // The combat track is categorized Music at its authored gain, so the
        // mix applies the Music level and Master without touching the fade.
        {
            let world = app.world_mut();
            let categorized = world
                .query_filtered::<&CategorizedPlayback, With<Track>>()
                .single(world)
                .expect("the combat track is categorized");
            assert_eq!(categorized.category, AudioCategory::Music);
            assert_eq!(categorized.source_gain, COMBAT_GAIN);
        }
        app.world_mut().entity_mut(id).insert(Dead);
        app.update();
        assert_eq!(track(&mut app), Track::Combat);
        assert_eq!(*app.world().resource::<CombatState>(), CombatState::Clear);
        let gain = |app: &mut App| {
            let world = app.world_mut();
            world
                .query_filtered::<&PlaybackSettings, With<Track>>()
                .single(world)
                .expect("one music player")
                .volume
                .to_linear()
        };
        let full = gain(&mut app);
        let mut elapsed = step;
        while elapsed < DISENGAGE_DELAY - COMBAT_FADE / 2 {
            app.update();
            elapsed += step;
        }
        let fading = gain(&mut app);
        assert!(fading > 0. && fading < full);
        // The fade writes only the retained source gain; the mix sync owns
        // the baked settings volume, so it stays at source × Music level.
        let fading_source = {
            let world = app.world_mut();
            world
                .query_filtered::<&CategorizedPlayback, With<Track>>()
                .single(world)
                .expect("the combat track is categorized")
                .source_gain
        };
        assert_eq!(fading, fading_source * 0.5);
        app.update();
        assert!(gain(&mut app) < fading);

        app.world_mut().entity_mut(id).remove::<Dead>();
        app.update();
        assert_eq!(gain(&mut app), full);
        app.world_mut().entity_mut(id).insert(Dead);
        elapsed = Duration::ZERO;
        while elapsed < COMBAT_HOLD + step {
            app.update();
            elapsed += step;
        }
        for state in [
            GameState::SleepMenu,
            GameState::Sleeping,
            GameState::Transferring,
        ] {
            let previous = gain(&mut app);
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(state);
            app.update();
            elapsed += step;
            assert!(gain(&mut app) < previous);
        }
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
