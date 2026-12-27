//! Active player temporary status effects HUD (#897).
//!
//! Reads directly from [`ActorStatuses`] and the validated [`Statuses`]
//! catalog without maintaining any separate UI timers. Renders active,
//! reserved, suppressed, and cooling-down entries in the top-left corner
//! during unobstructed gameplay, and hides cleanly whenever cleared or
//! when a gameplay gate closes.

use super::{HUD_TEXT_BACKING, compass::BELOW_COMPASS_TOP_PX, text_style};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use plutonian_game::player_menu::PlayerMenu;
use plutonian_game::{
    GameState,
    combat::{CombatSystems, Dead},
    content::{ContentId, StatusDirection, StatusQuantity, StatusStrength, StatusUnit, Statuses},
    dialogue::Dialogue,
    interaction::InteractionSystems,
    player::Player,
    save::BedSaveSet,
    statuses::{ActorStatuses, StatusInstanceId, StatusSourceKey, StatusSystems},
};
use std::collections::{BTreeMap, BTreeSet};

const STATUS_HUD_LEFT_PX: f32 = 24.0;
const STATUS_HUD_MAX_WIDTH_PX: f32 = 210.0;
const STATUS_HUD_GAP_PX: f32 = 6.0;
const STATUS_CHIP_PAD_X_PX: f32 = 10.0;
const STATUS_CHIP_PAD_Y_PX: f32 = 5.0;
const STATUS_TITLE_SIZE_PX: f32 = 14.0;
const STATUS_DETAIL_SIZE_PX: f32 = 12.0;

/// Visual styling for each status entry state, matching the existing HUD
/// palette (cyan active, amber reserved, muted grey suppressed/cooldown).
const ACTIVE_BORDER: Color = Color::srgb(0.36, 0.78, 0.88);
const ACTIVE_TEXT: Color = Color::srgb(0.94, 0.98, 1.0);
const RESERVED_BORDER: Color = Color::srgb(0.86, 0.62, 0.28);
const RESERVED_TEXT: Color = Color::srgb(0.98, 0.84, 0.56);
const SUPPRESSED_BORDER: Color = Color::srgb(0.38, 0.42, 0.48);
const SUPPRESSED_TEXT: Color = Color::srgba(0.66, 0.70, 0.76, 0.82);
const COOLDOWN_BORDER: Color = Color::srgb(0.46, 0.54, 0.62);
const COOLDOWN_TEXT: Color = Color::srgb(0.76, 0.84, 0.90);

pub(crate) struct StatusHudPlugin;

impl Plugin for StatusHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(
            Update,
            refresh
                .after(InteractionSystems)
                .after(CombatSystems::Resolve)
                .after(StatusSystems::Apply)
                .after(BedSaveSet),
        );
    }
}

/// Classification of one rendered status chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusHudState {
    Active,
    Reserved,
    Suppressed,
    CoolingDown,
}

/// Read-only display model for one row in the active status HUD.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StatusHudEntry {
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) state: StatusHudState,
    pub(crate) key: StatusHudEntryKey,
}

/// Stable identity for reconciling chip entities without unnecessary despawns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusHudEntryKey {
    Instance(StatusInstanceId),
    Cooldown(StatusSourceKey),
}

/// Format remaining gameplay time rounded up to tenths of a second so a live
/// effect or cooldown never briefly reads `0.0s` before its deadline passes.
fn format_remaining_s(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).ceil() / 10.0;
    format!("{tenths:.1}s")
}

/// Format a status strength in the unit its quantity is felt in.
pub(super) fn format_strength(strength: StatusStrength, quantity: StatusQuantity) -> String {
    let sign = match strength.direction {
        StatusDirection::Increase => "+",
        StatusDirection::Decrease => "-",
    };
    let mut amount = f64::from(strength.amount);
    if quantity == StatusQuantity::Defense {
        // Hits resolve in whole points of defense.
        amount = amount.round();
    }
    let rounded = amount.round();
    let value = if (amount - rounded).abs() <= 1e-6 {
        format!("{rounded:.0}")
    } else {
        format!("{amount:.1}")
    };
    let unit = match strength.unit {
        StatusUnit::Percent => "%",
        StatusUnit::Flat if quantity == StatusQuantity::HealthRegeneration => " health/s",
        StatusUnit::Flat => "",
    };
    format!("{sign}{value}{unit}")
}

fn format_uses(remaining: u32, reserved: u32) -> String {
    let noun = if remaining == 1 { "use" } else { "uses" };
    if reserved > 0 {
        format!("{remaining} {noun} ({reserved} reserved)")
    } else {
        format!("{remaining} {noun}")
    }
}

/// Project `ActorStatuses` directly into ordered HUD entries using the shared
/// catalog evaluation for suppression and live timers/uses/cooldowns.
///
/// Mutates nothing and keeps no separate timer state.
pub(crate) fn resolve_status_entries(
    statuses: &ActorStatuses,
    catalog: &Statuses,
) -> Vec<StatusHudEntry> {
    if statuses.is_empty() {
        return Vec::new();
    }
    let mut stack_counts: BTreeMap<(ContentId, ContentId), u32> = BTreeMap::new();
    let mut quantities = BTreeSet::new();
    for instance in statuses.instances() {
        *stack_counts
            .entry((instance.group_id, instance.key.effect_id))
            .or_default() += 1;
        if let Some(group) = catalog.group(instance.group_id) {
            quantities.insert(group.quantity);
        }
    }

    let mut stack_seen: BTreeMap<(ContentId, ContentId), u32> = BTreeMap::new();
    let mut ordered_instances = Vec::new();
    for quantity in quantities {
        let evaluation = statuses.evaluate_quantity(catalog, quantity);
        for group in evaluation.groups {
            for view in group.contributors.into_iter().chain(group.suppressed) {
                ordered_instances.push((quantity, view));
            }
        }
    }
    ordered_instances.sort_by_key(|(_, view)| (view.group_id, view.accepted_order));

    let mut entries = Vec::with_capacity(ordered_instances.len() + statuses.cooldowns().len());
    for (quantity, view) in ordered_instances {
        let pair = (view.group_id, view.key.effect_id);
        let stack_total = stack_counts.get(&pair).copied().unwrap_or(1);
        let stack_index = stack_seen
            .entry(pair)
            .and_modify(|count| *count += 1)
            .or_insert(1);
        let name = catalog.get(view.key.effect_id).map_or_else(
            || view.key.effect_id.as_str().to_owned(),
            |def| def.name.clone(),
        );
        let title = if stack_total > 1 {
            format!("{name}  ·  Stack {stack_index}/{stack_total}")
        } else {
            name
        };

        let mut parts = Vec::with_capacity(4);
        let state = if view.suppressed {
            parts.push("Suppressed".to_owned());
            StatusHudState::Suppressed
        } else if view.reserved_uses > 0 {
            parts.push("Reserved".to_owned());
            StatusHudState::Reserved
        } else {
            StatusHudState::Active
        };
        parts.push(format_strength(view.strength, quantity));
        if let Some(remaining_uses) = view.remaining_uses {
            parts.push(format_uses(remaining_uses, view.reserved_uses));
        }
        if let Some(remaining_s) = view.remaining_s {
            parts.push(format_remaining_s(remaining_s));
        }

        entries.push(StatusHudEntry {
            title,
            detail: parts.join("  ·  "),
            state,
            key: StatusHudEntryKey::Instance(view.id),
        });
    }

    for (&key, &remaining_s) in statuses.cooldowns() {
        if remaining_s <= 0.0 {
            continue;
        }
        let name = catalog
            .get(key.effect_id)
            .map_or_else(|| key.effect_id.as_str().to_owned(), |def| def.name.clone());
        entries.push(StatusHudEntry {
            title: name,
            detail: format!("Cooldown  ·  {}", format_remaining_s(remaining_s)),
            state: StatusHudState::CoolingDown,
            key: StatusHudEntryKey::Cooldown(key),
        });
    }
    entries
}

fn state_colors(state: StatusHudState) -> (Color, Color) {
    match state {
        StatusHudState::Active => (ACTIVE_BORDER, ACTIVE_TEXT),
        StatusHudState::Reserved => (RESERVED_BORDER, RESERVED_TEXT),
        StatusHudState::Suppressed => (SUPPRESSED_BORDER, SUPPRESSED_TEXT),
        StatusHudState::CoolingDown => (COOLDOWN_BORDER, COOLDOWN_TEXT),
    }
}

#[derive(Component)]
pub(crate) struct StatusHudPanel;

#[derive(Component)]
struct StatusHudRow {
    key: StatusHudEntryKey,
    title: Entity,
    detail: Entity,
}

/// Snapshot of a displayed row for tests and desktop smoke assertions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayedStatusRow {
    pub title: String,
    pub detail: String,
    pub state: StatusHudState,
}

fn decode_row_state(border: Color) -> StatusHudState {
    if border == ACTIVE_BORDER {
        StatusHudState::Active
    } else if border == RESERVED_BORDER {
        StatusHudState::Reserved
    } else if border == SUPPRESSED_BORDER {
        StatusHudState::Suppressed
    } else if border == COOLDOWN_BORDER {
        StatusHudState::CoolingDown
    } else {
        panic!("unexpected status HUD border color: {border:?}");
    }
}

/// Read the currently displayed status rows, or empty when hidden.
#[cfg(test)]
pub(crate) fn displayed_statuses(world: &mut World) -> Vec<DisplayedStatusRow> {
    let (panel_node, children) = world
        .query_filtered::<(&Node, Option<&Children>), With<StatusHudPanel>>()
        .single(world)
        .expect("status HUD panel");
    if panel_node.display == Display::None {
        return Vec::new();
    }
    let Some(children) = children else {
        return Vec::new();
    };
    let child_ids: Vec<Entity> = children.iter().collect();
    child_ids
        .into_iter()
        .map(|entity| {
            let row = world
                .get::<StatusHudRow>(entity)
                .expect("status HUD child is a row");
            let border = world
                .get::<BorderColor>(entity)
                .expect("status HUD row has border");
            let title = world
                .get::<Text>(row.title)
                .expect("status HUD row title")
                .0
                .clone();
            let detail = world
                .get::<Text>(row.detail)
                .expect("status HUD row detail")
                .0
                .clone();
            DisplayedStatusRow {
                title,
                detail,
                state: decode_row_state(border.top),
            }
        })
        .collect()
}

/// Read-only view of the rendered status HUD for desktop smoke assertions.
#[derive(SystemParam)]
pub struct StatusHudRead<'w, 's> {
    panel: Query<'w, 's, (&'static Node, Option<&'static Children>), With<StatusHudPanel>>,
    rows: Query<'w, 's, (&'static StatusHudRow, &'static BorderColor)>,
    texts: Query<'w, 's, &'static Text>,
}

impl StatusHudRead<'_, '_> {
    pub fn displayed(&self) -> Vec<DisplayedStatusRow> {
        let Ok((node, children)) = self.panel.single() else {
            return Vec::new();
        };
        if node.display == Display::None {
            return Vec::new();
        }
        let Some(children) = children else {
            return Vec::new();
        };
        children
            .iter()
            .filter_map(|entity| {
                let (row, border) = self.rows.get(entity).ok()?;
                let title = self.texts.get(row.title).ok()?.0.clone();
                let detail = self.texts.get(row.detail).ok()?.0.clone();
                Some(DisplayedStatusRow {
                    title,
                    detail,
                    state: decode_row_state(border.top),
                })
            })
            .collect()
    }
}

fn setup(mut commands: Commands) {
    commands.spawn((
        StatusHudPanel,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            left: px(STATUS_HUD_LEFT_PX),
            top: px(BELOW_COMPASS_TOP_PX),
            max_width: px(STATUS_HUD_MAX_WIDTH_PX),
            flex_direction: FlexDirection::Column,
            row_gap: px(STATUS_HUD_GAP_PX),
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn refresh(
    state: Res<State<GameState>>,
    catalog: Option<Res<Statuses>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    player: Query<Option<Ref<ActorStatuses>>, (With<Player>, Without<Dead>)>,
    panel: Single<(Entity, &mut Node, Option<&Children>), With<StatusHudPanel>>,
    mut rows: Query<(&StatusHudRow, &mut BorderColor)>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
    mut commands: Commands,
    mut last_playing: Local<bool>,
) {
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    let (panel_entity, mut panel_node, children) = panel.into_inner();
    let Some((definitions, Some(statuses))) = catalog
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing)
    else {
        *last_playing = false;
        hide_panel(&mut panel_node, children, &mut commands);
        return;
    };

    let catalog_changed = catalog.as_ref().is_some_and(|catalog| catalog.is_changed());
    let gate_changed = !*last_playing;
    *last_playing = true;
    if children.is_some() && !gate_changed && !catalog_changed && !statuses.is_changed() {
        return;
    }

    let entries = resolve_status_entries(&statuses, definitions);
    if entries.is_empty() {
        hide_panel(&mut panel_node, children, &mut commands);
        return;
    }

    if panel_node.display != Display::Flex {
        panel_node.display = Display::Flex;
    }
    let same_structure = children.is_some_and(|children| {
        children.len() == entries.len()
            && children
                .iter()
                .zip(entries.iter())
                .all(|(entity, entry)| rows.get(entity).is_ok_and(|(row, _)| row.key == entry.key))
    });
    if same_structure {
        let Some(children) = children else {
            return;
        };
        for (entity, entry) in children.iter().zip(entries.iter()) {
            let Ok((row, mut border)) = rows.get_mut(entity) else {
                continue;
            };
            let (border_color, text_color) = state_colors(entry.state);
            border.set_if_neq(BorderColor::all(border_color));
            if let Ok((mut title, mut color)) = texts.get_mut(row.title) {
                // Compare before cloning: a timed status re-resolves every
                // fixed tick, but its tenths digit changes far less often.
                if title.0 != entry.title {
                    title.set_if_neq(Text::new(entry.title.clone()));
                }
                color.set_if_neq(TextColor(text_color));
            }
            if let Ok((mut detail, mut color)) = texts.get_mut(row.detail) {
                if detail.0 != entry.detail {
                    detail.set_if_neq(Text::new(entry.detail.clone()));
                }
                color.set_if_neq(TextColor(text_color));
            }
        }
        return;
    }

    for &child in children.into_iter().flatten() {
        commands.entity(child).despawn();
    }
    for entry in entries {
        spawn_row(&mut commands, panel_entity, &entry);
    }
}

fn spawn_row(commands: &mut Commands, panel: Entity, entry: &StatusHudEntry) {
    let (border_color, text_color) = state_colors(entry.state);
    let title = commands
        .spawn((
            Text::new(entry.title.clone()),
            text_style(STATUS_TITLE_SIZE_PX).0,
            TextColor(text_color),
            Pickable::IGNORE,
        ))
        .id();
    let detail = commands
        .spawn((
            Text::new(entry.detail.clone()),
            text_style(STATUS_DETAIL_SIZE_PX).0,
            TextColor(text_color),
            TextLayout::new(Justify::Left, LineBreak::WordBoundary),
            Pickable::IGNORE,
        ))
        .id();
    let row = commands
        .spawn((
            ChildOf(panel),
            StatusHudRow {
                key: entry.key,
                title,
                detail,
            },
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(1.0),
                max_width: px(STATUS_HUD_MAX_WIDTH_PX),
                padding: UiRect::axes(px(STATUS_CHIP_PAD_X_PX), px(STATUS_CHIP_PAD_Y_PX)),
                border: UiRect::new(px(3.0), px(1.0), px(1.0), px(1.0)),
                border_radius: BorderRadius::all(px(3.0)),
                ..default()
            },
            BackgroundColor(HUD_TEXT_BACKING),
            BorderColor::all(border_color),
            Pickable::IGNORE,
        ))
        .id();
    commands.entity(title).insert(ChildOf(row));
    commands.entity(detail).insert(ChildOf(row));
}

fn hide_panel(panel_node: &mut Mut<Node>, children: Option<&Children>, commands: &mut Commands) {
    if panel_node.display != Display::None {
        panel_node.display = Display::None;
    }
    for &child in children.into_iter().flatten() {
        commands.entity(child).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::{
        content::{
            ActorCapability, ActorKind, StatusCombinationPolicy, StatusDefinition,
            StatusEventCondition, StatusGroupDefinition, StatusQuantity, StatusReapplicationPolicy,
            StatusRecipient, StatusTriggerEvent, test_statuses,
        },
        player_menu::MenuTab,
        statuses::StatusSourceKey,
        test_app::{base_app, finish_app},
    };
    use std::time::Duration;

    fn status_hud_app(catalog: Statuses) -> App {
        let mut app = base_app(Duration::from_millis(20));
        app.insert_resource(catalog)
            .init_resource::<PlayerMenu>()
            .init_resource::<Dialogue>()
            .add_plugins(StatusHudPlugin);
        finish_app(&mut app, 0);
        app
    }

    fn key(effect: &str, grant: &str, bits: u64) -> StatusSourceKey {
        StatusSourceKey {
            effect_id: ContentId::new(effect),
            grant_id: ContentId::new(grant),
            source_actor: Entity::from_bits(bits),
        }
    }

    fn multi_instance_discount_catalog() -> Statuses {
        let group_id = ContentId::new("power_cost_discount");
        let weak = StatusDefinition {
            id: ContentId::new("weak_discount"),
            name: "Minor Focus".into(),
            description: "Smaller cast discount.".into(),
            group: group_id,
            trigger: StatusTriggerEvent::ConfirmedHit,
            conditions: Vec::<StatusEventCondition>::new(),
            recipient: StatusRecipient::SourceActor,
            eligible_actors: vec![ActorKind::Player],
            required_capabilities: vec![ActorCapability::Casting],
            strength: StatusStrength {
                direction: StatusDirection::Decrease,
                amount: 10.0,
                unit: StatusUnit::Percent,
            },
            duration_s: None,
            uses: Some(1),
            cooldown_s: Some(4.0),
        };
        let strong = StatusDefinition {
            id: ContentId::new("strong_discount"),
            name: "Major Focus".into(),
            description: "Larger cast discount.".into(),
            group: group_id,
            trigger: StatusTriggerEvent::ConfirmedHit,
            conditions: Vec::<StatusEventCondition>::new(),
            recipient: StatusRecipient::SourceActor,
            eligible_actors: vec![ActorKind::Player],
            required_capabilities: vec![ActorCapability::Casting],
            strength: StatusStrength {
                direction: StatusDirection::Decrease,
                amount: 30.0,
                unit: StatusUnit::Percent,
            },
            duration_s: Some(5.0),
            uses: Some(1),
            cooldown_s: Some(6.0),
        };
        Statuses {
            groups: vec![StatusGroupDefinition {
                id: group_id,
                quantity: StatusQuantity::PowerCost,
                direction: StatusDirection::Decrease,
                unit: StatusUnit::Percent,
                combination: StatusCombinationPolicy::Strongest,
                reapplication: StatusReapplicationPolicy::Accumulate,
                max_instances: 2,
                min_magnitude: None,
                max_magnitude: 50.0,
            }],
            statuses: vec![weak, strong],
        }
    }

    #[test]
    fn hud_displays_active_reserved_cooldown_and_cleared_states() {
        let catalog = test_statuses().clone();
        let discount = catalog
            .get(ContentId::new("next_cast_discount"))
            .expect("shipped discount");
        let group = catalog.group(discount.group).expect("discount group");
        let source_key = key("next_cast_discount", "scenario_staff", 1);

        let mut app = status_hud_app(catalog.clone());
        let player = app
            .world_mut()
            .spawn((Player::default(), ActorStatuses::default()))
            .id();
        app.update();
        assert!(displayed_statuses(app.world_mut()).is_empty());

        // Active limited-use effect.
        let instance = app
            .world_mut()
            .get_mut::<ActorStatuses>(player)
            .expect("statuses")
            .admit(discount, group, source_key)
            .expect("admit discount");
        app.update();
        let rows = displayed_statuses(app.world_mut());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, discount.name);
        assert_eq!(rows[0].state, StatusHudState::Active);
        let uses = discount.uses.expect("discount is uses-limited");
        assert!(
            rows[0].detail.contains(&format_uses(uses, 0)),
            "{}",
            rows[0].detail
        );
        assert!(
            rows[0].detail.contains(&format_strength(
                discount.strength,
                StatusQuantity::PowerCost
            )),
            "{}",
            rows[0].detail
        );

        // Reserved use during cast.
        assert!(
            app.world_mut()
                .get_mut::<ActorStatuses>(player)
                .expect("statuses")
                .reserve_use(instance)
        );
        app.update();
        let rows = displayed_statuses(app.world_mut());
        assert_eq!(rows[0].state, StatusHudState::Reserved);
        assert!(
            rows[0].detail.contains(&format_uses(uses, 1)),
            "{}",
            rows[0].detail
        );

        // Commit transitions straight to cooling down with live remaining time.
        let outcome = app
            .world_mut()
            .get_mut::<ActorStatuses>(player)
            .expect("statuses")
            .commit_reserved_use(instance)
            .expect("commit reserved use");
        assert!(outcome.expired && outcome.cooldown_started);
        app.update();
        let rows = displayed_statuses(app.world_mut());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].state, StatusHudState::CoolingDown);
        let cooldown_s = f64::from(discount.cooldown_s.expect("discount cools down"));
        assert!(
            rows[0].detail.contains(&format_remaining_s(cooldown_s)),
            "{}",
            rows[0].detail
        );

        // Shared timer advancement updates the readout without any UI timer.
        app.world_mut()
            .get_mut::<ActorStatuses>(player)
            .expect("statuses")
            .advance(1.5);
        app.update();
        let rows = displayed_statuses(app.world_mut());
        assert!(
            rows[0]
                .detail
                .contains(&format_remaining_s(cooldown_s - 1.5)),
            "{}",
            rows[0].detail
        );

        // Clearing removes every row and hides the panel.
        app.world_mut()
            .get_mut::<ActorStatuses>(player)
            .expect("statuses")
            .clear();
        app.update();
        assert!(displayed_statuses(app.world_mut()).is_empty());
    }

    #[test]
    fn hud_displays_suppressed_runner_up_and_accumulated_stacks() {
        let catalog = multi_instance_discount_catalog();
        let weak = catalog
            .get(ContentId::new("weak_discount"))
            .expect("weak discount");
        let strong = catalog
            .get(ContentId::new("strong_discount"))
            .expect("strong discount");
        let group = catalog.group(weak.group).expect("discount group");

        let mut app = status_hud_app(catalog.clone());
        let mut statuses = ActorStatuses::default();
        statuses
            .admit(weak, group, key("weak_discount", "grant_a", 1))
            .expect("admit weak");
        statuses
            .admit(strong, group, key("strong_discount", "grant_b", 2))
            .expect("admit strong");
        app.world_mut().spawn((Player::default(), statuses));
        app.update();
        let rows = displayed_statuses(app.world_mut());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, weak.name);
        assert_eq!(rows[0].state, StatusHudState::Suppressed);
        assert_eq!(rows[1].title, strong.name);
        assert_eq!(rows[1].state, StatusHudState::Active);
        assert!(
            rows[1].detail.contains(&format_remaining_s(f64::from(
                strong.duration_s.expect("strong is timed")
            ))),
            "{}",
            rows[1].detail
        );

        // Accumulated instances of the same effect display stack labels and
        // independent timers plus their OnAdmission cooldowns.
        let shipped = test_statuses().clone();
        let slow = shipped
            .get(ContentId::new("timed_movement_slow"))
            .expect("shipped slow");
        let slow_group = shipped.group(slow.group).expect("slow group");
        let mut stacked = ActorStatuses::default();
        stacked
            .admit(slow, slow_group, key("timed_movement_slow", "sword", 10))
            .expect("first slow");
        stacked.advance(1.0);
        stacked
            .admit(slow, slow_group, key("timed_movement_slow", "spear", 11))
            .expect("second slow");
        let entries = resolve_status_entries(&stacked, &shipped);
        let slow_duration_s = f64::from(slow.duration_s.expect("slow is timed"));
        assert_eq!(
            entries[0].title,
            format!("{}  ·  Stack {}/{}", slow.name, 1, 2)
        );
        assert!(
            entries[0]
                .detail
                .contains(&format_remaining_s(slow_duration_s - 1.0)),
            "{}",
            entries[0].detail
        );
        assert_eq!(
            entries[1].title,
            format!("{}  ·  Stack {}/{}", slow.name, 2, 2)
        );
        assert!(
            entries[1]
                .detail
                .contains(&format_remaining_s(slow_duration_s)),
            "{}",
            entries[1].detail
        );
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.state == StatusHudState::CoolingDown)
                .count(),
            2,
            "OnAdmission cooldowns stay visible alongside active instances"
        );
    }

    #[test]
    fn hud_hides_across_gameplay_gates_and_death() {
        let catalog = test_statuses().clone();
        let slow = catalog
            .get(ContentId::new("timed_movement_slow"))
            .expect("shipped slow");
        let group = catalog.group(slow.group).expect("slow group");
        let mut statuses = ActorStatuses::default();
        statuses
            .admit(slow, group, key("timed_movement_slow", "spear", 5))
            .expect("admit slow");

        let mut app = status_hud_app(catalog);
        let player = app.world_mut().spawn((Player::default(), statuses)).id();
        app.update();
        assert!(!displayed_statuses(app.world_mut()).is_empty());

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        app.update();
        assert!(displayed_statuses(app.world_mut()).is_empty());

        *app.world_mut().resource_mut::<PlayerMenu>() = PlayerMenu::default();
        app.update();
        assert!(!displayed_statuses(app.world_mut()).is_empty());

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        app.update();
        assert!(displayed_statuses(app.world_mut()).is_empty());

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert!(!displayed_statuses(app.world_mut()).is_empty());

        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert!(displayed_statuses(app.world_mut()).is_empty());
    }
}
