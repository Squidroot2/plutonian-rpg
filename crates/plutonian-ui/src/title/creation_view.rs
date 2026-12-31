//! The character creation screen's layout and styling.
//!
//! Spawned once per visit so hit targets stay put as values change, and
//! restyled in place from [`CharacterCreation`] whenever it changes.
use super::{NameEntry, TitleCover};
use super::{
    creation::{
        self, CharacterCreation, CreationAction, CreationButton, Focus, ROWS, Row, swatch_index,
    },
    creation_preview,
    profession::ProfessionPicker,
};
use crate::{menu_input::MenuOwner, menu_ui, model_stage};
use bevy::prelude::*;
use plutonian_game::{GameState, content::SurfaceRole};
use strum::VariantArray;

const HEADING_SIZE_VMIN: f32 = 4.2;
const TEXT_SIZE_VMIN: f32 = 2.2;
const HINT_SIZE_VMIN: f32 = 1.8;
const ROW_HEIGHT_VMIN: f32 = 4.6;
const ROW_GAP_VMIN: f32 = 0.6;
const LABEL_WIDTH_PERCENT: f32 = 32.0;
const ARROW_WIDTH_VMIN: f32 = 4.0;
const CHIP_SIZE_VMIN: f32 = 3.2;
const CHIP_GAP_VMIN: f32 = 0.8;
/// The preview's share of the window height. Its width follows from the
/// render target's aspect ratio, capped so a narrow window keeps the panel.
const PREVIEW_HEIGHT_VH: f32 = 72.0;
const PREVIEW_MAX_WIDTH_VW: f32 = 40.0;
const PANEL_WIDTH_VMIN: f32 = 62.0;
const PANEL_MAX_WIDTH_VW: f32 = 54.0;
/// Shown by a colour row whose piece is not worn.
const DISABLED_TEXT: Color = Color::srgb(0.42, 0.48, 0.54);
const TEXT: Color = Color::srgb(0.87, 0.92, 0.96);

#[derive(Component)]
pub struct CreationScreen;

/// What hovering this entity focuses.
#[derive(Component, Clone, Copy)]
pub struct FocusTarget(pub Focus);

/// The value shown by one row.
#[derive(Component)]
pub struct ValueText(pub Row);

/// One colour on a colour row.
#[derive(Component)]
pub struct Chip {
    pub role: SurfaceRole,
    pub index: usize,
}

#[derive(Component)]
pub struct RowLabel(pub Row);

/// A row's step button, which keeps its own fill when the row restyles.
#[derive(Component)]
pub struct Arrow;

/// Spawn the screen and its preview stage once per visit, and despawn both
/// when it closes, so the render target goes with them.
pub(super) fn render(
    mut commands: Commands,
    creation: Res<CharacterCreation>,
    screens: Query<Entity, Or<(With<CreationScreen>, With<creation_preview::CreationStage>)>>,
    images: Option<ResMut<Assets<Image>>>,
) {
    if !creation.is_open() {
        for entity in &screens {
            commands.entity(entity).despawn();
        }
        return;
    }
    let Some(mut images) = images else {
        return;
    };
    if !screens.is_empty() {
        return;
    }
    let image = model_stage::render_target(&mut images, creation_preview::texture_size());
    creation_preview::spawn_stage(&mut commands, &image);
    commands
        .spawn((
            CreationScreen,
            DespawnOnExit(GameState::Title),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: vmin(1.7),
                ..default()
            },
            BackgroundColor(Color::srgb(0.02, 0.04, 0.065)),
        ))
        .with_children(|screen| {
            screen.spawn((
                Text::new("How do you look?"),
                TextFont::from_font_size(FontSize::VMin(HEADING_SIZE_VMIN)),
                TextColor(Color::WHITE),
            ));
            screen
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: vmin(3.0),
                    max_width: percent(96),
                    ..default()
                })
                .with_children(|body| {
                    spawn_preview(body, image);
                    spawn_panel(body);
                });
        });
}

fn spawn_preview(body: &mut ChildSpawnerCommands, image: Handle<Image>) {
    body.spawn(Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: vmin(1.0),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|column| {
        column
            .spawn((
                creation_preview::PreviewFrame,
                ImageNode::new(image).with_mode(NodeImageMode::Stretch),
                Node {
                    height: vh(PREVIEW_HEIGHT_VH),
                    max_width: vw(PREVIEW_MAX_WIDTH_VW),
                    aspect_ratio: Some(creation_preview::aspect_ratio()),
                    flex_shrink: 0.0,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(4)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BorderColor::all(menu_ui::MENU_IDLE_BORDER),
            ))
            .observe(creation_preview::drag_turn)
            .with_child((
                creation_preview::PreviewStatus,
                Text::default(),
                TextFont::from_font_size(FontSize::VMin(TEXT_SIZE_VMIN)),
                TextColor(TEXT),
                TextLayout::justify(Justify::Center),
                Node {
                    max_width: percent(86),
                    ..default()
                },
                Pickable::IGNORE,
            ));
        column.spawn((
            Text::new("Drag the preview to turn"),
            TextFont::from_font_size(FontSize::VMin(HINT_SIZE_VMIN)),
            TextColor(DISABLED_TEXT),
            Pickable::IGNORE,
        ));
    });
}

fn spawn_panel(body: &mut ChildSpawnerCommands) {
    body.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: vmin(ROW_GAP_VMIN),
        width: vmin(PANEL_WIDTH_VMIN),
        max_width: vw(PANEL_MAX_WIDTH_VW),
        ..default()
    })
    .with_children(|panel| {
        for row in ROWS {
            spawn_row(panel, row);
        }
        panel
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::SpaceBetween,
                row_gap: vmin(ROW_GAP_VMIN),
                column_gap: vmin(ROW_GAP_VMIN),
                margin: UiRect::top(vmin(1.2)),
                ..default()
            })
            .with_children(|buttons| {
                for &button in CreationButton::VARIANTS {
                    spawn_button(buttons, button);
                }
            });
    });
}

fn bordered(node: Node) -> impl Bundle {
    (
        Node {
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(3)),
            ..node
        },
        BackgroundColor(menu_ui::IDLE),
        BorderColor::all(menu_ui::MENU_IDLE_BORDER),
    )
}

fn spawn_row(panel: &mut ChildSpawnerCommands, row: Row) {
    let focus = FocusTarget(Focus::Row(row));
    panel
        .spawn((
            focus,
            bordered(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                min_height: vmin(ROW_HEIGHT_VMIN),
                padding: UiRect::horizontal(vmin(1.2)),
                ..default()
            }),
        ))
        .with_children(|line| {
            line.spawn((
                RowLabel(row),
                Text::new(row.label()),
                TextFont::from_font_size(FontSize::VMin(TEXT_SIZE_VMIN)),
                TextColor(TEXT),
                Node {
                    width: percent(LABEL_WIDTH_PERCENT),
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
            match row {
                Row::Colour(role) => spawn_chips(line, role, focus),
                _ => spawn_stepper(line, row, focus),
            }
        });
}

fn spawn_stepper(line: &mut ChildSpawnerCommands, row: Row, focus: FocusTarget) {
    let arrow = |line: &mut ChildSpawnerCommands, glyph: &'static str, direction: isize| {
        line.spawn((
            focus,
            Arrow,
            CreationAction::Step(row, direction),
            Node {
                width: vmin(ARROW_WIDTH_VMIN),
                height: vmin(ROW_HEIGHT_VMIN - 1.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(menu_ui::BUTTON),
        ))
        .observe(creation::click)
        .with_child((
            Text::new(glyph),
            TextFont::from_font_size(FontSize::VMin(TEXT_SIZE_VMIN)),
            TextColor(TEXT),
            Pickable::IGNORE,
        ));
    };
    arrow(line, "<", -1);
    line.spawn((
        ValueText(row),
        Text::default(),
        TextFont::from_font_size(FontSize::VMin(TEXT_SIZE_VMIN)),
        TextColor(TEXT),
        TextLayout::justify(Justify::Center),
        Node {
            flex_grow: 1.0,
            ..default()
        },
        Pickable::IGNORE,
    ));
    arrow(line, ">", 1);
}

fn spawn_chips(line: &mut ChildSpawnerCommands, role: SurfaceRole, focus: FocusTarget) {
    line.spawn((
        Node {
            flex_direction: FlexDirection::Row,
            column_gap: vmin(CHIP_GAP_VMIN),
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(|chips| {
        for (index, swatch) in role.swatches().iter().enumerate() {
            let colour = swatch.tint.map_or(Color::NONE, |[red, green, blue]| {
                Color::srgb(red, green, blue)
            });
            chips
                .spawn((
                    focus,
                    Chip { role, index },
                    CreationAction::Paint(role, index),
                    Node {
                        width: vmin(CHIP_SIZE_VMIN),
                        height: vmin(CHIP_SIZE_VMIN),
                        border: UiRect::all(px(2)),
                        border_radius: BorderRadius::all(px(3)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(colour),
                    BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                ))
                .observe(creation::click)
                .with_children(|chip| {
                    // The authored colour depends on the material, so
                    // its chip shows a mark instead of a fill.
                    if swatch.tint.is_none() {
                        chip.spawn((
                            Node {
                                width: percent(40),
                                height: percent(40),
                                ..default()
                            },
                            UiTransform::from_rotation(Rot2::degrees(45.0)),
                            BackgroundColor(menu_ui::MENU_IDLE_BORDER),
                            Pickable::IGNORE,
                        ));
                    }
                });
        }
    });
    line.spawn((
        ValueText(Row::Colour(role)),
        Text::default(),
        TextFont::from_font_size(FontSize::VMin(TEXT_SIZE_VMIN)),
        TextColor(TEXT),
        TextLayout::justify(Justify::Center),
        Node {
            flex_grow: 1.0,
            margin: UiRect::left(vmin(1.0)),
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn spawn_button(buttons: &mut ChildSpawnerCommands, button: CreationButton) {
    buttons
        .spawn((
            FocusTarget(Focus::Button(button)),
            CreationAction::Press(button),
            bordered(Node {
                flex_grow: 1.0,
                justify_content: JustifyContent::Center,
                padding: UiRect::axes(vmin(1.6), vmin(0.9)),
                ..default()
            }),
        ))
        .observe(creation::click)
        .with_child((
            Text::new(button.label()),
            TextFont::from_font_size(FontSize::VMin(TEXT_SIZE_VMIN)),
            TextColor(Color::WHITE),
            Pickable::IGNORE,
        ));
}

/// Pointer movement over a control focuses it, as on the other menus.
pub(super) fn focus_hovered(
    mut pointer: menu_ui::MenuPointer,
    mut creation: ResMut<CharacterCreation>,
    targets: Query<&FocusTarget>,
    entry: Res<NameEntry>,
    profession: Res<ProfessionPicker>,
    cover: TitleCover,
    next: Res<NextState<GameState>>,
) {
    let target = pointer.target(|entity| targets.get(entity).ok().map(|target| target.0));
    if let Some(focus) = target
        && cover.owner(&next, (&entry, &creation, &profession)) == MenuOwner::Creation
        && focus != creation.focus()
    {
        creation.request(CreationAction::Focus(focus));
    }
}

/// Restyle the existing controls after the draft or focus changes.
pub(super) fn refresh(
    creation: Res<CharacterCreation>,
    mut values: Query<(&ValueText, &mut Text, &mut TextColor), Without<RowLabel>>,
    mut labels: Query<(&RowLabel, &mut TextColor), Without<ValueText>>,
    mut targets: Query<
        (
            &FocusTarget,
            Option<&Chip>,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        Without<Arrow>,
    >,
) {
    if !creation.is_changed() || !creation.is_open() {
        return;
    }
    let draft = creation.draft();
    let shade = |row: Row| {
        if row.available(draft) {
            TEXT
        } else {
            DISABLED_TEXT
        }
    };
    for (value, mut text, mut colour) in &mut values {
        let shown = if value.0.available(draft) {
            value.0.value(draft).unwrap_or_default()
        } else {
            creation::NONE_LABEL
        };
        if text.0 != shown {
            text.0 = shown.into();
        }
        colour.set_if_neq(TextColor(shade(value.0)));
    }
    for (label, mut colour) in &mut labels {
        colour.set_if_neq(TextColor(shade(label.0)));
    }
    for (target, chip, mut background, mut border) in &mut targets {
        let focused = target.0 == creation.focus();
        let outline = |on| {
            BorderColor::all(if on {
                menu_ui::MENU_SELECTED_BORDER
            } else {
                menu_ui::MENU_IDLE_BORDER
            })
        };
        match (target.0, chip) {
            (Focus::Row(Row::Colour(role)), Some(chip)) => {
                let available = Row::Colour(role).available(draft);
                let chosen = available && chip.index == swatch_index(role, draft);
                border.set_if_neq(outline(chosen));
                let fill =
                    role.swatches()[chip.index]
                        .tint
                        .map_or(Color::NONE, |[red, green, blue]| {
                            Color::srgba(red, green, blue, if available { 1.0 } else { 0.25 })
                        });
                background.set_if_neq(BackgroundColor(fill));
            }
            (Focus::Row(_), None) | (Focus::Button(_), _) => {
                background.set_if_neq(BackgroundColor(if focused {
                    menu_ui::SELECTED
                } else {
                    menu_ui::IDLE
                }));
                border.set_if_neq(outline(focused));
            }
            (Focus::Row(_), Some(_)) => {}
        }
    }
}
