use std::collections::VecDeque;

use bevy::prelude::*;
use plutonian_game::{
    GameState,
    crafting::{RecipeLearned, RecipeTransitionSystems},
    quest::{QuestTransition, QuestTransitionKind, QuestTransitionSystems},
    save::SessionReset,
};

use super::{level_up::LevelBanner, title::TITLE_FONT};

const BANNER_SECONDS: f32 = 2.8;
const QUEUED_BANNER_SECONDS: f32 = 2.0;
const BANNER_ENTER_SECONDS: f32 = 0.24;
const BANNER_EXIT_SECONDS: f32 = 0.45;
const BANNER_TRAVEL_PX: f32 = 14.0;
const BANNER_START_SCALE: f32 = 0.90;
/// Matches `LevelBanner`'s resting height below the compass.
pub const BANNER_TOP_PERCENT: f32 = 13.0;
/// Shifts below an active `LevelBanner` while staying above the conversation panel.
pub const BANNER_BELOW_LEVEL_TOP_PERCENT: f32 = 29.0;
// Above dialogue/notices (`modal_overlay` at 50), below settings (60) and fades (110).
const BANNER_Z_INDEX: i32 = 52;
const PANEL_COLOR: Color = Color::srgb(0.029, 0.043, 0.059);
const STARTED_COLOR: Color = Color::srgb(0.45, 0.84, 0.94);
const COMPLETED_COLOR: Color = Color::srgb(1.0, 0.79, 0.43);
const FAILED_COLOR: Color = Color::srgb(0.94, 0.40, 0.38);
const RECIPE_LEARNED_COLOR: Color = Color::srgb(0.55, 0.90, 0.62);
const HEADING_PX: f32 = 22.0;
const TITLE_PX: f32 = 20.0;

/// Which transition produced a transient status banner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BannerTransition {
    Quest(QuestTransition),
    Recipe(RecipeLearned),
}

/// FIFO queue of quest and recipe status transitions waiting for the transient banner slot.
#[derive(Resource, Default)]
pub struct QuestBannerQueue {
    pending: VecDeque<BannerTransition>,
}

impl QuestBannerQueue {
    pub fn pending(&self) -> &VecDeque<BannerTransition> {
        &self.pending
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

/// Active transient quest or recipe status banner entity.
#[derive(Component)]
pub struct QuestBanner {
    pub transition: BannerTransition,
    elapsed: f32,
    duration: f32,
}

/// Full-width positioning wrapper for an active [`QuestBanner`].
#[derive(Component)]
pub struct QuestBannerOverlay;

pub struct QuestBannerPlugin;

impl Plugin for QuestBannerPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<QuestTransition>()
            .add_message::<RecipeLearned>()
            .init_resource::<QuestBannerQueue>()
            .add_observer(reset_on_session_reset)
            .add_systems(
                Update,
                (enqueue_transitions, update_banner)
                    .chain()
                    .after(QuestTransitionSystems)
                    .after(RecipeTransitionSystems)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub fn banner_heading(kind: QuestTransitionKind) -> &'static str {
    match kind {
        QuestTransitionKind::Started => "QUEST STARTED",
        QuestTransitionKind::Completed => "QUEST COMPLETE",
        QuestTransitionKind::Failed => "QUEST FAILED",
    }
}

pub fn recipe_banner_heading() -> &'static str {
    "RECIPE LEARNED"
}

fn entry_heading(transition: &BannerTransition) -> &'static str {
    match transition {
        BannerTransition::Quest(quest) => banner_heading(quest.kind),
        BannerTransition::Recipe(_) => recipe_banner_heading(),
    }
}

fn entry_title(transition: &BannerTransition) -> &str {
    match transition {
        BannerTransition::Quest(quest) => &quest.title,
        BannerTransition::Recipe(recipe) => &recipe.title,
    }
}

fn entry_accent(transition: &BannerTransition) -> Color {
    match transition {
        BannerTransition::Quest(quest) => match quest.kind {
            QuestTransitionKind::Started => STARTED_COLOR,
            QuestTransitionKind::Completed => COMPLETED_COLOR,
            QuestTransitionKind::Failed => FAILED_COLOR,
        },
        BannerTransition::Recipe(_) => RECIPE_LEARNED_COLOR,
    }
}

fn banner_top_percent(level_banner_active: bool) -> f32 {
    if level_banner_active {
        BANNER_BELOW_LEVEL_TOP_PERCENT
    } else {
        BANNER_TOP_PERCENT
    }
}

fn banner_pose(enter: f32, exit: f32) -> UiTransform {
    let scale = BANNER_START_SCALE.lerp(1.0, enter);
    UiTransform {
        scale: Vec2::splat(scale),
        ..UiTransform::from_xy(px(0), px(-BANNER_TRAVEL_PX * (1.0 - enter + exit)))
    }
}

fn reset_on_session_reset(
    _reset: On<SessionReset>,
    mut commands: Commands,
    mut queue: ResMut<QuestBannerQueue>,
    overlays: Query<Entity, With<QuestBannerOverlay>>,
) {
    if !queue.is_empty() {
        queue.clear();
    }
    for overlay in &overlays {
        commands.entity(overlay).despawn();
    }
}

fn enqueue_transitions(
    mut transitions: MessageReader<QuestTransition>,
    mut recipes: MessageReader<RecipeLearned>,
    mut queue: ResMut<QuestBannerQueue>,
) {
    for transition in transitions.read() {
        queue
            .pending
            .push_back(BannerTransition::Quest(transition.clone()));
    }
    for recipe in recipes.read() {
        queue
            .pending
            .push_back(BannerTransition::Recipe(recipe.clone()));
    }
}

fn update_banner(
    time: Res<Time>,
    mut commands: Commands,
    mut queue: ResMut<QuestBannerQueue>,
    level_banners: Query<(), With<LevelBanner>>,
    mut overlays: Query<&mut Node, With<QuestBannerOverlay>>,
    mut banners: Query<(
        &ChildOf,
        &Children,
        &mut QuestBanner,
        &mut UiTransform,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut text: Query<&mut TextColor>,
) {
    let level_banner_active = !level_banners.is_empty();
    let mut active = false;
    for (overlay, labels, mut banner, mut transform, mut panel, mut border) in &mut banners {
        banner.elapsed += time.delta_secs();
        if banner.elapsed >= banner.duration {
            commands.entity(overlay.parent()).despawn();
            continue;
        }
        active = true;
        if let Ok(mut node) = overlays.get_mut(overlay.parent()) {
            let desired_top = percent(banner_top_percent(level_banner_active));
            if node.top != desired_top {
                node.top = desired_top;
            }
        }
        let accent = entry_accent(&banner.transition);
        let enter = 1.0 - (1.0 - (banner.elapsed / BANNER_ENTER_SECONDS).min(1.0)).powi(3);
        let exit = (1.0 - (banner.duration - banner.elapsed) / BANNER_EXIT_SECONDS).max(0.0);
        let opacity = enter * (1.0 - exit);
        transform.set_if_neq(banner_pose(enter, exit));
        panel.set_if_neq(BackgroundColor(PANEL_COLOR.with_alpha(0.94 * opacity)));
        border.set_if_neq(BorderColor::all(accent.with_alpha(opacity)));
        for label in labels.iter() {
            if let Ok(mut color) = text.get_mut(label) {
                let faded = color.0.with_alpha(opacity);
                color.set_if_neq(TextColor(faded));
            }
        }
    }
    if !active
        && !queue.is_empty()
        && let Some(transition) = queue.pending.pop_front()
    {
        let duration = if queue.is_empty() {
            BANNER_SECONDS
        } else {
            QUEUED_BANNER_SECONDS
        };
        spawn_banner(&mut commands, transition, level_banner_active, duration);
    }
}

fn spawn_banner(
    commands: &mut Commands,
    transition: BannerTransition,
    level_banner_active: bool,
    duration: f32,
) {
    let accent = entry_accent(&transition);
    let heading = entry_heading(&transition);
    let title = entry_title(&transition).to_owned();
    commands
        .spawn((
            Name::new("Quest transition overlay"),
            QuestBannerOverlay,
            DespawnOnExit(GameState::Playing),
            Node {
                position_type: PositionType::Absolute,
                top: percent(banner_top_percent(level_banner_active)),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(BANNER_Z_INDEX),
            Pickable::IGNORE,
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    QuestBanner {
                        transition,
                        elapsed: 0.0,
                        duration,
                    },
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(px(28), px(10)),
                        row_gap: px(3),
                        border: UiRect::vertical(px(2)),
                        ..default()
                    },
                    banner_pose(0.0, 0.0),
                    BackgroundColor(PANEL_COLOR.with_alpha(0.0)),
                    BorderColor::all(accent.with_alpha(0.0)),
                    Pickable::IGNORE,
                ))
                .with_children(|panel| {
                    panel.spawn((
                        Text::new(heading),
                        TextFont {
                            font: TITLE_FONT.into(),
                            font_size: HEADING_PX.into(),
                            ..default()
                        },
                        TextColor(accent.with_alpha(0.0)),
                        Pickable::IGNORE,
                    ));
                    let (font, color) = super::text_style(TITLE_PX);
                    panel.spawn((
                        Text::new(title),
                        font,
                        TextColor(color.0.with_alpha(0.0)),
                        Pickable::IGNORE,
                    ));
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;
    use plutonian_game::quest::QuestId;
    use std::time::Duration;

    const TICK: Duration = Duration::from_millis(20);

    fn ticks_for(seconds: f32) -> usize {
        let mut elapsed = Duration::ZERO;
        let target = Duration::from_secs_f32(seconds);
        let mut ticks = 0usize;
        while elapsed <= target {
            elapsed += TICK;
            ticks += 1;
        }
        // Account for f32 accumulation across ticks and the despawn check occurring on the next frame.
        ticks + 2
    }

    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins.set(bevy::time::TimePlugin),
            StatesPlugin,
            QuestBannerPlugin,
        ))
        .insert_state(GameState::Playing);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(TICK));
        app
    }

    fn active_banner(world: &mut World) -> Option<(BannerTransition, Val, Vec<String>, bool)> {
        let (overlay, children, banner, overlay_pickable, banner_pickable) = world
            .query::<(&ChildOf, &Children, &QuestBanner, &Pickable)>()
            .iter(world)
            .map(|(overlay, children, banner, pickable)| {
                let overlay_pickable = world
                    .get::<Pickable>(overlay.parent())
                    .copied()
                    .unwrap_or_default();
                (
                    overlay.parent(),
                    children.iter().collect::<Vec<_>>(),
                    banner.transition.clone(),
                    overlay_pickable,
                    *pickable,
                )
            })
            .next()?;
        let top = world.get::<Node>(overlay)?.top;
        let labels: Vec<String> = children
            .into_iter()
            .filter_map(|child| world.get::<Text>(child).map(|text| text.0.clone()))
            .collect();
        let ignores_pointer =
            overlay_pickable == Pickable::IGNORE && banner_pickable == Pickable::IGNORE;
        Some((banner, top, labels, ignores_pointer))
    }

    #[test]
    fn quest_banner_queues_transitions_shifts_below_level_banner_and_resets_on_session_reset() {
        let mut app = test_app();
        app.update();

        // Idle frames must not mark QuestBannerQueue changed.
        app.world_mut().clear_trackers();
        app.update();
        assert!(
            !app.world().resource_ref::<QuestBannerQueue>().is_changed(),
            "idle frames must not mutate QuestBannerQueue"
        );

        let started = QuestTransition {
            quest_id: QuestId::new("alpha"),
            title: "Alpha Quest".into(),
            kind: QuestTransitionKind::Started,
        };
        let completed = QuestTransition {
            quest_id: QuestId::new("beta"),
            title: "Beta Quest".into(),
            kind: QuestTransitionKind::Completed,
        };
        let failed = QuestTransition {
            quest_id: QuestId::new("gamma"),
            title: "Gamma Quest".into(),
            kind: QuestTransitionKind::Failed,
        };

        app.world_mut().write_message(started.clone());
        app.world_mut().write_message(completed.clone());
        app.world_mut().write_message(failed.clone());
        app.update();

        let (shown, top, labels, ignores_pointer) =
            active_banner(app.world_mut()).expect("first queued banner shows immediately");
        assert_eq!(shown, BannerTransition::Quest(started.clone()));
        assert_eq!(top, percent(BANNER_TOP_PERCENT));
        assert_eq!(
            labels,
            [banner_heading(QuestTransitionKind::Started), "Alpha Quest"]
        );
        assert!(ignores_pointer, "banner must not block pointer input");
        assert_eq!(
            app.world().resource::<QuestBannerQueue>().pending().len(),
            2
        );

        // Spawning a LevelBanner shifts the active QuestBanner downward.
        let level_banner = app.world_mut().spawn(LevelBanner::test_placeholder()).id();
        app.update();
        let (_, shifted_top, _, _) =
            active_banner(app.world_mut()).expect("banner remains active while LevelBanner shows");
        assert_eq!(shifted_top, percent(BANNER_BELOW_LEVEL_TOP_PERCENT));

        app.world_mut().entity_mut(level_banner).despawn();
        app.update();
        let (_, restored_top, _, _) =
            active_banner(app.world_mut()).expect("banner returns to default height");
        assert_eq!(restored_top, percent(BANNER_TOP_PERCENT));

        // Advancing past QUEUED_BANNER_SECONDS expires the first banner and shows the next.
        for _ in 0..ticks_for(QUEUED_BANNER_SECONDS) {
            app.update();
        }
        let (next_shown, _, next_labels, _) =
            active_banner(app.world_mut()).expect("second queued banner follows FIFO");
        assert_eq!(next_shown, BannerTransition::Quest(completed));
        assert_eq!(
            next_labels,
            [banner_heading(QuestTransitionKind::Completed), "Beta Quest"]
        );
        assert_eq!(
            app.world().resource::<QuestBannerQueue>().pending().len(),
            1
        );

        // SessionReset clears both the active overlay and the remaining queue.
        app.world_mut().trigger(SessionReset);
        app.update();
        assert!(active_banner(app.world_mut()).is_none());
        assert!(app.world().resource::<QuestBannerQueue>().is_empty());

        // Single remaining banner runs once and expires cleanly.
        app.world_mut().write_message(failed.clone());
        app.update();
        let (last_shown, _, last_labels, _) =
            active_banner(app.world_mut()).expect("failed transition displays");
        assert_eq!(last_shown, BannerTransition::Quest(failed));
        assert_eq!(
            last_labels,
            [banner_heading(QuestTransitionKind::Failed), "Gamma Quest"]
        );
        for _ in 0..ticks_for(BANNER_SECONDS) {
            app.update();
        }
        assert!(active_banner(app.world_mut()).is_none());

        // Recipe learned banner uses the same queue and clears cleanly.
        let learned = RecipeLearned {
            recipe_id: plutonian_game::content::ContentId::new("battery"),
            title: "Battery".into(),
        };
        app.world_mut().write_message(learned.clone());
        app.update();
        let (recipe_shown, _, recipe_labels, _) =
            active_banner(app.world_mut()).expect("recipe learned banner displays");
        assert_eq!(recipe_shown, BannerTransition::Recipe(learned));
        assert_eq!(recipe_labels, [recipe_banner_heading(), "Battery"]);
        for _ in 0..ticks_for(BANNER_SECONDS) {
            app.update();
        }
        assert!(active_banner(app.world_mut()).is_none());
    }
}
