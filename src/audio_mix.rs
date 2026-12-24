//! Independent Music and Effects levels alongside Master.
//!
//! Every playing sound carries [`CategorizedPlayback`]: its category and the
//! gain its call site authored, retained verbatim. The effective gain is
//! always recomputed from that retained gain as
//! `source gain × category level × Master`, so changing a level, muting
//! Master, and restoring it never compounds or loses the original gain.
//! Master itself rides Bevy's [`GlobalVolume`]: sink creation already
//! multiplies the category-baked [`PlaybackSettings`] volume by it, and the
//! sync system multiplies by it again for sounds that are already playing —
//! never both on the same value, so Master applies exactly once.

use bevy::{
    audio::{AudioSink, AudioSinkPlayback, GlobalVolume, SpatialAudioSink, Volume},
    prelude::*,
};

/// Which mix bus a sound belongs to. Every existing one-shot sound is
/// [`AudioCategory::Effects`]; the looping music tracks are
/// [`AudioCategory::Music`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AudioCategory {
    Music,
    Effects,
}

impl AudioCategory {
    /// The persisted level for this category, with a missing preference
    /// counting as unity so apps without settings keep the authored mix.
    pub(crate) fn level(self, music: f32, effects: f32) -> f32 {
        match self {
            Self::Music => music,
            Self::Effects => effects,
        }
    }
}

/// Player-selected Music level persisted as `music_volume`.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(crate) struct MusicVolume(pub(crate) f32);

/// A missing Music preference is unity: existing mixes are unchanged.
impl Default for MusicVolume {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Player-selected Effects level persisted as `effects_volume`.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(crate) struct EffectsVolume(pub(crate) f32);

/// A missing Effects preference is unity: existing mixes are unchanged.
impl Default for EffectsVolume {
    fn default() -> Self {
        Self(1.0)
    }
}

/// A playing sound's category and authored (source) gain.
///
/// The source gain is the contract: level changes recompute from it rather
/// than scaling the already-scaled playback volume, which would compound.
/// Call sites that animate a gain over time (the combat music fade) write
/// the new source gain here and the sync system rebakes from it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct CategorizedPlayback {
    pub(crate) category: AudioCategory,
    pub(crate) source_gain: f32,
}

/// The effective linear gain for one sound: source × category × Master.
pub(crate) fn mixed_gain(source_gain: f32, category_level: f32, master: f32) -> f32 {
    source_gain * category_level * master
}

/// Classify a sound at its spawn site.
///
/// Reads the authored gain out of `settings`, bakes the category level into
/// the settings volume (Master is excluded: Bevy multiplies it in at sink
/// creation), and returns the components to spawn. Baking at spawn means a
/// newly started sound is at its effective level from its first frame,
/// before the sync system has run.
pub(crate) fn categorized(
    category: AudioCategory,
    mut settings: PlaybackSettings,
    category_level: f32,
) -> (CategorizedPlayback, PlaybackSettings) {
    let source_gain = settings.volume.to_linear();
    settings.volume = Volume::Linear(source_gain * category_level);
    (
        CategorizedPlayback {
            category,
            source_gain,
        },
        settings,
    )
}

pub(crate) struct AudioMixPlugin;

impl Plugin for AudioMixPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MusicVolume>()
            .init_resource::<EffectsVolume>()
            .add_systems(PostUpdate, sync_categorized_volume);
    }
}

/// Recompute every categorized sound from its retained source gain.
///
/// Runs in `PostUpdate`, after the Update systems that move levels and
/// fades, so a change lands on already-playing sinks the same frame without
/// restarting playback. Only the volume is touched: spatial settings,
/// emitter placement, mode, and lifetime are preserved, and each sink type
/// receives the same mixed gain Bevy would have applied at creation.
fn sync_categorized_volume(
    music: Option<Res<MusicVolume>>,
    effects: Option<Res<EffectsVolume>>,
    global: Option<Res<GlobalVolume>>,
    mut sounds: Query<(
        Ref<CategorizedPlayback>,
        &mut PlaybackSettings,
        Option<&mut AudioSink>,
        Option<&mut SpatialAudioSink>,
    )>,
) {
    let music_level = music.as_deref().map_or(1.0, |volume| volume.0);
    let effects_level = effects.as_deref().map_or(1.0, |volume| volume.0);
    let master = global
        .as_deref()
        .map_or(1.0, |global| global.volume.to_linear());
    let levels_changed = music.as_ref().is_some_and(|music| music.is_changed())
        || effects.as_ref().is_some_and(|effects| effects.is_changed())
        || global.as_ref().is_some_and(|global| global.is_changed());
    for (categorized, mut settings, sink, spatial) in &mut sounds {
        let category_level = categorized.category.level(music_level, effects_level);
        let baked = Volume::Linear(categorized.source_gain * category_level);
        if settings.volume != baked {
            settings.volume = baked;
        }
        let audible = Volume::Linear(mixed_gain(categorized.source_gain, category_level, master));
        let needs_sink = levels_changed
            || categorized.is_changed()
            || sink.as_ref().is_some_and(|sink| sink.is_added())
            || spatial.as_ref().is_some_and(|spatial| spatial.is_added());
        if needs_sink {
            if let Some(mut sink) = sink {
                if sink.volume() != audible {
                    sink.set_volume(audible);
                }
            }
            if let Some(mut spatial) = spatial {
                if spatial.volume() != audible {
                    spatial.set_volume(audible);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{asset::AssetPlugin, audio::SpatialScale};

    fn mix_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AudioMixPlugin))
            .init_resource::<GlobalVolume>()
            .insert_resource(MusicVolume(1.0))
            .insert_resource(EffectsVolume(1.0));
        app
    }

    fn spawn_sound(app: &mut App, category: AudioCategory, settings: PlaybackSettings) -> Entity {
        let (categorized, settings) = categorized(category, settings, 1.0);
        app.world_mut()
            .spawn((
                AudioPlayer::new(Handle::default()),
                categorized,
                settings,
                Transform::default(),
            ))
            .id()
    }

    fn baked_volume(app: &App, entity: Entity) -> f32 {
        app.world()
            .get::<PlaybackSettings>(entity)
            .expect("sound keeps playback settings")
            .volume
            .to_linear()
    }

    #[test]
    fn categorized_bakes_the_category_level_and_retains_the_source_gain() {
        for (category, music, effects, expected_baked) in [
            (AudioCategory::Music, 0.4, 0.9, 0.5 * 0.4),
            (AudioCategory::Effects, 0.4, 0.9, 0.5 * 0.9),
            (AudioCategory::Music, 1.0, 1.0, 0.5),
            (AudioCategory::Effects, 0.0, 0.0, 0.0),
        ] {
            let settings = PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.5));
            let level = category.level(music, effects);
            let (categorized, settings) = categorized(category, settings, level);
            assert_eq!(categorized.category, category);
            assert_eq!(categorized.source_gain, 0.5, "authored gain is retained");
            assert_eq!(settings.volume.to_linear(), expected_baked);
            assert!(matches!(settings.mode, bevy::audio::PlaybackMode::Despawn));
        }
        // The mix formula composes source, category, and Master exactly once.
        assert_eq!(mixed_gain(0.5, 0.4, 0.25), 0.5 * 0.4 * 0.25);
        assert_eq!(
            mixed_gain(0.5, 0.4, 0.0),
            0.0,
            "muted Master silences the mix"
        );
        assert_eq!(mixed_gain(0.5, 0.4, 1.0), 0.2);
    }

    #[test]
    fn level_changes_recompute_from_the_retained_gain_without_compounding() {
        let mut app = mix_app();
        let music_entity = spawn_sound(
            &mut app,
            AudioCategory::Music,
            PlaybackSettings::LOOP.with_volume(Volume::Linear(0.5)),
        );
        let effects_entity = spawn_sound(
            &mut app,
            AudioCategory::Effects,
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.2)),
        );
        app.update();
        assert_eq!(baked_volume(&app, music_entity), 0.5);
        assert_eq!(baked_volume(&app, effects_entity), 0.2);

        // Independent levels: changing one never touches the other category.
        app.world_mut().resource_mut::<EffectsVolume>().0 = 0.5;
        app.update();
        assert_eq!(baked_volume(&app, effects_entity), 0.2 * 0.5);
        assert_eq!(baked_volume(&app, music_entity), 0.5);
        app.world_mut().resource_mut::<MusicVolume>().0 = 0.4;
        app.update();
        assert_eq!(baked_volume(&app, music_entity), 0.5 * 0.4);
        assert_eq!(baked_volume(&app, effects_entity), 0.2 * 0.5);

        // Repeated changes recompute from the retained gain, and the
        // relative gain between categories survives every change.
        for effects_level in [0.25, 1.0, 0.75] {
            app.world_mut().resource_mut::<EffectsVolume>().0 = effects_level;
            app.update();
            assert_eq!(baked_volume(&app, effects_entity), 0.2 * effects_level);
            let ratio = baked_volume(&app, effects_entity) / baked_volume(&app, music_entity);
            assert_eq!(ratio, 0.2 * effects_level / (0.5 * 0.4));
        }

        // Master rides GlobalVolume and is never baked into the settings
        // volume, so muting and restoring it leaves both mixes untouched.
        let music_before = baked_volume(&app, music_entity);
        let effects_before = baked_volume(&app, effects_entity);
        app.world_mut().resource_mut::<GlobalVolume>().volume = Volume::Linear(0.0);
        app.update();
        assert_eq!(baked_volume(&app, music_entity), music_before);
        assert_eq!(baked_volume(&app, effects_entity), effects_before);
        app.world_mut().resource_mut::<GlobalVolume>().volume = Volume::Linear(1.0);
        app.update();
        assert_eq!(baked_volume(&app, music_entity), music_before);
        assert_eq!(baked_volume(&app, effects_entity), effects_before);

        // A fading source gain (combat music) rebakes from the new gain.
        app.world_mut()
            .get_mut::<CategorizedPlayback>(music_entity)
            .expect("music sound is categorized")
            .source_gain = 0.25;
        app.update();
        assert_eq!(baked_volume(&app, music_entity), 0.25 * 0.4);
        assert_eq!(baked_volume(&app, effects_entity), effects_before);
    }

    #[test]
    fn spatial_settings_survive_level_changes() {
        let mut app = mix_app();
        let scale = SpatialScale::new(2.0);
        let entity = spawn_sound(
            &mut app,
            AudioCategory::Effects,
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(0.4))
                .with_spatial(true)
                .with_spatial_scale(scale),
        );
        app.update();
        app.world_mut().resource_mut::<EffectsVolume>().0 = 0.5;
        app.update();
        let settings = app
            .world()
            .get::<PlaybackSettings>(entity)
            .expect("spatial sound keeps playback settings");
        assert!(settings.spatial, "spatial playback stays enabled");
        assert_eq!(
            settings.spatial_scale.map(|scale| scale.0),
            Some(scale.0),
            "spatial scale is preserved"
        );
        assert_eq!(settings.volume.to_linear(), 0.4 * 0.5);
        let categorized = app
            .world()
            .get::<CategorizedPlayback>(entity)
            .expect("spatial sound stays categorized");
        assert_eq!(categorized.category, AudioCategory::Effects);
        assert_eq!(categorized.source_gain, 0.4);
    }

    #[test]
    fn newly_started_sounds_bake_the_current_levels() {
        let mut app = mix_app();
        app.world_mut().resource_mut::<MusicVolume>().0 = 0.4;
        app.world_mut().resource_mut::<EffectsVolume>().0 = 0.5;
        for (category, source_gain, expected) in [
            (AudioCategory::Music, 0.5, 0.5 * 0.4),
            (AudioCategory::Effects, 0.2, 0.2 * 0.5),
        ] {
            let level = category.level(0.4, 0.5);
            let (categorized, settings) = categorized(
                category,
                PlaybackSettings::LOOP.with_volume(Volume::Linear(source_gain)),
                level,
            );
            let entity = app
                .world_mut()
                .spawn((categorized, settings, Transform::default()))
                .id();
            app.update();
            assert_eq!(baked_volume(&app, entity), expected);
        }
    }
}
