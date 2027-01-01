use super::TitleInput;
use crate::{
    menu_input::{HostMenu, MenuOwner, host_owner},
    menu_ui::{
        PendingReveal, modal_overlay, reveal_row, scroll_hovered, scroll_range_y, sync_rows,
    },
    settings::SettingsMenu,
};
use bevy::{
    ecs::system::SystemParam,
    input::{InputSystems, mouse::AccumulatedMouseScroll},
    prelude::*,
    ui::{RelativeCursorPosition, UiGlobalTransform, UiSystems},
};
use plutonian_game::{
    GameState,
    content::SaveCatalogResources,
    controls::{Control, Keybinds, binding_labels},
    pause::PauseInputSystems,
    save::{PlutonianDate, RunSave, SaveEntry, SaveSlot},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const SAVE_ROW_HEIGHT_PX: f32 = 40.0;

#[derive(Resource, Default)]
pub(crate) struct SavePicker {
    /// Whether the save list is open and accepting input.
    pub(super) open: bool,
    /// File of the highlighted save: the selection's identity.
    selected: Option<PathBuf>,
    /// Position of `selected` in `SaveSlot::entries`, for navigation and fallback.
    cursor: usize,
    /// File the delete confirmation prompt, if shown, would remove.
    confirming: Option<PathBuf>,
    /// Admitted input action queued for the picker update system to process.
    pending: Option<PickerAction>,
    /// Latest load or delete failure shown in the picker.
    error: Option<String>,
    /// Keyboard moves and deletions this session,
    /// so the list reveals the selection once for each.
    steps: u32,
}

impl SavePicker {
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.clear_session();
        self.error = None;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn close(&mut self) {
        self.open = false;
        self.clear_session();
    }

    fn clear_session(&mut self) {
        self.selected = None;
        self.cursor = 0;
        self.confirming = None;
        self.pending = None;
        self.steps = 0;
    }

    /// Follow the selected file through changes to the list.
    /// If it is gone, select the entry now at its old position,
    /// otherwise the preceding one.
    /// A confirmation whose file is gone is cancelled.
    /// Writes only on a difference, so an unchanged picker is not marked changed.
    fn reconcile(picker: &mut ResMut<Self>, entries: &[SaveEntry]) {
        let cursor = picker
            .selected
            .as_deref()
            .and_then(|path| position(entries, path))
            .unwrap_or_else(|| picker.cursor.min(entries.len().saturating_sub(1)));
        let selected = entries.get(cursor).map(|entry| &entry.path);
        if picker.cursor != cursor || picker.selected.as_ref() != selected {
            picker.cursor = cursor;
            picker.selected = selected.cloned();
        }
        if picker
            .confirming
            .as_deref()
            .is_some_and(|path| position(entries, path).is_none())
        {
            picker.confirming = None;
        }
    }

    /// Whether the exposed layer (list or delete confirmation) offers `action`
    /// for the listed `entries`.
    fn accepts(&self, action: &PickerAction, entries: &[SaveEntry]) -> bool {
        match action {
            PickerAction::Select(path) | PickerAction::Load(path) | PickerAction::Delete(path) => {
                self.confirming.is_none() && position(entries, path).is_some()
            }
            PickerAction::Close => self.confirming.is_none(),
            PickerAction::Confirm(path) => self.confirming.as_ref() == Some(path),
            PickerAction::Cancel => self.confirming.is_some(),
        }
    }

    /// The single way keyboard and pointer input queue an action.
    /// The first valid request is kept until `process` drains it.
    /// Takes `ResMut` so a rejected request does not mark the picker changed.
    fn admit(picker: &mut ResMut<Self>, action: PickerAction, entries: &[SaveEntry]) {
        if picker.pending.is_none() && picker.accepts(&action, entries) {
            picker.pending = Some(action);
        }
    }
}

fn position(entries: &[SaveEntry], path: &Path) -> Option<usize> {
    entries.iter().position(|entry| entry.path == path)
}

/// What decides, besides the picker itself, whether it owns input right now.
#[derive(SystemParam)]
struct PickerHost<'w> {
    state: Res<'w, State<GameState>>,
    settings: Option<Res<'w, SettingsMenu>>,
}

impl PickerHost<'_> {
    fn owned_by(&self, picker: &SavePicker, next: &NextState<GameState>) -> bool {
        let state = *self.state.get();
        let host = if state == GameState::Paused {
            HostMenu::Paused
        } else {
            HostMenu::Title
        };
        let owner = host_owner(
            host,
            state,
            !matches!(next, NextState::Unchanged),
            self.settings.as_deref().is_some_and(SettingsMenu::is_open),
            picker.is_open(),
            false,
        );
        owner == MenuOwner::SavePicker
    }
}

#[derive(Clone, Component)]
enum PickerAction {
    Select(PathBuf),
    Load(PathBuf),
    Delete(PathBuf),
    Confirm(PathBuf),
    Cancel,
    Close,
}

/// What the last layout showed, to tell a viewport change that displaced
/// the selection from one the user had already scrolled away from.
#[derive(Default, Component)]
struct PickerPane {
    size: Vec2,
    inverse_scale: f32,
    /// Whether the selected row was wholly shown, or about to be.
    selection_shown: bool,
}

/// Handles to the parts of the mounted screen that change while it is open.
#[derive(Component)]
struct PickerView {
    list: Entity,
    error: Entity,
    prompt: Entity,
    confirm_row: Entity,
    confirm: Entity,
    hint: Entity,
    back: Entity,
    /// Displayed rows in `SaveSlot::entries` order.
    rows: Vec<(PathBuf, RowHandles)>,
    /// Row handles and ordinal by path, rebuilt when the listing changes.
    lookup: BTreeMap<PathBuf, (RowHandles, usize)>,
    /// Path whose selection marker is showing.
    marked: Option<PathBuf>,
    /// The `SavePicker::steps` value a reveal was last requested for.
    followed: u32,
}

#[derive(Clone, Copy)]
struct RowHandles {
    root: Entity,
    load: Entity,
    marker: Entity,
    label: Entity,
}

pub(crate) struct SavePickerPlugin;

impl Plugin for SavePickerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SavePicker>()
            .add_systems(
                PreUpdate,
                keyboard
                    .after(InputSystems)
                    .before(TitleInput)
                    .before(PauseInputSystems)
                    .run_if(in_picker_state),
            )
            .add_systems(
                Update,
                (process, mount, render, scroll)
                    .chain()
                    .run_if(in_picker_state),
            )
            .add_systems(
                PostUpdate,
                follow_selection
                    .after(UiSystems::Layout)
                    .run_if(in_picker_state),
            )
            .add_systems(OnExit(GameState::Title), close_picker)
            .add_systems(OnExit(GameState::Paused), close_picker);
    }
}

fn in_picker_state(state: Res<State<GameState>>) -> bool {
    matches!(state.get(), GameState::Title | GameState::Paused)
}

fn close_picker(mut picker: ResMut<SavePicker>) {
    if picker.open {
        picker.close();
    }
}

fn keyboard(
    bindings: Res<Keybinds>,
    keys: Res<ButtonInput<KeyCode>>,
    slot: Res<SaveSlot>,
    host: PickerHost,
    next: Res<NextState<GameState>>,
    mut picker: ResMut<SavePicker>,
) {
    if !host.owned_by(&picker, &next) {
        return;
    }
    SavePicker::reconcile(&mut picker, &slot.entries);
    let escape = keys.just_pressed(KeyCode::Escape);
    let confirm = bindings.just_pressed(Control::MenuAction, &keys);
    let step_to = |cursor: usize| {
        let entry = slot.entries.get(cursor)?;
        Some(PickerAction::Select(entry.path.clone()))
    };
    let action = if let Some(target) = &picker.confirming {
        if escape {
            Some(PickerAction::Cancel)
        } else {
            confirm.then(|| PickerAction::Confirm(target.clone()))
        }
    } else if escape {
        Some(PickerAction::Close)
    } else if bindings.just_pressed(Control::MenuUp, &keys) {
        step_to(picker.cursor.saturating_sub(1))
    } else if bindings.just_pressed(Control::MenuDown, &keys) {
        step_to((picker.cursor + 1).min(slot.entries.len().saturating_sub(1)))
    } else if keys.just_pressed(KeyCode::Delete) {
        picker.selected.clone().map(PickerAction::Delete)
    } else if confirm {
        picker.selected.clone().map(PickerAction::Load)
    } else {
        None
    };
    if let Some(action) = action {
        SavePicker::admit(&mut picker, action, &slot.entries);
    }
}

fn process(
    mut picker: ResMut<SavePicker>,
    mut slot: ResMut<SaveSlot>,
    mut run: ResMut<RunSave>,
    catalogs: Option<SaveCatalogResources>,
    host: PickerHost,
    mut next: ResMut<NextState<GameState>>,
) {
    if !picker.open {
        return;
    }
    SavePicker::reconcile(&mut picker, &slot.entries);
    if picker.pending.is_none() {
        return;
    }
    let Some(action) = picker.pending.take() else {
        return;
    };
    // The owner, mode, or list may have changed since the action was admitted.
    if !host.owned_by(&picker, &next) || !picker.accepts(&action, &slot.entries) {
        return;
    }
    match action {
        PickerAction::Select(path) => {
            picker.selected = Some(path);
            picker.steps = picker.steps.wrapping_add(1);
        }
        PickerAction::Load(path) => {
            if let Some(catalogs) = catalogs
                && let Some(index) = position(&slot.entries, &path)
            {
                if slot.load_into(index, &mut run, catalogs.save_catalogs()) {
                    picker.close();
                    next.set(GameState::Loading);
                } else if let Some(error) = slot.error() {
                    picker.error = Some(error.to_owned());
                }
            }
        }
        PickerAction::Delete(path) => {
            picker.selected = Some(path.clone());
            picker.confirming = Some(path);
        }
        PickerAction::Confirm(path) => {
            if let Some(index) = position(&slot.entries, &path) {
                match slot.delete(index) {
                    Ok(()) => picker.steps = picker.steps.wrapping_add(1),
                    Err(error) => {
                        picker.error = Some(format!("Could not delete save: {error}"));
                    }
                }
            }
            picker.confirming = None;
        }
        PickerAction::Cancel => picker.confirming = None,
        PickerAction::Close => picker.close(),
    }
    if picker.open {
        SavePicker::reconcile(&mut picker, &slot.entries);
    }
}

/// Spawn one screen for each open session, and remove it on close.
fn mount(
    mut commands: Commands,
    state: Res<State<GameState>>,
    picker: Res<SavePicker>,
    screens: Query<Entity, With<PickerView>>,
) {
    if !picker.open {
        for screen in &screens {
            commands.entity(screen).despawn();
        }
    } else if screens.is_empty() {
        spawn_screen(&mut commands, *state.get());
    }
}

/// Build the parts of the screen that outlive every listing change.
/// `render` fills in their text and visibility.
fn spawn_screen(commands: &mut Commands, host: GameState) {
    let title = commands
        .spawn((
            Text::new("Load Game"),
            TextFont {
                font_size: 28.0.into(),
                ..default()
            },
        ))
        .id();
    let list = commands
        .spawn((
            PickerPane::default(),
            PendingReveal::<PathBuf>(None),
            ScrollPosition::default(),
            RelativeCursorPosition::default(),
            Node {
                width: percent(100),
                min_height: px(0),
                max_height: vh(56),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .id();
    let error = commands
        .spawn((Text::default(), TextColor(Color::srgb(1.0, 0.6, 0.5))))
        .id();
    let prompt = commands.spawn(Text::default()).id();
    // Its action names the file, so `render` adds it with the prompt.
    let confirm = spawn_button(commands, "Delete");
    let cancel = spawn_button(commands, "Cancel");
    commands.entity(cancel).insert(PickerAction::Cancel);
    let confirm_row = commands
        .spawn(Node {
            column_gap: px(10),
            ..default()
        })
        .add_children(&[confirm, cancel])
        .id();
    let hint = commands.spawn(Text::default()).id();
    let back = spawn_button(commands, "Back");
    commands.entity(back).insert(PickerAction::Close);
    let panel = commands
        .spawn((
            Node {
                width: px(680),
                max_width: percent(90),
                max_height: percent(85),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(24)),
                row_gap: px(10),
                ..default()
            },
            BackgroundColor(Color::srgb(0.04, 0.08, 0.13)),
        ))
        .add_children(&[title, list, error, prompt, confirm_row, hint, back])
        .id();
    commands
        .spawn((
            PickerView {
                list,
                error,
                prompt,
                confirm_row,
                confirm,
                hint,
                back,
                rows: Vec::new(),
                lookup: BTreeMap::new(),
                marked: None,
                followed: 0,
            },
            DespawnOnExit(host),
            modal_overlay(),
        ))
        .add_child(panel);
}

/// Update the mounted screen in place.
fn render(
    mut commands: Commands,
    bindings: Res<Keybinds>,
    picker: Res<SavePicker>,
    slot: Res<SaveSlot>,
    mut views: Query<&mut PickerView>,
    mut reveals: Query<&mut PendingReveal<PathBuf>>,
    mut texts: Query<&mut Text>,
    mut nodes: Query<&mut Node>,
    mut visibilities: Query<&mut Visibility>,
) {
    for mut view in &mut views {
        let opened = view.is_added();
        if opened || slot.is_changed() {
            sync_listing(&mut commands, &mut view, &picker, &slot.entries);
            // Rows spawned just now are not queryable yet and are already current.
            for entry in &slot.entries {
                if let Some(&(row, _)) = view.lookup.get(&entry.path) {
                    refresh_row(&mut commands, &mut texts, row, entry);
                }
            }
        }
        if view.marked != picker.selected {
            for (path, shown) in [(&view.marked, false), (&picker.selected, true)] {
                if let Some((row, _)) = path.as_ref().and_then(|path| view.lookup.get(path))
                    && let Ok(mut visibility) = visibilities.get_mut(row.marker)
                {
                    *visibility = marker_visibility(shown);
                }
            }
            view.marked.clone_from(&picker.selected);
        }
        if (opened || view.followed != picker.steps)
            && let Ok(mut reveal) = reveals.get_mut(view.list)
        {
            view.followed = picker.steps;
            reveal.0.clone_from(&picker.selected);
        }
        if !opened && !picker.is_changed() && !slot.is_changed() && !bindings.is_changed() {
            continue;
        }
        let confirming = picker.confirming.is_some();
        match &picker.confirming {
            Some(target) => commands
                .entity(view.confirm)
                .insert(PickerAction::Confirm(target.clone())),
            None => commands.entity(view.confirm).remove::<PickerAction>(),
        };
        for (entity, shown) in [
            (view.error, picker.error.is_some()),
            (view.prompt, confirming),
            (view.confirm_row, confirming),
            (view.hint, !confirming),
            (view.back, !confirming),
        ] {
            let display = if shown { Display::Flex } else { Display::None };
            if let Ok(mut node) = nodes.get_mut(entity)
                && node.display != display
            {
                node.display = display;
            }
        }
        set_text(
            &mut texts,
            view.prompt,
            picker
                .confirming
                .as_deref()
                .and_then(|path| position(&slot.entries, path))
                .map(|index| delete_prompt(&slot.entries[index]))
                .unwrap_or_default(),
        );
        set_text(
            &mut texts,
            view.error,
            picker.error.clone().unwrap_or_default(),
        );
        set_text(
            &mut texts,
            view.hint,
            format!(
                "{} load · Delete removes · Esc closes",
                binding_labels(&bindings, Control::MenuAction)
            ),
        );
    }
}

/// Match the rows to the listed paths, keeping the handles of those that stay.
fn sync_listing(
    commands: &mut Commands,
    view: &mut PickerView,
    picker: &SavePicker,
    entries: &[SaveEntry],
) {
    let listed: BTreeMap<&Path, &SaveEntry> = entries
        .iter()
        .map(|entry| (entry.path.as_path(), entry))
        .collect();
    sync_rows(
        commands,
        view.list,
        &mut view.rows,
        entries.iter().map(|entry| entry.path.clone()).collect(),
        [],
        |commands, path| {
            let entry = listed[path.as_path()];
            spawn_row(commands, entry, picker.selected.as_ref() == Some(path))
        },
        |row| row.root,
    );
    view.lookup = view
        .rows
        .iter()
        .enumerate()
        .map(|(ordinal, (path, row))| (path.clone(), (*row, ordinal)))
        .collect();
}

fn spawn_row(commands: &mut Commands, entry: &SaveEntry, selected: bool) -> RowHandles {
    let marker = commands
        .spawn((
            Text::new("›"),
            marker_visibility(selected),
            Node {
                flex_shrink: 0.0,
                margin: UiRect::right(px(8)),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let label = commands
        .spawn((
            Text::new(entry_label(entry)),
            TextColor(text_color(entry.name.is_some())),
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let load = commands
        .spawn((
            button(1.0),
            PickerAction::Load(entry.path.clone()),
            pickable(entry.name.is_some()),
        ))
        .observe(click)
        .add_children(&[marker, label])
        .id();
    let delete = spawn_button(commands, "Delete");
    commands
        .entity(delete)
        .insert(PickerAction::Delete(entry.path.clone()));
    // Minimum height: a label that wraps at compact
    // widths grows the row instead of clipping.
    let root = commands
        .spawn(Node {
            min_height: px(SAVE_ROW_HEIGHT_PX),
            flex_direction: FlexDirection::Row,
            column_gap: px(8),
            flex_shrink: 0.0,
            ..default()
        })
        .add_children(&[load, delete])
        .id();
    RowHandles {
        root,
        load,
        marker,
        label,
    }
}

/// Bring a retained row up to date with its entry's preview metadata.
fn refresh_row(
    commands: &mut Commands,
    texts: &mut Query<&mut Text>,
    row: RowHandles,
    entry: &SaveEntry,
) {
    if texts.contains(row.label) {
        let readable = entry.name.is_some();
        set_text(texts, row.label, entry_label(entry));
        commands
            .entity(row.label)
            .insert(TextColor(text_color(readable)));
        commands.entity(row.load).insert(pickable(readable));
    }
}

fn set_text(texts: &mut Query<&mut Text>, entity: Entity, value: String) {
    if let Ok(mut text) = texts.get_mut(entity)
        && text.0 != value
    {
        text.0 = value;
    }
}

fn marker_visibility(selected: bool) -> Visibility {
    // Hidden keeps its space, so moving the selection cannot rewrap a label.
    if selected {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn pickable(enabled: bool) -> Pickable {
    if enabled {
        Pickable::default()
    } else {
        Pickable::IGNORE
    }
}

fn text_color(enabled: bool) -> Color {
    if enabled {
        Color::WHITE
    } else {
        Color::srgb(0.5, 0.5, 0.5)
    }
}

fn button(grow: f32) -> impl Bundle {
    (
        BackgroundColor(Color::srgb(0.10, 0.18, 0.27)),
        Node {
            flex_grow: grow,
            min_height: px(36),
            padding: UiRect::all(px(8)),
            ..default()
        },
    )
}

/// A button with a fixed caption. The caller gives it its action.
fn spawn_button(commands: &mut Commands, label: &str) -> Entity {
    let text = commands
        .spawn((Text::new(label), TextColor(Color::WHITE), Pickable::IGNORE))
        .id();
    commands
        .spawn(button(0.0))
        .observe(click)
        .add_child(text)
        .id()
}

fn click(
    event: On<PointerClick>,
    actions: Query<&PickerAction>,
    slot: Res<SaveSlot>,
    host: PickerHost,
    next: Res<NextState<GameState>>,
    mut picker: ResMut<SavePicker>,
) {
    if event.button == PointerButton::Primary
        && let Ok(action) = actions.get(event.entity)
        && host.owned_by(&picker, &next)
    {
        SavePicker::admit(&mut picker, action.clone(), &slot.entries);
    }
}

/// Wheel the list. A gesture over it also drops the pending reveal.
fn scroll(
    wheel: Option<Res<AccumulatedMouseScroll>>,
    picker: Res<SavePicker>,
    mut panes: Query<
        (
            &ComputedNode,
            &RelativeCursorPosition,
            &mut ScrollPosition,
            &mut PendingReveal<PathBuf>,
        ),
        With<PickerPane>,
    >,
) {
    let Some(wheel) = wheel else {
        return;
    };
    // The delete prompt covers the list, so the list does not scroll behind it.
    if wheel.delta.y == 0.0 || picker.confirming.is_some() {
        return;
    }
    for (node, cursor, mut position, mut reveal) in &mut panes {
        if cursor.cursor_over() {
            scroll_hovered(wheel.delta.y, cursor, node, &mut position);
            reveal.0 = None;
        }
    }
}

/// Keep the list inside its current range,
/// then serve its pending reveal from this frame's layout.
/// A viewport change that displaces a shown selection requests one too.
fn follow_selection(
    picker: Res<SavePicker>,
    views: Query<&PickerView>,
    mut panes: Query<(
        &mut PickerPane,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ScrollPosition,
        &mut PendingReveal<PathBuf>,
    )>,
    nodes: Query<(&ComputedNode, &UiGlobalTransform)>,
) {
    for view in &views {
        let Ok((mut pane, node, transform, mut position, mut reveal)) = panes.get_mut(view.list)
        else {
            continue;
        };
        let Some((path, &(handles, _))) = picker
            .selected
            .as_ref()
            .and_then(|path| Some((path, view.lookup.get(path)?)))
        else {
            reveal.0 = None;
            pane.selection_shown = false;
            continue;
        };
        if node.size().y <= 0.0 {
            continue;
        }
        let clamped = position.0.y.min(scroll_range_y(node));
        if clamped != position.0.y {
            position.0.y = clamped;
        }
        let Ok((row, row_transform)) = nodes.get(handles.root) else {
            continue;
        };
        let resized = pane.size != node.size() || pane.inverse_scale != node.inverse_scale_factor();
        if resized && pane.selection_shown {
            reveal.0 = Some(path.clone());
        }
        let revealed =
            reveal.0.is_some() && reveal_row(node, transform, &mut position, row, row_transform);
        if revealed {
            reveal.0 = None;
        }
        // Half a pixel of slack absorbs layout rounding.
        let offset = (row_transform.translation.y - transform.translation.y).abs();
        pane.size = node.size();
        pane.inverse_scale = node.inverse_scale_factor();
        pane.selection_shown = revealed || offset + row.size().y * 0.5 <= node.size().y * 0.5 + 0.5;
    }
}

/// One picker row: the entry's own saved day (when readable) beside its
/// name and filesystem timestamp. The day comes from the checkpoint file,
/// never from the active run's clock.
fn entry_label(entry: &SaveEntry) -> String {
    let name = entry.name.as_deref().unwrap_or("Unreadable save");
    let day = entry.day.map_or_else(String::new, |day| {
        format!(" · Day {}", PlutonianDate::from_day(day).day_number)
    });
    format!("{name}{day}  —  {}", format_time(entry.modified))
}

/// Confirmation text naming the file `picker.confirming` would remove.
fn delete_prompt(entry: &SaveEntry) -> String {
    let filename = entry.path.file_name().map_or_else(
        || entry.path.to_string_lossy(),
        |name| name.to_string_lossy(),
    );
    format!(
        "Delete this save permanently?\n{} ({filename})",
        entry_label(entry)
    )
}

// Convert filesystem timestamps to a stable UTC date without depending on the local timezone.
fn format_time(time: Option<SystemTime>) -> String {
    let Some(seconds) = time
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
    else {
        return "Unknown time".into();
    };
    let Ok(days) = i64::try_from(seconds / 86_400) else {
        return "Unknown time".into();
    };
    let days = days + 719_468;
    let era = days / 146_097;
    let day = days - era * 146_097;
    let year_of_era = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let date = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    let day_seconds = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{date:02} {:02}:{:02} UTC",
        day_seconds / 3_600,
        day_seconds % 3_600 / 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_ui::test_layout::{add_ui_layout, assert_in_view};
    use plutonian_game::{interaction::pointer_click, save::test_support::TestDirectory};
    use std::{fs, time::Duration};

    /// Click the rendered button carrying `wanted` (not merely queue the action).
    fn click_button(app: &mut App, wanted: impl Fn(&PickerAction) -> bool) {
        let world = app.world_mut();
        let button = world
            .query::<(Entity, &PickerAction)>()
            .iter(world)
            .find_map(|(entity, action)| wanted(action).then_some(entity))
            .expect("the picker shows the button");
        world.trigger(pointer_click(button));
    }

    fn press(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn listed(app: &App) -> Vec<PathBuf> {
        let slot = app.world().resource::<SaveSlot>();
        slot.entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect()
    }

    fn selected(app: &App) -> Option<PathBuf> {
        app.world().resource::<SavePicker>().selected.clone()
    }

    fn prompt_text(app: &mut App) -> String {
        let world = app.world_mut();
        let prompt = world
            .query::<&PickerView>()
            .single(world)
            .expect("one picker")
            .prompt;
        world.get::<Text>(prompt).expect("prompt text").0.clone()
    }

    fn files(app: &App) -> Vec<bool> {
        app.world()
            .resource::<SaveSlot>()
            .entries
            .iter()
            .map(|entry| entry.path.exists())
            .collect()
    }

    #[test]
    fn delete_confirmation_holds_input_and_stale_actions_do_nothing() {
        for host in [GameState::Title, GameState::Paused] {
            let dir = TestDirectory::new();
            for name in ["a.save", "b.save", "c.save"] {
                fs::write(dir.0.join(name), "unreadable").expect("write a save");
            }
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
                .insert_state(host)
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<Keybinds>()
                .insert_resource(SaveSlot::open(Some(dir.0.clone())))
                .init_resource::<RunSave>()
                .add_plugins(SavePickerPlugin);
            app.world_mut().resource_mut::<SavePicker>().open();
            app.update();

            // The prompt ignores the list behind it and keeps its target.
            let [first, middle, last] =
                <[PathBuf; 3]>::try_from(listed(&app)).expect("three saves");
            let delete = |path: &PathBuf| {
                let path = path.clone();
                move |a: &PickerAction| matches!(a, PickerAction::Delete(p) if *p == path)
            };
            click_button(&mut app, delete(&middle));
            app.update();
            click_button(&mut app, delete(&last));
            app.update();
            click_button(
                &mut app,
                |a| matches!(a, PickerAction::Load(p) if *p == first),
            );
            app.update();
            press(&mut app, KeyCode::ArrowDown);
            press(&mut app, KeyCode::Escape);
            let picker = app.world().resource::<SavePicker>();
            assert!(picker.is_open() && picker.confirming.is_none(), "{host:?}");
            assert_eq!(selected(&app).as_ref(), Some(&middle), "{host:?}");
            assert_eq!(files(&app), [true; 3], "{host:?}");

            // The first request wins, so a second one cannot replace it.
            press(&mut app, KeyCode::Delete);
            click_button(&mut app, |a| matches!(a, PickerAction::Confirm(_)));
            click_button(&mut app, |a| matches!(a, PickerAction::Cancel));
            app.update();
            assert!(!middle.exists(), "{host:?}");
            assert_eq!(files(&app), [true; 2], "{host:?}");
            // The save now at the deleted row's position takes the selection.
            assert_eq!(selected(&app).as_ref(), Some(&last), "{host:?}");

            // Selection and the prompt follow their file through a reorder.
            press(&mut app, KeyCode::Delete);
            app.world_mut().resource_mut::<SaveSlot>().entries.reverse();
            app.update();
            assert_eq!(selected(&app).as_ref(), Some(&last), "{host:?}");
            assert_eq!(
                app.world().resource::<SavePicker>().confirming.as_ref(),
                Some(&last),
                "{host:?}"
            );
            let last_name = last
                .file_name()
                .expect("save filename")
                .to_string_lossy()
                .into_owned();
            let prompt = prompt_text(&mut app);
            assert!(
                prompt.contains("Unreadable save") && prompt.contains(&last_name),
                "{host:?}: {prompt}"
            );
            // Updating only the slot metadata refreshes the open prompt.
            if let Some(entry) = app
                .world_mut()
                .resource_mut::<SaveSlot>()
                .entries
                .iter_mut()
                .find(|entry| entry.path == last)
            {
                entry.name = Some("Renamed".into());
            }
            app.update();
            let prompt = prompt_text(&mut app);
            assert!(
                prompt.contains("Renamed") && prompt.contains(&last_name),
                "{host:?}: {prompt}"
            );
            press(&mut app, KeyCode::Escape);

            // A queued request whose file left the list touches no other file.
            for queued in ["delete", "confirm"] {
                app.world_mut().resource_mut::<SaveSlot>().refresh();
                app.update();
                let target = selected(&app).expect("a selected save");
                if queued == "confirm" {
                    press(&mut app, KeyCode::Delete);
                    click_button(&mut app, |a| matches!(a, PickerAction::Confirm(_)));
                } else {
                    click_button(&mut app, delete(&target));
                }
                app.world_mut()
                    .resource_mut::<SaveSlot>()
                    .entries
                    .retain(|entry| entry.path != target);
                app.update();
                let picker = app.world().resource::<SavePicker>();
                assert!(picker.confirming.is_none(), "{host:?} {queued}");
                assert!(first.exists() && last.exists(), "{host:?} {queued}");
            }
            app.world_mut().resource_mut::<SaveSlot>().refresh();
            app.update();

            // Neither reopening nor a pending state change applies an old request.
            press(&mut app, KeyCode::Delete);
            click_button(&mut app, |a| matches!(a, PickerAction::Confirm(_)));
            app.world_mut().resource_mut::<SavePicker>().open();
            app.update();
            press(&mut app, KeyCode::Delete);
            click_button(&mut app, |a| matches!(a, PickerAction::Confirm(_)));
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            app.update();
            assert!(!app.world().resource::<SavePicker>().is_open(), "{host:?}");
            assert_eq!(files(&app), [true; 2], "{host:?}");

            // Deleting the last row selects the one before it, then nothing.
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(host);
            app.update();
            app.world_mut().resource_mut::<SavePicker>().open();
            app.update();
            press(&mut app, KeyCode::ArrowDown);
            for expected in [Some(listed(&app)[0].clone()), None] {
                press(&mut app, KeyCode::Delete);
                press(&mut app, KeyCode::Enter);
                assert_eq!(selected(&app), expected, "{host:?}");
            }
            assert!(listed(&app).is_empty(), "{host:?}");
            app.world_mut().resource_mut::<SavePicker>().open();
            press(&mut app, KeyCode::Enter);
            press(&mut app, KeyCode::Escape);
            assert!(!app.world().resource::<SavePicker>().is_open(), "{host:?}");
        }
    }

    /// The action on the `Load` or `Delete` button beside `label`.
    fn row_path(app: &mut App, label: &str) -> PathBuf {
        let world = app.world_mut();
        let button = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| text.contains(label).then_some(parent.parent()))
            .expect("the picker shows the row");
        match world.get::<PickerAction>(button) {
            Some(PickerAction::Load(path)) => path.clone(),
            _ => panic!("the row's button loads a save"),
        }
    }

    #[test]
    fn rows_stay_bound_to_their_file_through_navigation_and_deletion() {
        let dir = TestDirectory::new();
        let long = "Ada the very long-winded wanderer of the far northern reaches".repeat(3);
        let entries: Vec<_> = [
            ("a.save", Some("Twin"), Some(0)),
            ("b.save", Some("Twin"), Some(4)),
            ("c.save", Some(long.as_str()), Some(6)),
            ("d.save", None, None),
        ]
        .into_iter()
        .map(|(file, name, day)| {
            let path = dir.0.join(file);
            fs::write(&path, "unreadable").expect("write a save");
            SaveEntry {
                path,
                name: name.map(str::to_owned),
                day,
                modified: None,
            }
        })
        .collect();
        let paths: Vec<_> = entries.iter().map(|entry| entry.path.clone()).collect();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(GameState::Title)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<SaveSlot>()
            .init_resource::<RunSave>()
            .add_plugins(SavePickerPlugin);
        app.world_mut().resource_mut::<SaveSlot>().entries = entries;
        app.world_mut().resource_mut::<SavePicker>().open();
        app.update();

        // Move onto the second of two saves sharing a name, then cancel.
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Delete);
        press(&mut app, KeyCode::Escape);
        assert_eq!(selected(&app).as_ref(), Some(&paths[1]));
        assert_eq!(row_path(&mut app, "Day 5"), paths[1]);

        // Delete a preceding row, then act on a remaining one.
        for (target, expected_label, expected_file) in [
            (&paths[0], "Twin · Day 1", "a.save"),
            (&paths[2], "Day 7", "c.save"),
            (&paths[3], "Unreadable save", "d.save"),
        ] {
            click_button(
                &mut app,
                |a| matches!(a, PickerAction::Delete(p) if p == target),
            );
            app.update();
            let prompt = prompt_text(&mut app);
            assert!(
                prompt.contains("Delete this save permanently?")
                    && prompt.contains(expected_label)
                    && prompt.contains(expected_file)
                    && !prompt.contains(&dir.0.to_string_lossy().into_owned()),
                "{prompt}"
            );
            click_button(
                &mut app,
                |a| matches!(a, PickerAction::Confirm(p) if p == target),
            );
            app.update();
            assert!(!target.exists());
            assert!(paths[1].exists());
            assert_eq!(row_path(&mut app, "Day 5"), paths[1]);
        }
    }

    /// The pane, and the whole displayed row of the selected file.
    fn pane_and_selected_row(app: &mut App) -> (Entity, Entity) {
        let selected = selected(app).expect("a selected save");
        let world = app.world_mut();
        let view = world
            .query::<&PickerView>()
            .single(world)
            .expect("one picker");
        (view.list, view.lookup[&selected].0.root)
    }

    fn assert_selection_in_view(app: &mut App) {
        let (pane, row) = pane_and_selected_row(app);
        assert_in_view(app, pane, row);
    }

    /// Press `key`, then draw the offset written after that frame's layout.
    fn tap(app: &mut App, key: KeyCode) {
        press(app, key);
        app.update();
    }

    fn offset(app: &mut App) -> f32 {
        let (pane, _) = pane_and_selected_row(app);
        app.world()
            .get::<ScrollPosition>(pane)
            .expect("pane scrolls")
            .0
            .y
    }

    fn set_pane_height(app: &mut App, height: f32) {
        let (pane, _) = pane_and_selected_row(app);
        app.world_mut()
            .get_mut::<Node>(pane)
            .expect("pane node")
            .max_height = px(height);
        app.update();
        app.update();
    }

    /// Put the pointer on the pane and turn the wheel toward the top.
    fn wheel_to_top(app: &mut App) {
        let (pane, _) = pane_and_selected_row(app);
        let center = app
            .world()
            .get::<UiGlobalTransform>(pane)
            .expect("placed")
            .translation;
        let world = app.world_mut();
        world
            .query::<&mut Window>()
            .single_mut(world)
            .expect("one window")
            .set_physical_cursor_position(Some(center.as_dvec2()));
        // Let the pane notice the pointer before the wheel turns.
        app.update();
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, 100.0);
        app.update();
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::ZERO;
        app.update();
    }

    fn picker_layout_app(host: GameState, size: UVec2, entries: Vec<SaveEntry>) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            bevy::transform::TransformPlugin,
        ))
        .init_asset::<Mesh>()
        .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
        .insert_state(host)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<AccumulatedMouseScroll>()
        .init_resource::<Keybinds>()
        .init_resource::<SaveSlot>()
        .init_resource::<RunSave>()
        .add_plugins(SavePickerPlugin);
        add_ui_layout(&mut app);
        let world = app.world_mut();
        world
            .query::<&mut Window>()
            .single_mut(world)
            .expect("one window")
            .resolution = bevy::window::WindowResolution::new(size.x, size.y);
        world
            .query::<&mut Camera>()
            .single_mut(world)
            .expect("one camera")
            .viewport = Some(bevy::camera::Viewport {
            physical_size: size,
            ..default()
        });
        world.resource_mut::<SaveSlot>().entries = entries;
        world.resource_mut::<SavePicker>().open();
        app.update();
        app.update();
        app
    }

    fn row_height(app: &mut App, path: &Path) -> f32 {
        let world = app.world_mut();
        let view = world
            .query::<&PickerView>()
            .single(world)
            .expect("one picker");
        let root = view.lookup[path].0.root;
        world.get::<ComputedNode>(root).expect("laid out").size().y
    }

    #[test]
    fn row_labels_fill_load_button_and_wrap_to_content_height() {
        for size in [UVec2::new(1280, 720), UVec2::new(640, 480)] {
            let dir = TestDirectory::new();
            let long_name = "Ada the long-winded wanderer ".repeat(4);
            let entries = vec![
                ("short.save", Some("Ada"), Some(0)),
                ("long.save", Some(long_name.as_str()), Some(1)),
                ("broken.save", None, None),
            ]
            .into_iter()
            .map(|(file, name, day)| {
                let path = dir.0.join(file);
                fs::write(&path, "unreadable").expect("write a save");
                SaveEntry {
                    path,
                    name: name.map(str::to_owned),
                    day,
                    modified: None,
                }
            })
            .collect::<Vec<_>>();
            let short_path = entries[0].path.clone();
            let long_path = entries[1].path.clone();
            let mut app = picker_layout_app(GameState::Title, size, entries);

            let rows: Vec<_> = {
                let world = app.world_mut();
                let view = world
                    .query::<&PickerView>()
                    .single(world)
                    .expect("one picker");
                view.rows.clone()
            };
            let world = app.world();
            for (path, handles) in &rows {
                let root = world.get::<ComputedNode>(handles.root).expect("root");
                let load = world.get::<ComputedNode>(handles.load).expect("load");
                let marker = world.get::<ComputedNode>(handles.marker).expect("marker");
                let label = world.get::<ComputedNode>(handles.label).expect("label");
                let text_info = world
                    .get::<bevy::text::TextLayoutInfo>(handles.label)
                    .expect("text layout");
                let root_xform = world
                    .get::<UiGlobalTransform>(handles.root)
                    .expect("root transform");
                let load_xform = world
                    .get::<UiGlobalTransform>(handles.load)
                    .expect("load transform");
                let marker_xform = world
                    .get::<UiGlobalTransform>(handles.marker)
                    .expect("marker transform");
                let label_xform = world
                    .get::<UiGlobalTransform>(handles.label)
                    .expect("label transform");
                let load_pad = load.padding();
                let label_left = label_xform.translation.x - label.size().x * 0.5;
                let label_right = label_xform.translation.x + label.size().x * 0.5;
                let marker_right = marker_xform.translation.x + marker.size().x * 0.5;
                let load_content_right =
                    load_xform.translation.x + load.size().x * 0.5 - load_pad.max_inset.x;
                assert!(label.size().x > 0.0, "{size} {path:?}: zero-width label");
                assert!(
                    label_left >= marker_right - 1.0,
                    "{size} {path:?}: label left {label_left} overlaps marker right {marker_right}"
                );
                assert!(
                    (label_right - load_content_right).abs() <= 1.0,
                    "{size} {path:?}: label right {label_right} != load inner right {load_content_right}"
                );
                assert!(
                    label.size().y <= text_info.size.y + 1.0,
                    "{size} {path:?}: label {} taller than text {}",
                    label.size().y,
                    text_info.size.y
                );
                let expected_row_height =
                    (text_info.size.y + load_pad.min_inset.y + load_pad.max_inset.y)
                        .max(SAVE_ROW_HEIGHT_PX);
                assert!(
                    root.size().y <= expected_row_height + 1.0,
                    "{size} {path:?}: row {} taller than needed {}",
                    root.size().y,
                    expected_row_height
                );
                let delete = world.get::<Children>(handles.root).expect("row buttons")[1];
                let delete_node = world.get::<ComputedNode>(delete).expect("delete");
                let delete_xform = world
                    .get::<UiGlobalTransform>(delete)
                    .expect("delete transform");
                let delete_right = delete_xform.translation.x + delete_node.size().x * 0.5;
                let root_right = root_xform.translation.x + root.size().x * 0.5;
                assert!(
                    delete_node.size().x > 0.0 && delete_right <= root_right + 1.0,
                    "{size} {path:?}: delete button overflows root ({delete_right} > {root_right})"
                );
            }
            let short_height = row_height(&mut app, &short_path);
            let long_height = row_height(&mut app, &long_path);
            assert!(
                (short_height - SAVE_ROW_HEIGHT_PX).abs() <= 1.0,
                "{size}: short row height {short_height} != {SAVE_ROW_HEIGHT_PX}"
            );
            assert!(
                long_height > short_height,
                "{size}: long row {long_height} did not grow past short row {short_height}"
            );
        }
    }

    #[test]
    fn wrapped_rows_stay_revealed_without_overriding_manual_scrolling() {
        let dir = TestDirectory::new();
        let entries: Vec<_> = (0..8)
            .map(|index| {
                let path = dir.0.join(format!("{index}.save"));
                fs::write(&path, "unreadable").expect("write a save");
                // Every other name wraps, so no row height predicts another.
                let name = format!(
                    "Ada {index} {}",
                    "the long-winded wanderer ".repeat(1 + index % 2 * 6)
                );
                SaveEntry {
                    path,
                    name: Some(name),
                    day: Some(u32::try_from(index).expect("index fits")),
                    modified: Some(
                        UNIX_EPOCH
                            + Duration::from_secs(
                                u64::try_from(index).expect("index fits") * 86_400,
                            ),
                    ),
                }
            })
            .collect();
        let expected_labels: Vec<_> = entries.iter().map(entry_label).collect();
        let paths: Vec<_> = entries.iter().map(|entry| entry.path.clone()).collect();
        let mut app = picker_layout_app(GameState::Title, UVec2::new(1280, 800), entries);
        let short_height = row_height(&mut app, &paths[0]);
        let tall_height = row_height(&mut app, &paths[1]);
        assert!(
            tall_height > short_height,
            "fixture must wrap odd rows ({tall_height} <= {short_height})"
        );
        // Keep the pane taller than the tallest wrapped row so every selected
        // row can fit whole, while still overflowing the full list.
        set_pane_height(&mut app, tall_height + short_height);

        for path in &paths[1..] {
            tap(&mut app, KeyCode::ArrowDown);
            assert_eq!(selected(&app).as_ref(), Some(path));
            assert_selection_in_view(&mut app);
        }
        assert!(offset(&mut app) > 0.0, "the fixture overflows its pane");
        for path in paths[..7].iter().rev() {
            tap(&mut app, KeyCode::ArrowUp);
            assert_eq!(selected(&app).as_ref(), Some(path));
            assert_selection_in_view(&mut app);
        }

        // A smaller viewport brings a shown selection back.
        for _ in 0..5 {
            tap(&mut app, KeyCode::ArrowDown);
        }
        set_pane_height(&mut app, tall_height + 10.0);
        assert_selection_in_view(&mut app);

        // The wheel's position survives idle frames, a cancelled Delete,
        // and a viewport change, until the keyboard moves again.
        let revealed = offset(&mut app);
        wheel_to_top(&mut app);
        let manual = offset(&mut app);
        assert!(manual < revealed, "the wheel moved the list");
        tap(&mut app, KeyCode::Delete);
        let prompt = prompt_text(&mut app);
        assert!(
            prompt.contains("Delete this save permanently?")
                && prompt.contains(&expected_labels[5])
                && prompt.contains("5.save")
                && !prompt.contains(&dir.0.to_string_lossy().into_owned()),
            "{prompt}"
        );
        tap(&mut app, KeyCode::Escape);
        set_pane_height(&mut app, tall_height + 20.0);
        assert_eq!(offset(&mut app), manual);
        assert_eq!(selected(&app).as_ref(), Some(&paths[5]));
        tap(&mut app, KeyCode::ArrowDown);
        assert_selection_in_view(&mut app);

        // The fallback after deleting the last save is revealed.
        tap(&mut app, KeyCode::ArrowDown);
        wheel_to_top(&mut app);
        tap(&mut app, KeyCode::Delete);
        let prompt = prompt_text(&mut app);
        assert!(
            prompt.contains("Delete this save permanently?")
                && prompt.contains(&expected_labels[7])
                && prompt.contains("7.save")
                && !prompt.contains(&dir.0.to_string_lossy().into_owned()),
            "{prompt}"
        );
        tap(&mut app, KeyCode::Enter);
        assert_eq!(selected(&app).as_ref(), Some(&paths[6]));
        assert_selection_in_view(&mut app);
        let (_, row) = pane_and_selected_row(&mut app);
        let load = app.world().get::<Children>(row).expect("row buttons")[0];
        assert!(matches!(
            app.world().get::<PickerAction>(load),
            Some(PickerAction::Load(path)) if *path == paths[6]
        ));
    }

    #[test]
    fn opening_picker_resets_previous_selection_and_errors() {
        let mut picker = SavePicker {
            open: false,
            selected: Some("old.save".into()),
            cursor: 3,
            confirming: Some("old.save".into()),
            pending: Some(PickerAction::Close),
            error: Some("old error".into()),
            steps: 2,
        };

        picker.open();

        assert!(picker.is_open());
        assert!(picker.selected.is_none());
        assert_eq!(picker.cursor, 0);
        assert!(picker.confirming.is_none());
        assert!(picker.pending.is_none());
        assert!(picker.error.is_none());
    }

    #[test]
    fn escape_closes_picker_without_resuming_paused_game() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<SaveSlot>()
            .init_resource::<RunSave>()
            .add_plugins(SavePickerPlugin);
        app.update();

        app.world_mut().resource_mut::<SavePicker>().open();
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();

        assert!(!app.world().resource::<SavePicker>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Paused
        );
    }

    #[test]
    fn picker_rows_show_each_saves_day_alongside_name_and_timestamp() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(GameState::Title)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<SaveSlot>()
            .init_resource::<RunSave>()
            .add_plugins(SavePickerPlugin);
        app.update();

        let leap_day = UNIX_EPOCH + Duration::from_secs(1_709_214_120);
        app.world_mut().resource_mut::<SaveSlot>().entries = vec![
            SaveEntry {
                path: "day-ten.save".into(),
                name: Some("Ada".into()),
                day: Some(9),
                modified: Some(leap_day),
            },
            SaveEntry {
                path: "day-two.save".into(),
                name: Some("Ben".into()),
                day: Some(1),
                modified: None,
            },
            SaveEntry {
                path: "latest.save".into(),
                name: Some("Max".into()),
                day: Some(u32::MAX),
                modified: Some(UNIX_EPOCH),
            },
            SaveEntry {
                path: "broken.save".into(),
                name: None,
                day: None,
                modified: Some(UNIX_EPOCH),
            },
        ];
        app.world_mut().resource_mut::<SavePicker>().open();
        app.update();

        let texts: Vec<String> = {
            let world = app.world_mut();
            let mut query = world.query::<&Text>();
            query
                .iter(world)
                .map(|text| text.0.clone())
                .collect::<Vec<_>>()
        };
        let row_for = |needle: &str| {
            texts
                .iter()
                .find(|text| text.contains(needle))
                .unwrap_or_else(|| panic!("no picker row containing {needle:?} in {texts:?}"))
                .clone()
        };

        // Each readable row carries its own saved day, whatever the others
        // hold, beside the existing name and timestamp (or its fallback).
        let day_ten = row_for("Ada");
        assert!(day_ten.contains("Day 10"), "{day_ten}");
        assert!(day_ten.contains(&format_time(Some(leap_day))), "{day_ten}");
        let day_two = row_for("Ben");
        assert!(day_two.contains("Day 2"), "{day_two}");
        assert!(day_two.contains("Unknown time"), "{day_two}");
        // The shared conversion stays safe across the whole stored range.
        let latest = row_for("Max");
        assert!(latest.contains("Day 4294967296"), "{latest}");
        // Unreadable saves invent no day.
        let unreadable = row_for("Unreadable save");
        assert!(!unreadable.contains("Day"), "{unreadable}");
    }

    #[test]
    fn timestamps_display_utc_dates_including_leap_days() {
        assert_eq!(format_time(Some(UNIX_EPOCH)), "1970-01-01 00:00 UTC");
        assert_eq!(
            format_time(Some(UNIX_EPOCH + Duration::from_secs(1_709_214_120))),
            "2024-02-29 13:42 UTC"
        );
        assert_eq!(format_time(None), "Unknown time");
    }
}
