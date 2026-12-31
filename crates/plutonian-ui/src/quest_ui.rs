use crate::{
    menu_ui::{
        BUTTON, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, PendingReveal, SELECTED, button, column,
        menu_direction, reveal_row, scroll_pane, scroll_range_y, sync_rows,
    },
    text_style,
};
use bevy::{
    input::mouse::AccumulatedMouseScroll,
    prelude::*,
    ui::RelativeCursorPosition,
    ui::{UiGlobalTransform, UiSystems},
};
use plutonian_game::{
    content::Items,
    controls::{Control, Keybinds},
    experience::ExperienceUpdates,
    inventory::{Inventory, ItemKind},
    player::PlayerRead,
    player_menu::{MenuTab, PlayerMenu},
    quest::{QuestDefinition, QuestId, QuestJournal, QuestOutcome, QuestProgress, QuestStatus},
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
/// The detail pane, with what its body currently displays.
/// A new screen starts with nothing shown, so its first sync always builds.
#[derive(Component, Default)]
struct QuestDetails {
    shown: Option<ShownDetails>,
}
/// The inputs the detail body was last compared against.
struct ShownDetails {
    session_generation: u64,
    journal_revision: u64,
    /// `None` is the empty state.
    content: Option<DetailContent>,
}
/// The journal state the detail body is built from, apart from the live
/// [`QuestCounter`] fields.
#[derive(PartialEq, Eq)]
struct DetailContent {
    quest: QuestId,
    /// Carries the active objective or the failure reason.
    outcome: QuestOutcome,
    completed: Vec<usize>,
}
#[derive(Component, Clone, PartialEq, Eq)]
enum QuestCounter {
    /// The active objective's authored defeat requirement.
    Defeated { quest: QuestId, objective: String },
    /// The active objective's authored carry goal.
    Carried { item: ItemKind, goal: u32 },
    /// The active objective's authored craft goal.
    Crafted { quest: QuestId, goal: u32 },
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
                    sync_list_state,
                    sync_details,
                    refresh_quest_counts,
                )
                    .chain()
                    .after(ExperienceUpdates)
                    .run_if(|menu: Res<PlayerMenu>| menu.is_on(MenuTab::Quest)),
            )
            .add_systems(
                PostUpdate,
                (follow_selection, clamp_details_scroll).after(UiSystems::Layout),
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
                    PendingReveal::<QuestId>(None),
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
            panes.spawn((
                QuestDetails::default(),
                scroll_pane(MenuTab::Quest, percent(68)),
            ));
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
/// Entering the list, or replacing a departed selection,
/// asks [`follow_selection`] to show the selected row.
fn refresh_membership(
    mut commands: Commands,
    menu: Res<PlayerMenu>,
    journal: Res<QuestJournal>,
    subtab: Res<QuestSubtab>,
    session: Res<QuestSessionGeneration>,
    mut selection: ResMut<QuestSelection>,
    mut lists: Query<(
        Entity,
        &mut QuestList,
        &Children,
        &mut PendingReveal<QuestId>,
    )>,
    empty_messages: Query<(), With<QuestEmptyMessage>>,
    mut empty_nodes: Query<&mut Node, With<QuestEmptyMessage>>,
) {
    let Ok((entity, mut list, children, mut reveal)) = lists.single_mut() else {
        return;
    };
    let opened = menu.is_changed() && menu.is_on(MenuTab::Quest);
    let entered =
        opened || list.subtab != Some(*subtab) || list.session_generation != Some(session.0);
    let membership_changed =
        entered || list.journal_revision != Some(journal.revision()) || journal.is_changed();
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
    let replaced = selection.0 != next_selection;
    if replaced {
        selection.0 = next_selection;
    }
    if entered || replaced {
        reveal.0 = next_selection;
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
    mut list: Query<(&QuestList, &mut PendingReveal<QuestId>)>,
) {
    if !menu.accepts(MenuTab::Quest) {
        return;
    }
    let direction = menu_direction(&bindings, &keys);
    let action = bindings.just_pressed(Control::MenuAction, &keys);
    if direction == 0 && !action {
        return;
    }
    let Ok((list, mut reveal)) = list.single_mut() else {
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
        reveal.0 = Some(next_id);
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

/// Refresh subtab and row highlights and tracking checkboxes in place.
fn sync_list_state(
    journal: Res<QuestJournal>,
    subtab: Res<QuestSubtab>,
    selection: Res<QuestSelection>,
    list: Query<&QuestList>,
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
    mut seen_subtab: Local<Option<QuestSubtab>>,
) {
    if *seen_subtab != Some(*subtab) || subtab.is_changed() {
        for (button, mut background) in &mut buttons {
            background.set_if_neq(row_background(button.0 == *subtab));
        }
        *seen_subtab = Some(*subtab);
    }
    if (*seen_journal != Some(journal.revision()) || journal.is_changed())
        && let Ok(list) = list.single()
    {
        sync_tracking_toggles(list, &journal, &mut toggles, &mut marks);
        *seen_journal = Some(journal.revision());
    }
    if *previous != selection.0 {
        for (row, mut background) in &mut rows {
            background.set_if_neq(row_background(selection.0.as_ref() == Some(&row.id)));
        }
        previous.clone_from(&selection.0);
    }
}

/// Rebuild the detail body only when what it displays changes.
/// Scroll returns to the top for a different quest or a replaced session,
/// and otherwise keeps the reading position.
fn sync_details(
    mut commands: Commands,
    journal: Res<QuestJournal>,
    subtab: Res<QuestSubtab>,
    session: Res<QuestSessionGeneration>,
    selection: Res<QuestSelection>,
    mut details: Query<(
        Entity,
        &mut QuestDetails,
        Option<&Children>,
        &mut ScrollPosition,
    )>,
) {
    let Ok((entity, mut pane, children, mut scroll)) = details.single_mut() else {
        return;
    };
    let previous = pane
        .shown
        .as_ref()
        .filter(|shown| shown.session_generation == session.0);
    if let Some(shown) = previous
        && shown.journal_revision == journal.revision()
        && !journal.is_changed()
        && !selection.is_changed()
        && !subtab.is_changed()
    {
        return;
    }
    let selected = journal.entries().find(|(quest, progress)| {
        Some(quest.id) == selection.0 && progress.status() == subtab.status()
    });
    let content = selected.map(|(quest, progress)| DetailContent {
        quest: quest.id,
        outcome: progress.outcome.clone(),
        completed: progress.completed.clone(),
    });
    let rebuild = previous.is_none_or(|shown| shown.content != content);
    let quest_id = |content: &Option<DetailContent>| content.as_ref().map(|content| content.quest);
    if previous.is_none_or(|shown| quest_id(&shown.content) != quest_id(&content)) {
        scroll.0 = Vec2::ZERO;
    }
    pane.shown = Some(ShownDetails {
        session_generation: session.0,
        journal_revision: journal.revision(),
        content,
    });
    if !rebuild {
        return;
    }

    clear(&mut commands, children);
    commands.entity(entity).with_children(|details| {
        if let Some((quest, progress)) = selected {
            spawn_quest_details(details, quest, progress);
        } else {
            details.spawn((
                Text::new("No quests in your journal yet."),
                text_style(17.0),
            ));
        }
    });
}

/// The detail body of one quest.
/// Counters spawn empty; [`refresh_quest_counts`] fills them.
fn spawn_quest_details(
    details: &mut ChildSpawnerCommands,
    quest: &QuestDefinition,
    progress: &QuestProgress,
) {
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
            let mut counter = |counter: QuestCounter| {
                details.spawn((counter, Text::default(), text_style(17.0)));
            };
            if objective.defeat_goal().is_some() {
                counter(QuestCounter::Defeated {
                    quest: quest.id,
                    objective: objective.id.clone(),
                });
            }
            if let Some((item, goal)) = objective.carry_goal() {
                counter(QuestCounter::Carried { item, goal });
            }
            if let Some((_, goal)) = objective.craft_goal() {
                counter(QuestCounter::Crafted {
                    quest: quest.id,
                    goal,
                });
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
}

/// Keep the list inside its current range,
/// then serve its pending reveal from this frame's layout.
/// A closed menu, a wheel gesture over the list,
/// or a selection that moved on drops the request.
fn follow_selection(
    menu: Res<PlayerMenu>,
    wheel: Res<AccumulatedMouseScroll>,
    selection: Res<QuestSelection>,
    mut lists: Query<(
        &QuestList,
        &ComputedNode,
        &UiGlobalTransform,
        &RelativeCursorPosition,
        &mut ScrollPosition,
        &mut PendingReveal<QuestId>,
    )>,
    nodes: Query<(&ComputedNode, &UiGlobalTransform)>,
) {
    let Ok((list, pane, pane_transform, cursor, mut position, mut reveal)) = lists.single_mut()
    else {
        return;
    };
    let accepting = menu.accepts(MenuTab::Quest);
    if reveal.0.is_some() && (!accepting || (wheel.delta.y != 0.0 && cursor.cursor_over())) {
        reveal.0 = None;
    }
    if !accepting || pane.size().y <= 0.0 {
        return;
    }
    let clamped = position.0.y.min(scroll_range_y(pane));
    if clamped != position.0.y {
        position.0.y = clamped;
    }
    let Some(id) = reveal.0 else {
        return;
    };
    let row = (selection.0 == Some(id))
        .then(|| list.rows.iter().find(|(quest, _)| *quest == id))
        .flatten();
    let Some((_, handle)) = row else {
        reveal.0 = None;
        return;
    };
    if let Ok((node, transform)) = nodes.get(handle.root)
        && reveal_row(pane, pane_transform, &mut position, node, transform)
    {
        reveal.0 = None;
    }
}

/// Keep the stored offset within a detail body that became shorter.
/// Bevy clamps only the drawn position.
fn clamp_details_scroll(
    mut panes: Query<
        (&ComputedNode, &mut ScrollPosition),
        (With<QuestDetails>, Changed<ComputedNode>),
    >,
) {
    for (node, mut scroll) in &mut panes {
        // A node without a layout has no known range.
        let range = scroll_range_y(node);
        if node.size() != Vec2::ZERO && scroll.0.y > range {
            scroll.0.y = range;
        }
    }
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

/// Fill new counters, then update each only when its own input changes.
fn refresh_quest_counts(
    mut counters: Query<(Ref<QuestCounter>, &mut Text)>,
    journal: Res<QuestJournal>,
    inventory: PlayerRead<Inventory>,
    items: Res<Items>,
    mut seen_journal: Local<Option<u64>>,
) {
    let journal_changed = *seen_journal != Some(journal.revision()) || journal.is_changed();
    *seen_journal = Some(journal.revision());
    let carried_changed = inventory.is_changed() || items.is_changed();
    for (counter, mut text) in &mut counters {
        let input_changed = match *counter {
            QuestCounter::Carried { .. } => carried_changed,
            QuestCounter::Defeated { .. } | QuestCounter::Crafted { .. } => journal_changed,
        };
        if !(input_changed || counter.is_added()) {
            continue;
        }
        let next = match &*counter {
            QuestCounter::Defeated { quest, objective } => {
                let (defeated, goal) = journal.defeat_progress(*quest, objective).unwrap_or((0, 0));
                format!("Defeated  {defeated}/{goal}")
            }
            QuestCounter::Carried { item, goal } => {
                let carried = inventory.count(*item).min(*goal);
                let name = items[*item].name();
                format!("{name} in backpack  {carried}/{goal}")
            }
            QuestCounter::Crafted { quest, goal } => {
                let crafted = journal
                    .entries()
                    .find(|(definition, _)| definition.id == *quest)
                    .map_or(0, |(_, progress)| progress.crafted);
                format!("Crafted  {crafted}/{goal}")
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
        // The selection follows the subtab in `refresh_membership`.
        subtab.set_if_neq(button.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_ui::test_layout::{add_ui_layout, assert_in_view};
    use plutonian_game::{
        interaction::pointer_click,
        player::{Player, PlayerWorldExt as _},
        quest::{
            CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, FactId, LAST_LIGHT,
            OLD_RELAY, QuestAction, RELIGHT_BEACON, REST_BEFORE_THE_RELAY, TOVANS_CRAFTING,
            TOVANS_MYCELIUM, WORM_NEST, record_test_craft, restore_test_journal, test_facts,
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
        quest_log_app_with(|_| {}, journal)
    }

    fn quest_log_app_with(add_plugins: fn(&mut App), journal: QuestJournal) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<AccumulatedMouseScroll>();
        add_plugins(&mut app);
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

    fn shows_reward(app: &mut App) -> bool {
        details_texts(app).iter().any(|text| text.contains(" XP"))
    }

    fn shows_progress(app: &mut App, current: u32, goal: u32) -> bool {
        let progress = format!("  {current}/{goal}");
        details_texts(app)
            .iter()
            .any(|text| text.ends_with(&progress))
    }

    fn details_scroll(app: &mut App) -> Mut<'_, ScrollPosition> {
        let world = app.world_mut();
        let pane = world
            .query_filtered::<Entity, With<QuestDetails>>()
            .single(world)
            .expect("one detail pane");
        world
            .get_mut::<ScrollPosition>(pane)
            .expect("the detail pane scrolls")
    }

    #[test]
    fn progress_updates_keep_the_reading_position_until_the_selection_changes() {
        let mut journal = three_status_journal();
        for fact in ["accepted_tovan_mycelium", "accepted_tovan_crafting"] {
            journal
                .record_declared_fact(&test_facts(), FactId::new(fact))
                .expect("shipped fact");
        }
        let objective = |id| {
            let (quest, _) = journal
                .entries()
                .find(|(quest, _)| quest.id == id)
                .expect("the quest started");
            &quest.objectives[0]
        };
        let (carried, carry_goal) = objective(TOVANS_MYCELIUM)
            .carry_goal()
            .expect("a carry quest");
        let (crafted, craft_goal) = objective(TOVANS_CRAFTING)
            .craft_goal()
            .expect("a craft quest");
        let mut app = quest_log_app(journal);
        let offset = Vec2::new(0.0, 40.0);

        click_row(&mut app, TOVANS_MYCELIUM);
        assert!(shows_progress(&mut app, 0, carry_goal));
        details_scroll(&mut app).0 = offset;
        let mut bag = Inventory::<ItemKind>::default();
        assert!(bag.add(carried, 1, plutonian_game::content::test_items()));
        app.world_mut().set_player_data(bag);
        app.update();
        assert!(shows_progress(&mut app, 1, carry_goal));
        assert_eq!(details_scroll(&mut app).0, offset);

        click_row(&mut app, TOVANS_CRAFTING);
        assert_eq!(details_scroll(&mut app).0, Vec2::ZERO);
        assert!(shows_progress(&mut app, 0, craft_goal));
        details_scroll(&mut app).0 = offset;
        click_toggle(&mut app, TOVANS_MYCELIUM);
        assert_eq!(details_scroll(&mut app).0, offset);

        record_test_craft(&mut app.world_mut().resource_mut(), crafted, 1);
        app.update();
        assert!(shows_progress(&mut app, 1, craft_goal));

        // Finishing the craft moves to the next objective of the same quest.
        record_test_craft(&mut app.world_mut().resource_mut(), crafted, craft_goal - 1);
        app.update();
        assert_eq!(selection(&app), Some(TOVANS_CRAFTING));
        assert!(!shows_progress(&mut app, craft_goal, craft_goal));
        assert_eq!(details_scroll(&mut app).0, offset);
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

        assert!(shows_reward(&mut app));

        click_subtab(&mut app, QuestSubtab::Failed);
        assert_eq!(rows(&mut app), [(LAST_LIGHT, QuestStatus::Failed)]);
        assert_eq!(selection(&app), Some(LAST_LIGHT));
        assert!(!shows_reward(&mut app));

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

        let placement = app
            .world()
            .resource::<QuestJournal>()
            .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
            .expect("cavern defeat requirement")
            .placements[0];
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record_defeat(placement);
        app.update();
        assert!(detail_texts(&mut app).contains(&format!("Defeated  1/{goal}")));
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
        assert!(
            !shows_reward(&mut app),
            "the earlier quest's details must not linger"
        );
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

    fn add_layout_plugins(app: &mut App) {
        app.add_plugins((
            bevy::asset::AssetPlugin::default(),
            bevy::transform::TransformPlugin,
            bevy::input::InputPlugin,
        ));
        app.init_asset::<Mesh>()
            .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>();
        add_ui_layout(app);
    }

    fn pane_entity<M: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<M>>()
            .single(world)
            .expect("one pane")
    }

    fn offset<M: Component>(app: &mut App) -> f32 {
        let pane = pane_entity::<M>(app);
        app.world()
            .get::<ScrollPosition>(pane)
            .expect("pane scrolls")
            .0
            .y
    }

    fn set_offset<M: Component>(app: &mut App, y: f32) {
        let pane = pane_entity::<M>(app);
        app.world_mut()
            .get_mut::<ScrollPosition>(pane)
            .expect("pane scrolls")
            .0
            .y = y;
        app.update();
    }

    /// Run only the game schedules, so that picking and input
    /// cannot overwrite the keys, wheel, and pointer a test sets.
    fn run_game_frame(app: &mut App) {
        app.world_mut().run_schedule(Update);
        app.world_mut().run_schedule(PostUpdate);
    }

    fn tap(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        run_game_frame(app);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        // Draw the offset written after that frame's layout.
        app.update();
    }

    fn assert_selection_in_view(app: &mut App) {
        let selected = selection(app).expect("a quest is selected");
        let world = app.world_mut();
        let row = world
            .query::<(Entity, &QuestRow)>()
            .iter(world)
            .find(|(_, row)| row.id == selected)
            .map(|(entity, _)| entity)
            .expect("the selected quest has a row");
        let pane = pane_entity::<QuestList>(app);
        assert_in_view(app, pane, row);
    }

    #[test]
    fn selection_is_revealed_without_overriding_manual_scrolling() {
        let mut app = quest_log_app_with(add_layout_plugins, four_active_journal());
        for pane in [
            pane_entity::<QuestList>(&mut app),
            pane_entity::<QuestDetails>(&mut app),
        ] {
            app.world_mut()
                .get_mut::<Node>(pane)
                .expect("pane node")
                .max_height = px(80);
        }
        app.update();

        // Down through every row and around, then up around the other end.
        for _ in 0..rows(&mut app).len() {
            tap(&mut app, KeyCode::ArrowDown);
            assert_selection_in_view(&mut app);
        }
        tap(&mut app, KeyCode::ArrowUp);
        assert_selection_in_view(&mut app);
        let bottom = offset::<QuestList>(&mut app);
        assert!(bottom > 0.0, "the fixture overflows its pane");

        // Tracking changes keep both manual offsets.
        set_offset::<QuestList>(&mut app, 0.0);
        set_offset::<QuestDetails>(&mut app, 20.0);
        tap(&mut app, KeyCode::KeyE);
        assert_eq!(offset::<QuestList>(&mut app), 0.0);
        assert_eq!(offset::<QuestDetails>(&mut app), 20.0);

        // The wheel beats a reveal requested in the same frame.
        let list = pane_entity::<QuestList>(&mut app);
        app.world_mut()
            .get_mut::<RelativeCursorPosition>(list)
            .expect("pane tracks the pointer")
            .cursor_over = true;
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, -1.0);
        tap(&mut app, KeyCode::ArrowUp);
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::ZERO;
        app.update();
        assert_eq!(offset::<QuestList>(&mut app), 0.0);

        // Returning from another subtab shows the new selection.
        set_offset::<QuestList>(&mut app, bottom);
        click_subtab(&mut app, QuestSubtab::Completed);
        click_subtab(&mut app, QuestSubtab::Active);
        app.update();
        assert_selection_in_view(&mut app);

        // Completing the selected quest shows its replacement.
        assert_eq!(selection(&app), Some(OLD_RELAY));
        set_offset::<QuestList>(&mut app, bottom);
        for action in [
            QuestAction::EnteredRelay,
            QuestAction::OpenedArchiveGate,
            QuestAction::ReadSurveyLog,
        ] {
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .record(action);
        }
        app.update();
        app.update();
        assert_ne!(selection(&app), Some(OLD_RELAY));
        assert_selection_in_view(&mut app);
        assert!(
            details_texts(&mut app)
                .iter()
                .any(|text| text == "Rest Before the Relay")
        );
    }
}
