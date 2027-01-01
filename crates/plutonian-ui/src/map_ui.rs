use super::{compass_plane, menu_ui, styled_text, text_style};
use bevy::prelude::*;
use plutonian_game::player_menu::{MenuTab, PlayerMenu};
use plutonian_game::{
    content::{Areas, LandmarkKind, LocationDefinition, Locations, SheetBorder},
    experience::{DiscoveredLocations, LastDiscovery, VisitedAreas},
    player::Player,
    save::{PlutonianDate, RespawnClock, Weekday},
    world::AreaId,
};
use strum::VariantArray;

const CHART: Color = Color::srgb(0.035, 0.078, 0.102);
const RULE: Color = Color::srgb(0.21, 0.35, 0.41);
const BEACON: Color = Color::srgb(0.99, 0.77, 0.39);
const HATCH: Color = Color::srgb(0.87, 0.64, 0.94);
const ESCARPMENT: Color = Color::srgb(0.34, 0.53, 0.61);
const BORDER: Color = Color::srgb(0.55, 0.89, 0.72);
const ESCARPMENT_WIDTH_PX: f32 = 2.0;
pub(super) const PIN: Color = Color::srgb(0.88, 0.96, 1.0);
const INACTIVE_WEEKDAY_TEXT: Color = Color::srgb(0.62, 0.72, 0.78);
const CHART_INSET_PX: Vec2 = Vec2::new(30.0, 22.0);
const LABEL_WIDTH_PX: f32 = 128.0;
const LABEL_GAP_PX: f32 = 12.0;
const LABEL_HEIGHT_PX: f32 = 18.0;
const BORDER_GLYPH_PX: f32 = 9.0;
const BORDER_MARK_PX: Vec2 = Vec2::new(LABEL_WIDTH_PX, LABEL_HEIGHT_PX + BORDER_GLYPH_PX);
const INTERIOR_INDENT_PX: f32 = 10.0;

#[derive(Component)]
pub struct DateText;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekdayChip(pub Weekday);

/// The map's drawing surface, holding the Area whose sheet it shows.
#[derive(Component, Clone, Copy)]
pub struct MapSheet(pub AreaId);

/// A control that turns the map to an Area's sheet:
/// an entry in the sheet list, or a border mark on the sheet itself.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetLink(pub AreaId);

/// Names the sheet on show.
#[derive(Component)]
pub(super) struct SheetTitle;

/// The known sheets, each with its discovered interiors beneath it.
#[derive(Component)]
pub struct SheetList;

/// The map key's border row, shown once there is a border mark to explain
/// so that a new game's key does not hint at other sheets.
#[derive(Component)]
pub(super) struct BorderKey;

#[derive(Component)]
pub(super) struct LastDiscoveredText;

pub(super) fn spawn(page: &mut ChildSpawnerCommands) {
    page.spawn((
        Node {
            min_width: px(0),
            flex_grow: 1.0,
            border: UiRect::all(px(1)),
            ..menu_ui::column()
        },
        BackgroundColor(CHART),
        BorderColor::all(RULE),
    ))
    .with_children(|panel| {
        spawn_calendar(panel);
        spawn_sheet(panel);
        panel.spawn((
            LastDiscoveredText,
            Text::default(),
            text_style(15.0),
            Node {
                min_height: px(28),
                padding: UiRect::horizontal(px(12)),
                ..default()
            },
        ));
    });
    page.spawn(menu_ui::scroll_pane(MenuTab::Map, px(156)))
        .with_children(|sidebar| {
            sidebar.spawn((Text::new("MAP KEY"), text_style(14.0)));
            for (glyph, label) in [
                (Glyph::Beacon, "Beacon"),
                (Glyph::Hatch, "Hatch"),
                (Glyph::Escarpment, "Escarpment"),
                (Glyph::Pin, "Discovered"),
            ] {
                spawn_key_row(sidebar, glyph, label);
            }
            sidebar
                .spawn((
                    BorderKey,
                    Node {
                        display: Display::None,
                        ..default()
                    },
                ))
                .with_children(|row| spawn_key_row(row, Glyph::Border, "Way through"));
            sidebar.spawn((
                Node {
                    height: px(1),
                    flex_shrink: 0.0,
                    margin: UiRect::vertical(px(6)),
                    ..default()
                },
                BackgroundColor(RULE),
            ));
            sidebar.spawn((Text::new("SHEET"), text_style(14.0)));
            sidebar.spawn((SheetList, menu_ui::column()));
        });
}

fn spawn_sheet(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((
            Node {
                padding: UiRect::axes(px(12), px(6)),
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            BackgroundColor(menu_ui::BUTTON),
        ))
        .with_children(|header| {
            header.spawn((SheetTitle, Text::default(), text_style(14.0)));
            header.spawn((Text::new("N"), text_style(14.0)));
        });
    panel.spawn((
        MapSheet(AreaId::default()),
        Node {
            flex_grow: 1.0,
            min_height: px(0),
            overflow: Overflow::clip(),
            ..default()
        },
    ));
}

/// Turn to the sheet for the player's surroundings each time the map opens.
/// The choice then stays with the player until the map closes.
pub(super) fn open_sheet(
    menu: Res<PlayerMenu>,
    areas: Option<Res<Areas>>,
    player: Query<(&Player, &VisitedAreas)>,
    mut sheet: Single<&mut MapSheet>,
    mut was_open: Local<bool>,
) {
    // The menu also counts as changed when it is asked to close,
    // so its change tick cannot stand in for opening.
    if !menu.is_on(MenuTab::Map) {
        *was_open = false;
        return;
    }
    let (Some(areas), Ok((player, visited))) = (areas, player.single()) else {
        return;
    };
    if !std::mem::replace(&mut *was_open, true) {
        sheet.0 = opening_sheet(&areas, visited, player.area);
    }
}

fn opening_sheet(areas: &Areas, visited: &VisitedAreas, area: AreaId) -> AreaId {
    let sheet = if areas.has_map_sheet(area) {
        area
    } else {
        areas.outdoor_area(area)
    };
    if visited.contains(sheet) {
        sheet
    } else {
        // An interior reached without passing through the Area above it
        // must not reveal that Area.
        AreaId::default()
    }
}

fn turn_to_sheet(
    click: On<PointerClick>,
    menu: Res<PlayerMenu>,
    links: Query<&SheetLink>,
    mut sheet: Single<&mut MapSheet>,
) {
    if menu.accepts(MenuTab::Map)
        && click.button == PointerButton::Primary
        && let Ok(link) = links.get(click.entity)
    {
        sheet.0 = link.0;
    }
}

fn known_borders<'a>(
    areas: &'a Areas,
    visited: &'a VisitedAreas,
    area: AreaId,
) -> impl Iterator<Item = SheetBorder> + 'a {
    areas
        .sheet_borders(area)
        .filter(|border| visited.contains(border.neighbor))
}

fn spawn_calendar(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((
            Node {
                padding: UiRect::axes(px(12), px(6)),
                column_gap: px(12),
                row_gap: px(6),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
                border: UiRect::bottom(px(1)),
                ..default()
            },
            BackgroundColor(menu_ui::PANE),
            BorderColor::all(RULE),
        ))
        .with_children(|calendar| {
            calendar.spawn((DateText, Text::default(), styled_text(15.0, PIN)));
            calendar
                .spawn(Node {
                    column_gap: px(4),
                    row_gap: px(4),
                    flex_wrap: FlexWrap::Wrap,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|strip| {
                    for &weekday in Weekday::VARIANTS {
                        strip
                            .spawn((
                                WeekdayChip(weekday),
                                Node {
                                    padding: UiRect::axes(px(6), px(2)),
                                    border: UiRect::all(px(1)),
                                    border_radius: BorderRadius::all(px(3)),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                BackgroundColor(menu_ui::IDLE),
                                BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                            ))
                            .with_child((
                                Text::new(weekday.name()),
                                styled_text(12.0, INACTIVE_WEEKDAY_TEXT),
                                Pickable::IGNORE,
                            ));
                    }
                });
        });
}

fn refresh_calendar(
    day: u32,
    date_text: &mut Mut<Text>,
    weekdays: &mut Query<(
        &WeekdayChip,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    labels: &mut Query<&mut TextColor>,
) {
    let date = PlutonianDate::from_day(day);
    date_text.set_if_neq(Text::new(date.to_string()));
    for (chip, mut background, mut border, children) in weekdays {
        let active = chip.0 == date.weekday;
        let (fill, outline, ink) = if active {
            (
                menu_ui::SELECTED,
                menu_ui::MENU_SELECTED_BORDER,
                Color::WHITE,
            )
        } else {
            (
                menu_ui::IDLE,
                menu_ui::MENU_IDLE_BORDER,
                INACTIVE_WEEKDAY_TEXT,
            )
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(BorderColor::all(outline));
        for child in children.iter() {
            if let Ok(mut color) = labels.get_mut(child) {
                color.set_if_neq(TextColor(ink));
            }
        }
    }
}

pub(super) fn refresh(
    menu: Res<PlayerMenu>,
    clock: Res<RespawnClock>,
    areas: Res<Areas>,
    locations: Option<Res<Locations>>,
    player: Query<
        (
            Ref<DiscoveredLocations>,
            Ref<LastDiscovery>,
            Ref<VisitedAreas>,
        ),
        With<Player>,
    >,
    sheet: Single<(Entity, Ref<MapSheet>, &ComputedNode)>,
    list: Single<Entity, With<SheetList>>,
    mut border_key: Single<&mut Node, With<BorderKey>>,
    mut title: Single<
        &mut Text,
        (
            With<SheetTitle>,
            Without<DateText>,
            Without<LastDiscoveredText>,
        ),
    >,
    mut date_text: Single<&mut Text, (With<DateText>, Without<LastDiscoveredText>)>,
    mut weekdays: Query<(
        &WeekdayChip,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut labels: Query<&mut TextColor>,
    mut last_text: Single<&mut Text, (With<LastDiscoveredText>, Without<DateText>)>,
    mut drawn_size: Local<Vec2>,
    mut commands: Commands,
) {
    if menu.is_changed() || clock.is_changed() {
        refresh_calendar(clock.day(), &mut date_text, &mut weekdays, &mut labels);
    }
    let Some(locations) = locations else {
        return;
    };
    let Ok((discovered, last, visited)) = player.single() else {
        return;
    };
    let (sheet_entity, sheet, computed) = *sheet;
    let changed = menu.is_changed()
        || locations.is_changed()
        || discovered.is_changed()
        || visited.is_changed()
        || sheet.is_changed();
    let size = computed.size() * computed.inverse_scale_factor();
    if size.cmpgt(Vec2::ZERO).all() && (changed || *drawn_size != size) {
        *drawn_size = size;
        commands
            .entity(sheet_entity)
            .despawn_children()
            .with_children(|marks| {
                let projection = Projection::new(&locations, &areas, sheet.0, size);
                draw_sheet(marks, sheet.0, &projection, &locations, &areas, &discovered);
                for border in known_borders(&areas, &visited, sheet.0) {
                    draw_border(marks, &projection, border, areas.hud_label(border.neighbor));
                }
            });
    }
    if changed {
        title.set_if_neq(Text::new(areas.hud_label(sheet.0)));
        let has_borders = areas.ids().any(|area| {
            areas.has_map_sheet(area)
                && visited.contains(area)
                && known_borders(&areas, &visited, area).next().is_some()
        });
        menu_ui::set_display(&mut border_key, has_borders);
        commands
            .entity(*list)
            .despawn_children()
            .with_children(|list| {
                spawn_sheet_list(list, &areas, &locations, &discovered, &visited, sheet.0);
            });
    }
    if changed || last.is_changed() {
        let label = last
            .0
            .and_then(|id| {
                known_locations(&locations, &discovered).find(|location| location.id == id)
            })
            .map_or_else(String::new, |location| {
                format!("Last discovered: {}", location.name)
            });
        last_text.set_if_neq(Text::new(label));
    }
}

struct Projection {
    center: Vec2,
    size: Vec2,
    scale: f32,
}

impl Projection {
    fn new(locations: &Locations, areas: &Areas, area: AreaId, size: Vec2) -> Self {
        // Include known and unknown points so discoveries never shift the sheet.
        let points = locations
            .landmarks
            .iter()
            .filter(|landmark| landmark.area == area)
            .flat_map(|landmark| landmark.points_world(areas).filter_map(Result::ok))
            .chain(
                locations
                    .locations
                    .iter()
                    .filter(|location| location.area == area)
                    .filter_map(|location| location.position_world(areas).ok()),
            );
        let (min, max) = points.map(|point| Self::plane(point.into())).fold(
            (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
            |(min, max), point| (min.min(point), max.max(point)),
        );
        let span = (max - min).max(Vec2::ONE);
        let available = (size - CHART_INSET_PX * 2.0).max(Vec2::ZERO);
        Self {
            center: (min + max) / 2.0,
            size,
            scale: (available / span).min_element(),
        }
    }

    fn plane(position: Vec3) -> Vec2 {
        let east_north = compass_plane(position);
        Vec2::new(east_north.x, -east_north.y)
    }

    fn project(&self, position: [f32; 3]) -> Vec2 {
        (Self::plane(position.into()) - self.center) * self.scale + self.size / 2.0
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Glyph {
    Beacon,
    Hatch,
    Escarpment,
    Pin,
    Border,
}

impl Glyph {
    fn mark(self, parent: &mut ChildSpawnerCommands, center: Vec2) {
        let (size, filled, border, rounding) = match self {
            Self::Beacon => (Vec2::splat(13.0), Color::NONE, BEACON, 7.0),
            Self::Hatch => (Vec2::splat(7.0), HATCH, Color::NONE, 1.0),
            Self::Escarpment => (
                Vec2::new(12.0, ESCARPMENT_WIDTH_PX),
                ESCARPMENT,
                Color::NONE,
                0.0,
            ),
            Self::Pin => (Vec2::splat(6.0), PIN, Color::NONE, 3.0),
            Self::Border => (Vec2::splat(BORDER_GLYPH_PX), BORDER, Color::NONE, 0.0),
        };
        parent.spawn((
            self,
            Node {
                border: if border == Color::NONE {
                    UiRect::ZERO
                } else {
                    UiRect::all(px(1))
                },
                border_radius: BorderRadius::all(px(rounding)),
                ..absolute(center - size / 2.0, size)
            },
            BackgroundColor(filled),
            BorderColor::all(border),
            Pickable::IGNORE,
        ));
    }
}

fn absolute(top_left: Vec2, size: Vec2) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(top_left.x),
        top: px(top_left.y),
        width: px(size.x),
        height: px(size.y),
        ..default()
    }
}

fn spawn_key_row(parent: &mut ChildSpawnerCommands, glyph: Glyph, label: &str) {
    const ICON_PX: f32 = 16.0;
    parent
        .spawn(Node {
            flex_shrink: 0.0,
            column_gap: px(6),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                width: px(ICON_PX),
                height: px(ICON_PX),
                ..default()
            })
            .with_children(|icon| glyph.mark(icon, Vec2::splat(ICON_PX / 2.0)));
            row.spawn((Text::new(label), text_style(14.0), Pickable::IGNORE));
        });
}

fn draw_sheet(
    sheet: &mut ChildSpawnerCommands,
    area: AreaId,
    projection: &Projection,
    locations: &Locations,
    areas: &Areas,
    discovered: &DiscoveredLocations,
) {
    let size = projection.size;
    for landmark in locations.landmarks.iter().filter(|mark| mark.area == area) {
        match &landmark.geometry_local {
            LandmarkKind::Beacon(_) => {
                if let Some(Ok(point)) = landmark.points_world(areas).next() {
                    Glyph::Beacon.mark(sheet, projection.project(point));
                }
            }
            LandmarkKind::Hatch(_) => {
                if let Some(Ok(point)) = landmark.points_world(areas).next() {
                    Glyph::Hatch.mark(sheet, projection.project(point));
                }
            }
            LandmarkKind::Escarpment(_) => {
                let mut previous = None;
                for point in landmark.points_world(areas) {
                    let Ok(point) = point else {
                        previous = None;
                        continue;
                    };
                    if let Some(start) = previous {
                        let a = projection.project(start);
                        let b = projection.project(point);
                        let delta = b - a;
                        let size = Vec2::new(delta.length(), ESCARPMENT_WIDTH_PX);
                        sheet.spawn((
                            Glyph::Escarpment,
                            absolute((a + b - size) / 2.0, size),
                            UiTransform::from_rotation(Rot2::radians(delta.to_angle())),
                            BackgroundColor(ESCARPMENT),
                            Pickable::IGNORE,
                        ));
                    }
                    previous = Some(point);
                }
            }
        }
    }
    for location in known_locations(locations, discovered).filter(|l| l.area == area) {
        let Ok(center) = location.position_world(areas) else {
            continue;
        };
        let position = projection.project(center);
        Glyph::Pin.mark(sheet, position);
        let on_right = position.x + LABEL_GAP_PX + LABEL_WIDTH_PX <= size.x;
        let (left, justify) = if on_right {
            (position.x + LABEL_GAP_PX, Justify::Left)
        } else {
            (position.x - LABEL_GAP_PX - LABEL_WIDTH_PX, Justify::Right)
        };
        sheet.spawn((
            Text::new(&location.name),
            text_style(14.0),
            TextLayout::justify(justify),
            absolute(
                Vec2::new(left.max(0.0), position.y - LABEL_HEIGHT_PX / 2.0),
                Vec2::new(LABEL_WIDTH_PX.min(size.x), LABEL_HEIGHT_PX),
            ),
            Pickable::IGNORE,
        ));
    }
}

/// Draw a clickable mark naming the neighbor, with its name on the side
/// nearer the sheet's edge to keep clear of the places inside.
fn draw_border(
    sheet: &mut ChildSpawnerCommands,
    projection: &Projection,
    border: SheetBorder,
    neighbor: &str,
) {
    let point = projection.project(border.position);
    let above = point.y < projection.size.y / 2.0;
    let glyph_y = if above {
        BORDER_MARK_PX.y - BORDER_GLYPH_PX / 2.0
    } else {
        BORDER_GLYPH_PX / 2.0
    };
    // The border does not widen the projection, which would leave a gap for
    // an undiscovered neighbor. Keep a mark beyond the edge on the sheet.
    let top_left = (point - Vec2::new(BORDER_MARK_PX.x / 2.0, glyph_y))
        .min(projection.size - BORDER_MARK_PX)
        .max(Vec2::ZERO);
    let label_y = if above { 0.0 } else { BORDER_GLYPH_PX };
    sheet
        .spawn((
            SheetLink(border.neighbor),
            absolute(top_left, BORDER_MARK_PX),
        ))
        .observe(turn_to_sheet)
        .with_children(|mark| {
            Glyph::Border.mark(mark, Vec2::new(BORDER_MARK_PX.x / 2.0, glyph_y));
            mark.spawn((
                Text::new(neighbor),
                styled_text(14.0, BORDER),
                TextLayout::justify(Justify::Center),
                absolute(
                    Vec2::new(0.0, label_y),
                    Vec2::new(BORDER_MARK_PX.x, LABEL_HEIGHT_PX),
                ),
                Pickable::IGNORE,
            ));
        });
}

fn spawn_sheet_list(
    list: &mut ChildSpawnerCommands,
    areas: &Areas,
    locations: &Locations,
    discovered: &DiscoveredLocations,
    visited: &VisitedAreas,
    shown: AreaId,
) {
    for outdoor in areas
        .ids()
        .filter(|&area| areas.is_outdoor(area) && visited.contains(area))
    {
        spawn_sheet_link(list, areas, outdoor, shown);
        list.spawn(Node {
            padding: UiRect::left(px(INTERIOR_INDENT_PX)),
            ..menu_ui::column()
        })
        .with_children(|interiors| {
            for interior in areas
                .ids()
                .filter(|&area| !areas.is_outdoor(area) && areas.outdoor_area(area) == outdoor)
            {
                if !areas.has_map_sheet(interior) {
                    for location in known_locations(locations, discovered)
                        .filter(|location| location.area == interior)
                    {
                        spawn_key_row(interiors, Glyph::Pin, &location.name);
                    }
                } else if visited.contains(interior) {
                    spawn_sheet_link(interiors, areas, interior, shown);
                }
            }
        });
    }
}

fn spawn_sheet_link(list: &mut ChildSpawnerCommands, areas: &Areas, area: AreaId, shown: AreaId) {
    list.spawn((SheetLink(area), menu_ui::button()))
        .insert(BackgroundColor(if area == shown {
            menu_ui::SELECTED
        } else {
            menu_ui::BUTTON
        }))
        .observe(turn_to_sheet)
        .with_child((
            Text::new(areas.hud_label(area)),
            text_style(14.0),
            Pickable::IGNORE,
        ));
}

fn known_locations<'a>(
    locations: &'a Locations,
    discovered: &'a DiscoveredLocations,
) -> impl Iterator<Item = &'a LocationDefinition> {
    locations
        .locations
        .iter()
        .filter(|location| discovered.0.contains(&location.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::{
        camera::orbit_forward,
        content::{
            AreaTransition, ContentId, Landmark, MouthObstruction, MouthVisual, TransitionEnd,
            TransitionMouth, shift_area_origin, test_areas, test_locations,
        },
        interaction::pointer_click,
    };

    const SHEET_SIZE: Vec2 = Vec2::new(500.0, 400.0);
    const TEST_AREA: AreaId = AreaId::new("test_area");

    #[test]
    fn a_point_due_compass_north_projects_above_the_reference_point() {
        let sheet = Projection::new(
            test_locations(),
            &test_areas(),
            AreaId::NivalisBasin,
            Vec2::new(640.0, 400.0),
        );
        let reference = Vec3::new(9.0, 2.0, 14.0);
        let north_yaw = 0.0;
        let north = reference + orbit_forward(north_yaw) * 20.0;
        let origin = sheet.project(reference.to_array());
        let point = sheet.project(north.to_array());
        assert_eq!(point.x, origin.x);
        assert!(point.y < origin.y);
    }

    #[test]
    fn places_in_another_area_never_shift_a_sheet() {
        let mut locations = test_locations().clone();
        let place = [9.0, 2.0, 14.0];
        let project = |locations: &Locations| {
            Projection::new(locations, &test_areas(), AreaId::NivalisBasin, SHEET_SIZE)
                .project(place)
        };
        let before = project(&locations);
        locations
            .locations
            .iter_mut()
            .find(|location| location.area == AreaId::OldRelay)
            .expect("Relay location")
            .position_local = [900.0, 0.0, -500.0];
        assert_eq!(project(&locations), before);
    }

    #[test]
    fn landmarks_pins_and_borders_follow_a_translated_outdoor_area_together() {
        let locations = test_locations();
        let abbey = AreaId::ClaraAbbey;
        let nivalis = AreaId::NivalisBasin;
        let abbey_pin = locations
            .locations
            .iter()
            .find(|location| location.area == abbey)
            .expect("Abbey location");
        let abbey_landmark = locations
            .landmarks
            .iter()
            .find(|landmark| landmark.area == abbey)
            .expect("Abbey landmark");
        let nivalis_pin = locations
            .locations
            .iter()
            .find(|location| location.area == nivalis)
            .expect("Nivalis location");
        let nivalis_landmark = locations
            .landmarks
            .iter()
            .find(|landmark| landmark.area == nivalis)
            .expect("Nivalis landmark");

        // One pin, one landmark vertex and one border point of a sheet,
        // projected under `areas`; an unresolved point fails the test.
        let sheet_points =
            |areas: &Areas, sheet: AreaId, pin: &LocationDefinition, landmark: &Landmark| {
                let projection = Projection::new(locations, areas, sheet, SHEET_SIZE);
                let pin = pin.position_world(areas).expect("pin center");
                let vertex = landmark
                    .points_world(areas)
                    .next()
                    .expect("landmark vertex")
                    .expect("landmark vertex resolves");
                let border = areas
                    .sheet_borders(sheet)
                    .next()
                    .expect("sheet border")
                    .position;
                [pin, vertex, border].map(|point| projection.project(point))
            };

        let areas = test_areas();
        let mut shifted = test_areas();
        shift_area_origin(&mut shifted, abbey, Vec3::new(500.0, 20.0, -300.0));
        // Translated sums round differently at the new magnitude, so sheet
        // positions agree to a fraction of a pixel, not bit-exactly.
        for (before, after) in sheet_points(&areas, abbey, abbey_pin, abbey_landmark)
            .into_iter()
            .zip(sheet_points(&shifted, abbey, abbey_pin, abbey_landmark))
        {
            assert!(
                (before - after).length() < 0.1,
                "{before} followed its translated Area to {after}"
            );
        }
        // Moving the Abbey origin leaves another sheet's points where they were.
        for (before, after) in sheet_points(&areas, nivalis, nivalis_pin, nivalis_landmark)
            .into_iter()
            .zip(sheet_points(
                &shifted,
                nivalis,
                nivalis_pin,
                nivalis_landmark,
            ))
        {
            assert!(
                (before - after).length() < 0.1,
                "{before} stayed on its sheet at {after}"
            );
        }
    }

    /// The map page on its own, with a player and a laid-out sheet.
    fn map_app(areas: Areas) -> App {
        let mut app = App::new();
        app.insert_resource(test_locations().clone())
            .insert_resource(areas)
            .init_resource::<PlayerMenu>()
            .init_resource::<RespawnClock>()
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn(Node::default()).with_children(spawn);
                commands.spawn(Player::default());
            })
            .add_systems(
                Update,
                (
                    open_sheet,
                    refresh.run_if(|menu: Res<PlayerMenu>| menu.is_on(MenuTab::Map)),
                )
                    .chain(),
            );
        app.update();
        let sheet = the::<MapSheet>(app.world_mut());
        app.world_mut().entity_mut(sheet).insert(ComputedNode {
            size: SHEET_SIZE,
            inverse_scale_factor: 1.0,
            ..default()
        });
        app
    }

    /// Stand the player in `area` and open the map there afresh.
    fn open_in(app: &mut App, area: AreaId) {
        app.world_mut().resource_mut::<PlayerMenu>().hide();
        app.update();
        let world = app.world_mut();
        let player = the::<Player>(world);
        world.get_mut::<Player>(player).expect("player").area = area;
        world
            .get_mut::<VisitedAreas>(player)
            .expect("player owns visited Areas")
            .0
            .insert(area);
        world.resource_mut::<PlayerMenu>().show(MenuTab::Map);
        app.update();
    }

    fn discover(app: &mut App, id: ContentId) {
        let world = app.world_mut();
        let player = the::<Player>(world);
        world
            .get_mut::<DiscoveredLocations>(player)
            .expect("player owns discovered places")
            .0
            .insert(id);
        world.entity_mut(player).insert(LastDiscovery(Some(id)));
        app.update();
    }

    fn the<T: Component>(world: &mut World) -> Entity {
        world
            .query_filtered::<Entity, With<T>>()
            .single(world)
            .expect("exactly one entity of this kind")
    }

    fn shown(app: &mut App) -> AreaId {
        let sheet = the::<MapSheet>(app.world_mut());
        app.world().get::<MapSheet>(sheet).expect("sheet").0
    }

    /// The sheets `Root` links to: the list's entries or the sheet's borders.
    fn links<Root: Component>(app: &mut App) -> Vec<(AreaId, Entity)> {
        let world = app.world_mut();
        let root = the::<Root>(world);
        descendants(world, root)
            .into_iter()
            .filter_map(|entity| Some((world.get::<SheetLink>(entity)?.0, entity)))
            .collect()
    }

    fn linked<Root: Component>(app: &mut App) -> Vec<AreaId> {
        links::<Root>(app)
            .into_iter()
            .map(|(area, _)| area)
            .collect()
    }

    fn click<Root: Component>(app: &mut App, area: AreaId) {
        let (_, link) = links::<Root>(app)
            .into_iter()
            .find(|&(target, _)| target == area)
            .unwrap_or_else(|| panic!("a link to {area}"));
        app.world_mut().trigger(pointer_click(link));
        app.update();
    }

    fn descendants(world: &mut World, root: Entity) -> Vec<Entity> {
        world
            .query::<&Children>()
            .query(world)
            .iter_descendants::<Children>(root)
            .collect()
    }

    fn text_in<Root: Component>(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let root = the::<Root>(world);
        descendants(world, root)
            .into_iter()
            .filter_map(|entity| world.get::<Text>(entity).map(|text| text.0.clone()))
            .collect()
    }

    fn border_key_display(app: &mut App) -> Display {
        let key = the::<BorderKey>(app.world_mut());
        app.world().get::<Node>(key).expect("key row").display
    }

    /// The shipped Areas plus one outdoor neighbor of Nivalis Basin,
    /// joined through definitions alone.
    fn areas_with_a_test_neighbor() -> Areas {
        let mut areas = test_areas();
        let mut definition = areas.expect(AreaId::ClaraAbbey).clone();
        definition.id = TEST_AREA;
        definition.hud_label = "TEST AREA".to_owned();
        definition.beds.clear();
        areas.areas.push(definition);
        let end = |area, portal: &str| TransitionEnd {
            area,
            portal: ContentId::parse(portal).expect("valid portal ID"),
            // Beyond every charted point, so the marks must be kept in view.
            landing_local: [9_000.0, 0.0, 0.0],
            yaw: 0.0,
            mouth: TransitionMouth {
                anchor_local: [0.0, 0.0, 0.0],
                name: format!("Test mouth {portal}"),
                label: "Take the passage".to_owned(),
                obstruction: MouthObstruction::Passage,
                visual: MouthVisual::Scene,
                gate: None,
            },
        };
        areas.transitions.push(AreaTransition {
            id: ContentId::new("test_border"),
            ends: vec![
                end(AreaId::NivalisBasin, "test_out"),
                end(TEST_AREA, "test_back"),
            ],
        });
        areas.validate().expect("test Area validates");
        areas
    }

    #[test]
    fn a_new_game_shows_the_starting_sheet_and_no_sign_of_another() {
        let areas = test_areas();
        let mut app = map_app(areas.clone());
        open_in(&mut app, AreaId::default());
        assert_eq!(shown(&mut app), AreaId::default());
        assert_eq!(linked::<SheetList>(&mut app), [AreaId::default()]);
        assert_eq!(linked::<MapSheet>(&mut app), []);
        assert_eq!(border_key_display(&mut app), Display::None);
        let world = app.world_mut();
        let texts: Vec<_> = world.query::<&Text>().iter(world).cloned().collect();
        for area in areas.ids().filter(|&area| area != AreaId::default()) {
            let label = areas.hud_label(area);
            assert!(
                texts.iter().all(|text| text.0 != label),
                "{label} is hidden"
            );
        }
    }

    #[test]
    fn entering_an_area_charts_it_and_links_both_sheets() {
        // The test Area is there to show that a definition is all it takes.
        let neighbor = TEST_AREA;
        let mut app = map_app(areas_with_a_test_neighbor());
        open_in(&mut app, neighbor);
        assert_eq!(shown(&mut app), neighbor, "opens where the player is");
        assert_eq!(
            linked::<SheetList>(&mut app),
            [AreaId::NivalisBasin, neighbor]
        );
        assert_eq!(border_key_display(&mut app), Display::Flex);
        let areas = app.world().resource::<Areas>().clone();
        assert_eq!(
            text_in::<MapSheet>(&mut app),
            [areas.hud_label(AreaId::NivalisBasin)],
            "no place is named before it is discovered"
        );

        // Border marks turn the sheet both ways, and so does the list.
        click::<MapSheet>(&mut app, AreaId::NivalisBasin);
        assert_eq!(shown(&mut app), AreaId::NivalisBasin);
        assert_eq!(linked::<MapSheet>(&mut app), [neighbor]);
        let (_, mark) = links::<MapSheet>(&mut app)[0];
        let node = app.world().get::<Node>(mark).expect("mark layout");
        for (start, length, limit) in [
            (node.left, node.width, SHEET_SIZE.x),
            (node.top, node.height, SHEET_SIZE.y),
        ] {
            let (Val::Px(start), Val::Px(length)) = (start, length) else {
                panic!("marks are placed in pixels");
            };
            assert!(start >= 0.0 && start + length <= limit, "mark is in view");
        }
        click::<MapSheet>(&mut app, neighbor);
        assert_eq!(shown(&mut app), neighbor);
        click::<SheetList>(&mut app, AreaId::NivalisBasin);
        assert_eq!(shown(&mut app), AreaId::NivalisBasin);

        // Closing keeps the choice for that frame; reopening starts over.
        app.world_mut().resource_mut::<PlayerMenu>().request_close();
        app.update();
        assert_eq!(shown(&mut app), AreaId::NivalisBasin);
        open_in(&mut app, neighbor);
        assert_eq!(shown(&mut app), neighbor);
    }

    #[test]
    fn interiors_open_and_are_listed_under_the_outdoor_area_that_holds_them() {
        let mut areas = test_areas();
        areas
            .areas
            .iter_mut()
            .find(|area| area.id == AreaId::WormNest)
            .expect("shipped interior")
            .map_sheet = true;
        // An interior within an interior still belongs to the outdoor Area.
        areas
            .areas
            .iter_mut()
            .find(|area| area.id == AreaId::InnCellar)
            .expect("shipped interior")
            .entrance_area = Some(AreaId::OldRelay);
        areas.validate().expect("test interiors validate");
        let mut app = map_app(areas.clone());
        for (area, sheet) in [
            (AreaId::OldRelay, AreaId::NivalisBasin),
            (AreaId::InnCellar, AreaId::NivalisBasin),
            (AreaId::WormNest, AreaId::WormNest),
        ] {
            open_in(&mut app, area);
            assert_eq!(shown(&mut app), sheet, "opening inside {area}");
        }
        // A charted interior links to the sheet it opens from, both ways.
        assert_eq!(linked::<MapSheet>(&mut app), [AreaId::NivalisBasin]);

        let relay = test_locations()
            .locations
            .iter()
            .find(|location| location.area == AreaId::OldRelay)
            .expect("Relay location");
        let nivalis = areas.hud_label(AreaId::NivalisBasin);
        let nest = areas.hud_label(AreaId::WormNest);
        assert_eq!(text_in::<SheetList>(&mut app), [nivalis, nest]);
        discover(&mut app, relay.id);
        assert_eq!(
            text_in::<SheetList>(&mut app),
            [nivalis, relay.name.as_str(), nest]
        );
    }

    #[test]
    fn an_interior_does_not_reveal_an_outdoor_area_the_player_never_entered() {
        let mut areas = test_areas();
        areas
            .areas
            .iter_mut()
            .find(|area| area.id == AreaId::OldRelay)
            .expect("shipped interior")
            .entrance_area = Some(AreaId::ClaraAbbey);
        let mut app = map_app(areas);
        open_in(&mut app, AreaId::OldRelay);
        assert_eq!(shown(&mut app), AreaId::default());
        assert_eq!(linked::<SheetList>(&mut app), [AreaId::default()]);
    }

    #[test]
    fn landmarks_are_charted_and_discoveries_name_places_on_their_own_sheet() {
        let mut app = map_app(test_areas());
        let locations = test_locations().clone();
        let place = |area, starts_known: bool| {
            locations
                .locations
                .iter()
                .find(|location| {
                    location.area == area
                        && DiscoveredLocations::default().0.contains(&location.id) == starts_known
                })
                .expect("shipped location")
        };
        let start = place(AreaId::NivalisBasin, true);
        let inn = place(AreaId::NivalisBasin, false);
        let abbey = place(AreaId::ClaraAbbey, false);
        open_in(&mut app, AreaId::NivalisBasin);
        assert_eq!(text_in::<MapSheet>(&mut app), [start.name.as_str()]);
        assert_landmarks(&mut app, AreaId::NivalisBasin);

        discover(&mut app, inn.id);
        discover(&mut app, abbey.id);
        let mut names = text_in::<MapSheet>(&mut app);
        names.sort();
        let mut expected = [start.name.clone(), inn.name.clone()];
        expected.sort();
        assert_eq!(names, expected);
        let last = the::<LastDiscoveredText>(app.world_mut());
        assert_eq!(
            app.world().get::<Text>(last).expect("anchor").0,
            format!("Last discovered: {}", abbey.name)
        );

        open_in(&mut app, AreaId::ClaraAbbey);
        assert!(text_in::<MapSheet>(&mut app).contains(&abbey.name));
        assert!(!text_in::<MapSheet>(&mut app).contains(&inn.name));
        assert_landmarks(&mut app, AreaId::ClaraAbbey);

        let player = the::<Player>(app.world_mut());
        app.world_mut()
            .entity_mut(player)
            .insert(LastDiscovery::default());
        app.update();
        assert!(app.world().get::<Text>(last).expect("anchor").is_empty());
    }

    fn assert_landmarks(app: &mut App, area: AreaId) {
        let mut expected = [0; 3];
        for landmark in &app.world().resource::<Locations>().landmarks {
            if landmark.area == area {
                match &landmark.geometry_local {
                    LandmarkKind::Beacon(_) => expected[0] += 1,
                    LandmarkKind::Hatch(_) => expected[1] += 1,
                    LandmarkKind::Escarpment(points) => expected[2] += points.len() - 1,
                }
            }
        }
        let world = app.world_mut();
        let sheet = the::<MapSheet>(world);
        let marks = descendants(world, sheet);
        let drawn = [Glyph::Beacon, Glyph::Hatch, Glyph::Escarpment].map(|glyph| {
            marks
                .iter()
                .filter(|&&entity| world.get::<Glyph>(entity) == Some(&glyph))
                .count()
        });
        assert_eq!(drawn, expected, "beacons, hatches and escarpment lines");
    }

    #[test]
    fn max_stored_day_widens_beyond_u32() {
        let date = PlutonianDate::from_day(u32::MAX);
        assert_eq!(date.day_number, u64::from(u32::MAX) + 1);
    }
}
