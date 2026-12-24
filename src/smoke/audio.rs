//! Desktop smoke scenario for the Music and Effects mix (#925).
//!
//! Spawns overlapping categorized test sounds on the real audio output,
//! changes each category level and mutes and restores Master while they are
//! playing, then starts additional sounds. Assertions read the live sink
//! volumes: each must equal source gain × category level × Master exactly
//! once, with the same entities still playing (no restart).
//! In CI the workflow points ALSA's default PCM at a null output, since the
//! hosted runner has no sound device for Bevy to create sinks on.

use crate::{
    GameState,
    audio_mix::{AudioCategory, EffectsVolume, MusicVolume, categorized},
    loading::GameAssets,
    player::Player,
};
use bevy::{
    app::AppExit,
    audio::{AudioSink, AudioSinkPlayback, GlobalVolume, SpatialAudioSink, Volume},
    ecs::system::SystemParam,
    prelude::*,
};
use std::time::Duration;

/// Virtual time budget: title flow plus a handful of settle frames.
pub(super) const AUDIO_TIMEOUT: Duration = Duration::from_secs(90);

const EFFECTS_GAIN: f32 = 0.2;
const MUSIC_GAIN: f32 = 0.5;
const SPATIAL_GAIN: f32 = 0.4;
const CHANGED_EFFECTS: f32 = 0.5;
const CHANGED_MUSIC: f32 = 0.4;
/// Frames to let a level change reach the sinks (the mix syncs in PostUpdate).
const SETTLE_FRAMES: u8 = 2;
/// Frames to wait for sinks after spawning before blaming the output device.
///
/// Sinks appear within a few frames of spawning when Bevy has a working
/// output; the generous bound only trips where there is none, failing with
/// that diagnosis instead of idling to the virtual budget.
const SINK_WAIT_FRAMES: u32 = 600;

#[derive(Resource, Debug, Default, Clone, Copy)]
pub(super) enum AudioCheck {
    #[default]
    Spawn,
    VerifyInitial {
        effects: Entity,
        music: Entity,
        spatial: Entity,
    },
    ChangeEffects {
        effects: Entity,
        music: Entity,
        spatial: Entity,
    },
    VerifyEffects {
        effects: Entity,
        music: Entity,
        spatial: Entity,
    },
    ChangeMusic {
        effects: Entity,
        music: Entity,
        spatial: Entity,
    },
    VerifyMusic {
        effects: Entity,
        music: Entity,
        spatial: Entity,
    },
    MuteMaster {
        effects: Entity,
        music: Entity,
        spatial: Entity,
    },
    VerifyMuted {
        effects: Entity,
        music: Entity,
        spatial: Entity,
        master: f32,
    },
    RestoreMaster {
        effects: Entity,
        music: Entity,
        spatial: Entity,
        master: f32,
    },
    VerifyRestored {
        effects: Entity,
        music: Entity,
        spatial: Entity,
    },
    SpawnAdditional {
        effects: Entity,
        music: Entity,
        spatial: Entity,
    },
    VerifyAdditional {
        effects: Entity,
        music: Entity,
        spatial: Entity,
        extra_effects: Entity,
        extra_music: Entity,
    },
    Done,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<AudioCheck>()
        .add_systems(Update, drive.run_if(in_state(GameState::Playing)));
}

/// Levels the driver expects, read from the live resources each frame.
#[derive(Clone, Copy)]
struct Levels {
    effects: f32,
    music: f32,
    master: f32,
}

#[derive(Clone, Copy)]
struct Expected {
    effects_sink: f32,
    music_sink: f32,
    spatial_sink: f32,
}

fn expected(levels: Levels) -> Expected {
    Expected {
        effects_sink: EFFECTS_GAIN * levels.effects * levels.master,
        music_sink: MUSIC_GAIN * levels.music * levels.master,
        spatial_sink: SPATIAL_GAIN * levels.effects * levels.master,
    }
}

/// The whole mix surface the driver reads and writes in one system.
#[derive(SystemParam)]
struct AudioDriver<'w, 's> {
    check: ResMut<'w, AudioCheck>,
    assets: Option<Res<'w, GameAssets>>,
    effects_volume: Option<ResMut<'w, EffectsVolume>>,
    music_volume: Option<ResMut<'w, MusicVolume>>,
    global: Option<ResMut<'w, GlobalVolume>>,
    player: Query<'w, 's, &'static Transform, With<Player>>,
    sinks: Query<'w, 's, &'static AudioSink>,
    spatial_sinks: Query<'w, 's, &'static SpatialAudioSink>,
    settings: Query<'w, 's, &'static PlaybackSettings>,
    settled: Local<'s, u8>,
    sink_wait: Local<'s, u32>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive(mut driver: AudioDriver) {
    if driver.assets.is_none() {
        return;
    }
    match *driver.check {
        AudioCheck::Spawn
        | AudioCheck::VerifyInitial { .. }
        | AudioCheck::ChangeEffects { .. }
        | AudioCheck::VerifyEffects { .. }
        | AudioCheck::ChangeMusic { .. }
        | AudioCheck::VerifyMusic { .. } => driver.early_phases(),
        _ => driver.late_phases(),
    }
}

impl AudioDriver<'_, '_> {
    fn levels(&self) -> Levels {
        Levels {
            effects: self
                .effects_volume
                .as_deref()
                .map_or(1.0, |volume| volume.0),
            music: self.music_volume.as_deref().map_or(1.0, |volume| volume.0),
            master: self
                .global
                .as_deref()
                .map_or(1.0, |global| global.volume.to_linear()),
        }
    }

    fn assets(&self) -> &GameAssets {
        self.assets
            .as_deref()
            .expect("driver only runs with assets")
    }

    /// Count settle frames since a level change. Two frames cover the
    /// Update change and the PostUpdate mix sync that lands it on sinks.
    fn settle(&mut self) -> bool {
        *self.settled = self.settled.saturating_add(1);
        *self.settled >= SETTLE_FRAMES
    }

    fn assert_levels(&self, effects: Entity, music: Entity, spatial: Entity) -> bool {
        let levels = self.levels();
        assert_sink_levels(
            &self.sinks,
            &self.spatial_sinks,
            &self.settings,
            effects,
            music,
            spatial,
            &expected(levels),
            levels,
        )
    }

    fn early_phases(&mut self) {
        let levels = self.levels();
        let phase = *self.check;
        match phase {
            AudioCheck::Spawn => {
                let at = self
                    .player
                    .single()
                    .map_or(Vec3::ZERO, |transform| transform.translation)
                    + Vec3::new(2.0, 1.0, 0.0);
                let footstep = self.assets().footstep_sound.clone();
                let effects = spawn_looping(
                    &mut self.commands,
                    &footstep,
                    AudioCategory::Effects,
                    EFFECTS_GAIN,
                    levels.effects,
                );
                let music = spawn_looping(
                    &mut self.commands,
                    &footstep,
                    AudioCategory::Music,
                    MUSIC_GAIN,
                    levels.music,
                );
                let spatial = self
                    .commands
                    .spawn((
                        Transform::from_translation(at),
                        AudioPlayer::new(self.assets().footstep_sound.clone()),
                        categorized(
                            AudioCategory::Effects,
                            PlaybackSettings::LOOP
                                .with_volume(Volume::Linear(SPATIAL_GAIN))
                                .with_spatial(true),
                            levels.effects,
                        ),
                    ))
                    .id();
                *self.check = AudioCheck::VerifyInitial {
                    effects,
                    music,
                    spatial,
                };
            }
            AudioCheck::VerifyInitial {
                effects,
                music,
                spatial,
            } => {
                if self.assert_levels(effects, music, spatial) {
                    *self.check = AudioCheck::ChangeEffects {
                        effects,
                        music,
                        spatial,
                    };
                } else {
                    *self.sink_wait = self.sink_wait.saturating_add(1);
                    assert!(
                        *self.sink_wait < SINK_WAIT_FRAMES,
                        "audio smoke found no sinks after spawning: Bevy inserted no \
                         AudioSink/SpatialAudioSink, so there is no working audio \
                         output device (in CI the workflow provides an ALSA null \
                         default output)"
                    );
                }
            }
            AudioCheck::ChangeEffects {
                effects,
                music,
                spatial,
            } => {
                if let Some(effects) = self.effects_volume.as_deref_mut() {
                    effects.0 = CHANGED_EFFECTS;
                }
                *self.settled = 0;
                *self.check = AudioCheck::VerifyEffects {
                    effects,
                    music,
                    spatial,
                };
            }
            AudioCheck::VerifyEffects {
                effects,
                music,
                spatial,
            } => {
                if self.settle() {
                    self.assert_levels(effects, music, spatial);
                    *self.check = AudioCheck::ChangeMusic {
                        effects,
                        music,
                        spatial,
                    };
                }
            }
            AudioCheck::ChangeMusic {
                effects,
                music,
                spatial,
            } => {
                if let Some(music) = self.music_volume.as_deref_mut() {
                    music.0 = CHANGED_MUSIC;
                }
                *self.settled = 0;
                *self.check = AudioCheck::VerifyMusic {
                    effects,
                    music,
                    spatial,
                };
            }
            AudioCheck::VerifyMusic {
                effects,
                music,
                spatial,
            } if self.settle() => {
                self.assert_levels(effects, music, spatial);
                *self.check = AudioCheck::MuteMaster {
                    effects,
                    music,
                    spatial,
                };
            }
            _ => {}
        }
    }

    fn late_phases(&mut self) {
        let levels = self.levels();
        let phase = *self.check;
        match phase {
            AudioCheck::MuteMaster {
                effects,
                music,
                spatial,
            } => {
                if let Some(global) = self.global.as_deref_mut() {
                    global.volume = Volume::Linear(0.0);
                }
                *self.settled = 0;
                *self.check = AudioCheck::VerifyMuted {
                    effects,
                    music,
                    spatial,
                    master: levels.master,
                };
            }
            AudioCheck::VerifyMuted {
                effects,
                music,
                spatial,
                master,
            } => {
                if self.settle() {
                    self.assert_levels(effects, music, spatial);
                    *self.check = AudioCheck::RestoreMaster {
                        effects,
                        music,
                        spatial,
                        master,
                    };
                }
            }
            AudioCheck::RestoreMaster {
                effects,
                music,
                spatial,
                master,
            } => {
                if let Some(global) = self.global.as_deref_mut() {
                    global.volume = Volume::Linear(master);
                }
                *self.settled = 0;
                *self.check = AudioCheck::VerifyRestored {
                    effects,
                    music,
                    spatial,
                };
            }
            AudioCheck::VerifyRestored {
                effects,
                music,
                spatial,
            } => {
                if self.settle() {
                    self.assert_levels(effects, music, spatial);
                    *self.check = AudioCheck::SpawnAdditional {
                        effects,
                        music,
                        spatial,
                    };
                }
            }
            AudioCheck::SpawnAdditional {
                effects,
                music,
                spatial,
            } => {
                let footstep = self.assets().footstep_sound.clone();
                let extra_effects = spawn_looping(
                    &mut self.commands,
                    &footstep,
                    AudioCategory::Effects,
                    EFFECTS_GAIN,
                    levels.effects,
                );
                let extra_music = spawn_looping(
                    &mut self.commands,
                    &footstep,
                    AudioCategory::Music,
                    MUSIC_GAIN,
                    levels.music,
                );
                *self.settled = 0;
                *self.check = AudioCheck::VerifyAdditional {
                    effects,
                    music,
                    spatial,
                    extra_effects,
                    extra_music,
                };
            }
            AudioCheck::VerifyAdditional {
                effects,
                music,
                spatial,
                extra_effects,
                extra_music,
            } if self.settle() => {
                self.assert_levels(effects, music, spatial);
                let want = expected(levels);
                assert_eq!(
                    self.sinks
                        .get(extra_effects)
                        .ok()
                        .map(|sink| sink.volume().to_linear()),
                    Some(want.effects_sink),
                    "a newly started effects sound begins at the current levels"
                );
                assert_eq!(
                    self.sinks
                        .get(extra_music)
                        .ok()
                        .map(|sink| sink.volume().to_linear()),
                    Some(want.music_sink),
                    "a newly started music sound begins at the current levels"
                );
                info!("AUDIO SMOKE PASS: independent Music and Effects levels applied live");
                *self.check = AudioCheck::Done;
                self.exit.write(AppExit::Success);
            }
            _ => {}
        }
    }
}

fn spawn_looping(
    commands: &mut Commands,
    source: &Handle<AudioSource>,
    category: AudioCategory,
    gain: f32,
    category_level: f32,
) -> Entity {
    commands
        .spawn((
            AudioPlayer::new(source.clone()),
            categorized(
                category,
                PlaybackSettings::LOOP.with_volume(Volume::Linear(gain)),
                category_level,
            ),
        ))
        .id()
}

/// Assert the three overlapping sources sit at their mixed levels.
///
/// Returns false while any sink has not been created yet (the first frames
/// after spawning). The same entities are read every phase, so a pass also
/// proves level changes never restart playback.
fn assert_sink_levels(
    sinks: &Query<&AudioSink>,
    spatial_sinks: &Query<&SpatialAudioSink>,
    settings: &Query<&PlaybackSettings>,
    effects: Entity,
    music: Entity,
    spatial: Entity,
    want: &Expected,
    levels: Levels,
) -> bool {
    let (Ok(effects_sink), Ok(music_sink), Ok(spatial_sink)) = (
        sinks.get(effects),
        sinks.get(music),
        spatial_sinks.get(spatial),
    ) else {
        return false;
    };
    assert_eq!(
        effects_sink.volume().to_linear(),
        want.effects_sink,
        "effects sink level"
    );
    assert_eq!(
        music_sink.volume().to_linear(),
        want.music_sink,
        "music sink level"
    );
    assert_eq!(
        spatial_sink.volume().to_linear(),
        want.spatial_sink,
        "spatial sink level"
    );
    // The relative gain between categories does not depend on Master: with
    // both sinks audible it is fixed by the source gains and levels alone,
    // so muting and restoring Master leaves it unchanged.
    if levels.master > 0.0 && levels.music > 0.0 {
        let ratio = effects_sink.volume().to_linear() / music_sink.volume().to_linear();
        let expected_ratio = EFFECTS_GAIN * levels.effects / (MUSIC_GAIN * levels.music);
        assert!(
            (ratio - expected_ratio).abs() < 0.0001,
            "relative gain {ratio} must stay {expected_ratio}"
        );
    }
    let spatial_settings = settings
        .get(spatial)
        .expect("spatial source keeps settings");
    assert!(spatial_settings.spatial, "spatial playback stays enabled");
    true
}
