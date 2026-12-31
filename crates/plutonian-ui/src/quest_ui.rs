use crate::{
    menu_ui::{
        BUTTON, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, SELECTED, button, column, menu_direction,
        scroll_pane, scroll_row_into_view, sync_rows,
    },
    text_style,
};
use bevy::{prelude::*, ui::UiGlobalTransform};
use plutonian_game::{
    content::Items,
    controls::{Control, Keybinds},
    experience::ExperienceUpdates,
    inventory::{Inventory, ItemKind},
    player::PlayerRead,
    player_menu::{MenuTab, PlayerMenu},
    quest::{QuestId, QuestJournal, QuestOutcome, QuestStatus},
    save::SessionReset,
};
use strum::VariantArray;

pub struct QuestUiPlugin;

#[derive(Resource, Default)]
pub struct QuestSelection(Option<QuestId>);

impl QuestSelection {
    pub fn selected(&self) -> Option<QuestId> {
        self.0
    }
}

/// Which quest-status group the quest log shows.
/// The log always opens on [`QuestSubtab::Active`].
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub enum QuestSubtab {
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
pub struct QuestSubtabButton(pub QuestSubtab);
/// Tracking checkbox on an active quest row.
/// `tracked` mirrors the journal and is refreshed in place after journal
/// changes.
#[derive(Component)]
pub struct QuestTrackToggle {
    pub id: QuestId,
    pub tracked: bool,
}
#[derive(Component, Default)]
struct QuestList {
    rows: Vec<(QuestId, QuestRowHandle)>,
    subtab: Option<QuestSubtab>,
    journal_revision: Option<u64>,
    session_generation: Option<u64>,
}
struct QuestRowHandle {
    root: Entity,
    toggle: Option<Entity>,
}
#[derive(Resource, Default)]
struct QuestSessionGeneration(u64);
#[derive(Component)]
struct QuestEmptyMessage;
#[derive(Component)]
struct QuestToggleMark;
#[derive(Component)]
struct QuestDetails;
#[derive(Component, Clone, PartialEq, Eq)]
enum QuestCounter {
    /// The active objective's authored defeat requirement.
    Defeated { quest: QuestId, objective: String },
    /// The active objective's authored carry goal.
    Carried { item: ItemKind, goal: u32 },
}
#[derive(Component)]
pub struct QuestRow {
    pub id: QuestId,
    pub status: QuestStatus,
}
impl Plugin for QuestUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<QuestSelection>()
            .init_resource::<QuestSubtab>()
            .init_resource::<QuestSessionGeneration>()
            .add_observer(reset_on_session_reset)
            .add_systems(
                Update,
                (
                    reset_on_open,
                    cycle_subtab,
                    refresh_membership,
                    navigate,
                    sync,
                    refresh_quest_counts,
                )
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
            panes
                .spawn((
                    QuestList::default(),
                    scroll_pane(MenuTab::Quest, percent(32)),
                ))
                .with_child((
                    QuestEmptyMessage,
                    Node {
                        display: Display::None,
                        ..default()
                    },
                    Text::new("None"),
                    text_style(15.0),
                    Pickable::IGNORE,
                ));
            panes.spawn((QuestDetails, scroll_pane(MenuTab::Quest, percent(68))));
        });
    });
}

/// A replaced session starts with no quest selection or subtab carried over.
fn reset_on_session_reset(
    _reset: On<SessionReset>,
    mut selection: ResMut<QuestSelection>,
    mut subtab: ResMut<QuestSubtab>,
    mut session: ResMut<QuestSessionGeneration>,
) {
    *selection = QuestSelection::default();
    subtab.set_if_neq(QuestSubtab::default());
    session.0 = session.0.wrapping_add(1);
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

/// Reconcile the ordered quest IDs before input navigation reads the list.
fn refresh_membership(
    mut commands: Commands,
    menu: Res<PlayerMenu>,
    journal: Res<QuestJournal>,
    subtab: Res<QuestSubtab>,
    session: Res<QuestSessionGeneration>,
    mut selection: ResMut<QuestSelection>,
    mut lists: Query<(Entity, &mut QuestList, &Children)>,
    empty_messages: Query<(), With<QuestEmptyMessage>>,
    mut empty_nodes: Query<&mut Node, With<QuestEmptyMessage>>,
) {
    let Ok((entity, mut list, children)) = lists.single_mut() else {
        return;
    };
    let opened = menu.is_changed() && menu.is_on(MenuTab::Quest);
    let membership_changed = opened
        || list.subtab != Some(*subtab)
        || list.journal_revision != Some(journal.revision())
        || list.session_generation != Some(session.0)
        || journal.is_changed();
    if !membership_changed {
        return;
    }

    let desired: Vec<_> = journal
        .entries()
        .filter(|(_, progress)| progress.status() == subtab.status())
        .map(|(quest, _)| quest.id)
        .collect();
    let next_selection = selection
        .0
        .filter(|id| desired.contains(id))
        .or_else(|| desired.first().copied());
    if selection.0 != next_selection {
        selection.0 = next_selection;
    }

    let fixed_children: Vec<_> = children
        .iter()
        .filter(|child| empty_messages.get(*child).is_ok())
        .collect();
    if let Some(empty) = fixed_children.first()
        && let Ok(mut node) = empty_nodes.get_mut(*empty)
    {
        node.display = if desired.is_empty() {
            Display::Flex
        } else {
            Display::None
        };
    }
    sync_rows(
        &mut commands,
        entity,
        &mut list.rows,
        desired,
        fixed_children,
        |commands, id| spawn_quest_row(commands, id, selection.0, &journal),
        |handle| handle.root,
    );
    list.subtab = Some(*subtab);
    list.journal_revision = Some(journal.revision());
    list.session_generation = Some(session.0);
}

/// Navigate the retained quest IDs with MenuUp/MenuDown and toggle tracking
/// on the selected active quest with MenuAction.
fn navigate(
    menu: Res<PlayerMenu>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    subtab: Res<QuestSubtab>,
    mut selection: ResMut<QuestSelection>,
    mut journal: ResMut<QuestJournal>,
    rows: Query<(&QuestRow, &ComputedNode, &UiGlobalTransform), Without<QuestList>>,
    mut list: Query<(
        &QuestList,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ScrollPosition,
    )>,
) {
    if !menu.accepts(MenuTab::Quest) {
        return;
    }
    let direction = menu_direction(&bindings, &keys);
    let action = bindings.just_pressed(Control::MenuAction, &keys);
    if direction == 0 && !action {
        return;
    }
    let Ok((list, list_node, list_transform, mut position)) = list.single_mut() else {
        return;
    };
    if list.rows.is_empty() {
        return;
    }
    if direction != 0 {
        let current = selection
            .0
            .and_then(|id| list.rows.iter().position(|(quest, _)| *quest == id))
            .unwrap_or(0);
        let index = isize::try_from(current).expect("quest index fits in isize");
        let len = isize::try_from(list.rows.len()).expect("quest count fits in isize");
        let next = usize::try_from((index + direction).rem_euclid(len))
            .expect("wrapped quest index is non-negative");
        let next_id = list.rows[next].0;
        if selection.0 != Some(next_id) {
            selection.0 = Some(next_id);
        }
        if let Some((_, node, transform)) = rows.iter().find(|(row, _, _)| row.id == next_id) {
            scroll_row_into_view(list_node, list_transform, &mut position, node, transform);
        }
    }
    if action
        && *subtab == QuestSubtab::Active
        && let Some(id) = selection.0
    {
        journal.toggle_tracked(id);
    }
}

fn spawn_quest_row(
    commands: &mut Commands,
    id: &QuestId,
    selected: Option<QuestId>,
    journal: &QuestJournal,
) -> QuestRowHandle {
    let (quest, progress) = journal
        .entries()
        .find(|(quest, _)| quest.id == *id)
        .expect("desired quest ID belongs to the journal");
    let status = progress.status();
    let mut toggle = None;
    let mut row = commands.spawn((button(), QuestRow { id: *id, status }));
    row.insert(row_background(selected == Some(*id)));
    let root = row.id();
    row.observe(select).with_children(|children| {
        if status == QuestStatus::Active {
            toggle = Some(spawn_track_toggle(children, *id, journal.is_tracked(*id)));
        }
        children.spawn((Text::new(&quest.title), text_style(17.0), Pickable::IGNORE));
    });
    QuestRowHandle { root, toggle }
}

/// A checkbox showing one active quest's tracked state.
/// Only active rows get a checkbox; its mark stays on the entity and changes
/// with the journal state.
fn spawn_track_toggle(parent: &mut ChildSpawnerCommands, id: QuestId, tracked: bool) -> Entity {
    let mut toggle = parent.spawn((
        QuestTrackToggle { id, tracked },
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
    let entity = toggle.id();
    toggle.observe(toggle_tracking).with_child((
        QuestToggleMark,
        Text::new(if tracked { "X" } else { "" }),
        text_style(15.0),
        Pickable::IGNORE,
    ));
    entity
}

fn sync(
    mut commands: Commands,
    journal: Res<QuestJournal>,
    subtab: Res<QuestSubtab>,
    session: Res<QuestSessionGeneration>,
    selection: Res<QuestSelection>,
    list: Query<&QuestList>,
    mut details: Query<(Entity, Option<&Children>, &mut ScrollPosition), With<QuestDetails>>,
    mut rows: Query<
        (&QuestRow, &mut BackgroundColor),
        (Without<QuestSubtabButton>, Without<QuestTrackToggle>),
    >,
    mut buttons: Query<(&QuestSubtabButton, &mut BackgroundColor), Without<QuestTrackToggle>>,
    mut toggles: Query<(
        &mut QuestTrackToggle,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut marks: Query<&mut Text, With<QuestToggleMark>>,
    mut previous: Local<Option<QuestId>>,
    mut seen_journal: Local<Option<u64>>,
    mut seen_session: Local<Option<u64>>,
    mut seen_subtab: Local<Option<QuestSubtab>>,
) {
    let journal_changed = *seen_journal != Some(journal.revision()) || journal.is_changed();
    let session_changed = *seen_session != Some(session.0);
    let subtab_changed = *seen_subtab != Some(*subtab) || subtab.is_changed();
    if subtab_changed {
        for (button, mut background) in &mut buttons {
            background.set_if_neq(row_background(button.0 == *subtab));
        }
    }
    if journal_changed && let Ok(list) = list.single() {
        sync_tracking_toggles(&list, &journal, &mut toggles, &mut marks);
    }
    let selection_changed = *previous != selection.0;
    if selection_changed {
        for (row, mut background) in &mut rows {
            background.set_if_neq(row_background(selection.0.as_ref() == Some(&row.id)));
        }
        previous.clone_from(&selection.0);
    }
    if !(selection_changed || journal_changed || subtab_changed || session_changed) {
        *seen_journal = Some(journal.revision());
        *seen_session = Some(session.0);
        *seen_subtab = Some(*subtab);
        return;
    }
    if let Ok((entity, children, mut scroll)) = details.single_mut() {
        clear(&mut commands, children);
        if selection_changed {
            scroll.0 = Vec2::ZERO;
        }
        commands.entity(entity).with_children(|details| {
            if let Some((quest, progress)) = journal.entries().find(|(quest, progress)| {
                Some(quest.id) == selection.0 && progress.status() == subtab.status()
            }) {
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
                        if objective.defeat_goal().is_some()
                            && let Some(objective_id) = journal.current_objective(quest.id)
                        {
                            details.spawn((
                                QuestCounter::Defeated {
                                    quest: quest.id,
                                    objective: objective_id.to_owned(),
                                },
                                Text::default(),
                                text_style(17.0),
                            ));
                        }
                        if let Some((item, goal)) = objective.carry_goal() {
                            details.spawn((
                                QuestCounter::Carried { item, goal },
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
    *seen_session = Some(session.0);
    *seen_subtab = Some(*subtab);
}

fn sync_tracking_toggles(
    list: &QuestList,
    journal: &QuestJournal,
    toggles: &mut Query<(
        &mut QuestTrackToggle,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    marks: &mut Query<&mut Text, With<QuestToggleMark>>,
) {
    for (id, handle) in &list.rows {
        let Some(entity) = handle.toggle else {
            continue;
        };
        let tracked = journal.is_tracked(*id);
        let Ok((mut toggle, mut background, mut border, children)) = toggles.get_mut(entity) else {
            continue;
        };
        if toggle.tracked == tracked {
            continue;
        }
        toggle.tracked = tracked;
        background.set_if_neq(BackgroundColor(if tracked {
            SELECTED
        } else {
            Color::NONE
        }));
        border.set_if_neq(BorderColor::all(if tracked {
            MENU_SELECTED_BORDER
        } else {
            MENU_IDLE_BORDER
        }));
        for child in children {
            if let Ok(mut mark) = marks.get_mut(*child) {
                mark.set_if_neq(Text::new(if tracked { "X" } else { "" }));
            }
        }
    }
}

fn refresh_quest_counts(
    mut counters: Query<(&QuestCounter, &mut Text)>,
    journal: Res<QuestJournal>,
    inventory: PlayerRead<Inventory>,
    items: Res<Items>,
) {
    for (counter, mut text) in &mut counters {
        let next = match counter {
            QuestCounter::Defeated { quest, objective } => {
                let (defeated, goal) = journal.defeat_progress(*quest, objective).unwrap_or((0, 0));
                format!("Defeated  {defeated}/{goal}")
            }
            QuestCounter::Carried { item, goal } => {
                let carried = inventory.count(*item).min(*goal);
                let name = items[*item].name();
                format!("{name} in backpack  {carried}/{goal}")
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
    subtab: Res<QuestSubtab>,
    journal: Res<QuestJournal>,
    mut selection: ResMut<QuestSelection>,
) {
    if menu.accepts(MenuTab::Quest)
        && click.button == PointerButton::Primary
        && let Ok(row) = rows.get(click.entity)
        && row.status == subtab.status()
        && journal.status(row.id) == Some(row.status)
    {
        selection.0 = Some(row.id);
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
    subtab: Res<QuestSubtab>,
    mut journal: ResMut<QuestJournal>,
) {
    if click.button != PointerButton::Primary || !menu.accepts(MenuTab::Quest) {
        return;
    }
    let Ok(toggle) = toggles.get(click.entity) else {
        return;
    };
    if *subtab != QuestSubtab::Active || journal.status(toggle.id) != Some(QuestStatus::Active) {
        return;
    }
    click.propagate(false);
    let id = toggle.id;
    journal.toggle_tracked(id);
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
    use plutonian_game::{
        interaction::pointer_click,
        player::{Player, PlayerWorldExt as _},
        quest::{
            CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, FactId, LAST_LIGHT,
            OLD_RELAY, QuestAction, RELIGHT_BEACON, REST_BEFORE_THE_RELAY, WORM_NEST,
            restore_test_journal, test_facts, test_journal,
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

    #[test]
    fn session_reset_clears_quest_selection_and_subtab() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        plutonian_game::test_app::add_session_reset_resources(&mut app);
        app.add_plugins(QuestUiPlugin);
        {
            let world = app.world_mut();
            world.resource_mut::<QuestSelection>().0 = Some(QuestId::new("previous_session"));
            *world.resource_mut::<QuestSubtab>() = QuestSubtab::Completed;
            assert_eq!(
                world.resource::<QuestSelection>().0,
                Some(QuestId::new("previous_session"))
            );
            assert_eq!(*world.resource::<QuestSubtab>(), QuestSubtab::Completed);
        }
        // No app update intervenes: the reset completes when it returns.
        plutonian_game::save::reset_session(app.world_mut());
        let world = app.world();
        assert_eq!(
            world.resource::<QuestSelection>().0,
            None,
            "quest selection carried over"
        );
        assert_eq!(
            *world.resource::<QuestSubtab>(),
            QuestSubtab::Active,
            "quest subtab carried over"
        );
    }

    fn quest_log_app(journal: QuestJournal) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<Keybinds>();
        app.add_plugins(QuestUiPlugin);
        app.add_systems(Last, crate::menu_ui::close);
        app.insert_resource(plutonian_game::content::test_items().clone());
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

    fn rows(app: &mut App) -> Vec<(QuestId, QuestStatus)> {
        let world = app.world_mut();
        let mut query = world.query::<&QuestRow>();
        query.iter(world).map(|row| (row.id, row.status)).collect()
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

    fn selection(app: &App) -> Option<QuestId> {
        app.world().resource::<QuestSelection>().0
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
        app.world_mut().trigger(pointer_click(entity));
        app.update();
    }

    fn toggles(app: &mut App) -> BTreeMap<QuestId, bool> {
        let world = app.world_mut();
        let mut query = world.query::<&QuestTrackToggle>();
        query
            .iter(world)
            .map(|toggle| (toggle.id, toggle.tracked))
            .collect()
    }

    fn toggle_state(app: &mut App, id: QuestId) -> bool {
        toggles(app)
            .get(&id)
            .copied()
            .expect("the quest must have a tracking checkbox")
    }

    fn toggle_mark(app: &mut App, id: QuestId) -> String {
        let world = app.world_mut();
        let child = {
            let mut query = world.query::<(&QuestTrackToggle, &Children)>();
            query
                .iter(world)
                .find(|(toggle, _)| toggle.id == id)
                .and_then(|(_, children)| children.iter().next())
                .expect("the quest checkbox has a mark child")
        };
        world
            .get::<Text>(child)
            .expect("the checkbox mark has text")
            .0
            .clone()
    }

    fn tracked_ids(app: &App) -> Vec<QuestId> {
        app.world()
            .resource::<QuestJournal>()
            .tracked_quests()
            .to_vec()
    }

    fn journal_is_tracked(app: &App, id: QuestId) -> bool {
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
        app.world_mut().trigger(pointer_click(entity));
        app.update();
    }

    fn click_toggle(app: &mut App, id: QuestId) {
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

    fn click_row(app: &mut App, id: QuestId) {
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

    #[test]
    fn clicking_subtabs_filters_rows_and_moves_the_selection() {
        let journal = three_status_journal();
        let mut app = quest_log_app(journal);
        assert_eq!(subtab(&app), QuestSubtab::Active);
        assert_highlighted_subtab(&mut app, QuestSubtab::Active);
        assert_eq!(
            rows(&mut app),
            [
                (OLD_RELAY, QuestStatus::Active),
                (REST_BEFORE_THE_RELAY, QuestStatus::Active),
            ]
        );
        assert_eq!(selection(&app), Some(OLD_RELAY));

        click_subtab(&mut app, QuestSubtab::Completed);
        assert_highlighted_subtab(&mut app, QuestSubtab::Completed);
        assert_eq!(rows(&mut app), [(RELIGHT_BEACON, QuestStatus::Completed)]);
        assert_eq!(selection(&app), Some(RELIGHT_BEACON));

        click_subtab(&mut app, QuestSubtab::Failed);
        assert_eq!(rows(&mut app), [(LAST_LIGHT, QuestStatus::Failed)]);
        assert_eq!(selection(&app), Some(LAST_LIGHT));

        click_subtab(&mut app, QuestSubtab::Active);
        assert_eq!(
            rows(&mut app),
            [
                (OLD_RELAY, QuestStatus::Active),
                (REST_BEFORE_THE_RELAY, QuestStatus::Active),
            ]
        );
        assert_eq!(selection(&app), Some(OLD_RELAY));
    }

    #[test]
    fn cavern_briefing_shows_an_empty_defeat_counter_in_the_active_log() {
        let mut journal = test_journal();
        journal
            .record_declared_fact(
                &plutonian_game::quest::test_facts(),
                plutonian_game::quest::TALKED_TO_NEMI,
            )
            .expect("shipped fact");
        journal.record(QuestAction::RecoveredCore);
        journal
            .record_declared_fact(&test_facts(), FactId::new("returned_beacon_core"))
            .expect("shipped fact");
        for action in [
            QuestAction::EnteredRelay,
            QuestAction::OpenedArchiveGate,
            QuestAction::ReadSurveyLog,
            QuestAction::RestedAtBed,
        ] {
            journal.record(action);
        }
        journal.offer_cavern_report();
        journal
            .record_declared_fact(&test_facts(), FactId::new("reported_archive_hushcap"))
            .expect("shipped fact");
        let (_, goal) = journal
            .defeat_progress(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
            .expect("cavern defeat requirement");
        let mut app = quest_log_app(journal);
        app.update();
        assert_eq!(
            rows(&mut app),
            [(CONTAIN_THE_HUSHCAPS, QuestStatus::Active)]
        );
        assert_eq!(selection(&app), Some(CONTAIN_THE_HUSHCAPS));
        assert!(detail_texts(&mut app).contains(&format!("Defeated  0/{goal}")));
    }

    #[test]
    fn recording_through_the_bypass_refreshes_the_rows_and_details() {
        let mut app = quest_log_app(test_journal());
        assert_eq!(rows(&mut app), [(LAST_LIGHT, QuestStatus::Active)]);

        // Record through the bypass so only the revision bump can
        // refresh the log; a change tick would not fire here.
        {
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            journal
                .bypass_change_detection()
                .record_declared_fact(&test_facts(), plutonian_game::quest::TALKED_TO_NEMI)
                .expect("shipped fact");
            journal
                .bypass_change_detection()
                .record(QuestAction::RecoveredCore);
            journal
                .bypass_change_detection()
                .record_declared_fact(&test_facts(), FactId::new("returned_beacon_core"))
                .expect("shipped fact");
        }
        app.update();
        assert_eq!(
            rows(&mut app),
            [
                (OLD_RELAY, QuestStatus::Active),
                (REST_BEFORE_THE_RELAY, QuestStatus::Active),
            ]
        );
        assert_eq!(selection(&app), Some(OLD_RELAY));

        // Completing the selected relay quest removes it from Active and
        // keeps the remaining active quest selected after another bypassed
        // journal update.
        {
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            for action in [
                QuestAction::EnteredRelay,
                QuestAction::OpenedArchiveGate,
                QuestAction::ReadSurveyLog,
            ] {
                journal.bypass_change_detection().record(action);
            }
        }
        app.update();
        assert_eq!(
            rows(&mut app),
            [(REST_BEFORE_THE_RELAY, QuestStatus::Active)]
        );
        assert_eq!(selection(&app), Some(REST_BEFORE_THE_RELAY));
    }

    #[test]
    fn session_replacement_refreshes_equal_revision_journals() {
        let current = restore_test_journal(&test_journal().snapshot());
        let replacement = restore_test_journal(&three_status_journal().snapshot());
        assert_eq!(current.revision(), replacement.revision());

        let mut app = quest_log_app(current);
        assert_eq!(rows(&mut app), [(LAST_LIGHT, QuestStatus::Active)]);

        app.world_mut().trigger(SessionReset);
        app.insert_resource(replacement);
        app.update();

        assert_eq!(
            rows(&mut app),
            [
                (OLD_RELAY, QuestStatus::Active),
                (REST_BEFORE_THE_RELAY, QuestStatus::Active),
            ]
        );
        assert_eq!(selection(&app), Some(OLD_RELAY));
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
        assert_eq!(selection(&app), Some(RELIGHT_BEACON));
        press(&mut app, KeyCode::ArrowRight);
        assert_eq!(subtab(&app), QuestSubtab::Failed);
        press(&mut app, KeyCode::ArrowRight);
        assert_eq!(subtab(&app), QuestSubtab::Active);
        press(&mut app, KeyCode::KeyA);
        assert_eq!(subtab(&app), QuestSubtab::Failed);

        // Switching to another tab and back resets to Active.
        press(&mut app, KeyCode::ArrowRight);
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
        assert_eq!(selection(&app), Some(OLD_RELAY));
        assert_highlighted_subtab(&mut app, QuestSubtab::Active);
    }

    #[test]
    fn checkbox_clicks_toggle_only_tracking_across_frames() {
        let mut app = quest_log_app(three_status_journal());
        assert_eq!(
            toggles(&mut app),
            BTreeMap::from([(OLD_RELAY, true), (REST_BEFORE_THE_RELAY, true),]),
            "both active quests start auto-tracked"
        );
        assert_eq!(selection(&app), Some(OLD_RELAY));
        let details_before = details_texts(&mut app);

        // Uncheck the nonselected row: only tracking changes.
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);
        assert!(!journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
        assert!(!toggle_state(&mut app, REST_BEFORE_THE_RELAY));
        assert_eq!(toggle_mark(&mut app, REST_BEFORE_THE_RELAY), "");
        assert!(journal_is_tracked(&app, OLD_RELAY));
        assert_eq!(toggle_mark(&mut app, OLD_RELAY), "X");
        assert_eq!(selection(&app), Some(OLD_RELAY));
        assert_eq!(details_texts(&mut app), details_before);

        // An idle frame leaves the checkbox and details untouched.
        app.update();
        assert!(!toggle_state(&mut app, REST_BEFORE_THE_RELAY));
        assert_eq!(details_texts(&mut app), details_before);

        // Recheck it on a later frame; the displayed details still stay put.
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);
        assert!(journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
        assert!(toggle_state(&mut app, REST_BEFORE_THE_RELAY));
        assert_eq!(toggle_mark(&mut app, REST_BEFORE_THE_RELAY), "X");
        assert_eq!(selection(&app), Some(OLD_RELAY));
        assert_eq!(details_texts(&mut app), details_before);

        // The selected row's own checkbox also toggles tracking only.
        click_toggle(&mut app, OLD_RELAY);
        assert!(!journal_is_tracked(&app, OLD_RELAY));
        assert!(!toggle_state(&mut app, OLD_RELAY));
        assert_eq!(toggle_mark(&mut app, OLD_RELAY), "");
        assert_eq!(selection(&app), Some(OLD_RELAY));
        assert_eq!(details_texts(&mut app), details_before);

        // Completed and Failed rows carry no tracking controls, and
        // returning to Active preserves the checkbox state.
        click_subtab(&mut app, QuestSubtab::Completed);
        assert!(toggles(&mut app).is_empty());
        click_subtab(&mut app, QuestSubtab::Failed);
        assert!(toggles(&mut app).is_empty());
        click_subtab(&mut app, QuestSubtab::Active);
        assert_eq!(
            toggles(&mut app),
            BTreeMap::from([(OLD_RELAY, false), (REST_BEFORE_THE_RELAY, true),])
        );
    }

    #[test]
    fn clicking_a_title_selects_the_quest_without_changing_tracking() {
        let mut app = quest_log_app(three_status_journal());
        click_toggle(&mut app, REST_BEFORE_THE_RELAY);
        assert_eq!(selection(&app), Some(OLD_RELAY));

        click_row(&mut app, REST_BEFORE_THE_RELAY);
        assert_eq!(selection(&app), Some(REST_BEFORE_THE_RELAY));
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
    }

    /// Old Relay, Rest Before the Relay, Contain the Hushcaps, and
    /// The Worm Nest all stay active at once.
    fn four_active_journal() -> QuestJournal {
        let mut journal = test_journal();
        journal.sync_discovered_locations([plutonian_game::content::ContentId::new("worm_nest")]);
        for action in [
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
        assert_eq!(selection(&app), Some(OLD_RELAY));
        assert_eq!(
            toggles(&mut app),
            BTreeMap::from([
                (OLD_RELAY, false),
                (REST_BEFORE_THE_RELAY, false),
                (CONTAIN_THE_HUSHCAPS, false),
                (WORM_NEST, false),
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
        assert_eq!(toggle_mark(&mut app, WORM_NEST), "");
        assert!(
            toggle_state(&mut app, CONTAIN_THE_HUSHCAPS),
            "the new row checks"
        );
        assert_eq!(toggle_mark(&mut app, CONTAIN_THE_HUSHCAPS), "X");
        assert_eq!(selection(&app), Some(OLD_RELAY));
    }

    #[test]
    fn keyboard_navigation_wraps_quests_and_menu_action_toggles_tracking() {
        let mut app = quest_log_app(three_status_journal());
        assert_eq!(selection(&app), Some(OLD_RELAY));
        assert!(journal_is_tracked(&app, OLD_RELAY));
        assert!(journal_is_tracked(&app, REST_BEFORE_THE_RELAY));

        // Down moves to the second active quest and updates the details pane.
        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(selection(&app), Some(REST_BEFORE_THE_RELAY));
        assert!(
            details_texts(&mut app)
                .iter()
                .any(|text| text == "Rest Before the Relay")
        );

        // MenuAction toggles tracking on the selected active quest only.
        press(&mut app, KeyCode::KeyE);
        assert!(!journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
        assert!(!toggle_state(&mut app, REST_BEFORE_THE_RELAY));
        assert!(journal_is_tracked(&app, OLD_RELAY));
        assert_eq!(selection(&app), Some(REST_BEFORE_THE_RELAY));

        // Down wraps from the last quest back to the first; Up wraps the other way.
        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(selection(&app), Some(OLD_RELAY));
        press(&mut app, KeyCode::ArrowUp);
        assert_eq!(selection(&app), Some(REST_BEFORE_THE_RELAY));

        // Secondary MenuAction binding re-enables tracking on the selected quest.
        press(&mut app, KeyCode::Enter);
        assert!(journal_is_tracked(&app, REST_BEFORE_THE_RELAY));
        assert!(toggle_state(&mut app, REST_BEFORE_THE_RELAY));

        // Completed and Failed subtabs ignore MenuAction tracking toggles.
        click_subtab(&mut app, QuestSubtab::Completed);
        assert_eq!(selection(&app), Some(RELIGHT_BEACON));
        press(&mut app, KeyCode::KeyE);
        assert!(!journal_is_tracked(&app, RELIGHT_BEACON));
        assert!(toggles(&mut app).is_empty());

        click_subtab(&mut app, QuestSubtab::Failed);
        assert_eq!(selection(&app), Some(LAST_LIGHT));
        press(&mut app, KeyCode::KeyE);
        assert!(!journal_is_tracked(&app, LAST_LIGHT));
        assert!(toggles(&mut app).is_empty());
    }
}
