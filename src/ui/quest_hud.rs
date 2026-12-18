use super::{HUD_TEXT_BACKING, menu_ui::PlayerMenu, text_style};
use crate::{
    GameState,
    combat::{CombatSystems, Dead},
    dialogue::Dialogue,
    interaction::InteractionSystems,
    player::Player,
    quest::{MAX_TRACKED_QUESTS, QuestJournal, QuestOutcome},
    save::BedSaveSet,
};
#[cfg(feature = "smoke")]
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

/// Right inset matching the experience notice above the tracked quest HUD,
/// so both right-aligned readouts share one edge.
const QUEST_HUD_RIGHT_PX: f32 = 30.0;
/// Top offset below the experience notice (which starts at 24 px with one
/// 18 px line plus padding) and the single-line FPS counter, so the tracked
/// pairs never cover either readout.
const QUEST_HUD_TOP_PX: f32 = 60.0;
/// Fixed panel width: long titles wrap inside it instead of running under
/// the compass at the top center or off the right edge.
const QUEST_HUD_WIDTH_PX: f32 = 340.0;
const QUEST_TITLE_SIZE_PX: f32 = 17.0;
const OBJECTIVE_TITLE_SIZE_PX: f32 = 14.0;
const PAIR_GAP_PX: f32 = 10.0;
const TITLE_OBJECTIVE_GAP_PX: f32 = 2.0;

pub(crate) struct QuestHudPlugin;

impl Plugin for QuestHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(
            Update,
            refresh
                .after(InteractionSystems)
                .after(CombatSystems::Resolve)
                .after(BedSaveSet),
        );
    }
}

/// Quest title and current objective title pairs for the tracked quests,
/// newest tracked first. Terminal or unknown tracked entries are skipped:
/// the journal removes terminal quests from the tracked list as actions
/// settle, so an active entry is the norm, but a stale entry must never
/// panic the HUD. Directions and counters are deliberately excluded.
pub(crate) fn tracked_pairs(journal: &QuestJournal) -> Vec<(&str, &str)> {
    tracked_pair_iter(journal).collect()
}

/// Lazy form of [`tracked_pairs`]: `refresh` consumes it into a stack
/// array, so idle frames recompute the display without allocating.
fn tracked_pair_iter(journal: &QuestJournal) -> impl Iterator<Item = (&str, &str)> {
    journal
        .tracked_quests()
        .iter()
        .rev()
        .take(MAX_TRACKED_QUESTS)
        .filter_map(|id| journal.entries().find(|(quest, _)| &quest.id == id))
        .filter_map(|(quest, progress)| match progress.outcome {
            QuestOutcome::Active(index) => {
                Some((quest.title.as_str(), quest.objectives[index].title.as_str()))
            }
            QuestOutcome::Completed | QuestOutcome::Failed(_) => None,
        })
}

#[derive(Component)]
pub(crate) struct TrackedQuestHud;

#[derive(Component, Clone, Copy)]
struct TrackedQuestPair(usize);

/// Text slot on the tracked quest HUD: a quest title or the objective
/// title beneath it, indexed by display pair (newest pair first).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum TrackedQuestHudText {
    Quest(usize),
    Objective(usize),
}

/// Displayed quest/objective title pairs, newest first, or empty when the
/// HUD container is hidden (gameplay gates closed or nothing tracked).
#[cfg(test)]
pub(crate) fn displayed_pairs(world: &mut World) -> Vec<(String, String)> {
    let container_display = world
        .query_filtered::<&Node, With<TrackedQuestHud>>()
        .single(world)
        .expect("tracked quest HUD container")
        .display;
    if container_display == Display::None {
        return Vec::new();
    }
    let mut slots: Vec<(usize, Entity)> = {
        let mut query = world.query::<(Entity, &TrackedQuestPair, &Node)>();
        query
            .iter(world)
            .filter(|(_, _, node)| node.display != Display::None)
            .map(|(entity, pair, _)| (pair.0, entity))
            .collect()
    };
    slots.sort_by_key(|(index, _)| *index);
    slots
        .iter()
        .map(|(_, entity)| {
            let children = world
                .get::<Children>(*entity)
                .expect("every tracked quest pair carries its two titles");
            let titles: Vec<String> = children
                .iter()
                .map(|child| {
                    world
                        .get::<Text>(child)
                        .expect("pair children are title texts")
                        .0
                        .clone()
                })
                .collect();
            match titles.as_slice() {
                [quest, objective] => (quest.clone(), objective.clone()),
                _ => panic!("every tracked quest pair carries its two titles"),
            }
        })
        .collect()
}

/// Read-only view of the tracked quest HUD's rendered container, visible
/// slot nodes, and title texts for desktop smoke assertions.
#[cfg(feature = "smoke")]
#[derive(SystemParam)]
pub(crate) struct TrackedQuestHudRead<'w, 's> {
    container: Query<'w, 's, &'static Node, With<TrackedQuestHud>>,
    slots: Query<'w, 's, (&'static TrackedQuestPair, &'static Node)>,
    texts: Query<'w, 's, (&'static TrackedQuestHudText, &'static Text)>,
}

#[cfg(feature = "smoke")]
impl TrackedQuestHudRead<'_, '_> {
    /// Displayed quest/objective title pairs, newest first, or empty when
    /// the HUD container is hidden.
    pub(crate) fn displayed_pairs(&self) -> Vec<(String, String)> {
        let Ok(container) = self.container.single() else {
            return Vec::new();
        };
        if container.display == Display::None {
            return Vec::new();
        }
        let mut visible: Vec<usize> = self
            .slots
            .iter()
            .filter(|(_, node)| node.display != Display::None)
            .map(|(pair, _)| pair.0)
            .collect();
        visible.sort_unstable();
        visible
            .into_iter()
            .map(|slot| {
                let quest = self
                    .texts
                    .iter()
                    .find_map(|(kind, text)| {
                        (*kind == TrackedQuestHudText::Quest(slot)).then(|| text.0.clone())
                    })
                    .expect("visible tracked quest pair has a quest title text");
                let objective = self
                    .texts
                    .iter()
                    .find_map(|(kind, text)| {
                        (*kind == TrackedQuestHudText::Objective(slot)).then(|| text.0.clone())
                    })
                    .expect("visible tracked quest pair has an objective title text");
                (quest, objective)
            })
            .collect()
    }
}

fn setup(mut commands: Commands) {
    let container = commands
        .spawn((
            TrackedQuestHud,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                top: px(QUEST_HUD_TOP_PX),
                right: px(QUEST_HUD_RIGHT_PX),
                width: px(QUEST_HUD_WIDTH_PX),
                flex_direction: FlexDirection::Column,
                row_gap: px(PAIR_GAP_PX),
                padding: UiRect::axes(px(10), px(6)),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
            BackgroundColor(HUD_TEXT_BACKING),
            Pickable::IGNORE,
        ))
        .id();
    commands.entity(container).with_children(|panel| {
        for slot in 0..MAX_TRACKED_QUESTS {
            panel
                .spawn((
                    TrackedQuestPair(slot),
                    Node {
                        display: Display::None,
                        width: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(TITLE_OBJECTIVE_GAP_PX),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|pair| {
                    pair.spawn((
                        TrackedQuestHudText::Quest(slot),
                        Text::default(),
                        text_style(QUEST_TITLE_SIZE_PX),
                        TextLayout::new(Justify::Right, LineBreak::WordBoundary),
                        Node {
                            width: percent(100),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ));
                    pair.spawn((
                        TrackedQuestHudText::Objective(slot),
                        Text::default(),
                        text_style(OBJECTIVE_TITLE_SIZE_PX),
                        TextLayout::new(Justify::Right, LineBreak::WordBoundary),
                        Node {
                            width: percent(100),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ));
                });
        }
    });
}

fn refresh(
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    journal: Option<Res<QuestJournal>>,
    living_player: Query<(), (With<Player>, Without<Dead>)>,
    mut slots: Query<
        (
            Option<&TrackedQuestHud>,
            Option<&TrackedQuestPair>,
            &mut Node,
        ),
        Or<(With<TrackedQuestHud>, With<TrackedQuestPair>)>,
    >,
    mut texts: Query<(&TrackedQuestHudText, &mut Text)>,
) {
    // Gameplay visibility mirrors the power HUD: playing, no player menu,
    // no dialogue, and a living player.
    let playing = *state.get() == GameState::Playing
        && !menu.is_open()
        && !dialogue.is_open()
        && living_player.iter().next().is_some();
    // Pairs are recomputed from the journal every frame instead of gating
    // on its revision: a journal replacement (checkpoint restore) starts
    // at the initial revision, so a revision match must not leave stale
    // pairs from the previous journal on screen. Writes happen only when
    // a value actually changes, so idle frames leave entities and change
    // ticks untouched. The recompute fills a stack array capped at the
    // tracked limit, so it allocates nothing on any frame.
    let mut pairs: [Option<(&str, &str)>; MAX_TRACKED_QUESTS] = [None; MAX_TRACKED_QUESTS];
    let mut pair_count = 0;
    if playing && let Some(journal) = journal.as_deref() {
        for (cell, pair) in pairs.iter_mut().zip(tracked_pair_iter(journal)) {
            *cell = Some(pair);
            pair_count += 1;
        }
    }
    for (hud, pair, mut node) in &mut slots {
        let display = match (hud.is_some(), pair) {
            (true, _) => {
                if pair_count == 0 {
                    Display::None
                } else {
                    Display::Flex
                }
            }
            (false, Some(pair)) => {
                if pair.0 < pair_count {
                    Display::Flex
                } else {
                    Display::None
                }
            }
            (false, None) => continue,
        };
        if node.display != display {
            node.display = display;
        }
    }
    for (kind, mut text) in &mut texts {
        let value = match kind {
            TrackedQuestHudText::Quest(slot) => {
                pairs.get(*slot).copied().flatten().map(|pair| pair.0)
            }
            TrackedQuestHudText::Objective(slot) => {
                pairs.get(*slot).copied().flatten().map(|pair| pair.1)
            }
        };
        if let Some(value) = value
            && text.as_str() != value
        {
            **text = value.to_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Dead,
        dialogue::Dialogue,
        player::Player,
        quest::{QuestAction, QuestCatalog},
        test_app::{base_app, finish_app},
        ui::menu_ui::{MenuTab, PlayerMenu},
        world::WorldLayout,
    };
    use std::time::Duration;

    /// Four-quest synthetic catalog: Alpha and Beta start at SessionStart,
    /// Gamma and Delta start on later actions, Beta completes on
    /// ReturnedCore, and Alpha fails on AttackedNemi.
    const SYNTHETIC_CATALOG: &str = r#"[
        (
            id: "alpha",
            title: "Alpha Quest",
            summary: "Alpha summary.",
            completion: "Alpha complete.",
            completion_xp: 10,
            starts_when: [SessionStart],
            first_objective: "a_first",
            interrupts: [(on: AttackedNemi, reason: "Alpha interrupted.")],
            objectives: [
                (id: "a_first", title: "Alpha first step", directions: "Alpha first directions.",
                 transitions: [(when: Action(TalkedToNemi), to: Objective("a_second"))]),
                (id: "a_second", title: "Alpha second step", directions: "Alpha second directions.",
                 transitions: [(when: Action(RecoveredCore), to: Complete)]),
            ],
        ),
        (
            id: "beta",
            title: "Beta Quest",
            summary: "Beta summary.",
            completion: "Beta complete.",
            completion_xp: 10,
            starts_when: [SessionStart],
            first_objective: "b_only",
            objectives: [
                (id: "b_only", title: "Beta only step", directions: "Beta directions.",
                 transitions: [(when: Action(ReturnedCore), to: Complete)]),
            ],
        ),
        (
            id: "gamma",
            title: "Gamma Quest",
            summary: "Gamma summary.",
            completion: "Gamma complete.",
            completion_xp: 10,
            starts_when: [Action(DiscoveredWormNest)],
            first_objective: "g_only",
            objectives: [
                (id: "g_only", title: "Gamma only step", directions: "Gamma directions.",
                 transitions: [(when: Action(EnteredRelay), to: Complete)]),
            ],
        ),
        (
            id: "delta",
            title: "Delta Quest",
            summary: "Delta summary.",
            completion: "Delta complete.",
            completion_xp: 10,
            starts_when: [Action(DiscoveredOverlook)],
            first_objective: "d_only",
            objectives: [
                (id: "d_only", title: "Delta only step", directions: "Delta directions.",
                 transitions: [(when: Action(EnteredWormNest), to: Complete)]),
            ],
        ),
    ]"#;

    const BETA_PAIR: (&str, &str) = ("Beta Quest", "Beta only step");
    const ALPHA_FIRST_PAIR: (&str, &str) = ("Alpha Quest", "Alpha first step");
    const ALPHA_SECOND_PAIR: (&str, &str) = ("Alpha Quest", "Alpha second step");
    const GAMMA_PAIR: (&str, &str) = ("Gamma Quest", "Gamma only step");
    const DELTA_PAIR: (&str, &str) = ("Delta Quest", "Delta only step");

    fn synthetic_catalog() -> QuestCatalog {
        ron::from_str(SYNTHETIC_CATALOG).expect("synthetic quest catalog parses")
    }

    fn synthetic_journal(auto_track: bool) -> QuestJournal {
        QuestJournal::new_with_auto_track(synthetic_catalog(), WorldLayout::Campaign, auto_track)
    }

    fn hud_app(journal: QuestJournal) -> (App, Entity) {
        let mut app = base_app(Duration::from_millis(20));
        app.init_resource::<PlayerMenu>()
            .init_resource::<Dialogue>()
            .insert_resource(journal)
            .add_plugins(QuestHudPlugin);
        finish_app(&mut app, 0);
        let player = app.world_mut().spawn(Player::default()).id();
        app.update();
        (app, player)
    }

    /// Record through the bypass so only the journal state itself can
    /// refresh the HUD; a change tick must not be what drives it.
    fn record(app: &mut App, action: QuestAction) {
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record(action);
        app.update();
    }

    fn assert_displayed(app: &mut App, pairs: &[(&str, &str)]) {
        assert_eq!(
            displayed_pairs(app.world_mut()),
            pairs
                .iter()
                .map(|(quest, objective)| (quest.to_string(), objective.to_string()))
                .collect::<Vec<(String, String)>>()
        );
    }

    fn container_display(app: &mut App) -> Display {
        app.world_mut()
            .query_filtered::<&Node, With<TrackedQuestHud>>()
            .single(app.world())
            .expect("tracked quest HUD container")
            .display
    }

    fn pair_entities(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut pairs: Vec<(usize, Entity)> = {
            let mut query = world.query::<(Entity, &TrackedQuestPair)>();
            query
                .iter(world)
                .map(|(entity, pair)| (pair.0, entity))
                .collect()
        };
        pairs.sort_by_key(|(index, _)| *index);
        pairs.into_iter().map(|(_, entity)| entity).collect()
    }

    #[test]
    fn tracked_pairs_are_newest_first_with_current_objective_titles() {
        let mut journal = synthetic_journal(true);
        assert_eq!(
            tracked_pairs(&journal),
            [BETA_PAIR, ALPHA_FIRST_PAIR],
            "session-start quests track in catalog order, so Beta displays first"
        );

        journal.record(QuestAction::TalkedToNemi);
        assert_eq!(
            tracked_pairs(&journal),
            [BETA_PAIR, ALPHA_SECOND_PAIR],
            "the pair follows the advanced objective without reordering"
        );
    }

    #[test]
    fn activation_adds_the_newest_pair_and_a_fourth_tracked_quest_evicts_the_oldest() {
        let (mut app, _) = hud_app(synthetic_journal(true));
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_FIRST_PAIR]);

        record(&mut app, QuestAction::DiscoveredWormNest);
        assert_displayed(&mut app, &[GAMMA_PAIR, BETA_PAIR, ALPHA_FIRST_PAIR]);

        record(&mut app, QuestAction::DiscoveredOverlook);
        assert_displayed(&mut app, &[DELTA_PAIR, GAMMA_PAIR, BETA_PAIR]);
    }

    #[test]
    fn advancing_an_objective_updates_only_its_objective_title() {
        let (mut app, _) = hud_app(synthetic_journal(true));
        record(&mut app, QuestAction::TalkedToNemi);
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_SECOND_PAIR]);
    }

    #[test]
    fn completing_a_tracked_quest_removes_its_pair() {
        let (mut app, _) = hud_app(synthetic_journal(true));
        record(&mut app, QuestAction::ReturnedCore);
        assert_displayed(&mut app, &[ALPHA_FIRST_PAIR]);
    }

    #[test]
    fn failing_a_tracked_quest_removes_its_pair() {
        let (mut app, _) = hud_app(synthetic_journal(true));
        record(&mut app, QuestAction::AttackedNemi);
        assert_displayed(&mut app, &[BETA_PAIR]);
    }

    #[test]
    fn empty_tracked_selection_shows_no_pairs_and_no_container() {
        let (mut app, _) = hud_app(synthetic_journal(false));
        assert_displayed(&mut app, &[]);
        assert_eq!(container_display(&mut app), Display::None);

        assert!(
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .bypass_change_detection()
                .track_quest("beta")
        );
        app.update();
        assert_displayed(&mut app, &[BETA_PAIR]);
        assert_eq!(container_display(&mut app), Display::Flex);

        assert!(
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .bypass_change_detection()
                .untrack_quest("beta")
        );
        app.update();
        assert_displayed(&mut app, &[]);
        assert_eq!(container_display(&mut app), Display::None);
    }

    #[test]
    fn journal_replacement_with_a_matching_revision_refreshes_the_displayed_pairs() {
        fn restored(journal: &QuestJournal) -> QuestJournal {
            let snapshot = journal.snapshot();
            QuestJournal::from_snapshot(synthetic_catalog(), WorldLayout::Campaign, &snapshot)
                .expect("synthetic snapshot restores")
        }

        let mut advanced = synthetic_journal(true);
        advanced.record(QuestAction::TalkedToNemi);
        let advanced = restored(&advanced);
        let fresh = restored(&synthetic_journal(true));
        assert_eq!(
            advanced.revision(),
            fresh.revision(),
            "test precondition: both restored journals share the initial revision"
        );

        let (mut app, _) = hud_app(advanced);
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_SECOND_PAIR]);

        app.insert_resource(fresh);
        app.update();
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_FIRST_PAIR]);
    }

    #[test]
    fn idle_frames_leave_the_displayed_pairs_and_entities_stable() {
        let (mut app, _) = hud_app(synthetic_journal(true));
        let before = pair_entities(&mut app);
        app.update();
        app.update();
        assert_eq!(pair_entities(&mut app), before);
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_FIRST_PAIR]);
    }

    #[test]
    fn visibility_follows_gameplay_menu_dialogue_pause_and_death() {
        let (mut app, player) = hud_app(synthetic_journal(true));
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_FIRST_PAIR]);

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        app.update();
        assert_displayed(&mut app, &[]);

        *app.world_mut().resource_mut::<PlayerMenu>() = PlayerMenu::default();
        app.update();
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_FIRST_PAIR]);

        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("A notice.");
        app.update();
        assert_displayed(&mut app, &[]);

        app.world_mut().resource_mut::<Dialogue>().clear();
        app.update();
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_FIRST_PAIR]);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        app.update();
        assert_displayed(&mut app, &[]);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert_displayed(&mut app, &[BETA_PAIR, ALPHA_FIRST_PAIR]);

        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert_displayed(&mut app, &[]);
    }

    fn font_px(font: &TextFont) -> f32 {
        match font.font_size {
            FontSize::Px(px) => px,
            other => panic!("tracked quest HUD titles use pixel sizes, got {other:?}"),
        }
    }

    #[test]
    fn hud_is_right_anchored_with_wrapping_titles_and_smaller_objective_titles() {
        let (mut app, _) = hud_app(synthetic_journal(true));
        let world = app.world_mut();

        let container = world
            .query_filtered::<&Node, With<TrackedQuestHud>>()
            .single(world)
            .expect("tracked quest HUD container");
        assert_eq!(container.position_type, PositionType::Absolute);
        assert_ne!(container.right, Val::Auto, "anchored to the right edge");
        assert_eq!(container.left, Val::Auto);
        assert_ne!(container.top, Val::Auto);
        assert_ne!(
            container.width,
            Val::Auto,
            "a constrained width is what makes long titles wrap"
        );

        let slots = world.query::<&TrackedQuestPair>().iter(world).count();
        assert_eq!(slots, MAX_TRACKED_QUESTS);

        let mut quest_px = None;
        let mut objective_px = None;
        let mut query = world.query::<(&TrackedQuestHudText, &TextFont, &TextLayout, &Node)>();
        for (kind, font, layout, node) in query.iter(world) {
            assert_eq!(
                node.width,
                percent(100),
                "full-width text nodes wrap long titles inside the panel"
            );
            assert_eq!(layout.justify, Justify::Right);
            match *kind {
                TrackedQuestHudText::Quest(0) => quest_px = Some(font_px(font)),
                TrackedQuestHudText::Objective(0) => objective_px = Some(font_px(font)),
                _ => {}
            }
        }
        let (quest_px, objective_px) = (
            quest_px.expect("newest pair quest title text"),
            objective_px.expect("newest pair objective title text"),
        );
        assert!(
            objective_px < quest_px,
            "the objective title sits directly beneath in slightly smaller text"
        );
    }
}
