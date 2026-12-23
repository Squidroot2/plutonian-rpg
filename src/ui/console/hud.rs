use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    player::{MovementTuning, Player, Stamina},
    ui::mono_text_style,
};
use bevy::prelude::*;
use std::fmt::Write;

#[derive(Resource, Default)]
pub(super) struct Watches {
    pub position: bool,
    pub movement: bool,
}

#[derive(Component)]
pub(super) struct Readout;

pub(super) fn spawn(mut commands: Commands, watches: Res<Watches>) {
    if !watches.position && !watches.movement {
        return;
    }
    commands.spawn((
        Readout,
        DespawnOnExit(GameState::Playing),
        Text::default(),
        mono_text_style(14.),
        Node {
            position_type: PositionType::Absolute,
            right: px(16),
            bottom: percent(15),
            padding: UiRect::all(px(12)),
            ..default()
        },
        GlobalZIndex(40),
        BackgroundColor(Color::srgba(0.025, 0.055, 0.085, 0.95)),
    ));
}

pub(super) fn position(player: &Player, pose: &Transform) -> String {
    let p = pose.translation;
    format!(
        "{:?}   X {:.3}   Y {:.3}   Z {:.3}",
        player.area, p.x, p.y, p.z
    )
}

pub(super) fn settings(tuning: &MovementTuning, player: &Player) -> String {
    let c = tuning.candidate();
    format!(
        "{} | Start {}\nWalk {:.2} / Run {:.2} / Sprint {:.2} m/s\nBase drain {:.2} stamina/s\nRefill walk {:.1}s / stand {:.1}s",
        tuning.label(),
        if player.run_enabled { "Run" } else { "Walk" },
        c.walk_speed_mps,
        c.run_speed_mps,
        c.sprint_speed_mps,
        c.sprint_drain_per_second,
        c.walk_refill_seconds,
        c.standing_refill_seconds
    )
}

pub(super) fn display(
    mut text: Single<&mut Text, With<Readout>>,
    watches: Res<Watches>,
    players: Single<(&Player, &Transform, &AttributeRanks, &Stamina)>,
    tuning: Res<MovementTuning>,
) {
    let (player, pose, ranks, stamina) = *players;
    let mut body = String::new();
    if watches.position {
        body.push_str(&position(player, pose));
    }
    if watches.movement {
        if !body.is_empty() {
            body.push('\n');
        }
        let speed = player.velocity.xz().length();
        let air = if player.grounded { "" } else { " (air)" };
        let drain = tuning.sprint_drain_at(ranks.rank(AttributeId::Endurance));
        let sprint = if drain == 0.0 {
            "FREE"
        } else if player.sprint_exhausted || stamina.is_empty() {
            "EXHAUSTED"
        } else {
            "ready"
        };
        write!(body, "{}\nSpeed {speed:.2} m/s  Gait {:?}{air}\nStamina {:.2}/{:.2}  Sprint {sprint}\nDrain {drain:.2} stamina/s\nRecovery walk {:.2} / stand {:.2} stamina/s",
            settings(&tuning, player),player.pace,stamina.current(),stamina.maximum(),
            stamina.walking_recovery_per_second(),stamina.standing_recovery_per_second()
        ).expect("writing to a String");
    }
    if text.0 != body {
        text.0 = body;
    }
}
