use az::CheckedAs;
use std::{
    f32::consts::TAU,
    num::{NonZeroU16, NonZeroU32},
    time::Duration,
};

use bevy::{
    audio::{AddAudioSource, ChannelCount, Decodable, SampleRate, Source, Volume},
    prelude::*,
};

use crate::{
    GameState,
    audio_mix::{AudioCategory, EffectsVolume, categorized},
    combat::{CombatSystems, ConfirmedHit, Dead},
    consumables::{BombDetonated, TrapTriggered},
    enemy::Enemy,
    experience::LevelGained,
    inventory::ItemKind,
    outward_pulse::PulseReleased,
    player::Player,
    ranged::RangedCycle,
    weapon::WeaponAttack,
};

pub struct CombatAudioPlugin;

impl Plugin for CombatAudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<Effect>()
            .add_systems(Startup, setup)
            .add_observer(play_pickup)
            .add_observer(play_level_up)
            .add_observer(play_pulse)
            .add_observer(play_bomb_detonation)
            .add_observer(play_trap_trigger)
            .add_systems(
                Update,
                play.after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Asset, TypePath, Clone, Copy)]
enum Effect {
    Thrust,
    Hit,
    Death,
    Pickup,
    Shot,
    Reload,
    LevelUp,
    Pulse,
    MethaneBlast,
    FrostBlast,
    JawSnap,
}

#[derive(Resource)]
struct Sounds {
    thrust: Handle<Effect>,
    hit: Handle<Effect>,
    death: Handle<Effect>,
    pickup: Handle<Effect>,
    shot: Handle<Effect>,
    reload: Handle<Effect>,
    level_up: Handle<Effect>,
    pulse: Handle<Effect>,
    methane_blast: Handle<Effect>,
    frost_blast: Handle<Effect>,
    jaw_snap: Handle<Effect>,
}

fn setup(mut commands: Commands, mut assets: ResMut<Assets<Effect>>) {
    commands.insert_resource(Sounds {
        thrust: assets.add(Effect::Thrust),
        hit: assets.add(Effect::Hit),
        death: assets.add(Effect::Death),
        pickup: assets.add(Effect::Pickup),
        shot: assets.add(Effect::Shot),
        reload: assets.add(Effect::Reload),
        level_up: assets.add(Effect::LevelUp),
        pulse: assets.add(Effect::Pulse),
        methane_blast: assets.add(Effect::MethaneBlast),
        frost_blast: assets.add(Effect::FrostBlast),
        jaw_snap: assets.add(Effect::JawSnap),
    });
}

#[derive(Event)]
pub struct ItemPickedUp;

fn play_pickup(
    _: On<ItemPickedUp>,
    sounds: Res<Sounds>,
    effects: Option<Res<EffectsVolume>>,
    mut commands: Commands,
) {
    spawn_sound(&mut commands, &sounds.pickup, effects_level(&effects));
}

fn play_level_up(
    _: On<LevelGained>,
    sounds: Res<Sounds>,
    effects: Option<Res<EffectsVolume>>,
    mut commands: Commands,
) {
    spawn_sound(&mut commands, &sounds.level_up, effects_level(&effects));
}

fn play_pulse(
    _: On<PulseReleased>,
    sounds: Res<Sounds>,
    effects: Option<Res<EffectsVolume>>,
    mut commands: Commands,
) {
    spawn_sound(&mut commands, &sounds.pulse, effects_level(&effects));
}

fn play_bomb_detonation(
    detonation: On<BombDetonated>,
    sounds: Res<Sounds>,
    effects: Option<Res<EffectsVolume>>,
    mut commands: Commands,
) {
    let sound = if detonation.item == ItemKind::FrostBomb {
        &sounds.frost_blast
    } else {
        &sounds.methane_blast
    };
    spawn_sound(&mut commands, sound, effects_level(&effects));
}

fn play_trap_trigger(
    trap: On<TrapTriggered>,
    sounds: Res<Sounds>,
    effects: Option<Res<EffectsVolume>>,
    mut commands: Commands,
) {
    let sound = if trap.blast_radius_m.is_some() {
        &sounds.methane_blast
    } else {
        &sounds.jaw_snap
    };
    spawn_sound(&mut commands, sound, effects_level(&effects));
}

/// The current Effects level, or unity when settings are absent (headless
/// apps without the settings plugin keep the authored mix).
fn effects_level(effects: &Option<Res<EffectsVolume>>) -> f32 {
    effects.as_deref().map_or(1.0, |volume| volume.0)
}

/// Authored gain shared by every combat effect sound.
const COMBAT_EFFECT_GAIN: f32 = 0.2;

fn spawn_sound(commands: &mut Commands, sound: &Handle<Effect>, effects_level: f32) {
    commands.spawn((
        AudioPlayer(sound.clone()),
        categorized(
            AudioCategory::Effects,
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(COMBAT_EFFECT_GAIN)),
            effects_level,
        ),
    ));
}

fn play(
    mut commands: Commands,
    sounds: Res<Sounds>,
    effects: Option<Res<EffectsVolume>>,
    attacks: Query<&WeaponAttack, With<Player>>,
    cycles: Query<&RangedCycle, With<Player>>,
    mut hits: MessageReader<ConfirmedHit>,
    deaths: Query<
        (),
        (
            Added<Dead>,
            With<Enemy>,
            Without<crate::combat::RestoredCorpse>,
        ),
    >,
) {
    let effects_level = effects_level(&effects);
    if attacks.iter().any(WeaponAttack::just_started) {
        spawn_sound(&mut commands, &sounds.thrust, effects_level);
    }
    if cycles.iter().any(|cycle| cycle.just_fired()) {
        spawn_sound(&mut commands, &sounds.shot, effects_level);
    }
    if cycles.iter().any(|cycle| cycle.just_started_reload()) {
        spawn_sound(&mut commands, &sounds.reload, effects_level);
    }
    for _ in hits.read() {
        spawn_sound(&mut commands, &sounds.hit, effects_level);
    }
    for () in &deaths {
        spawn_sound(&mut commands, &sounds.death, effects_level);
    }
}

const RATE: u32 = 24_000;
const LEVEL_UP_SAMPLES: usize = 24_000;
const PICKUP_SAMPLES: usize = 5_280;
// A rising D-major arpeggio with overlapping, bell-like tails.
const LEVEL_UP_NOTES: [(f32, f32); 4] = [
    (0.0, 587.33),
    (0.10, 739.99),
    (0.20, 880.0),
    (0.32, 1174.66),
];

/// Pure foley pickup: a warm cloth/leather grab, a muffled thump as the item
/// settles into the pack, and a soft follow-through brush.
fn pickup_sample(seconds: f32, tail: f32, brush_noise: f32) -> f32 {
    const GRAB_ATTACK_SECONDS: f32 = 0.012;
    const GRAB_DECAY_SECONDS: f32 = 0.040;
    const GRAB_GAIN: f32 = 1.44;
    const THUMP_START_SECONDS: f32 = 0.032;
    const THUMP_HZ: f32 = 135.0;
    const THUMP_DROP_HZ_PER_SECOND: f32 = 22.0;
    const THUMP_ATTACK_SECONDS: f32 = 0.005;
    const THUMP_DECAY_PER_SECOND: f32 = 38.0;
    const THUMP_GAIN: f32 = 0.52;
    const SETTLE_START_SECONDS: f32 = 0.055;
    const SETTLE_ATTACK_SECONDS: f32 = 0.008;
    const SETTLE_DECAY_SECONDS: f32 = 0.030;
    const SETTLE_GAIN: f32 = 0.75;

    let grab_env = (seconds / GRAB_ATTACK_SECONDS).min(1.0) * (-seconds / GRAB_DECAY_SECONDS).exp();
    let grab = brush_noise * grab_env * GRAB_GAIN;
    let thump = if seconds >= THUMP_START_SECONDS {
        let age = seconds - THUMP_START_SECONDS;
        let phase = TAU * (THUMP_HZ * age - THUMP_DROP_HZ_PER_SECOND * age * age);
        phase.sin()
            * (age / THUMP_ATTACK_SECONDS).min(1.0)
            * (-THUMP_DECAY_PER_SECOND * age).exp()
            * THUMP_GAIN
    } else {
        0.0
    };
    let settle = if seconds >= SETTLE_START_SECONDS {
        let age = seconds - SETTLE_START_SECONDS;
        brush_noise
            * (age / SETTLE_ATTACK_SECONDS).min(1.0)
            * (-age / SETTLE_DECAY_SECONDS).exp()
            * SETTLE_GAIN
    } else {
        0.0
    };
    (grab + thump + settle) * tail
}

fn level_up_sample(seconds: f32, tail: f32) -> f32 {
    const ATTACK_SECONDS: f32 = 0.012;
    const DECAY_PER_SECOND: f32 = 6.0;
    LEVEL_UP_NOTES
        .iter()
        .filter(|&&(start, _)| seconds >= start)
        .map(|&(start, hz)| {
            let age = seconds - start;
            let phase = TAU * hz * age;
            let envelope = (age / ATTACK_SECONDS).min(1.0) * (-DECAY_PER_SECOND * age).exp();
            let tone = 0.46 * phase.sin() + 0.14 * (2.0 * phase).sin() + 0.07 * (3.0 * phase).sin();
            tone * envelope
        })
        .sum::<f32>()
        * tail
}

struct Samples {
    effect: Effect,
    length: usize,
    index: usize,
    noise: u32,
    filtered: f32,
    brush_slow: f32,
    brush_fast: f32,
}

impl Decodable for Effect {
    type Decoder = Samples;

    fn decoder(&self) -> Samples {
        let length = match self {
            Self::Thrust => 3_600,
            Self::Hit => 2_880,
            Self::Death => 9_600,
            Self::Pickup => PICKUP_SAMPLES,
            Self::Shot => 7_200,
            Self::Reload => 9_600,
            Self::LevelUp => LEVEL_UP_SAMPLES,
            Self::Pulse => 13_200,
            Self::MethaneBlast => 14_400,
            Self::FrostBlast => 13_800,
            Self::JawSnap => 7_200,
        };
        Samples {
            effect: *self,
            length,
            index: 0,
            noise: 7241,
            filtered: 0.0,
            brush_slow: 0.0,
            brush_fast: 0.0,
        }
    }
}

impl Iterator for Samples {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.index >= self.length {
            return None;
        }
        // CheckedAs checks range, not precision; these counts are below 2^24.
        let index = self
            .index
            .checked_as::<f32>()
            .expect("sample index is below the sample count");
        let progress = index
            / self
                .length
                .checked_as::<f32>()
                .expect("effect length is a small fixed sample count");
        let seconds = index / RATE.checked_as::<f32>().expect("sample rate is below 2^24");
        self.index += 1;
        self.noise = self
            .noise
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let noise = (self.noise >> 8)
            .checked_as::<f32>()
            .expect("shifted noise has at most 24 bits")
            / 8_388_608.0
            - 1.0;
        self.filtered += 0.16 * (noise - self.filtered);
        self.brush_slow += 0.04 * (noise - self.brush_slow);
        self.brush_fast += 0.20 * (noise - self.brush_fast);
        let sweep = |start: f32, drop: f32| (TAU * seconds * (start - drop * progress * 0.5)).sin();
        let tail = 1.0 - progress;
        let sample = match self.effect {
            Effect::Thrust => (noise - self.filtered) * (4.0 * progress * tail) * tail,
            Effect::Hit => (0.7 * sweep(150.0, 95.0) + 0.3 * noise) * tail.powi(4),
            Effect::Pickup => pickup_sample(seconds, tail, self.brush_fast - self.brush_slow),
            Effect::Death => (0.55 * sweep(125.0, 95.0) + 0.45 * self.filtered) * tail.powi(2),
            // A methane report: a sharp crack over a low boom.
            Effect::Shot => {
                (0.8 * sweep(220.0, 170.0) + 0.5 * (noise - self.filtered)) * tail.powi(2)
            }
            // Two metallic clicks, one at the transfer and one at the re-grip.
            Effect::Reload => {
                let click = |at: f32| (-(progress - at) * 24.0).exp();
                let first = if progress >= 0.3 { click(0.3) } else { 0.0 };
                let second = if progress >= 0.85 { click(0.85) } else { 0.0 };
                (0.5 * sweep(900.0, 200.0) * (first + second) + 0.1 * noise) * tail
            }
            Effect::LevelUp => level_up_sample(seconds, tail),
            // A low whump under a rush of frost, with a glassy ring dying away.
            Effect::Pulse => {
                let ring = (TAU * 1_480.0 * seconds).sin() + 0.6 * (TAU * 2_217.0 * seconds).sin();
                0.7 * sweep(110.0, 80.0) * tail.powi(4)
                    + 0.55 * (noise - self.filtered) * (3.0 * progress).min(1.0) * tail.powi(3)
                    + 0.12 * ring * tail.powi(5)
            }
            // Heavy pressurized methane detonation: deep bass thump + hot crackle.
            Effect::MethaneBlast => {
                0.9 * sweep(95.0, 72.0) * tail.powi(2)
                    + 0.65 * self.filtered * tail.powi(2)
                    + 0.4 * (noise - self.filtered) * tail.powi(4)
            }
            // Cryo burst: brittle crystalline shatter over a cold whoosh.
            Effect::FrostBlast => {
                let chime = (TAU * 1_760.0 * seconds).sin() + 0.5 * (TAU * 2_640.0 * seconds).sin();
                0.45 * sweep(140.0, 90.0) * tail.powi(3)
                    + 0.55 * (noise - self.filtered) * tail.powi(2)
                    + 0.25 * chime * tail.powi(4)
            }
            // Jaws clapping shut: a hard crack, then taut metal ringing down.
            Effect::JawSnap => {
                let ring = (TAU * 640.0 * seconds).sin() + 0.5 * (TAU * 1_730.0 * seconds).sin();
                0.9 * (noise - self.filtered) * tail.powi(14)
                    + 0.6 * sweep(260.0, 180.0) * tail.powi(6)
                    + 0.3 * ring * tail.powi(4)
            }
        };
        Some(sample * (seconds * 350.0).min(1.0))
    }
}

impl Source for Samples {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.length - self.index)
    }

    fn channels(&self) -> ChannelCount {
        NonZeroU16::MIN
    }

    fn sample_rate(&self) -> SampleRate {
        NonZeroU32::new(RATE).expect("the effect sample rate is nonzero")
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(
            self.length
                .checked_as::<f64>()
                .expect("effect length is a small fixed sample count")
                / RATE
                    .checked_as::<f64>()
                    .expect("sample rate is a small fixed integer"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_mix::{AudioCategory, CategorizedPlayback};

    fn spawn_one(mut commands: Commands) {
        spawn_sound(&mut commands, &Handle::default(), 0.5);
    }

    #[test]
    fn combat_sounds_are_effects_at_their_authored_gain() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Startup, spawn_one);
        app.update();
        let world = app.world_mut();
        let categorized = world
            .query::<&CategorizedPlayback>()
            .single(world)
            .expect("the combat sound is categorized");
        assert_eq!(categorized.category, AudioCategory::Effects);
        assert_eq!(categorized.source_gain, COMBAT_EFFECT_GAIN);
        let settings = world
            .query::<&PlaybackSettings>()
            .single(world)
            .expect("the combat sound keeps playback settings");
        assert_eq!(settings.volume.to_linear(), COMBAT_EFFECT_GAIN * 0.5);
        assert!(matches!(settings.mode, bevy::audio::PlaybackMode::Despawn));
    }
}
