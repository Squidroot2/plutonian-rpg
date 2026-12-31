//! Character creation: the first question of a new game, before the name.
//!
//! The screen edits a draft look over the traits a player may choose, shows
//! it on a live preview (see [`super::creation_preview`]), and writes
//! [`NewAppearance`] on confirmation. Back returns to the title menu; the
//! draft survives a trip forward to the name and back again, and Start
//! Game begins from the neutral look.
use super::{NameEntry, TitleCover, creation_preview, creation_view, profession::ProfessionPicker};
use crate::menu_input::MenuOwner;
use bevy::{input::ButtonInput, input::keyboard::KeyCode, prelude::*};
use plutonian_game::{
    GameState,
    content::{
        AppearanceChoices, BodyBuild, GrowthStyle, MarkingStyle, PLAYER_HEIGHTS, SurfaceRole,
    },
    controls::{Control, Keybinds},
    player::{NewAppearance, PlayerAppearance},
};
use strum::VariantArray;

/// How far one step of the Turn control rotates the preview, in radians.
pub(super) const TURN_STEP_RAD: f32 = std::f32::consts::FRAC_PI_6;

/// One trait, or the preview's rotation, as a row of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Height,
    Build,
    Colour(SurfaceRole),
    Growth,
    Marking,
    Turn,
}

/// Every row, top to bottom. Each colour follows the trait it belongs to.
pub const ROWS: [Row; 12] = [
    Row::Height,
    Row::Build,
    Row::Colour(SurfaceRole::Skin),
    Row::Colour(SurfaceRole::Phosphor),
    Row::Colour(SurfaceRole::Eyes),
    Row::Colour(SurfaceRole::Nacre),
    Row::Colour(SurfaceRole::Cloak),
    Row::Growth,
    Row::Colour(SurfaceRole::Growth),
    Row::Marking,
    Row::Colour(SurfaceRole::Marking),
    Row::Turn,
];

impl Row {
    pub fn label(self) -> &'static str {
        match self {
            Self::Height => "Height",
            Self::Build => "Build",
            Self::Colour(SurfaceRole::Skin) => "Skin",
            Self::Colour(SurfaceRole::Phosphor) => "Phosphor",
            Self::Colour(SurfaceRole::Eyes) => "Eyes",
            Self::Colour(SurfaceRole::Nacre) => "Nacre ridge",
            Self::Colour(SurfaceRole::Cloak) => "Cloak",
            Self::Colour(SurfaceRole::Growth) => "Growth colour",
            Self::Colour(SurfaceRole::Marking) => "Marking colour",
            Self::Growth => "Head growth",
            Self::Marking => "Marking",
            Self::Turn => "Turn",
        }
    }

    /// A growth or marking colour means nothing without that piece.
    pub fn available(self, draft: &AppearanceChoices) -> bool {
        match self {
            Self::Colour(SurfaceRole::Growth) => draft.growth.is_some(),
            Self::Colour(SurfaceRole::Marking) => draft.marking.is_some(),
            _ => true,
        }
    }

    /// The row to fall back to when this one becomes unavailable.
    fn owner(self) -> Self {
        match self {
            Self::Colour(SurfaceRole::Growth) => Self::Growth,
            Self::Colour(SurfaceRole::Marking) => Self::Marking,
            row => row,
        }
    }

    /// The chosen value's name, or `None` for a row without one.
    pub fn value(self, draft: &AppearanceChoices) -> Option<&'static str> {
        match self {
            Self::Height => Some(PLAYER_HEIGHTS[height_index(draft.scale)].name),
            Self::Build => Some(draft.build.name()),
            Self::Colour(role) => Some(role.swatches()[swatch_index(role, draft)].name),
            Self::Growth => Some(draft.growth.map_or(NONE_LABEL, GrowthStyle::name)),
            Self::Marking => Some(draft.marking.map_or(NONE_LABEL, MarkingStyle::name)),
            Self::Turn => None,
        }
    }
}

/// The name of the "none" choice for a growth or marking.
pub const NONE_LABEL: &str = "None";

/// The buttons under the rows, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub enum CreationButton {
    Randomize,
    Reset,
    Back,
    Confirm,
}

impl CreationButton {
    pub fn label(self) -> &'static str {
        match self {
            Self::Randomize => "Randomize",
            Self::Reset => "Reset",
            Self::Back => "Back",
            Self::Confirm => "Confirm",
        }
    }
}

/// The control the keyboard acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Row(Row),
    Button(CreationButton),
}

impl Default for Focus {
    fn default() -> Self {
        Self::Row(ROWS[0])
    }
}

/// One request from the keyboard or pointer, applied in [`process`].
#[derive(Clone, Copy, Debug, PartialEq, Component)]
pub enum CreationAction {
    Focus(Focus),
    /// Move a row's value one choice along, or turn the preview.
    Step(Row, isize),
    /// Give a surface one of its swatches, by index.
    Paint(SurfaceRole, usize),
    Press(CreationButton),
}

/// Directions the menu controls move the focus in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Nav {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Resource, Default)]
pub struct CharacterCreation {
    open: bool,
    draft: AppearanceChoices,
    focus: Focus,
    pending: Option<CreationAction>,
}

impl CharacterCreation {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The look being edited, before unused colours are dropped.
    pub fn draft(&self) -> &AppearanceChoices {
        &self.draft
    }

    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// Queue an action as the keyboard or a click would.
    pub fn request(&mut self, action: CreationAction) {
        self.pending = Some(action);
    }

    /// Begin a new game's creation from the neutral look.
    pub(super) fn start(&mut self) {
        *self = Self {
            open: true,
            ..default()
        };
    }

    /// Return from the name prompt with the draft and focus kept.
    pub(super) fn reopen(&mut self) {
        self.open = true;
        self.pending = None;
    }
}

pub(super) struct CreationPlugin;

impl Plugin for CreationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CharacterCreation>()
            .add_plugins(creation_preview::CreationPreviewPlugin)
            .add_systems(
                Update,
                (
                    process,
                    creation_view::render,
                    creation_view::focus_hovered,
                    creation_preview::sync(),
                    creation_view::refresh,
                )
                    .chain()
                    .run_if(in_state(GameState::Title)),
            );
    }
}

/// Keyboard input for the creation screen. Runs inside the title
/// navigation system, like the profession question, so scripted and
/// desktop input share one timing path. Reading through the `ResMut`
/// leaves idle frames without a change tick.
pub(super) fn handle_keys(
    bindings: &Keybinds,
    keys: &ButtonInput<KeyCode>,
    mut creation: ResMut<CharacterCreation>,
) {
    let pressed = |control| bindings.just_pressed(control, keys);
    let focus = creation.focus;
    let nav = |nav| CreationAction::Focus(move_focus(focus, nav, &creation.draft));
    let action = if keys.just_pressed(KeyCode::Escape) {
        CreationAction::Press(CreationButton::Back)
    } else if pressed(Control::MenuUp) {
        nav(Nav::Up)
    } else if pressed(Control::MenuDown) {
        nav(Nav::Down)
    } else if pressed(Control::MenuLeft) {
        match focus {
            Focus::Row(row) => CreationAction::Step(row, -1),
            Focus::Button(_) => nav(Nav::Left),
        }
    } else if pressed(Control::MenuRight) {
        match focus {
            Focus::Row(row) => CreationAction::Step(row, 1),
            Focus::Button(_) => nav(Nav::Right),
        }
    } else if pressed(Control::MenuAction) {
        match focus {
            Focus::Row(row) => CreationAction::Step(row, 1),
            Focus::Button(button) => CreationAction::Press(button),
        }
    } else {
        return;
    };
    creation.pending = Some(action);
}

/// Where the focus goes from `focus`. Rows run top to bottom, skipping
/// unavailable colours, and either end leads to Confirm; a button leads
/// back up to the nearest end of the rows, or along to its neighbours.
pub(super) fn move_focus(focus: Focus, nav: Nav, draft: &AppearanceChoices) -> Focus {
    let rows: Vec<Row> = ROWS
        .into_iter()
        .filter(|row| row.available(draft))
        .collect();
    let confirm = Focus::Button(CreationButton::Confirm);
    match (focus, nav) {
        (Focus::Row(row), Nav::Up | Nav::Down) => {
            let index = rows
                .iter()
                .position(|&other| other == row)
                .expect("the focused row is available");
            let next = if nav == Nav::Up {
                index.checked_sub(1)
            } else {
                Some(index + 1).filter(|&next| next < rows.len())
            };
            next.map_or(confirm, |next| Focus::Row(rows[next]))
        }
        (Focus::Row(_), Nav::Left | Nav::Right) => focus,
        (Focus::Button(_), Nav::Up) => Focus::Row(*rows.last().expect("some row is available")),
        (Focus::Button(_), Nav::Down) => Focus::Row(rows[0]),
        (Focus::Button(button), Nav::Left | Nav::Right) => {
            let buttons = CreationButton::VARIANTS;
            let index = buttons
                .iter()
                .position(|&other| other == button)
                .expect("every button is listed");
            let next = if nav == Nav::Left {
                index.saturating_sub(1)
            } else {
                (index + 1).min(buttons.len() - 1)
            };
            Focus::Button(buttons[next])
        }
    }
}

fn height_index(scale: f32) -> usize {
    PLAYER_HEIGHTS
        .iter()
        .position(|height| height.scale == scale)
        .or_else(|| {
            let native = AppearanceChoices::default().scale;
            PLAYER_HEIGHTS
                .iter()
                .position(|height| height.scale == native)
        })
        .expect("the native height is offered")
}

pub fn swatch_index(role: SurfaceRole, draft: &AppearanceChoices) -> usize {
    let tint = draft.tints.get(&role).copied();
    role.swatches()
        .iter()
        .position(|swatch| swatch.tint == tint)
        .unwrap_or(0)
}

/// `index` moved `direction` places around `len` choices.
fn cycle(index: usize, len: usize, direction: isize) -> usize {
    let len = isize::try_from(len).expect("choice counts fit in isize");
    let index = isize::try_from(index).expect("choice indices fit in isize");
    usize::try_from((index + direction).rem_euclid(len)).expect("remainder is non-negative")
}

/// `current` moved along "none" followed by every style.
fn cycle_optional<T: Copy + PartialEq>(
    all: &[T],
    current: Option<T>,
    direction: isize,
) -> Option<T> {
    let index = current.map_or(0, |style| {
        all.iter()
            .position(|&other| other == style)
            .expect("the current style is registered")
            + 1
    });
    optional(all, cycle(index, all.len() + 1, direction))
}

/// "None" at zero, then every style in order.
fn optional<T: Copy>(all: &[T], index: usize) -> Option<T> {
    index.checked_sub(1).map(|index| all[index])
}

/// Move one row's value `direction` choices along, wrapping at the ends.
pub fn step(draft: &mut AppearanceChoices, row: Row, direction: isize) {
    match row {
        Row::Height => {
            let index = cycle(height_index(draft.scale), PLAYER_HEIGHTS.len(), direction);
            draft.scale = PLAYER_HEIGHTS[index].scale;
        }
        Row::Build => {
            let builds = BodyBuild::ALL;
            let index = builds
                .iter()
                .position(|&build| build == draft.build)
                .expect("the current build is registered");
            draft.build = builds[cycle(index, builds.len(), direction)];
        }
        Row::Colour(role) => {
            let swatches = role.swatches();
            let index = cycle(swatch_index(role, draft), swatches.len(), direction);
            draft.paint(role, &swatches[index]);
        }
        Row::Growth => draft.growth = cycle_optional(GrowthStyle::ALL, draft.growth, direction),
        Row::Marking => draft.marking = cycle_optional(MarkingStyle::ALL, draft.marking, direction),
        Row::Turn => {}
    }
}

/// A look drawn only from the offered choices. `pick(n)` returns an index
/// below `n`; the caller owns the randomness.
pub fn randomized(mut pick: impl FnMut(usize) -> usize) -> AppearanceChoices {
    let mut choices = AppearanceChoices {
        scale: PLAYER_HEIGHTS[pick(PLAYER_HEIGHTS.len())].scale,
        build: BodyBuild::ALL[pick(BodyBuild::ALL.len())],
        growth: optional(GrowthStyle::ALL, pick(GrowthStyle::ALL.len() + 1)),
        marking: optional(MarkingStyle::ALL, pick(MarkingStyle::ALL.len() + 1)),
        ..default()
    };
    for role in SurfaceRole::ALL {
        if Row::Colour(role).available(&choices) {
            let swatches = role.swatches();
            choices.paint(role, &swatches[pick(swatches.len())]);
        }
    }
    choices
}

/// The draft as the player will wear it: a colour kept for a growth or
/// marking that is no longer chosen is dropped.
pub fn finished(draft: &AppearanceChoices) -> AppearanceChoices {
    let mut choices = draft.clone();
    for role in [SurfaceRole::Growth, SurfaceRole::Marking] {
        if !Row::Colour(role).available(&choices) {
            choices.tints.remove(&role);
        }
    }
    choices
}

fn process(
    mut creation: ResMut<CharacterCreation>,
    mut entry: ResMut<NameEntry>,
    mut appearance: ResMut<NewAppearance>,
    keys: Res<ButtonInput<KeyCode>>,
    mut turntables: Query<&mut Transform, With<creation_preview::CreationTurntable>>,
    profession: Res<ProfessionPicker>,
    cover: TitleCover,
    next: Res<NextState<GameState>>,
) {
    // Check before taking so an idle screen never marks the resource changed.
    if creation.pending.is_none() {
        return;
    }
    let Some(action) = creation.pending.take() else {
        return;
    };
    // The screen may have been left or covered since the action was queued.
    if cover.owner(&next, (&entry, &creation, &profession)) != MenuOwner::Creation {
        return;
    }
    match action {
        CreationAction::Focus(focus) => {
            if let Focus::Row(row) = focus
                && !row.available(&creation.draft)
            {
                return;
            }
            creation.focus = focus;
        }
        CreationAction::Step(Row::Turn, direction) => {
            creation.focus = Focus::Row(Row::Turn);
            let turn = TURN_STEP_RAD * f32::from(i8::try_from(direction.signum()).expect("a sign"));
            for mut transform in &mut turntables {
                transform.rotate_y(turn);
            }
        }
        CreationAction::Step(row, direction) => {
            if row.available(&creation.draft) {
                creation.focus = Focus::Row(row);
                step(&mut creation.draft, row, direction);
            }
        }
        CreationAction::Paint(role, index) => {
            let row = Row::Colour(role);
            if row.available(&creation.draft)
                && let Some(swatch) = role.swatches().get(index)
            {
                creation.focus = Focus::Row(row);
                creation.draft.paint(role, swatch);
            }
        }
        CreationAction::Press(button) => {
            creation.focus = Focus::Button(button);
            press(&mut creation, button, &mut entry, &mut appearance, &keys);
        }
    }
    if let Focus::Row(row) = creation.focus
        && !row.available(&creation.draft)
    {
        creation.focus = Focus::Row(row.owner());
    }
}

fn press(
    creation: &mut CharacterCreation,
    button: CreationButton,
    entry: &mut NameEntry,
    appearance: &mut NewAppearance,
    keys: &ButtonInput<KeyCode>,
) {
    match button {
        CreationButton::Randomize => creation.draft = randomized(|count| fastrand::usize(..count)),
        CreationButton::Reset => creation.draft = AppearanceChoices::default(),
        CreationButton::Back => creation.open = false,
        CreationButton::Confirm => {
            appearance.0 = PlayerAppearance::new(finished(&creation.draft))
                .expect("every offered choice makes a valid player look");
            creation.open = false;
            entry.open_after(keys);
        }
    }
}

/// Queue the clicked control's action.
pub(super) fn click(
    event: On<PointerClick>,
    actions: Query<&CreationAction>,
    mut creation: ResMut<CharacterCreation>,
    entry: Res<NameEntry>,
    profession: Res<ProfessionPicker>,
    cover: TitleCover,
    next: Res<NextState<GameState>>,
) {
    if event.button == PointerButton::Primary
        && cover.owner(&next, (&entry, &creation, &profession)) == MenuOwner::Creation
        && let Ok(&action) = actions.get(event.entity)
    {
        creation.pending = Some(action);
    }
}

/// Accept the open screen's draft as a click on Confirm would.
#[cfg(test)]
pub(crate) fn confirm_for_test(app: &mut App) {
    let mut creation = app.world_mut().resource_mut::<CharacterCreation>();
    assert!(creation.is_open(), "Start Game opens character creation");
    creation.request(CreationAction::Press(CreationButton::Confirm));
    app.update();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_steps_both_ways_through_each_offered_choice_and_wraps() {
        for row in ROWS.into_iter().filter(|&row| row != Row::Turn) {
            let mut draft = AppearanceChoices {
                growth: Some(GrowthStyle::ALL[0]),
                marking: Some(MarkingStyle::ALL[0]),
                ..default()
            };
            let start = draft.clone();
            let mut seen = vec![row.value(&draft)];
            loop {
                step(&mut draft, row, 1);
                if draft == start {
                    break;
                }
                assert!(!seen.contains(&row.value(&draft)), "{row:?} repeats");
                seen.push(row.value(&draft));
            }
            let offered = match row {
                Row::Height => PLAYER_HEIGHTS.len(),
                Row::Build => BodyBuild::ALL.len(),
                Row::Colour(role) => role.swatches().len(),
                Row::Growth => GrowthStyle::ALL.len() + 1,
                Row::Marking => MarkingStyle::ALL.len() + 1,
                Row::Turn => unreachable!("filtered out"),
            };
            assert_eq!(seen.len(), offered, "{row:?} offers every choice once");
            step(&mut draft, row, -1);
            step(&mut draft, row, 1);
            assert_eq!(draft, start, "{row:?} steps back the way it came");
            PlayerAppearance::new(finished(&draft)).expect("a valid look");
        }
    }

    #[test]
    fn randomize_draws_only_offered_choices_and_drops_unused_colours() {
        // Each picker always answers the same end of every range.
        for pick in [|_: usize| 0, |count: usize| count - 1] {
            let choices = randomized(pick);
            PlayerAppearance::new(choices.clone()).expect("a valid look");
            assert!(PLAYER_HEIGHTS.iter().any(|h| h.scale == choices.scale));
            for role in SurfaceRole::ALL {
                let tint = choices.tints.get(&role).copied();
                let swatches = role.swatches();
                if Row::Colour(role).available(&choices) {
                    assert_eq!(tint, swatches[pick(swatches.len())].tint, "{role:?}");
                } else {
                    assert_eq!(tint, None, "{role:?} has no piece to colour");
                }
            }
        }
        assert_eq!(randomized(|_| 0).growth, None, "none is a choice");
        assert!(randomized(|count| count - 1).growth.is_some());
    }

    #[test]
    fn focus_skips_unavailable_colours_and_wraps_through_confirm() {
        let bare = AppearanceChoices::default();
        let confirm = Focus::Button(CreationButton::Confirm);
        let mut focus = Focus::default();
        let mut visited = vec![focus];
        loop {
            focus = move_focus(focus, Nav::Down, &bare);
            if focus == confirm {
                break;
            }
            visited.push(focus);
        }
        let expected: Vec<Focus> = ROWS
            .into_iter()
            .filter(|row| row.available(&bare))
            .map(Focus::Row)
            .collect();
        assert_eq!(visited, expected);
        assert_eq!(move_focus(Focus::default(), Nav::Up, &bare), confirm);
        assert_eq!(
            move_focus(confirm, Nav::Up, &bare),
            Focus::Row(*ROWS.last().expect("rows"))
        );
        assert_eq!(move_focus(confirm, Nav::Down, &bare), Focus::default());

        let worn = AppearanceChoices {
            growth: Some(GrowthStyle::ALL[0]),
            ..default()
        };
        assert_eq!(
            move_focus(Focus::Row(Row::Growth), Nav::Down, &worn),
            Focus::Row(Row::Colour(SurfaceRole::Growth))
        );
        let mut focus = confirm;
        for _ in CreationButton::VARIANTS {
            focus = move_focus(focus, Nav::Left, &bare);
        }
        assert_eq!(focus, Focus::Button(CreationButton::VARIANTS[0]));
        assert_eq!(
            move_focus(Focus::Row(Row::Build), Nav::Left, &bare),
            Focus::Row(Row::Build),
            "left and right change a row's value instead"
        );
    }
}
