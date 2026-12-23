use crate::GameState;
use bevy::{audio::Volume, prelude::*};

pub(crate) struct MusicPlugin;

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Track {
    Title,
    Exploration,
}

impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, select_music.run_if(state_changed::<GameState>))
            .add_systems(
                PostUpdate,
                sync_volume.run_if(resource_changed::<GlobalVolume>),
            );
    }
}

fn select_music(
    mut commands: Commands,
    assets: Res<AssetServer>,
    state: Res<State<GameState>>,
    music: Query<(Entity, &Track)>,
) {
    let next = match state.get() {
        GameState::Title => Some(Track::Title),
        GameState::Playing => Some(Track::Exploration),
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

    #[test]
    fn music_follows_the_run_without_restarting_after_menus_or_transfers() {
        use GameState::*;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<AudioSource>()
            .init_resource::<GlobalVolume>()
            .init_state::<GameState>()
            .add_plugins(MusicPlugin);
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
