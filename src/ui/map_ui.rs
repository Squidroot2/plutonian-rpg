use super::{
    compass_plane,
    menu_ui::{self, MenuTab, PlayerMenu},
    text_style,
};
use crate::{
    content::{LandmarkKind, LocationDefinition, Locations},
    experience::{DiscoveredLocations, LastDiscovery},
    player::Player,
    save::{PlutonianDate, RespawnClock, Weekday},
    world::Area,
};
use bevy::prelude::*;
use strum::VariantArray;

const CHART: Color = Color::srgb(0.035, 0.078, 0.102);
const RULE: Color = Color::srgb(0.21, 0.35, 0.41);
const BEACON: Color = Color::srgb(0.99, 0.77, 0.39);
const HATCH: Color = Color::srgb(0.87, 0.64, 0.94);
const ESCARPMENT: Color = Color::srgb(0.34, 0.53, 0.61);
const ESCARPMENT_WIDTH_PX: f32 = 2.0;
const PIN: Color = Color::srgb(0.88, 0.96, 1.0);
const INACTIVE_WEEKDAY_TEXT: Color = Color::srgb(0.62, 0.72, 0.78);
const CHART_INSET_PX: Vec2 = Vec2::new(30.0, 22.0);
const LABEL_WIDTH_PX: f32 = 128.0;
const LABEL_GAP_PX: f32 = 12.0;
const LABEL_HEIGHT_PX: f32 = 18.0;

#[derive(Component)]
pub(crate) struct DateText;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WeekdayChip(pub(crate) Weekday);

#[derive(Component)]
pub(super) struct SurfaceSheet;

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
                header.spawn((Text::new("SURFACE SHEET"), text_style(14.0)));
                header.spawn((Text::new("N"), text_style(14.0)));
            });
        spawn_calendar(panel);
        panel.spawn((
            SurfaceSheet,
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                overflow: Overflow::clip(),
                ..default()
            },
        ));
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

fn styled_text(size: f32, color: Color) -> (TextFont, TextColor) {
    (text_style(size).0, TextColor(color))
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
    sheet: Single<(Entity, &ComputedNode), With<SurfaceSheet>>,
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
    mut last_size: Local<Vec2>,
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
    let (entity, computed) = *sheet;
    let size = computed.size() * computed.inverse_scale_factor();
    let changed = menu.is_changed() || locations.is_changed() || discovered.is_changed();
    if (changed || size != *last_size) && size.cmpgt(Vec2::ZERO).all() {
        *last_size = size;
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|sheet| spawn_surface(sheet, size, &locations, &discovered));
    }
    if changed {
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
    fn new(locations: &Locations, size: Vec2) -> Self {
        // Include known and unknown surface points so discoveries never shift the sheet.
        let points = locations
            .landmarks
            .iter()
            .flat_map(|landmark| landmark.kind.points())
            .chain(
                locations
                    .locations
                    .iter()
                    .filter(|location| location.area == Area::Surface)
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

fn spawn_surface(
    sheet: &mut ChildSpawnerCommands,
    size: Vec2,
    locations: &Locations,
    discovered: &DiscoveredLocations,
) {
    let projection = Projection::new(locations, size);
    for landmark in &locations.landmarks {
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
    for location in known_locations(locations, discovered).filter(|l| l.area == Area::Surface) {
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
        .filter(|location| location.area != Area::Surface)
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
    use crate::camera::orbit_forward;

    fn catalog() -> Locations {
        ron::from_str(include_str!("../../data/locations/catalog.location.ron"))
            .expect("shipped locations parse")
    }

    #[test]
    fn a_point_due_compass_north_projects_above_the_reference_point() {
        let sheet = Projection::new(&catalog(), Vec2::new(640.0, 400.0));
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
        let size = Vec2::new(500.0, 400.0);
        let before = Projection::new(&locations, size).project(surface.position);
        locations
            .locations
            .retain(|location| location.id != relay.id);
        assert_eq!(
            Projection::new(&locations, size).project(surface.position),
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
        let sheet = world
            .spawn((
                SurfaceSheet,
                ComputedNode {
                    size,
                    inverse_scale_factor: 1.0,
                    ..default()
                },
            ))
            .id();
        let interior = world.spawn(InteriorPins).id();
        let anchor = world.spawn((LastDiscoveredText, Text::default())).id();
        let date_entity = spawn_calendar_fixture(world);
        app.update();
        let world = app.world_mut();
        assert_sheet(world, sheet, &[]);
        assert_eq!(text_in(world, interior), ["No discoveries"]);
        assert_eq!(
            world.get::<Text>(date_entity).expect("date").0,
            "Pluna · Day 1"
        );
        assert_eq!(highlighted_weekdays(world), vec![Weekday::Pluna]);

        let mut discovery = world
            .get_mut::<DiscoveredLocations>(player)
            .expect("player owns discovered places");
        discovery.0.extend([surface.id, relay.id]);
        world
            .entity_mut(player)
            .insert(LastDiscovery(Some(relay.id)));
        app.update();
        let world = app.world_mut();
        assert_sheet(world, sheet, &[&surface.name]);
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

    fn assert_sheet(world: &mut World, sheet: Entity, extra_names: &[&str]) {
        let locations = world.resource::<Locations>();
        let initially_discovered = DiscoveredLocations::default();
        let start = known_locations(locations, &initially_discovered)
            .next()
            .expect("starting location");
        let mut expected = vec![start.name.clone()];
        expected.extend(extra_names.iter().map(|name| (*name).to_owned()));
        let mut marks = [0; 3];
        for landmark in &locations.landmarks {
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
            world.get::<Children>(sheet).expect("surface marks").len(),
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

    fn spawn_calendar_fixture(world: &mut World) -> Entity {
        let date = world.spawn((DateText, Text::default())).id();
        for &weekday in Weekday::VARIANTS {
            world
                .spawn((
                    WeekdayChip(weekday),
                    BackgroundColor(menu_ui::IDLE),
                    BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                ))
                .with_child((Text::new(weekday.name()), TextColor(INACTIVE_WEEKDAY_TEXT)));
        }
        date
    }

    fn highlighted_weekdays(world: &mut World) -> Vec<Weekday> {
        world
            .query::<(&WeekdayChip, &BackgroundColor, &BorderColor)>()
            .iter(world)
            .filter(|(_, bg, border)| {
                bg.0 == menu_ui::SELECTED
                    && **border == BorderColor::all(menu_ui::MENU_SELECTED_BORDER)
            })
            .map(|(chip, _, _)| chip.0)
            .collect()
    }

    #[test]
    fn six_day_week_rolls_over_and_widens_max_stored_day() {
        let expected_names = ["Pluna", "Chara", "Stygia", "Kerros", "Nix", "Hydra"];
        let actual_names: Vec<_> = Weekday::VARIANTS.iter().map(|day| day.name()).collect();
        assert_eq!(actual_names, expected_names);

        let mut app = App::new();
        app.init_resource::<PlayerMenu>()
            .init_resource::<RespawnClock>()
            .add_systems(Update, refresh);
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Map);
        world.spawn((SurfaceSheet, ComputedNode::default()));
        world.spawn(InteriorPins);
        world.spawn((LastDiscoveredText, Text::default()));
        let date_entity = spawn_calendar_fixture(world);

        for (day, weekday, label) in [
            (0, Weekday::Pluna, "Pluna · Day 1"),
            (1, Weekday::Chara, "Chara · Day 2"),
            (2, Weekday::Stygia, "Stygia · Day 3"),
            (3, Weekday::Kerros, "Kerros · Day 4"),
            (4, Weekday::Nix, "Nix · Day 5"),
            (5, Weekday::Hydra, "Hydra · Day 6"),
            (6, Weekday::Pluna, "Pluna · Day 7"),
            (9, Weekday::Kerros, "Kerros · Day 10"),
            (u32::MAX, Weekday::Kerros, "Kerros · Day 4294967296"),
        ] {
            let date = PlutonianDate::from_day(day);
            assert_eq!(date.weekday, weekday);
            assert_eq!(date.day_number, u64::from(day) + 1);
            assert_eq!(date.to_string(), label);

            app.world_mut().resource_mut::<RespawnClock>().set_day(day);
            app.update();
            assert_eq!(app.world().get::<Text>(date_entity).expect("date").0, label);
            assert_eq!(highlighted_weekdays(app.world_mut()), vec![weekday]);
        }
    }
}
