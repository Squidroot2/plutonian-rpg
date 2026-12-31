use super::TitleInput;
use crate::{
    menu_input::{HostMenu, MenuOwner, host_owner},
    menu_ui::{modal_overlay, scroll_hovered},
    settings::SettingsMenu,
};
use az::CheckedAs;
use bevy::{
    ecs::system::SystemParam,
    input::{InputSystems, mouse::AccumulatedMouseScroll},
    prelude::*,
    ui::RelativeCursorPosition,
};
use plutonian_game::{
    GameState,
    content::SaveCatalogResources,
    controls::{Control, Keybinds, binding_labels},
    pause::PauseInputSystems,
    save::{PlutonianDate, RunSave, SaveEntry, SaveSlot},
};
use std::{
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

#[derive(Component)]
struct PickerScreen;
#[derive(Component)]
struct PickerPane;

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
                (process, render, scroll).chain().run_if(in_picker_state),
            )
            .add_systems(OnExit(GameState::Title), close_picker)
            .add_systems(
                OnExit(GameState::Paused),
                (close_picker, despawn_picker_screen),
            );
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

fn despawn_picker_screen(mut commands: Commands, screens: Query<Entity, With<PickerScreen>>) {
    for screen in &screens {
        commands.entity(screen).despawn();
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
        PickerAction::Select(path) => picker.selected = Some(path),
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
            if let Some(index) = position(&slot.entries, &path)
                && let Err(error) = slot.delete(index)
            {
                picker.error = Some(format!("Could not delete save: {error}"));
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

fn render(
    mut commands: Commands,
    bindings: Res<Keybinds>,
    picker: Res<SavePicker>,
    slot: Res<SaveSlot>,
    screens: Query<Entity, With<PickerScreen>>,
) {
    if !picker.is_changed() && !slot.is_changed() {
        return;
    }
    for entity in &screens {
        commands.entity(entity).despawn();
    }
    if !picker.open {
        return;
    }
    commands
        .spawn((
            PickerScreen,
            DespawnOnExit(GameState::Title),
            modal_overlay(),
        ))
        .with_children(|overlay| {
            overlay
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
                .with_children(|panel| {
                    panel.spawn((
                        Text::new("Load Game"),
                        TextFont {
                            font_size: 28.0.into(),
                            ..default()
                        },
                    ));
                    panel
                        .spawn((
                            PickerPane,
                            ScrollPosition(Vec2::new(
                                0.0,
                                // CheckedAs checks range, not precision; save slot counts are below 2^24.
                                picker
                                    .cursor
                                    .checked_as::<f32>()
                                    .expect("selected row is within the small save slot list")
                                    * SAVE_ROW_HEIGHT_PX,
                            )),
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
                        .with_children(|list| {
                            for entry in &slot.entries {
                                // Minimum height: a label that wraps at compact
                                // widths grows the row instead of clipping.
                                list.spawn((Node {
                                    min_height: px(SAVE_ROW_HEIGHT_PX),
                                    flex_direction: FlexDirection::Row,
                                    column_gap: px(8),
                                    flex_shrink: 0.0,
                                    ..default()
                                },))
                                    .with_children(|row| {
                                        let label = entry_label(
                                            picker.selected.as_ref() == Some(&entry.path),
                                            entry,
                                        );
                                        row_button(
                                            row,
                                            &label,
                                            PickerAction::Load(entry.path.clone()),
                                            entry.name.is_some(),
                                            true,
                                        );
                                        row_button(
                                            row,
                                            "Delete",
                                            PickerAction::Delete(entry.path.clone()),
                                            true,
                                            false,
                                        );
                                    });
                            }
                        });
                    if let Some(error) = &picker.error {
                        panel.spawn((
                            Text::new(error.clone()),
                            TextColor(Color::srgb(1.0, 0.6, 0.5)),
                        ));
                    }
                    if let Some(target) = &picker.confirming {
                        panel.spawn(Text::new("Delete this save permanently?"));
                        panel
                            .spawn(Node {
                                column_gap: px(10),
                                ..default()
                            })
                            .with_children(|row| {
                                let confirm = PickerAction::Confirm(target.clone());
                                row_button(row, "Delete", confirm, true, false);
                                row_button(row, "Cancel", PickerAction::Cancel, true, false);
                            });
                    } else {
                        panel.spawn(Text::new(format!(
                            "{} load · Delete removes · Esc closes",
                            binding_labels(&bindings, Control::MenuAction)
                        )));
                        row_button(panel, "Back", PickerAction::Close, true, false);
                    }
                });
        });
}

fn row_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    action: PickerAction,
    enabled: bool,
    grow: bool,
) {
    parent
        .spawn((
            BackgroundColor(Color::srgb(0.10, 0.18, 0.27)),
            action,
            Node {
                flex_grow: if grow { 1.0 } else { 0.0 },
                min_height: px(36),
                padding: UiRect::all(px(8)),
                ..default()
            },
            if enabled {
                Pickable::default()
            } else {
                Pickable::IGNORE
            },
        ))
        .observe(click)
        .with_children(|button| {
            button.spawn((
                Text::new(label),
                TextColor(if enabled {
                    Color::WHITE
                } else {
                    Color::srgb(0.5, 0.5, 0.5)
                }),
                Pickable::IGNORE,
            ));
        });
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

fn scroll(
    wheel: Option<Res<AccumulatedMouseScroll>>,
    picker: Res<SavePicker>,
    mut panes: Query<
        (&ComputedNode, &RelativeCursorPosition, &mut ScrollPosition),
        With<PickerPane>,
    >,
) {
    // The delete prompt covers the list, so the list does not scroll behind it.
    if picker.confirming.is_some() {
        return;
    }
    if let Some(wheel) = wheel {
        for (node, cursor, mut position) in &mut panes {
            scroll_hovered(wheel.delta.y, cursor, node, &mut position);
        }
    }
}

/// One picker row: the entry's own saved day (when readable) beside its
/// name and filesystem timestamp. The day comes from the checkpoint file,
/// never from the active run's clock.
fn entry_label(selected: bool, entry: &SaveEntry) -> String {
    let name = entry.name.as_deref().unwrap_or("Unreadable save");
    let day = entry.day.map_or_else(String::new, |day| {
        format!(" · Day {}", PlutonianDate::from_day(day).day_number)
    });
    format!(
        "{}{name}{day}  —  {}",
        if selected { "› " } else { "  " },
        format_time(entry.modified)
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

    #[test]
    fn opening_picker_resets_previous_selection_and_errors() {
        let mut picker = SavePicker {
            open: false,
            selected: Some("old.save".into()),
            cursor: 3,
            confirming: Some("old.save".into()),
            pending: Some(PickerAction::Close),
            error: Some("old error".into()),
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
