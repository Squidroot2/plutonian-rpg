use super::{compass_plane, menu_ui, styled_text, text_style};
use bevy::{ecs::entity::EntityHashMap, prelude::*};
use plutonian_game::player_menu::{MenuTab, PlayerMenu};
use plutonian_game::{
    content::{LandmarkKind, LocationDefinition, Locations},
    experience::{DiscoveredLocations, LastDiscovery},
    player::Player,
    save::{PlutonianDate, RespawnClock, Weekday},
    world::Area,
};
use strum::VariantArray;

const CHART: Color = Color::srgb(0.035, 0.078, 0.102);
const RULE: Color = Color::srgb(0.21, 0.35, 0.41);
const BEACON: Color = Color::srgb(0.99, 0.77, 0.39);
const HATCH: Color = Color::srgb(0.87, 0.64, 0.94);
const ESCARPMENT: Color = Color::srgb(0.34, 0.53, 0.61);
const ESCARPMENT_WIDTH_PX: f32 = 2.0;
pub(super) const PIN: Color = Color::srgb(0.88, 0.96, 1.0);
const INACTIVE_WEEKDAY_TEXT: Color = Color::srgb(0.62, 0.72, 0.78);
const CHART_INSET_PX: Vec2 = Vec2::new(30.0, 22.0);
const LABEL_WIDTH_PX: f32 = 128.0;
const LABEL_GAP_PX: f32 = 12.0;
const LABEL_HEIGHT_PX: f32 = 18.0;

#[derive(Component)]
pub struct DateText;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekdayChip(pub Weekday);

/// The drawing surface of one Area's chart.
#[derive(Component, Clone, Copy)]
pub(super) struct MapSheet(Area);

/// The titled panel around a [`MapSheet`].
#[derive(Component, Clone, Copy)]
pub(super) struct SheetPanel(Area);

/// Areas broad enough to chart. Every other Area is listed by name in the sidebar.
const CHARTED: [(Area, &str, SheetWidth); 2] = [
    (Area::Surface, "SURFACE SHEET", SheetWidth::Fill),
    (Area::ClaraAbbey, "CLARA ABBEY", SheetWidth::Fixed(270.0)),
];

#[derive(Clone, Copy)]
enum SheetWidth {
    Fill,
    Fixed(f32),
}

fn is_charted(area: Area) -> bool {
    CHARTED.iter().any(|&(charted, ..)| charted == area)
}

#[derive(Component)]
pub(super) struct InteriorPins;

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
        panel
            .spawn(Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(1),
                ..default()
            })
            .with_children(|row| {
                for (area, title, width) in CHARTED {
                    spawn_sheet(row, area, title, width);
                }
            });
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
            sidebar.spawn((
                Node {
                    height: px(1),
                    flex_shrink: 0.0,
                    margin: UiRect::vertical(px(6)),
                    ..default()
                },
                BackgroundColor(RULE),
            ));
            sidebar.spawn((Text::new("INTERIOR"), text_style(14.0)));
            sidebar.spawn((InteriorPins, menu_ui::column()));
        });
}

fn spawn_sheet(row: &mut ChildSpawnerCommands, area: Area, title: &str, width: SheetWidth) {
    let node = match width {
        SheetWidth::Fill => Node {
            flex_grow: 1.0,
            min_width: px(0),
            ..menu_ui::column()
        },
        SheetWidth::Fixed(width) => Node {
            width: px(width),
            flex_shrink: 0.0,
            ..menu_ui::column()
        },
    };
    row.spawn((SheetPanel(area), node)).with_children(|panel| {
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
                header.spawn((Text::new(title), text_style(14.0)));
                header.spawn((Text::new("N"), text_style(14.0)));
            });
        panel.spawn((
            MapSheet(area),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                overflow: Overflow::clip(),
                ..default()
            },
        ));
    });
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
    locations: Option<Res<Locations>>,
    player: Query<(Ref<DiscoveredLocations>, Ref<LastDiscovery>), With<Player>>,
    sheets: Query<(Entity, &MapSheet, &ComputedNode)>,
    mut panels: Query<(&SheetPanel, &mut Node)>,
    interior: Single<Entity, With<InteriorPins>>,
    mut date_text: Single<&mut Text, (With<DateText>, Without<LastDiscoveredText>)>,
    mut weekdays: Query<(
        &WeekdayChip,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut labels: Query<&mut TextColor>,
    mut last_text: Single<&mut Text, (With<LastDiscoveredText>, Without<DateText>)>,
    mut drawn_sizes: Local<EntityHashMap<Vec2>>,
    mut commands: Commands,
) {
    if menu.is_changed() || clock.is_changed() {
        refresh_calendar(clock.day(), &mut date_text, &mut weekdays, &mut labels);
    }
    let Some(locations) = locations else {
        return;
    };
    let Ok((discovered, last)) = player.single() else {
        return;
    };
    let changed = menu.is_changed() || locations.is_changed() || discovered.is_changed();
    for (entity, sheet, computed) in &sheets {
        let size = computed.size() * computed.inverse_scale_factor();
        if !size.cmpgt(Vec2::ZERO).all() {
            // A sheet in a hidden panel has no size and misses changes, so it
            // must be redrawn when it comes back, even at its old size.
            drawn_sizes.remove(&entity);
        } else if changed || drawn_sizes.get(&entity) != Some(&size) {
            drawn_sizes.insert(entity, size);
            commands
                .entity(entity)
                .despawn_children()
                .with_children(|marks| draw_sheet(marks, sheet.0, size, &locations, &discovered));
        }
    }
    if changed {
        // An outlying Area gets its panel with its first discovery, so the map
        // never gives away a place the player has not found.
        for (panel, mut node) in &mut panels {
            let found = panel.0 == Area::Surface
                || known_locations(&locations, &discovered).any(|known| known.area == panel.0);
            let display = if found { Display::Flex } else { Display::None };
            if node.display != display {
                node.display = display;
            }
        }
        commands
            .entity(*interior)
            .despawn_children()
            .with_children(|panel| spawn_interiors(panel, &locations, &discovered));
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
    fn new(locations: &Locations, area: Area, size: Vec2) -> Self {
        // Include known and unknown points so discoveries never shift the sheet.
        let points = locations
            .landmarks
            .iter()
            .filter(|landmark| landmark.area == area)
            .flat_map(|landmark| landmark.kind.points())
            .chain(
                locations
                    .locations
                    .iter()
                    .filter(|location| location.area == area)
                    .map(|location| &location.position),
            );
        let (min, max) = points.map(|&point| Self::plane(point.into())).fold(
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
    area: Area,
    size: Vec2,
    locations: &Locations,
    discovered: &DiscoveredLocations,
) {
    let projection = Projection::new(locations, area, size);
    for landmark in locations.landmarks.iter().filter(|mark| mark.area == area) {
        match &landmark.kind {
            LandmarkKind::Beacon(point) => Glyph::Beacon.mark(sheet, projection.project(*point)),
            LandmarkKind::Hatch(point) => Glyph::Hatch.mark(sheet, projection.project(*point)),
            LandmarkKind::Escarpment(points) => {
                for [start, end] in points.array_windows() {
                    let a = projection.project(*start);
                    let b = projection.project(*end);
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
            }
        }
    }
    for location in known_locations(locations, discovered).filter(|l| l.area == area) {
        let position = projection.project(location.position);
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

fn spawn_interiors(
    panel: &mut ChildSpawnerCommands,
    locations: &Locations,
    discovered: &DiscoveredLocations,
) {
    let mut entries = known_locations(locations, discovered)
        .filter(|location| !is_charted(location.area))
        .peekable();
    if entries.peek().is_none() {
        panel.spawn((Text::new("No discoveries"), text_style(14.0)));
    }
    for location in entries {
        spawn_key_row(panel, Glyph::Pin, &location.name);
    }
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
    use plutonian_game::camera::orbit_forward;

    fn catalog() -> Locations {
        ron::from_str(include_str!("../../../data/locations/catalog.location.ron"))
            .expect("shipped locations parse")
    }

    #[test]
    fn a_point_due_compass_north_projects_above_the_reference_point() {
        let sheet = Projection::new(&catalog(), Area::Surface, Vec2::new(640.0, 400.0));
        let reference = Vec3::new(9.0, 2.0, 14.0);
        let north_yaw = 0.0;
        let north = reference + orbit_forward(north_yaw) * 20.0;
        let origin = sheet.project(reference.to_array());
        let point = sheet.project(north.to_array());
        assert_eq!(point.x, origin.x);
        assert!(point.y < origin.y);
    }

    #[test]
    fn landmarks_are_charted_and_discovery_puts_pins_on_their_own_sheet() {
        let mut locations = catalog();
        let surface = locations
            .locations
            .iter()
            .find(|location| location.id.as_str() == "inn")
            .expect("the inn is a discoverable surface location")
            .clone();
        let relay = locations
            .locations
            .iter_mut()
            .find(|location| location.area == Area::OldRelay)
            .expect("Relay location");
        // Interior coordinates must not affect the surface scale even after discovery.
        relay.position = [900.0, 0.0, -500.0];
        let relay = relay.clone();
        let abbey = locations
            .locations
            .iter()
            .find(|location| location.area == Area::ClaraAbbey)
            .expect("an outlying location")
            .clone();
        let size = Vec2::new(500.0, 400.0);
        let before = Projection::new(&locations, Area::Surface, size).project(surface.position);
        locations
            .locations
            .retain(|location| location.id != relay.id);
        assert_eq!(
            Projection::new(&locations, Area::Surface, size).project(surface.position),
            before
        );
        locations.locations.push(relay.clone());

        let mut app = App::new();
        app.insert_resource(locations)
            .init_resource::<PlayerMenu>()
            .init_resource::<RespawnClock>()
            .add_systems(Update, refresh);
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Map);
        let player = world.spawn(Player::default()).id();
        let [sheet, high_ice] = [Area::Surface, Area::ClaraAbbey].map(|area| {
            let computed = ComputedNode {
                size,
                inverse_scale_factor: 1.0,
                ..default()
            };
            world.spawn((MapSheet(area), computed)).id()
        });
        let panel = world
            .spawn((SheetPanel(Area::ClaraAbbey), Node::default()))
            .id();
        let interior = world.spawn(InteriorPins).id();
        let anchor = world.spawn((LastDiscoveredText, Text::default())).id();
        spawn_calendar_fixture(world);
        app.update();
        let world = app.world_mut();
        assert_sheet(world, Area::Surface, sheet, &[]);
        assert_eq!(panel_display(world, panel), Display::None);
        assert_eq!(text_in(world, interior), ["No discoveries"]);
        // Layout gives everything inside a hidden panel no size.
        resize(world, high_ice, Vec2::ZERO);

        let mut discovery = world
            .get_mut::<DiscoveredLocations>(player)
            .expect("player owns discovered places");
        discovery.0.extend([surface.id, relay.id, abbey.id]);
        world
            .entity_mut(player)
            .insert(LastDiscovery(Some(relay.id)));
        app.update();
        // The panel only regains its old size on the next layout pass.
        resize(app.world_mut(), high_ice, size);
        app.update();
        let world = app.world_mut();
        assert_sheet(world, Area::Surface, sheet, &[&surface.name]);
        assert_sheet(world, Area::ClaraAbbey, high_ice, &[&abbey.name]);
        assert_eq!(panel_display(world, panel), Display::Flex);
        assert_eq!(text_in(world, interior), [relay.name.as_str()]);
        assert_eq!(glyphs_in(world, interior, Glyph::Pin), 1);
        assert_eq!(
            world.get::<Text>(anchor).expect("anchor").0,
            format!("Last discovered: {}", relay.name)
        );
        world.entity_mut(player).insert(LastDiscovery::default());
        app.update();
        assert!(app.world().get::<Text>(anchor).expect("anchor").is_empty());
        assert_eq!(text_in(app.world_mut(), interior), [relay.name.as_str()]);
    }

    fn resize(world: &mut World, sheet: Entity, size: Vec2) {
        world
            .get_mut::<ComputedNode>(sheet)
            .expect("sheet layout")
            .size = size;
    }

    fn panel_display(world: &World, panel: Entity) -> Display {
        world.get::<Node>(panel).expect("sheet panel").display
    }

    fn assert_sheet(world: &mut World, area: Area, sheet: Entity, extra_names: &[&str]) {
        let locations = world.resource::<Locations>();
        let initially_discovered = DiscoveredLocations::default();
        let mut expected: Vec<_> = known_locations(locations, &initially_discovered)
            .filter(|start| start.area == area)
            .map(|start| start.name.clone())
            .collect();
        expected.extend(extra_names.iter().map(|name| (*name).to_owned()));
        let mut marks = [0; 3];
        for landmark in locations.landmarks.iter().filter(|mark| mark.area == area) {
            match &landmark.kind {
                LandmarkKind::Beacon(_) => marks[0] += 1,
                LandmarkKind::Hatch(_) => marks[1] += 1,
                LandmarkKind::Escarpment(points) => marks[2] += points.len() - 1,
            }
        }
        assert_eq!(text_in(world, sheet), expected);
        for (glyph, count) in [Glyph::Beacon, Glyph::Hatch, Glyph::Escarpment]
            .into_iter()
            .zip(marks)
        {
            assert_eq!(glyphs_in(world, sheet, glyph), count, "{glyph:?}");
        }
        assert_eq!(glyphs_in(world, sheet, Glyph::Pin), expected.len());
        assert_eq!(
            world.get::<Children>(sheet).expect("sheet marks").len(),
            marks.into_iter().sum::<usize>() + 2 * expected.len(),
            "only the mapped landmarks, discovered pins, and their labels are drawn"
        );
    }

    fn text_in(world: &mut World, root: Entity) -> Vec<String> {
        world
            .query::<&Children>()
            .query(world)
            .iter_descendants::<Children>(root)
            .filter_map(|entity| world.get::<Text>(entity).map(|text| text.0.clone()))
            .collect()
    }

    fn glyphs_in(world: &mut World, root: Entity, glyph: Glyph) -> usize {
        world
            .query::<&Children>()
            .query(world)
            .iter_descendants::<Children>(root)
            .filter(|&entity| world.get::<Glyph>(entity) == Some(&glyph))
            .count()
    }

    fn spawn_calendar_fixture(world: &mut World) {
        world.spawn((DateText, Text::default()));
        for &weekday in Weekday::VARIANTS {
            world
                .spawn((
                    WeekdayChip(weekday),
                    BackgroundColor(menu_ui::IDLE),
                    BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                ))
                .with_child((Text::new(weekday.name()), TextColor(INACTIVE_WEEKDAY_TEXT)));
        }
    }

    #[test]
    fn weekday_names_and_max_stored_day_widening() {
        let expected_names = ["Pluna", "Chara", "Stygia", "Kerros", "Nix", "Hydra"];
        let actual_names: Vec<_> = Weekday::VARIANTS.iter().map(|day| day.name()).collect();
        assert_eq!(actual_names, expected_names);

        let date = PlutonianDate::from_day(u32::MAX);
        assert_eq!(date.weekday, Weekday::Kerros);
        assert_eq!(date.day_number, u64::from(u32::MAX) + 1);
        assert_eq!(date.to_string(), "Kerros · Day 4294967296");
    }
}
