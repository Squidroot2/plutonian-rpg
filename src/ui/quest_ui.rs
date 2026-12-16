use crate::{
    controls::{Control, Keybinds},
    experience::ExperienceUpdates,
    inventory::{Inventory, ItemKind},
    player::PlayerRead,
    quest::{
        CAVERN_HUSHCAP_GOAL, CONTAIN_THE_HUSHCAPS, MYCELIUM_GOAL, QuestDefinition, QuestJournal,
        QuestOutcome, QuestProgress, QuestStatus, TOVANS_MYCELIUM,
    },
    ui::menu_ui::{
        BUTTON, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, MenuTab, PlayerMenu, SELECTED, button,
        column, scroll_pane,
    },
    ui::text_style,
};
use bevy::prelude::*;
use strum::VariantArray;

pub(crate) struct QuestUiPlugin;

#[derive(Resource, Default)]
pub(crate) struct QuestSelection(Option<String>);

impl QuestSelection {
    #[cfg(feature = "smoke")]
    pub(crate) fn selected(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

/// Which quest-status group the quest log shows.
/// The log always opens on [`QuestSubtab::Active`].
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub(crate) enum QuestSubtab {
    #[default]
    Active,
    Completed,
    Failed,
}

impl QuestSubtab {
    fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
        }
    }

    fn status(self) -> QuestStatus {
        match self {
            Self::Active => QuestStatus::Active,
            Self::Completed => QuestStatus::Completed,
            Self::Failed => QuestStatus::Failed,
        }
    }

    /// Step between subtabs, wrapping around the ends.
    fn step(self, direction: isize) -> Self {
        let index = Self::VARIANTS
            .iter()
            .position(|&subtab| subtab == self)
            .expect("every subtab is listed");
        let index = isize::try_from(index).expect("subtab count fits in an isize");
        let len = isize::try_from(Self::VARIANTS.len()).expect("subtab count fits in an isize");
        let index = (index + direction).rem_euclid(len);
        Self::VARIANTS[usize::try_from(index).expect("remainder is non-negative")]
    }
}

#[derive(Component)]
pub(crate) struct QuestSubtabButton(pub(crate) QuestSubtab);
/// Tracking checkbox on an active quest row.
/// `tracked` mirrors the journal when the list is rebuilt;
/// clicking toggles the journal, whose revision bump rebuilds the rows.
#[derive(Component)]
pub(crate) struct QuestTrackToggle {
    pub(crate) id: String,
    #[cfg_attr(
        all(not(test), not(feature = "smoke")),
        expect(
            dead_code,
            reason = "Read by the smoke scenarios when asserting on quest tracking."
        )
    )]
    pub(crate) tracked: bool,
}
#[derive(Component)]
struct QuestList;
#[derive(Component)]
struct QuestDetails;
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum QuestCounter {
    CavernDefeats,
    TovanMycelium,
}
#[derive(Component)]
pub(crate) struct QuestRow {
    pub(crate) id: String,
    #[cfg_attr(
        all(not(test), not(feature = "smoke")),
        expect(
            dead_code,
            reason = "Read by the smoke scenarios when asserting on the quest log."
        )
    )]
    pub(crate) status: QuestStatus,
}
impl Plugin for QuestUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<QuestSelection>()
            .init_resource::<QuestSubtab>()
            .add_systems(
                Update,
                (reset_on_open, cycle_subtab, sync, refresh_quest_counts)
                    .chain()
                    .after(ExperienceUpdates)
                    .run_if(|menu: Res<PlayerMenu>| menu.is_on(MenuTab::Quest)),
            );
    }
}

pub(crate) fn spawn(page: &mut ChildSpawnerCommands) {
    page.spawn(Node {
        width: percent(100),
        ..column()
    })
    .with_children(|page| {
        page.spawn(Node {
            column_gap: px(8),
            row_gap: px(8),
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|bar| {
            for &subtab in QuestSubtab::VARIANTS {
                bar.spawn((QuestSubtabButton(subtab), button()))
                    .observe(select_subtab)
                    .with_child((
                        Text::new(subtab.label()),
                        text_style(17.0),
                        Pickable::IGNORE,
                    ));
            }
        });
        page.spawn(Node {
            column_gap: px(12),
            flex_grow: 1.0,
            min_height: px(0),
            ..default()
        })
        .with_children(|panes| {
            panes.spawn((QuestList, scroll_pane(MenuTab::Quest, percent(32))));
            panes.spawn((QuestDetails, scroll_pane(MenuTab::Quest, percent(68))));
        });
    });
}

/// The quest log always opens on the Active subtab.
fn reset_on_open(menu: Res<PlayerMenu>, mut subtab: ResMut<QuestSubtab>) {
    if menu.is_changed() && menu.is_on(MenuTab::Quest) {
        subtab.set_if_neq(QuestSubtab::Active);
    }
}

/// Step between subtabs with MenuLeft/MenuRight, wrapping around the ends.
fn cycle_subtab(
    menu: Res<PlayerMenu>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    mut subtab: ResMut<QuestSubtab>,
) {
    if !menu.accepts(MenuTab::Quest) {
        return;
    }
    let direction = if bindings.just_pressed(Control::MenuLeft, &keys) {
        -1
    } else if bindings.just_pressed(Control::MenuRight, &keys) {
        1
    } else {
        return;
    };
    subtab.set_if_neq(subtab.step(direction));
}

/// Quests of the current subtab in catalog order.
fn visible_entries(
    journal: &QuestJournal,
    subtab: QuestSubtab,
) -> Vec<(&QuestDefinition, &QuestProgress)> {
    let mut entries: Vec<_> = journal.entries().collect();
    entries.sort_by_key(|(_, progress)| progress.status());
    entries
        .into_iter()
        .filter(|(_, progress)| progress.status() == subtab.status())
        .collect()
}

fn rebuild_list(
    commands: &mut Commands,
    entity: Entity,
    children: Option<&Children>,
    visible: &[(&QuestDefinition, &QuestProgress)],
    selection: &QuestSelection,
    journal: &QuestJournal,
) {
    clear(commands, children);
    commands.entity(entity).with_children(|list| {
        if visible.is_empty() {
            list.spawn((Text::new("None"), text_style(15.0), Pickable::IGNORE));
        }
        for (quest, progress) in visible {
            let background = row_background(selection.0.as_ref() == Some(&quest.id));
            let mut row = list.spawn((
                button(),
                QuestRow {
                    id: quest.id.clone(),
                    status: progress.status(),
                },
            ));
            row.insert(background).observe(select).with_children(|row| {
                if progress.status() == QuestStatus::Active {
                    spawn_track_toggle(row, &quest.id, journal.is_tracked(&quest.id));
                }
                row.spawn((Text::new(&quest.title), text_style(17.0), Pickable::IGNORE));
            });
        }
    });
}

/// A checkbox showing one active quest's tracked state.
/// Only active rows spawn one; completed and failed rows stay free of
/// tracking controls.
fn spawn_track_toggle(parent: &mut ChildSpawnerCommands, id: &str, tracked: bool) {
    let mut toggle = parent.spawn((
        QuestTrackToggle {
            id: id.to_owned(),
            tracked,
        },
        Node {
            width: px(20.0),
            height: px(20.0),
            margin: UiRect::right(px(8.0)),
            border: UiRect::all(px(1.0)),
            align_items: AlignItems::Center,
            align_self: AlignSelf::Center,
            justify_content: JustifyContent::Center,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(if tracked { SELECTED } else { Color::NONE }),
        BorderColor::all(if tracked {
            MENU_SELECTED_BORDER
        } else {
            MENU_IDLE_BORDER
        }),
    ));
    toggle.observe(toggle_tracking);
    if tracked {
        toggle.with_child((Text::new("X"), text_style(15.0), Pickable::IGNORE));
    }
}

fn sync(
    mut commands: Commands,
    journal: Res<QuestJournal>,
    subtab: Res<QuestSubtab>,
    mut selection: ResMut<QuestSelection>,
    list: Query<(Entity, Option<&Children>), With<QuestList>>,
    mut details: Query<(Entity, Option<&Children>, &mut ScrollPosition), With<QuestDetails>>,
    mut rows: Query<(&QuestRow, &mut BackgroundColor), Without<QuestSubtabButton>>,
    mut buttons: Query<(&QuestSubtabButton, &mut BackgroundColor)>,
    mut previous: Local<Option<String>>,
    mut seen_journal: Local<Option<u64>>,
) {
    let journal_changed = *seen_journal != Some(journal.revision());
    if subtab.is_changed() {
        for (button, mut background) in &mut buttons {
            background.set_if_neq(row_background(button.0 == *subtab));
        }
    }
    if !(selection.is_changed() || journal_changed || subtab.is_changed()) {
        return;
    }
    let visible = visible_entries(&journal, *subtab);
    if !visible
        .iter()
        .any(|(quest, _)| Some(&quest.id) == selection.0.as_ref())
    {
        selection.0 = visible.first().map(|(quest, _)| quest.id.clone());
    }
    if (journal_changed || subtab.is_changed())
        && let Ok((entity, children)) = list.single()
    {
        rebuild_list(
            &mut commands,
            entity,
            children,
            &visible,
            &selection,
            &journal,
        );
    }
    let selection_changed = *previous != selection.0;
    if selection_changed {
        for (row, mut background) in &mut rows {
            background.set_if_neq(row_background(selection.0.as_ref() == Some(&row.id)));
        }
        previous.clone_from(&selection.0);
    }
    if !(selection_changed || journal_changed || subtab.is_changed()) {
        return;
    }
    if let Ok((entity, children, mut scroll)) = details.single_mut() {
        clear(&mut commands, children);
        if selection_changed {
            scroll.0 = Vec2::ZERO;
        }
        commands.entity(entity).with_children(|details| {
            if let Some((quest, progress)) = visible
                .iter()
                .find(|(quest, _)| Some(&quest.id) == selection.0.as_ref())
            {
                details.spawn((Text::new(&quest.title), text_style(23.0)));
                details.spawn((Text::new(&quest.summary), text_style(17.0)));
                if !matches!(progress.outcome, QuestOutcome::Failed(_)) {
                    details.spawn((
                        Text::new(format!("Completion reward | {} XP", quest.completion_xp)),
                        text_style(17.0),
                    ));
                }
                match &progress.outcome {
                    QuestOutcome::Active(index) => {
                        let objective = &quest.objectives[*index];
                        details.spawn((
                            Text::new(format!("Current objective\n{}", objective.title)),
                            text_style(19.0),
                        ));
                        if quest.id == CONTAIN_THE_HUSHCAPS {
                            details.spawn((
                                QuestCounter::CavernDefeats,
                                Text::default(),
                                text_style(17.0),
                            ));
                        } else if quest.id == TOVANS_MYCELIUM {
                            details.spawn((
                                QuestCounter::TovanMycelium,
                                Text::default(),
                                text_style(17.0),
                            ));
                        }
                        if let Some((_, goal)) = objective.craft_goal() {
                            details.spawn((
                                Text::new(format!("Crafted  {}/{goal}", progress.crafted)),
                                text_style(17.0),
                            ));
                        }
                        details.spawn((Text::new(&objective.directions), text_style(17.0)));
                    }
                    QuestOutcome::Completed => {
                        details.spawn((Text::new(&quest.completion), text_style(17.0)));
                    }
                    QuestOutcome::Failed(reason) => {
                        details.spawn((Text::new("Quest failed"), text_style(19.0)));
                        details.spawn((Text::new(reason), text_style(17.0)));
                    }
                }
                if !progress.completed.is_empty() {
                    details.spawn((Text::new("Completed steps"), text_style(19.0)));
                    for &index in &progress.completed {
                        let objective = &quest.objectives[index];
                        details.spawn((
                            Text::new(format!("• {}", objective.title)),
                            text_style(16.0),
                        ));
                    }
                }
            } else {
                details.spawn((
                    Text::new("No quests in your journal yet."),
                    text_style(17.0),
                ));
            }
        });
    }
    *seen_journal = Some(journal.revision());
}

fn refresh_quest_counts(
    mut counters: Query<(&QuestCounter, &mut Text)>,
    journal: Res<QuestJournal>,
    inventory: PlayerRead<Inventory>,
) {
    for (&counter, mut text) in &mut counters {
        let next = match counter {
            QuestCounter::CavernDefeats => {
                let defeated = journal.cavern_defeat_count();
                format!("Hushcaps defeated  {defeated}/{CAVERN_HUSHCAP_GOAL}")
            }
            QuestCounter::TovanMycelium => {
                let carried = inventory.count(ItemKind::Mycelium).min(MYCELIUM_GOAL);
                format!("Mycelium in backpack  {carried}/{MYCELIUM_GOAL}")
            }
        };
        text.set_if_neq(Text::new(next));
    }
}

fn clear(commands: &mut Commands, children: Option<&Children>) {
    for child in children.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
}

fn row_background(selected: bool) -> BackgroundColor {
    BackgroundColor(if selected { SELECTED } else { BUTTON })
}

fn select(
    click: On<PointerClick>,
    rows: Query<&QuestRow>,
    menu: Res<PlayerMenu>,
    mut selection: ResMut<QuestSelection>,
) {
    if menu.accepts(MenuTab::Quest)
        && click.button == PointerButton::Primary
        && let Ok(row) = rows.get(click.entity)
    {
        selection.0 = Some(row.id.clone());
    }
}

/// Toggle tracking for the clicked checkbox only.
/// Stopping propagation keeps the row from also selecting the quest:
/// checking a row must never change the displayed details, and
/// clicking the title selects without touching tracking.
fn toggle_tracking(
    mut click: On<PointerClick>,
    toggles: Query<&QuestTrackToggle>,
    menu: Res<PlayerMenu>,
    mut journal: ResMut<QuestJournal>,
) {
    if click.button != PointerButton::Primary || !menu.accepts(MenuTab::Quest) {
        return;
    }
    let Ok(toggle) = toggles.get(click.entity) else {
        return;
    };
    click.propagate(false);
    let id = toggle.id.clone();
    journal.toggle_tracked(&id);
}

fn select_subtab(
    click: On<PointerClick>,
    buttons: Query<&QuestSubtabButton>,
    menu: Res<PlayerMenu>,
    mut subtab: ResMut<QuestSubtab>,
) {
    if menu.accepts(MenuTab::Quest)
        && click.button == PointerButton::Primary
        && let Ok(button) = buttons.get(click.entity)
    {
        // The selection follows the subtab in `sync`.
        subtab.set_if_neq(button.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        controls::{Binding, KeybindSlot},
        interaction::pointer_click,
        player::{Player, PlayerWorldExt as _},
        quest::{
            LAST_LIGHT, OLD_RELAY, QuestAction, RELIGHT_BEACON, REST_BEFORE_THE_RELAY, WORM_NEST,
            test_journal,
        },
    };
    use std::collections::BTreeMap;

    /// Old Relay and Rest Before the Relay stay active, Relight the Beacon
    /// completes, and The Last Light fails.
    fn three_status_journal() -> QuestJournal {
        let mut journal = test_journal();
        journal.record(QuestAction::AttackedNemi);
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::InstalledCore);
        journal.take_completion_xp();
        journal
    }

    fn quest_log_app(journal: QuestJournal) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<Keybinds>();
        app.add_plugins(QuestUiPlugin);
        app.add_systems(Last, crate::ui::menu_ui::close);
        app.insert_resource(journal);
        app.world_mut().spawn(Player::default());
        app.world_mut()
            .set_player_data(Inventory::<ItemKind>::default());
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Quest);
        app.insert_resource(menu);
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(spawn);
        });
        app.update();
        app
    }

    fn rows(app: &mut App) -> Vec<(String, QuestStatus)> {
        let world = app.world_mut();
        let mut query = world.query::<&QuestRow>();
        query
            .iter(world)
            .map(|row| (row.id.clone(), row.status))
            .collect()
    }

    fn subtab(app: &App) -> QuestSubtab {
        *app.world().resource::<QuestSubtab>()
    }

    fn assert_highlighted_subtab(app: &mut App, expected: QuestSubtab) {
        let world = app.world_mut();
        let mut buttons = world.query::<(&QuestSubtabButton, &BackgroundColor)>();
        for (button, background) in buttons.iter(world) {
            assert_eq!(
                *background,
                row_background(button.0 == expected),
                "{:?}",
                button.0
            );
        }
    }

    fn selection(app: &App) -> Option<String> {
        app.world().resource::<QuestSelection>().0.clone()
    }

    fn detail_texts(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut query = world.query::<&Text>();
        query.iter(world).map(|text| text.0.clone()).collect()
    }

    /// Press a key through the real input path, then clear it.
    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn click_subtab(app: &mut App, target: QuestSubtab) {
        let entity = {
            let world = app.world_mut();
            let mut buttons = world.query::<(Entity, &QuestSubtabButton)>();
            buttons
                .iter(world)
                .find(|(_, button)| button.0 == target)
                .map(|(entity, _)| entity)
                .expect("every subtab has a button")
        };
        let (window, camera) = {
            let world = app.world_mut();
            (world.spawn_empty().id(), world.spawn_empty().id())
        };
        app.world_mut()
            .trigger(pointer_click(entity, window, camera));
        app.update();
    }

    fn toggles(app: &mut App) -> BTreeMap<String, bool> {
        let world = app.world_mut();
        let mut query = world.query::<&QuestTrackToggle>();
        query
            .iter(world)
            .map(|toggle| (toggle.id.clone(), toggle.tracked))
            .collect()
    }

    fn toggle_state(app: &mut App, id: &str) -> bool {
        toggles(app)
            .get(id)
            .copied()
            .expect("the quest must have a tracking checkbox")
    }

    fn tracked_ids(app: &App) -> Vec<String> {
        app.world()
            .resource::<QuestJournal>()
            .tracked_quests()
            .to_vec()
    }

    fn journal_is_tracked(app: &App, id: &str) -> bool {
        app.world().resource::<QuestJournal>().is_tracked(id)
    }

    fn details_texts(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let children = {
            let mut panes = world.query_filtered::<&Children, With<QuestDetails>>();
            panes
                .iter(world)
                .next()
                .map(|children| children.iter().collect::<Vec<_>>())
                .unwrap_or_default()
        };
        children
            .iter()
            .filter_map(|child| world.get::<Text>(*child))
            .map(|text| text.0.clone())
            .collect()
    }

    fn click_entity(app: &mut App, entity: Entity) {
        let (window, camera) = {
            let world = app.world_mut();
            (world.spawn_empty().id(), world.spawn_empty().id())
        };
        app.world_mut()
            .trigger(pointer_click(entity, window, camera));
        app.update();
    }

    fn click_toggle(app: &mut App, id: &str) {
        let entity = {
            let world = app.world_mut();
            let mut query = world.query::<(Entity, &QuestTrackToggle)>();
            query
                .iter(world)
                .find(|(_, toggle)| toggle.id == id)
                .map(|(entity, _)| entity)
                .expect("the quest must have a tracking checkbox")
        };
        click_entity(app, entity);
    }

    fn click_row(app: &mut App, id: &str) {
        let entity = {
            let world = app.world_mut();
            let mut query = world.query::<(Entity, &QuestRow)>();
            query
                .iter(world)
                .find(|(_, row)| row.id == id)
                .map(|(entity, _)| entity)
                .expect("the quest must have a row")
        };
        click_entity(app, entity);
    }

    /// Record through the bypass so only the revision bump can refresh the log.
    fn record(app: &mut App, action: QuestAction) {
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record(action);
        app.update();
    }

    #[test]
    fn clicking_subtabs_filters_rows_and_moves_the_selection() {
        let journal = three_status_journal();
        let relay_reward = journal
            .completion_reward(OLD_RELAY)
            .expect("Old Relay has a reward");
        let mut app = quest_log_app(journal);
        assert_eq!(subtab(&app), QuestSubtab::Active);
        assert_highlighted_subtab(&mut app, QuestSubtab::Active);
        assert_eq!(
            rows(&mut app),
            [
                (OLD_RELAY.into(), QuestStatus::Active),
                (REST_BEFORE_THE_RELAY.into(), QuestStatus::Active),
            ]
        );
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        assert!(detail_texts(&mut app).contains(&format!("Completion reward | {relay_reward} XP")));

        click_subtab(&mut app, QuestSubtab::Completed);
        assert_highlighted_subtab(&mut app, QuestSubtab::Completed);
        assert_eq!(
            rows(&mut app),
            [(RELIGHT_BEACON.into(), QuestStatus::Completed)]
        );
        assert_eq!(selection(&app), Some(RELIGHT_BEACON.into()));
        assert!(
            detail_texts(&mut app)
                .iter()
                .any(|text| text.contains("relit Nivalis's beacon"))
        );

        click_subtab(&mut app, QuestSubtab::Failed);
        assert_eq!(rows(&mut app), [(LAST_LIGHT.into(), QuestStatus::Failed)]);
        assert_eq!(selection(&app), Some(LAST_LIGHT.into()));

        click_subtab(&mut app, QuestSubtab::Active);
        assert_eq!(
            rows(&mut app),
            [
                (OLD_RELAY.into(), QuestStatus::Active),
                (REST_BEFORE_THE_RELAY.into(), QuestStatus::Active),
            ]
        );
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
    }

    #[test]
    fn cavern_briefing_shows_an_empty_defeat_counter_in_the_active_log() {
        let mut journal = test_journal();
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
            QuestAction::EnteredRelay,
            QuestAction::OpenedArchiveGate,
            QuestAction::ReadSurveyLog,
            QuestAction::RestedAtBed,
        ] {
            journal.record(action);
        }
        journal.offer_cavern_report();
        journal.record(QuestAction::ReportedArchiveHushcap);
        let mut app = quest_log_app(journal);
        app.update();
        assert_eq!(
            rows(&mut app),
            [(CONTAIN_THE_HUSHCAPS.into(), QuestStatus::Active)]
        );
        assert_eq!(selection(&app), Some(CONTAIN_THE_HUSHCAPS.into()));
        assert!(
            detail_texts(&mut app).contains(&format!("Hushcaps defeated  0/{CAVERN_HUSHCAP_GOAL}"))
        );
    }

    #[test]
    fn recording_through_the_bypass_rebuilds_the_rows_and_details() {
        fn row_ids(app: &mut App) -> Vec<Entity> {
            let world = app.world_mut();
            let mut query = world.query_filtered::<Entity, With<QuestRow>>();
            query.iter(world).collect()
        }

        let mut app = quest_log_app(test_journal());
        assert_eq!(rows(&mut app), [(LAST_LIGHT.into(), QuestStatus::Active)]);
        let before = row_ids(&mut app);

        app.update();
        assert_eq!(
            row_ids(&mut app),
            before,
            "idle frames must leave the quest rows stable"
        );

        // Record through the bypass so only the revision bump can
        // refresh the log; a change tick would not fire here.
        {
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            for action in [
                QuestAction::TalkedToNemi,
                QuestAction::RecoveredCore,
                QuestAction::ReturnedCore,
            ] {
                journal.bypass_change_detection().record(action);
            }
        }
        app.update();
        assert_eq!(
            rows(&mut app),
            [
                (OLD_RELAY.into(), QuestStatus::Active),
                (REST_BEFORE_THE_RELAY.into(), QuestStatus::Active),
            ]
        );
        assert_ne!(row_ids(&mut app), before, "the rows must be rebuilt");
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
    }

    #[test]
    fn an_empty_subtab_shows_none_and_clears_the_selection() {
        let mut app = quest_log_app(test_journal());
        click_subtab(&mut app, QuestSubtab::Completed);
        assert!(rows(&mut app).is_empty());
        assert_eq!(selection(&app), None);
        assert!(detail_texts(&mut app).iter().any(|text| text == "None"));
    }

    #[test]
    fn menu_keys_wrap_around_subtabs_and_reopening_resets_to_active() {
        let mut app = quest_log_app(three_status_journal());
        press(&mut app, KeyCode::KeyD);
        assert_eq!(subtab(&app), QuestSubtab::Completed);
        assert_highlighted_subtab(&mut app, QuestSubtab::Completed);
        assert_eq!(selection(&app), Some(RELIGHT_BEACON.into()));
        press(&mut app, KeyCode::ArrowRight);
        assert_eq!(subtab(&app), QuestSubtab::Failed);
        press(&mut app, KeyCode::ArrowRight);
        assert_eq!(subtab(&app), QuestSubtab::Active);
        press(&mut app, KeyCode::KeyA);
        assert_eq!(subtab(&app), QuestSubtab::Failed);

        // A rebound MenuRight still steps through the real input path.
        app.world_mut()
            .resource_mut::<Keybinds>()
            .assign(
                Control::MenuRight,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::KeyB),
            )
            .expect("KeyB is free to bind");
        press(&mut app, KeyCode::KeyB);
        assert_eq!(subtab(&app), QuestSubtab::Active);

        // Switching to another tab and back resets to Active.
        press(&mut app, KeyCode::ArrowRight);
        assert_eq!(subtab(&app), QuestSubtab::Completed);
        {
            let world = app.world_mut();
            world.resource_mut::<PlayerMenu>().show(MenuTab::Inventory);
        }
        app.update();
        {
            let world = app.world_mut();
            world.resource_mut::<PlayerMenu>().show(MenuTab::Quest);
        }
        app.update();
        assert_eq!(subtab(&app), QuestSubtab::Active);
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        assert_highlighted_subtab(&mut app, QuestSubtab::Active);

        // Closing and reopening the menu resets to Active too.
        press(&mut app, KeyCode::ArrowLeft);
        assert_eq!(subtab(&app), QuestSubtab::Failed);
        {
            let world = app.world_mut();
            world
                .resource_mut::<PlayerMenu>()
                .shortcuts(false, false, false, false, false, false, false, true);
        }
        app.update();
        assert!(!app.world().resource::<PlayerMenu>().is_open());
        {
            let world = app.world_mut();
            world.resource_mut::<PlayerMenu>().show(MenuTab::Quest);
        }
        app.update();
        assert_eq!(subtab(&app), QuestSubtab::Active);
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
    }

    #[test]
    fn active_rows_carry_checkboxes_that_mirror_tracking() {
        let mut app = quest_log_app(three_status_journal());
        assert_eq!(
            toggles(&mut app),
            BTreeMap::from([
                (OLD_RELAY.to_owned(), true),
                (REST_BEFORE_THE_RELAY.to_owned(), true),
            ]),
            "both active quests start auto-tracked"
        );

        click_subtab(&mut app, QuestSubtab::Completed);
        assert!(
            toggles(&mut app).is_empty(),
            "completed rows have no tracking controls"
        );

        click_subtab(&mut app, QuestSubtab::Failed);
        assert!(
            toggles(&mut app).is_empty(),
            "failed rows have no tracking controls"
        );

        click_subtab(&mut app, QuestSubtab::Active);
        assert_eq!(
            toggles(&mut app),
            BTreeMap::from([
                (OLD_RELAY.to_owned(), true),
                (REST_BEFORE_THE_RELAY.to_owned(), true),
            ])
        );
    }

    #[test]
    fn checkbox_clicks_toggle_only_tracking_across_frames() {
        let mut app = quest_log_app(three_status_journal());
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        let details_before = details_texts(&mut app);

        // Uncheck the nonselected row: only tracking changes.
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);
        assert!(!journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
        assert!(!toggle_state(&mut app, REST_BEFORE_THE_RELAY));
        assert!(journal_is_tracked(&app, OLD_RELAY));
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        assert_eq!(details_texts(&mut app), details_before);

        // An idle frame leaves the checkbox and details untouched.
        app.update();
        assert!(!toggle_state(&mut app, REST_BEFORE_THE_RELAY));
        assert_eq!(details_texts(&mut app), details_before);

        // Recheck it on a later frame; the displayed details still stay put.
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);
        assert!(journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
        assert!(toggle_state(&mut app, REST_BEFORE_THE_RELAY));
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        assert_eq!(details_texts(&mut app), details_before);

        // The selected row's own checkbox also toggles tracking only.
        click_toggle(&mut app, OLD_RELAY);
        assert!(!journal_is_tracked(&app, OLD_RELAY));
        assert!(!toggle_state(&mut app, OLD_RELAY));
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        assert_eq!(details_texts(&mut app), details_before);
    }

    #[test]
    fn clicking_a_title_selects_the_quest_without_changing_tracking() {
        let mut app = quest_log_app(three_status_journal());
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));

        click_row(&mut app, REST_BEFORE_THE_RELAY);
        assert_eq!(selection(&app), Some(REST_BEFORE_THE_RELAY.into()));
        assert!(
            !journal_is_tracked(&app, REST_BEFORE_THE_RELAY),
            "selecting a quest must not check its box"
        );
        assert!(
            journal_is_tracked(&app, OLD_RELAY),
            "selecting a quest must not uncheck another"
        );
        assert!(
            details_texts(&mut app)
                .iter()
                .any(|text| text == "Rest Before the Relay")
        );

        click_row(&mut app, OLD_RELAY);
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        assert!(!journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
        assert!(journal_is_tracked(&app, OLD_RELAY));

        // Checking the now-selected row leaves the selection where it is.
        click_row(&mut app, REST_BEFORE_THE_RELAY);
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);
        assert!(journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
        assert_eq!(selection(&app), Some(REST_BEFORE_THE_RELAY.into()));
    }

    /// Old Relay, Rest Before the Relay, Contain the Hushcaps, and
    /// The Worm Nest all stay active at once.
    fn four_active_journal() -> QuestJournal {
        let mut journal = test_journal();
        for action in [
            QuestAction::DiscoveredWormNest,
            QuestAction::AttackedNemi,
            QuestAction::RecoveredCore,
            QuestAction::InstalledCore,
            QuestAction::ReturnedThroughRelayHatch,
        ] {
            journal.record(action);
        }
        for id in [
            OLD_RELAY,
            REST_BEFORE_THE_RELAY,
            CONTAIN_THE_HUSHCAPS,
            WORM_NEST,
        ] {
            assert_eq!(
                journal.status(id),
                Some(QuestStatus::Active),
                "{id} must be active for the replacement test"
            );
            journal.untrack_quest(id);
        }
        journal
    }

    #[test]
    fn checking_a_fourth_quest_replaces_the_oldest_and_updates_both_rows() {
        let mut app = quest_log_app(four_active_journal());
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        assert_eq!(
            toggles(&mut app),
            BTreeMap::from([
                (OLD_RELAY.to_owned(), false),
                (REST_BEFORE_THE_RELAY.to_owned(), false),
                (CONTAIN_THE_HUSHCAPS.to_owned(), false),
                (WORM_NEST.to_owned(), false),
            ])
        );

        click_toggle(&mut app, WORM_NEST);
        click_toggle(&mut app, OLD_RELAY);
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);
        assert_eq!(
            tracked_ids(&app),
            [WORM_NEST, OLD_RELAY, REST_BEFORE_THE_RELAY]
        );

        click_toggle(&mut app, CONTAIN_THE_HUSHCAPS);
        assert_eq!(
            tracked_ids(&app),
            [OLD_RELAY, REST_BEFORE_THE_RELAY, CONTAIN_THE_HUSHCAPS],
            "the fourth check evicts the oldest tracked quest"
        );
        assert!(
            !toggle_state(&mut app, WORM_NEST),
            "the evicted row unchecks"
        );
        assert!(
            toggle_state(&mut app, CONTAIN_THE_HUSHCAPS),
            "the new row checks"
        );
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));

        // An automatic fourth activation fills the slot the same way,
        // evicting the oldest manual check.
        record(&mut app, QuestAction::AcceptedTovanMycelium);
        assert_eq!(
            tracked_ids(&app),
            [REST_BEFORE_THE_RELAY, CONTAIN_THE_HUSHCAPS, TOVANS_MYCELIUM]
        );
        assert!(
            !toggle_state(&mut app, OLD_RELAY),
            "the evicted row unchecks after automatic activation"
        );
        assert!(
            toggle_state(&mut app, TOVANS_MYCELIUM),
            "the newly active row checks after automatic activation"
        );
    }

    #[test]
    fn objective_advancement_and_completion_resync_the_checkboxes() {
        let mut app = quest_log_app(test_journal());
        assert!(toggle_state(&mut app, LAST_LIGHT));
        assert_eq!(selection(&app), Some(LAST_LIGHT.into()));

        record(&mut app, QuestAction::TalkedToNemi);
        assert_eq!(tracked_ids(&app), [LAST_LIGHT]);
        assert!(toggle_state(&mut app, LAST_LIGHT));
        assert!(
            details_texts(&mut app)
                .iter()
                .any(|text| text == "Current objective\nRecover the beacon core"),
            "the details follow the advanced objective"
        );

        record(&mut app, QuestAction::RecoveredCore);
        record(&mut app, QuestAction::ReturnedCore);
        assert!(!journal_is_tracked(&app, LAST_LIGHT));
        assert_eq!(tracked_ids(&app), [OLD_RELAY, REST_BEFORE_THE_RELAY]);
        assert_eq!(
            rows(&mut app),
            [
                (OLD_RELAY.into(), QuestStatus::Active),
                (REST_BEFORE_THE_RELAY.into(), QuestStatus::Active),
            ]
        );
        assert_eq!(
            toggles(&mut app),
            BTreeMap::from([
                (OLD_RELAY.to_owned(), true),
                (REST_BEFORE_THE_RELAY.to_owned(), true),
            ]),
            "quests started by the completion are auto-tracked"
        );
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));

        click_subtab(&mut app, QuestSubtab::Completed);
        assert_eq!(
            rows(&mut app),
            [(LAST_LIGHT.into(), QuestStatus::Completed)]
        );
        assert!(toggles(&mut app).is_empty());
    }

    #[test]
    fn checkboxes_stay_usable_with_auto_tracking_off() {
        let mut journal = test_journal();
        journal.set_auto_track_enabled(false);
        journal.record(QuestAction::DiscoveredWormNest);
        let mut app = quest_log_app(journal);
        assert_eq!(
            toggles(&mut app),
            BTreeMap::from([(LAST_LIGHT.to_owned(), true), (WORM_NEST.to_owned(), false)]),
            "turning the preference off keeps existing checks and leaves new quests unchecked"
        );

        click_toggle(&mut app, WORM_NEST);
        assert!(journal_is_tracked(&app, WORM_NEST));
        assert_eq!(selection(&app), Some(LAST_LIGHT.into()));

        // A quest that starts while auto-tracking is off stays unchecked
        // until the player checks it by hand.
        record(&mut app, QuestAction::AttackedNemi);
        assert!(!journal_is_tracked(&app, LAST_LIGHT));
        assert!(!toggle_state(&mut app, RELIGHT_BEACON));
        assert_eq!(tracked_ids(&app), [WORM_NEST]);
        assert_eq!(selection(&app), Some(RELIGHT_BEACON.into()));

        click_toggle(&mut app, RELIGHT_BEACON);
        assert_eq!(tracked_ids(&app), [WORM_NEST, RELIGHT_BEACON]);

        // Re-enabling affects future activations only.
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .set_auto_track_enabled(true);
        record(&mut app, QuestAction::RecoveredCore);
        record(&mut app, QuestAction::InstalledCore);
        assert_eq!(
            tracked_ids(&app),
            [WORM_NEST, OLD_RELAY, REST_BEFORE_THE_RELAY]
        );
        assert!(toggle_state(&mut app, OLD_RELAY));
        assert!(toggle_state(&mut app, REST_BEFORE_THE_RELAY));
    }

    #[test]
    fn subtab_changes_and_reopening_the_menu_preserve_checkbox_state() {
        let mut app = quest_log_app(three_status_journal());
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);

        click_subtab(&mut app, QuestSubtab::Completed);
        assert!(toggles(&mut app).is_empty());
        click_subtab(&mut app, QuestSubtab::Active);
        assert!(toggle_state(&mut app, OLD_RELAY));
        assert!(!toggle_state(&mut app, REST_BEFORE_THE_RELAY));

        click_subtab(&mut app, QuestSubtab::Failed);
        {
            let world = app.world_mut();
            world
                .resource_mut::<PlayerMenu>()
                .shortcuts(false, false, false, false, false, false, false, true);
        }
        app.update();
        assert!(!app.world().resource::<PlayerMenu>().is_open());
        {
            let world = app.world_mut();
            world.resource_mut::<PlayerMenu>().show(MenuTab::Quest);
        }
        app.update();
        assert_eq!(subtab(&app), QuestSubtab::Active);
        assert!(toggle_state(&mut app, OLD_RELAY));
        assert!(!toggle_state(&mut app, REST_BEFORE_THE_RELAY));
        assert_eq!(selection(&app), Some(OLD_RELAY.into()));
        assert!(journal_is_tracked(&app, OLD_RELAY));
        assert!(!journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
    }
}
