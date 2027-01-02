//! Desktop capture of conversation presentation (#1025):
//! the speaker framing and the lower dialogue panel.
//!
//! The run walks [`SCRIPT`] one action at a time.
//! Conversations are opened, navigated and left through key presses,
//! and every capture waits for the camera to finish easing.

use super::{
    NEMI_APPROACH_SPOT, OutputDir, basin_world_point, capture_to, fail, place_player,
    runner::{DriverSystems, track},
};
use crate::world::WorldSite;
use crate::{
    camera::{ConversationFraming, Orbit},
    content::{NpcId, Placements},
    dialogue::{Choice, Dialogue, Page, Screen},
    experience::ExperienceNotice,
    interaction::{InteractionTarget, Nearby},
    player::{Dodge, Player},
    ui::{
        dialogue_ui::{ButtonChoice, ScrollPane},
        level_up::LevelBanner,
        quest_banner::{QuestBanner, QuestBannerQueue},
    },
    world::{AreaId, WorldLayout},
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

/// Large enough that Nemi's topic list overflows the lower panel.
const LARGE_UI_SCALE: f32 = 1.75;
/// Where the player stands to talk to the Innkeeper across the counter.
/// The low probe height grounds on the inn floor rather than its roof.
const INNKEEPER_APPROACH_SPOT: Vec3 = Vec3::new(-105.0, 0.5, 505.0);
/// Frames before an action may finish,
/// so a camera blend or layout pass triggered by the previous one has started.
const MIN_FRAMES: u16 = 5;
/// Frames between Interact presses while a conversation has not opened.
const INTERACT_RETRY_FRAMES: u16 = 30;
/// Frames an action may take before the run fails.
const ACTION_TIMEOUT_FRAMES: u16 = 500;
/// Rounding slack when checking that a row is inside the scrolled list.
const ROW_TOLERANCE_PX: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capture {
    NemiTopics,
    NemiReply,
    AfterLeaving,
    ScaledTop,
    ScaledLastRow,
    InnkeeperTopics,
}

impl Capture {
    fn filename(self) -> &'static str {
        match self {
            Self::NemiTopics => "dialogue-nemi-topics.png",
            Self::NemiReply => "dialogue-nemi-reply.png",
            Self::AfterLeaving => "dialogue-after-leaving.png",
            Self::ScaledTop => "dialogue-scaled-top.png",
            Self::ScaledLastRow => "dialogue-scaled-last-row.png",
            Self::InnkeeperTopics => "dialogue-innkeeper.png",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    /// Stand the player in front of a speaker.
    Visit(NpcId),
    /// Press Interact until the speaker's conversation opens.
    Open(NpcId),
    Press(KeyCode),
    /// Leave the conversation with Escape.
    Leave,
    /// Set the UI scale, or restore the run's own with `None`.
    Scale(Option<f32>),
    Capture(Capture),
}

const SCRIPT: [Action; 18] = [
    Action::Visit(NpcId::Nemi),
    Action::Open(NpcId::Nemi),
    Action::Capture(Capture::NemiTopics),
    // The first topic is selected on opening; Nemi's briefing is the long reply.
    Action::Press(KeyCode::Enter),
    Action::Capture(Capture::NemiReply),
    Action::Leave,
    Action::Capture(Capture::AfterLeaving),
    Action::Scale(Some(LARGE_UI_SCALE)),
    Action::Open(NpcId::Nemi),
    Action::Capture(Capture::ScaledTop),
    // Moving up from the first row wraps to the last.
    Action::Press(KeyCode::ArrowUp),
    Action::Capture(Capture::ScaledLastRow),
    Action::Leave,
    Action::Scale(None),
    Action::Visit(NpcId::Innkeeper),
    Action::Open(NpcId::Innkeeper),
    Action::Capture(Capture::InnkeeperTopics),
    Action::Leave,
];

/// Progress through [`SCRIPT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Progress {
    action: usize,
    /// Frames spent on this action.
    frames: u16,
    screenshot: Option<Entity>,
}

/// The dialogue driver's own progress; `WaitPlaying` runs the first
/// [`SCRIPT`] action once startup hands off to play.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    Acting(Progress),
}

/// Installs the dialogue driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput));
}

#[derive(SystemParam)]
struct Drive<'w, 's> {
    step: ResMut<'w, Step>,
    out: Res<'w, OutputDir>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    ui_scale: ResMut<'w, UiScale>,
    dialogue: Res<'w, Dialogue>,
    placements: Res<'w, Placements>,
    areas: Res<'w, crate::content::Areas>,
    nearby: Res<'w, Nearby>,
    notice: Res<'w, ExperienceNotice>,
    banners: Query<'w, 's, (), With<LevelBanner>>,
    quest_banners: Query<'w, 's, (), With<QuestBanner>>,
    quest_banner_queue: Res<'w, QuestBannerQueue>,
    spatial: SpatialQuery<'w, 's>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
        ),
    >,
    framing: Res<'w, ConversationFraming>,
    panes: Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform), With<ScrollPane>>,
    rows: Query<
        'w,
        's,
        (
            &'static ButtonChoice,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    screenshots: Query<'w, 's, (), With<Screenshot>>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive(mut drive: Drive, mut own_scale: Local<Option<f32>>) {
    let mut step = match *drive.step {
        Step::WaitPlaying => Progress::default(),
        Step::Acting(step) => step,
    };
    drive.keys.reset_all();
    let action = SCRIPT[step.action];
    match advance(&mut drive, action, &mut step, &mut own_scale) {
        Ok(false) if step.frames < ACTION_TIMEOUT_FRAMES => step.frames += 1,
        Ok(false) => {
            fail(
                &mut drive.exit,
                format_args!("Dialogue capture step {action:?} did not finish"),
            );
            return;
        }
        Ok(true) if step.action + 1 < SCRIPT.len() => {
            step = Progress {
                action: step.action + 1,
                ..default()
            };
        }
        Ok(true) => {
            println!("DIALOGUE CAPTURE PASS");
            drive.exit.write(AppExit::Success);
            return;
        }
        Err(error) => {
            fail(
                &mut drive.exit,
                format_args!("Dialogue capture step {action:?}: {error}"),
            );
            return;
        }
    }
    *drive.step = Step::Acting(step);
}

/// Run one frame of `action`; returns whether it has finished.
fn advance(
    drive: &mut Drive,
    action: Action,
    step: &mut Progress,
    own_scale: &mut Option<f32>,
) -> Result<bool, String> {
    match action {
        Action::Visit(npc) => {
            if step.frames == 0 {
                visit(drive, npc)?;
            }
            // Arriving somewhere new raises discovery overlays.
            Ok(step.frames >= MIN_FRAMES
                && drive.notice.text.is_none()
                && drive.banners.is_empty()
                && drive.quest_banners.is_empty()
                && drive.quest_banner_queue.is_empty())
        }
        Action::Open(npc) => {
            if let Some(profile) = speaking(&drive.dialogue) {
                if profile == npc {
                    return Ok(true);
                }
                return Err(format!("opened a conversation with {profile:?}"));
            }
            if step.frames % INTERACT_RETRY_FRAMES == MIN_FRAMES
                && matches!(drive.nearby.0, Some((_, InteractionTarget::Talk)))
            {
                drive.keys.press(KeyCode::KeyE);
            }
            Ok(false)
        }
        Action::Press(key) => {
            if step.frames == 0 {
                drive.keys.press(key);
            }
            Ok(step.frames >= MIN_FRAMES)
        }
        Action::Leave => {
            if step.frames == 0 {
                drive.keys.press(KeyCode::Escape);
            }
            Ok(!drive.dialogue.is_open())
        }
        Action::Scale(scale) => {
            let own = *own_scale.get_or_insert(drive.ui_scale.0);
            drive.ui_scale.0 = scale.unwrap_or(own);
            Ok(true)
        }
        Action::Capture(capture) => {
            if let Some(screenshot) = step.screenshot {
                return Ok(!drive.screenshots.contains(screenshot));
            }
            if step.frames >= MIN_FRAMES && drive.framing.is_at_rest() {
                check(drive, capture)?;
                step.screenshot = Some(capture_to(
                    &mut drive.commands,
                    &drive.out.0,
                    capture.filename(),
                ));
            }
            Ok(false)
        }
    }
}

fn visit(drive: &mut Drive, npc: NpcId) -> Result<(), String> {
    let (local_probe, target, yaw_offset) = match npc {
        // Off the line to Nemi, so the player does not stand between them and the camera.
        NpcId::Nemi => (
            NEMI_APPROACH_SPOT,
            WorldLayout::Campaign.spawn_point(&drive.areas, WorldSite::Keeper),
            0.30,
        ),
        NpcId::Innkeeper => {
            let post = drive
                .placements
                .npc_post(npc, &drive.areas)
                .ok_or("placements have no innkeeper post")?;
            (INNKEEPER_APPROACH_SPOT, post, 0.0)
        }
        other => return Err(format!("no approach spot for {other:?}")),
    };
    let probe = basin_world_point(&drive.areas, local_probe);
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    let (_, player, dodge, transform) = &mut *drive.player;
    place_player(
        &drive.spatial,
        &filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        probe,
        target,
        0.18,
        3.8,
    );
    drive.orbit.yaw += yaw_offset;
    Ok(())
}

/// Whose conversation is open, if any.
fn speaking(dialogue: &Dialogue) -> Option<NpcId> {
    match dialogue.screen()? {
        Screen::Conversation { profile, .. } => Some(*profile),
        Screen::Notice(_) => None,
    }
}

/// Refuse to save a capture that does not show what its name says.
fn check(drive: &Drive, capture: Capture) -> Result<(), String> {
    if capture == Capture::AfterLeaving {
        if drive.dialogue.is_open() {
            return Err("the conversation is still open".into());
        }
        if drive.framing.is_on_speaker() {
            return Err("the camera is still on the speaker".into());
        }
        return Ok(());
    }
    if !drive.framing.is_on_speaker() {
        return Err("the camera did not frame the speaker".into());
    }
    let Some(Screen::Conversation { page, .. }) = drive.dialogue.screen() else {
        return Err("no conversation is open".into());
    };
    let Ok((pane, pane_transform)) = drive.panes.single() else {
        return Err("the dialogue panel is missing".into());
    };
    let expected_page = match page {
        Page::Reply(_) => capture == Capture::NemiReply,
        Page::Topics => capture != Capture::NemiReply,
        Page::Refusal(_) => false,
    };
    if !expected_page {
        return Err("the conversation is on the wrong page".into());
    }
    if capture == Capture::ScaledTop && pane.content_size().y <= pane.size().y {
        return Err("the topic list does not overflow, so there is nothing to scroll".into());
    }
    if capture == Capture::ScaledLastRow
        && !last_row_is_selected_in_view(drive, pane, pane_transform)
    {
        return Err("the last row is not selected and in view".into());
    }
    Ok(())
}

/// `Goodbye` ends every topic list, and no selected topic means it is chosen.
fn last_row_is_selected_in_view(
    drive: &Drive,
    pane: &ComputedNode,
    pane_transform: &UiGlobalTransform,
) -> bool {
    drive.dialogue.selected_topic().is_none()
        && drive.rows.iter().any(|(button, row, transform)| {
            let offset = (transform.translation.y - pane_transform.translation.y).abs();
            button.choice == Choice::Goodbye
                && offset + row.size().y * 0.5 <= pane.size().y * 0.5 + ROW_TOLERANCE_PX
        })
}
