//! Desktop smoke scenario for the developer console's skill commands (#780).
//!
//! Types real keystrokes into the console: help, a grant, Tab completion,
//! a Footwork rank edit and its reset, and mastering for the status capture.
//! Between edits it resumes play and walks, so Footwork's movement bonus is
//! observed through the shipped controller. Balances, bypass rules, every
//! skill's mastered rank and rejections are covered headlessly.
//!
//! Keystrokes, state assertions, walking and captures run on separate frames.
use super::{SmokeCommands, capture};
use crate::desktop_automation::input::{ScriptText, ScriptedTextInput};
use crate::{
    GameState,
    content::{ContentId, Skills},
    player::Player,
    skills::SkillRanks,
};
use bevy::{
    app::AppExit, input::keyboard::Key, prelude::*, render::view::screenshot::Screenshot,
    window::PrimaryWindow,
};
use std::collections::VecDeque;

/// Frames between keystrokes and after each step, so egui redraws and
/// refreshes its suggestions before the next action.
const SETTLE_FRAMES: u32 = 4;
/// Frames of held input before sampling speed: long past acceleration.
const WALK_FRAMES: u32 = 40;
/// Metres per second by which sampled walking speeds may differ and still
/// count as equal: only sampling noise, whatever the perk's tuned bonus.
const SPEED_TOLERANCE_MPS: f32 = 0.001;

#[derive(Clone, Copy, Debug)]
enum Step {
    Open,
    Close,
    Command(&'static str),
    /// Type a prefix, accept the Tab suggestion, then type the rest.
    Complete(&'static str, &'static str),
    Walk,
    Check(Expect),
    Capture(&'static str),
}

#[derive(Clone, Copy, Debug)]
enum Expect {
    Rank(&'static str, u8),
    Faster,
    BaselineSpeed,
}

const SCRIPT: &[Step] = &[
    Step::Open,
    Step::Command("help"),
    Step::Capture("console-skill-help"),
    Step::Command("skill.grant 3"),
    // Meet Footwork's requirements whatever their tuned minimums are.
    Step::Command("attribute strength 100"),
    Step::Command("attribute agility 100"),
    Step::Close,
    Step::Walk,
    Step::Open,
    Step::Complete("skill.set foot", " 1"),
    Step::Check(Expect::Rank("footwork", 1)),
    Step::Close,
    Step::Walk,
    Step::Check(Expect::Faster),
    Step::Open,
    Step::Command("skill.set footwork 0"),
    Step::Close,
    Step::Walk,
    Step::Check(Expect::BaselineSpeed),
    Step::Open,
    Step::Command("skill.max_all"),
    Step::Command("skill.status"),
    Step::Capture("console-skills-mastered"),
];

#[derive(Resource, Debug, Default)]
pub(super) struct ConsoleCheck {
    step: usize,
    wait: u32,
    strokes: VecDeque<Stroke>,
    /// Where the player stood when the script began; `None` until grounded.
    origin: Option<Vec3>,
    walked: u32,
    /// Sampled walking speeds in script order.
    speeds: Vec<f32>,
    capture: Option<Entity>,
}

#[derive(Debug)]
struct Stroke {
    code: KeyCode,
    key: Key,
    text: Option<&'static str>,
}

impl Stroke {
    fn typed(text: &'static str) -> Self {
        Self {
            code: KeyCode::KeyA,
            key: Key::Character(text.into()),
            text: Some(text),
        }
    }

    fn named(code: KeyCode, key: Key) -> Self {
        Self {
            code,
            key,
            text: None,
        }
    }

    fn enter() -> Self {
        Self::named(KeyCode::Enter, Key::Enter)
    }
}

fn strokes(step: Step) -> Vec<Stroke> {
    match step {
        Step::Open => vec![Stroke {
            code: KeyCode::Backquote,
            ..Stroke::typed("`")
        }],
        Step::Close => vec![Stroke::named(KeyCode::Escape, Key::Escape)],
        Step::Command(line) => vec![Stroke::typed(line), Stroke::enter()],
        Step::Complete(prefix, rest) => vec![
            Stroke::typed(prefix),
            Stroke::named(KeyCode::Tab, Key::Tab),
            Stroke::enter(),
            Stroke::typed(rest),
            Stroke::enter(),
        ],
        Step::Walk | Step::Check(_) | Step::Capture(_) => Vec::new(),
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<ConsoleCheck>().add_systems(
        PreUpdate,
        drive
            .after(bevy::input::InputSystems)
            .in_set(ScriptText)
            .before(crate::player::input)
            .before(crate::pause::PauseInputSystems),
    );
}

fn drive(
    mut check: ResMut<ConsoleCheck>,
    state: Res<State<GameState>>,
    catalog: Option<Res<Skills>>,
    window: Single<Entity, With<PrimaryWindow>>,
    mut player: Query<(&mut Transform, &Player, &SkillRanks), With<Player>>,
    captures: Query<(), With<Screenshot>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut keyboard: MessageWriter<ScriptedTextInput>,
    mut commands: SmokeCommands,
    mut exit: MessageWriter<AppExit>,
) {
    // The catalog must be loaded before the console can resolve skill names.
    let (Some(_), Ok((mut pose, controller, ranks))) = (catalog, player.single_mut()) else {
        return;
    };
    if !matches!(state.get(), GameState::Playing | GameState::Console) {
        return;
    }
    if check.origin.is_none() {
        if controller.grounded {
            check.origin = Some(pose.translation);
        }
        return;
    }
    keys.reset_all();
    if check.wait > 0 {
        check.wait -= 1;
        return;
    }
    if let Some(stroke) = check.strokes.pop_front() {
        keyboard.write(ScriptedTextInput::press(
            *window,
            stroke.code,
            stroke.key,
            stroke.text,
        ));
        check.wait = SETTLE_FRAMES;
        return;
    }
    if check.capture.is_some_and(|shot| captures.get(shot).is_ok()) {
        return;
    }
    let Some(&step) = SCRIPT.get(check.step) else {
        info!("smoke: console skill commands verified");
        exit.write(AppExit::Success);
        return;
    };
    match step {
        Step::Walk => {
            assert_eq!(*state.get(), GameState::Playing, "walking needs play");
            if check.walked < WALK_FRAMES {
                check.walked += 1;
                keys.press(KeyCode::KeyW);
                return;
            }
            let speed = controller.velocity.with_y(0.0).length();
            assert!(speed > 1.0, "the walk must not be blocked, speed {speed}");
            check.speeds.push(speed);
            check.walked = 0;
            pose.translation = check.origin.expect("recorded at start");
        }
        Step::Check(expect) => {
            // Speed checks follow a walk; the rest read the paused build.
            let walked = matches!(expect, Expect::Faster | Expect::BaselineSpeed);
            let wanted = if walked {
                GameState::Playing
            } else {
                GameState::Console
            };
            assert_eq!(*state.get(), wanted, "{expect:?}");
            assert_expected(&check, expect, ranks);
        }
        Step::Capture(name) => check.capture = Some(capture(&mut commands, name)),
        Step::Open | Step::Close | Step::Command(_) | Step::Complete(..) => {
            check.strokes = strokes(step).into();
        }
    }
    check.step += 1;
    check.wait = SETTLE_FRAMES;
}

fn assert_expected(check: &ConsoleCheck, expect: Expect, ranks: &SkillRanks) {
    match expect {
        Expect::Rank(id, rank) => {
            assert_eq!(ranks.rank(ContentId::new(id)), rank, "{expect:?}");
        }
        Expect::Faster => {
            let previous = check.speeds.iter().rev().nth(1).expect("two walks");
            let latest = check.speeds.last().expect("two walks");
            assert!(
                *latest > previous + SPEED_TOLERANCE_MPS,
                "Footwork must raise walking speed: {:?}",
                check.speeds
            );
        }
        Expect::BaselineSpeed => {
            let (baseline, latest) = (
                check.speeds.first().expect("walked"),
                check.speeds.last().expect("walked"),
            );
            assert!(
                (latest - baseline).abs() <= SPEED_TOLERANCE_MPS,
                "removing Footwork must restore the baseline speed: {:?}",
                check.speeds
            );
        }
    }
}
