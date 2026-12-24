//! Desktop smoke scenario for the developer console's skill commands (#780).
//!
//! Types real keystrokes into the console: help, grants, Tab completion,
//! rank edits, both bypasses, mastering and clearing. Between edits it
//! resumes play and walks, so Footwork's movement bonus is observed through
//! the shipped controller. Rules and rejections are covered headlessly.
//!
//! Keystrokes, state assertions, walking and captures run on separate frames.
use super::{SmokeCommands, capture, input::ScriptText, input::ScriptedTextInput};
use crate::{
    GameState,
    content::{ContentId, Skills},
    player::{CharacterProgress, Player},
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
    Granted,
    Rank(&'static str, u8),
    Faster,
    BaselineSpeed,
    Mastered,
    Cleared,
}

const SCRIPT: &[Step] = &[
    Step::Open,
    Step::Command("help"),
    Step::Capture("console-skill-help"),
    Step::Command("skill.grant 3"),
    Step::Check(Expect::Granted),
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
    Step::Command("skill.set footwork 2"),
    Step::Close,
    Step::Walk,
    Step::Check(Expect::Faster),
    Step::Open,
    Step::Command("skill.set footwork 0"),
    Step::Check(Expect::Rank("footwork", 0)),
    Step::Close,
    Step::Walk,
    Step::Check(Expect::BaselineSpeed),
    Step::Open,
    Step::Command("attribute strength 1"),
    Step::Command("skill.ignore_attributes on"),
    Step::Command("skill.set long_reach 1"),
    Step::Check(Expect::Rank("long_reach", 0)),
    Step::Command("skill.ignore_attributes off"),
    Step::Command("skill.ignore_paths on"),
    Step::Command("skill.set long_reach 1"),
    Step::Check(Expect::Rank("long_reach", 0)),
    Step::Command("skill.ignore_attributes on"),
    Step::Command("skill.set long_reach 1"),
    Step::Check(Expect::Rank("long_reach", 1)),
    Step::Command("skill.max_all"),
    Step::Check(Expect::Mastered),
    Step::Command("skill.status"),
    Step::Capture("console-skills-mastered"),
    Step::Command("skill.clear"),
    Step::Check(Expect::Cleared),
];

#[derive(Resource, Debug, Default)]
pub(super) struct ConsoleCheck {
    step: usize,
    wait: u32,
    strokes: VecDeque<Stroke>,
    started: Option<CharacterProgress>,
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
    mut player: Query<(&mut Transform, &Player, &SkillRanks, &CharacterProgress), With<Player>>,
    captures: Query<(), With<Screenshot>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut keyboard: MessageWriter<ScriptedTextInput>,
    mut commands: SmokeCommands,
    mut exit: MessageWriter<AppExit>,
) {
    let (Some(catalog), Ok((mut pose, controller, ranks, progress))) =
        (catalog, player.single_mut())
    else {
        return;
    };
    if !matches!(state.get(), GameState::Playing | GameState::Console) {
        return;
    }
    if check.started.is_none() {
        if controller.grounded {
            check.started = Some(*progress);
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
            assert_expected(&check, expect, &catalog, ranks, progress);
        }
        Step::Capture(name) => check.capture = Some(capture(&mut commands, name)),
        Step::Open | Step::Close | Step::Command(_) | Step::Complete(..) => {
            check.strokes = strokes(step).into();
        }
    }
    check.step += 1;
    check.wait = SETTLE_FRAMES;
}

fn assert_expected(
    check: &ConsoleCheck,
    expect: Expect,
    catalog: &Skills,
    ranks: &SkillRanks,
    progress: &CharacterProgress,
) {
    let started = check.started.expect("recorded at start");
    assert_eq!(progress.level, started.level, "{expect:?}");
    assert_eq!(progress.unspent, started.unspent, "{expect:?}");
    let (baseline, latest) = (check.speeds.first(), check.speeds.last());
    match expect {
        Expect::Granted => {
            assert_eq!(progress.skill_unspent, started.skill_unspent + 3);
        }
        Expect::Rank(id, rank) => {
            assert_eq!(ranks.rank(ContentId::new(id)), rank, "{expect:?}");
        }
        Expect::Faster => {
            let previous = check.speeds.iter().rev().nth(1).expect("two walks");
            let latest = latest.expect("two walks");
            assert!(
                *latest > previous + SPEED_TOLERANCE_MPS,
                "Footwork must raise walking speed: {:?}",
                check.speeds
            );
        }
        Expect::BaselineSpeed => {
            let (baseline, latest) = (baseline.expect("walked"), latest.expect("walked"));
            assert!(
                (latest - baseline).abs() <= SPEED_TOLERANCE_MPS,
                "removing Footwork must restore the baseline speed: {:?}",
                check.speeds
            );
        }
        Expect::Mastered => {
            for id in catalog.ids() {
                let max_rank = catalog.get(id).expect("listed skill").max_rank();
                assert_eq!(usize::from(ranks.rank(id)), max_rank, "{id}");
            }
            assert_eq!(progress.skill_unspent, 0);
        }
        Expect::Cleared => {
            assert_eq!(ranks, &SkillRanks::default());
            assert_eq!(
                progress.skill_unspent,
                progress.granted_skill_points + started.skill_unspent
            );
        }
    }
}
