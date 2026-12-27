use super::{
    BAR_TRACK_COLOR, HUD_SLOT_BG_ALPHA, HUD_SLOT_BORDER, HUD_SLOT_UNAVAILABLE_BG_ALPHA,
    HUD_SLOT_UNAVAILABLE_BORDER, HUD_SLOT_UNAVAILABLE_GLYPH_TINT, STATUS_BAR_STACK_HEIGHT_PX,
    bottom_hud_side_spacer, bottom_hud_track_spacer, hud_slot_glyph, hud_slot_node,
    spawn_bottom_hud_row, text_style,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use plutonian_game::player_menu::PlayerMenu;
use plutonian_game::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::{CombatSystems, Dead, Uumma},
    content::{ContentId, PowerDefinition, Powers, Statuses},
    dialogue::Dialogue,
    interaction::InteractionSystems,
    player::Player,
    powers::{KnownPowers, power_cast_context, quote_power_cost},
    save::BedSaveSet,
    skills::{SkillContext, SkillModifiers},
    statuses::{ActorStatuses, StatusSystems},
};
use std::collections::BTreeMap;

/// Horizontal gap between the active Power icon and the left edge of the
/// centered pool-bar stack.
const POWER_ICON_GAP_PX: f32 = 12.0;
/// Square side length matching the three stacked pool bars and one-handed
/// ranged weapon slots.
const ICON_SIZE_PX: f32 = STATUS_BAR_STACK_HEIGHT_PX;
const BADGE_TEXT_SIZE_PX: f32 = 11.0;
/// High-opacity badge backing so effective cost digits stay legible over bright
/// Power glyphs such as Heal.
const BADGE_BG_ALPHA: f32 = 0.94;
/// Costs closer than this are treated as the same displayed price.
pub(super) const POWER_COST_DISPLAY_EPSILON: f64 = 1e-9;
/// Accent border and badge color for a ready Power priced below its catalog cost.
pub(super) const POWER_DISCOUNTED_COLOR: Color = Color::srgb(0.42, 0.90, 0.72);
/// Border and badge color for an unmet Focus requirement, kept distinct from
/// greyed-out resource shortage so both failure modes read clearly at a glance.
pub(super) const POWER_UNMET_FOCUS_COLOR: Color = Color::srgb(0.86, 0.62, 0.28);
const POWER_SHORTAGE_TEXT_COLOR: Color = Color::srgba(0.62, 0.66, 0.70, 0.75);

/// Canonical mapping from stable Power content ID to its HUD icon asset path.
const POWER_ICONS: &[(ContentId, &str)] = &[
    (ContentId::new("heal"), "ui/power_heal.png"),
    (
        ContentId::new("crystalline_ward"),
        "ui/power_crystalline_ward.png",
    ),
    (ContentId::new("second_wind"), "ui/power_second_wind.png"),
    (ContentId::new("mending"), "ui/power_mending.png"),
    (ContentId::new("crystal_bolt"), "ui/power_crystal_bolt.png"),
    (ContentId::new("frost_pulse"), "ui/power_frost_pulse.png"),
    (ContentId::new("rime_bolt"), "ui/power_rime_bolt.png"),
    (
        ContentId::new("crystal_lance"),
        "ui/power_crystal_lance.png",
    ),
];

pub(crate) struct PowerHudPlugin;

impl Plugin for PowerHudPlugin {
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

/// Why the active Power can or cannot currently be cast, derived from the
/// same Focus gate and read-only cost quote that cast start enforces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerAvailability {
    /// Meets minimum Focus and has enough Uumma for the effective cost.
    Ready,
    /// Meets minimum Focus, but current Uumma is below the effective cost.
    InsufficientUumma,
    /// Focus is below the Power's minimum requirement; a discount never waives it.
    UnmetFocus { required: u8, current: u8 },
}

/// Evaluate Power availability using cast start's exact ordering:
/// minimum Focus first (never waived by a discount), then Uumma against
/// the quoted effective cost.
pub(super) fn power_availability(
    definition: &PowerDefinition,
    ranks: Option<&AttributeRanks>,
    uumma: f64,
    effective_cost: f64,
) -> PowerAvailability {
    if let Some(ranks) = ranks {
        let current = ranks.rank(AttributeId::Focus);
        if current < definition.min_focus {
            return PowerAvailability::UnmetFocus {
                required: definition.min_focus,
                current,
            };
        }
    }
    if uumma >= effective_cost {
        PowerAvailability::Ready
    } else {
        PowerAvailability::InsufficientUumma
    }
}

/// Format an effective Power cost compactly without a trailing `.0`.
pub fn format_cost_badge(cost: f64) -> String {
    let rounded = cost.round();
    if (cost - rounded).abs() <= POWER_COST_DISPLAY_EPSILON {
        format!("{rounded:.0}")
    } else {
        format!("{cost:.1}")
    }
}

/// Complete HUD readout for the player's active Power on one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PowerHudView {
    Hidden,
    Visible {
        power: ContentId,
        cost: f64,
        base_cost: f64,
        availability: PowerAvailability,
    },
}

/// Last quoted cost reused across frames until an input that can change it
/// (active Power, stationary fact, or a changed catalog, modifier set or
/// status state) moves. Affordability itself is still compared against
/// current Uumma and Focus every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HudQuoteCache {
    power: ContentId,
    stationary: bool,
    cost: f64,
    base_cost: f64,
    min_focus: u8,
}

/// Resolve what the active Power HUD should display from the player's state.
///
/// Availability checks minimum Focus first and then compares current Uumma
/// against the same read-only quote a cast would start from under `context`,
/// never the bare catalog cost. Asking repeatedly spends and reserves nothing.
#[cfg(test)]
pub(crate) fn resolve_hud_view(
    known: &KnownPowers,
    uumma: &Uumma,
    powers: &Powers,
    ranks: Option<&AttributeRanks>,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
    statuses: Option<&ActorStatuses>,
    catalog: Option<&Statuses>,
) -> PowerHudView {
    quoted_hud_cost(known, powers, modifiers, context, statuses, catalog).map_or(
        PowerHudView::Hidden,
        |(power, definition, cost)| PowerHudView::Visible {
            power,
            cost,
            base_cost: f64::from(definition.cost),
            availability: power_availability(definition, ranks, uumma.current(), cost),
        },
    )
}

/// The active Power, its definition, and its quoted cost, or `None` when
/// there is nothing to show. Shared by the pure view above and the refresh
/// system's cache miss.
fn quoted_hud_cost<'a>(
    known: &KnownPowers,
    powers: &'a Powers,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
    statuses: Option<&ActorStatuses>,
    catalog: Option<&Statuses>,
) -> Option<(ContentId, &'a PowerDefinition, f64)> {
    let power = known.active()?;
    let definition = powers.get(power).ok()?;
    Some((
        power,
        definition,
        quote_power_cost(definition, modifiers, context, statuses, catalog).cost,
    ))
}

#[derive(Resource)]
struct PowerIconAssets {
    icons: BTreeMap<ContentId, Handle<Image>>,
}

impl PowerIconAssets {
    fn load(assets: Option<&AssetServer>) -> Self {
        let icons = POWER_ICONS
            .iter()
            .map(|&(id, path)| {
                let handle = assets.map_or_else(Handle::default, |server| server.load(path));
                (id, handle)
            })
            .collect();
        Self { icons }
    }

    fn handle(&self, id: ContentId) -> Option<&Handle<Image>> {
        self.icons.get(&id)
    }
}

#[derive(Component)]
pub struct PowerHudSlot;

#[derive(Component)]
struct PowerHudGlyph;

/// Compact effective-cost or unmet-Focus badge carried on the Power icon slot.
#[derive(Component)]
pub(crate) struct PowerHudBadge;

/// Visual state read back from the rendered Power HUD slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayedPowerHud {
    pub power: ContentId,
    pub badge: String,
    pub state: DisplayedPowerState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayedPowerState {
    Ready,
    Discounted,
    InsufficientUumma,
    UnmetFocus,
}

fn decode_power_state(border: Color, glyph_tint: Color) -> DisplayedPowerState {
    if border == POWER_DISCOUNTED_COLOR && glyph_tint == Color::WHITE {
        DisplayedPowerState::Discounted
    } else if border == HUD_SLOT_BORDER && glyph_tint == Color::WHITE {
        DisplayedPowerState::Ready
    } else if border == HUD_SLOT_UNAVAILABLE_BORDER && glyph_tint == HUD_SLOT_UNAVAILABLE_GLYPH_TINT
    {
        DisplayedPowerState::InsufficientUumma
    } else if border == POWER_UNMET_FOCUS_COLOR && glyph_tint == HUD_SLOT_UNAVAILABLE_GLYPH_TINT {
        DisplayedPowerState::UnmetFocus
    } else {
        panic!("unexpected power HUD styling: border={border:?} glyph={glyph_tint:?}");
    }
}

/// Read the currently displayed Power ID, badge text, and visual state, or
/// `None` when hidden.
#[cfg(test)]
pub(crate) fn displayed_power(world: &mut World) -> Option<DisplayedPowerHud> {
    let (slot_display, border_top) = {
        let (node, border) = world
            .query_filtered::<(&Node, &BorderColor), With<PowerHudSlot>>()
            .single(world)
            .expect("power HUD slot");
        (node.display, border.top)
    };
    if slot_display == Display::None {
        return None;
    }
    let (glyph_image, glyph_color) = {
        let glyph = world
            .query_filtered::<&ImageNode, With<PowerHudGlyph>>()
            .single(world)
            .expect("power HUD glyph");
        (glyph.image.clone(), glyph.color)
    };
    let badge = world
        .query_filtered::<&Text, With<PowerHudBadge>>()
        .single(world)
        .expect("power HUD badge")
        .0
        .clone();
    let icons = world.resource::<PowerIconAssets>();
    let (&power, _) = icons
        .icons
        .iter()
        .find(|(_, handle)| **handle == glyph_image)
        .expect("displayed power HUD glyph matches a mapped icon");
    Some(DisplayedPowerHud {
        power,
        badge,
        state: decode_power_state(border_top, glyph_color),
    })
}

/// Read-only view of the rendered Power HUD slot for desktop smoke checks.
#[derive(SystemParam)]
pub struct PowerHudRead<'w, 's> {
    slot: Query<'w, 's, (&'static Node, &'static BorderColor), With<PowerHudSlot>>,
    glyph: Query<'w, 's, &'static ImageNode, With<PowerHudGlyph>>,
    badge: Query<'w, 's, &'static Text, With<PowerHudBadge>>,
    icons: Res<'w, PowerIconAssets>,
}

impl PowerHudRead<'_, '_> {
    pub fn displayed(&self) -> Option<DisplayedPowerHud> {
        let (node, border) = self.slot.single().ok()?;
        if node.display == Display::None {
            return None;
        }
        let glyph = self.glyph.single().ok()?;
        let badge = self.badge.single().ok()?.0.clone();
        let (&power, _) = self
            .icons
            .icons
            .iter()
            .find(|(_, handle)| **handle == glyph.image)?;
        Some(DisplayedPowerHud {
            power,
            badge,
            state: decode_power_state(border.top, glyph.color),
        })
    }
}

fn setup(mut commands: Commands, assets: Option<Res<AssetServer>>) {
    commands.insert_resource(PowerIconAssets::load(assets.as_deref()));

    let root = spawn_bottom_hud_row(&mut commands);
    // Mirror the centered pool-bar stack so the active Power icon stays anchored
    // at a fixed offset to the left of the bars across all window widths, even
    // while individual pool bars fade out.
    let left = commands
        .spawn((
            ChildOf(root),
            Node {
                padding: UiRect::right(px(POWER_ICON_GAP_PX)),
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::Center,
                ..bottom_hud_side_spacer()
            },
            Pickable::IGNORE,
        ))
        .id();
    let slot = commands
        .spawn((
            ChildOf(left),
            PowerHudSlot,
            hud_slot_node(ICON_SIZE_PX, Display::None),
            BackgroundColor(BAR_TRACK_COLOR.with_alpha(HUD_SLOT_BG_ALPHA)),
            BorderColor::all(HUD_SLOT_BORDER),
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(slot),
        PowerHudGlyph,
        hud_slot_glyph(Handle::default()),
    ));
    commands.spawn((
        ChildOf(slot),
        PowerHudBadge,
        Node {
            position_type: PositionType::Absolute,
            right: px(2),
            bottom: px(2),
            padding: UiRect::axes(px(3), px(1)),
            border_radius: BorderRadius::all(px(2)),
            ..default()
        },
        BackgroundColor(BAR_TRACK_COLOR.with_alpha(BADGE_BG_ALPHA)),
        Text::default(),
        text_style(BADGE_TEXT_SIZE_PX),
        Pickable::IGNORE,
    ));
    commands.spawn((ChildOf(root), bottom_hud_track_spacer(), Pickable::IGNORE));
    commands.spawn((ChildOf(root), bottom_hud_side_spacer(), Pickable::IGNORE));
}

fn refresh(
    state: Res<State<GameState>>,
    powers: Option<Res<Powers>>,
    catalog: Option<Res<Statuses>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    icons: Res<PowerIconAssets>,
    player: Query<
        (
            Ref<KnownPowers>,
            &Uumma,
            &Player,
            Option<Ref<AttributeRanks>>,
            Option<Ref<SkillModifiers>>,
            Option<Ref<ActorStatuses>>,
        ),
        (With<Player>, Without<Dead>),
    >,
    slot: Single<
        (&mut Node, &mut BackgroundColor, &mut BorderColor),
        (
            With<PowerHudSlot>,
            Without<PowerHudGlyph>,
            Without<PowerHudBadge>,
        ),
    >,
    glyph: Single<&mut ImageNode, With<PowerHudGlyph>>,
    badge: Single<(&mut Text, &mut TextColor), With<PowerHudBadge>>,
    mut quote_cache: Local<Option<HudQuoteCache>>,
) {
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    if !playing {
        // Drop the cached quote while hidden so changes that land during
        // Pause, Sleep, Loading, Transfer, menus, or dialogue cannot leave
        // a stale price once the HUD returns (Bevy advances last_run even
        // when is_changed() is skipped).
        *quote_cache = None;
    }
    let view = powers
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing)
        .map_or(PowerHudView::Hidden, |(definitions, player)| {
            let (known, uumma, caster, ranks, modifiers, statuses) = player;
            let context = power_cast_context(caster);
            let inputs_changed = known.is_changed()
                || powers.as_ref().is_some_and(|powers| powers.is_changed())
                || catalog.as_ref().is_some_and(|catalog| catalog.is_changed())
                || modifiers
                    .as_ref()
                    .is_some_and(|modifiers| modifiers.is_changed())
                || statuses
                    .as_ref()
                    .is_some_and(|statuses| statuses.is_changed());
            let Some(power) = known.active() else {
                *quote_cache = None;
                return PowerHudView::Hidden;
            };
            let cache_hit = !inputs_changed
                && quote_cache.as_ref().is_some_and(|cached| {
                    cached.power == power && cached.stationary == context.stationary
                });
            let (cost, base_cost, min_focus) = if cache_hit {
                let cached = quote_cache
                    .as_ref()
                    .expect("cache hit implies a cached quote");
                (cached.cost, cached.base_cost, cached.min_focus)
            } else {
                let Some((_, definition, cost)) = quoted_hud_cost(
                    &known,
                    definitions,
                    modifiers.as_deref(),
                    &context,
                    statuses.as_deref(),
                    catalog.as_deref(),
                ) else {
                    *quote_cache = None;
                    return PowerHudView::Hidden;
                };
                let base_cost = f64::from(definition.cost);
                let min_focus = definition.min_focus;
                *quote_cache = Some(HudQuoteCache {
                    power,
                    stationary: context.stationary,
                    cost,
                    base_cost,
                    min_focus,
                });
                (cost, base_cost, min_focus)
            };
            let availability = match ranks.as_deref() {
                Some(ranks) if ranks.rank(AttributeId::Focus) < min_focus => {
                    PowerAvailability::UnmetFocus {
                        required: min_focus,
                        current: ranks.rank(AttributeId::Focus),
                    }
                }
                _ if uumma.current() >= cost => PowerAvailability::Ready,
                _ => PowerAvailability::InsufficientUumma,
            };
            PowerHudView::Visible {
                power,
                cost,
                base_cost,
                availability,
            }
        });

    let (mut slot_node, mut bg, mut border) = slot.into_inner();
    let mut glyph = glyph.into_inner();
    let (mut badge_text, mut badge_color) = badge.into_inner();
    let PowerHudView::Visible {
        power,
        cost,
        base_cost,
        availability,
    } = view
    else {
        hide_slot(&mut slot_node, &mut glyph, &mut badge_text);
        return;
    };
    let Some(handle) = icons.handle(power) else {
        hide_slot(&mut slot_node, &mut glyph, &mut badge_text);
        return;
    };

    if slot_node.display != Display::Flex {
        slot_node.display = Display::Flex;
    }
    let discounted = cost + POWER_COST_DISPLAY_EPSILON < base_cost;
    let (bg_alpha, border_color, tint, label, label_color) = match availability {
        PowerAvailability::Ready if discounted => (
            HUD_SLOT_BG_ALPHA,
            POWER_DISCOUNTED_COLOR,
            Color::WHITE,
            format_cost_badge(cost),
            POWER_DISCOUNTED_COLOR,
        ),
        PowerAvailability::Ready => (
            HUD_SLOT_BG_ALPHA,
            HUD_SLOT_BORDER,
            Color::WHITE,
            format_cost_badge(cost),
            Color::WHITE,
        ),
        PowerAvailability::InsufficientUumma => (
            HUD_SLOT_UNAVAILABLE_BG_ALPHA,
            HUD_SLOT_UNAVAILABLE_BORDER,
            HUD_SLOT_UNAVAILABLE_GLYPH_TINT,
            format_cost_badge(cost),
            POWER_SHORTAGE_TEXT_COLOR,
        ),
        PowerAvailability::UnmetFocus { required, .. } => (
            HUD_SLOT_UNAVAILABLE_BG_ALPHA,
            POWER_UNMET_FOCUS_COLOR,
            HUD_SLOT_UNAVAILABLE_GLYPH_TINT,
            format!("F{required}"),
            POWER_UNMET_FOCUS_COLOR,
        ),
    };
    bg.set_if_neq(BackgroundColor(BAR_TRACK_COLOR.with_alpha(bg_alpha)));
    border.set_if_neq(BorderColor::all(border_color));
    if glyph.image != *handle {
        glyph.image = handle.clone();
    }
    if glyph.color != tint {
        glyph.color = tint;
    }
    badge_text.set_if_neq(Text::new(label));
    badge_color.set_if_neq(TextColor(label_color));
}

fn hide_slot(slot_node: &mut Mut<Node>, glyph: &mut Mut<ImageNode>, badge_text: &mut Mut<Text>) {
    if slot_node.display != Display::None {
        slot_node.display = Display::None;
    }
    let empty = Handle::default();
    if glyph.image != empty {
        glyph.image = empty;
    }
    if !badge_text.0.is_empty() {
        badge_text.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::{
        attributes::{AttributeId, AttributeRanks},
        content::{
            ModifierPolicy, SkillBuilder, SkillCondition, SkillModifierTarget, SkillsBuilder,
            test_conditional_modifier, test_powers, test_requirement, test_statuses,
        },
        player_menu::MenuTab,
        skills::SkillRanks,
        statuses::{ActorStatuses, StatusSourceKey},
        test_app::{base_app, finish_app},
    };
    use std::{collections::BTreeSet, time::Duration};

    const HEAL: ContentId = ContentId::new("heal");
    const CRYSTAL_BOLT: ContentId = ContentId::new("crystal_bolt");

    fn hud_test_app() -> App {
        let mut app = base_app(Duration::from_millis(20));
        app.init_resource::<PlayerMenu>()
            .init_resource::<Dialogue>()
            .add_plugins(PowerHudPlugin);
        finish_app(&mut app, 0);
        app
    }

    #[test]
    fn every_shipped_power_has_a_hud_icon() {
        let catalog_ids: BTreeSet<ContentId> = test_powers().ids().collect();
        let mapped_ids: BTreeSet<ContentId> = POWER_ICONS.iter().map(|&(id, _)| id).collect();
        assert_eq!(
            mapped_ids, catalog_ids,
            "every shipped Power must have a HUD icon mapping and no stale entries may remain"
        );
    }

    #[test]
    fn hidden_without_player_or_active_power() {
        let mut app = hud_test_app();
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);

        let heal_badge = format_cost_badge(f64::from(test_powers().get(HEAL).expect("heal").cost));
        let mut known = KnownPowers::default();
        known.learn(HEAL);
        let player = app
            .world_mut()
            .spawn((Player::default(), known, Uumma::new(100.0, 1.0)))
            .id();
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);

        app.world_mut()
            .get_mut::<KnownPowers>(player)
            .expect("player powers")
            .set_active(Some(HEAL))
            .expect("heal is learned");
        app.update();
        assert_eq!(
            displayed_power(app.world_mut()),
            Some(DisplayedPowerHud {
                power: HEAL,
                badge: heal_badge,
                state: DisplayedPowerState::Ready,
            })
        );

        // Clearing the active power hides the slot.
        app.world_mut()
            .get_mut::<KnownPowers>(player)
            .expect("player powers")
            .set_active(None)
            .expect("clearing active power succeeds");
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);
    }

    #[test]
    fn visibility_follows_gameplay_gates_without_requiring_ranged_weapons() {
        let mut app = hud_test_app();
        let bolt_badge = format_cost_badge(f64::from(
            test_powers().get(CRYSTAL_BOLT).expect("bolt").cost,
        ));
        let mut known = KnownPowers::default();
        known.learn(CRYSTAL_BOLT);
        known.set_active(Some(CRYSTAL_BOLT)).expect("bolt learned");
        let player = app
            .world_mut()
            .spawn((Player::default(), known, Uumma::new(100.0, 1.0)))
            .id();
        let expected = Some(DisplayedPowerHud {
            power: CRYSTAL_BOLT,
            badge: bolt_badge,
            state: DisplayedPowerState::Ready,
        });
        app.update();
        assert_eq!(displayed_power(app.world_mut()), expected);

        // Open player menu -> hidden.
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Powers);
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);

        // Close menu -> visible again.
        *app.world_mut().resource_mut::<PlayerMenu>() = PlayerMenu::default();
        app.update();
        assert_eq!(displayed_power(app.world_mut()), expected);

        // Pause game -> hidden.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert_eq!(displayed_power(app.world_mut()), expected);

        // Dead player -> hidden.
        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);
    }

    #[test]
    fn affordability_uses_exact_catalog_cost_threshold() {
        let powers = test_powers();
        let heal_cost = f64::from(powers.get(HEAL).expect("heal").cost);

        let mut known = KnownPowers::default();
        known.learn(HEAL);
        known.set_active(Some(HEAL)).expect("heal active");

        // Exactly equal to cost is ready; slightly below is resource shortage.
        let mut uumma = Uumma::new(heal_cost + 20.0, 1.0);
        uumma.spend(20.0);
        assert_eq!(
            resolve_hud_view(
                &known,
                &uumma,
                powers,
                None,
                None,
                &SkillContext::default(),
                None,
                None
            ),
            PowerHudView::Visible {
                power: HEAL,
                cost: heal_cost,
                base_cost: heal_cost,
                availability: PowerAvailability::Ready,
            }
        );
        uumma.spend(0.01);
        assert_eq!(
            resolve_hud_view(
                &known,
                &uumma,
                powers,
                None,
                None,
                &SkillContext::default(),
                None,
                None
            ),
            PowerHudView::Visible {
                power: HEAL,
                cost: heal_cost,
                base_cost: heal_cost,
                availability: PowerAvailability::InsufficientUumma,
            }
        );
    }

    #[test]
    fn affordability_uses_the_effective_cost_not_the_catalog_cost() {
        let powers = test_powers();
        let base = f64::from(powers.get(HEAL).expect("heal").cost);
        // Half price while stationary, from a synthetic catalog.
        let catalog = SkillsBuilder::new()
            .centre_link("discount")
            .modifier_group(
                "power_cost",
                SkillModifierTarget::PowerCost,
                ModifierPolicy::Additive,
            )
            .skill(SkillBuilder::new("discount").rank(
                vec![test_requirement(AttributeId::Focus, 1)],
                vec![test_conditional_modifier(
                    SkillModifierTarget::PowerCost,
                    "power_cost",
                    -50,
                    vec![SkillCondition::Stationary],
                )],
            ))
            .build_validated();
        let ranks = SkillRanks::default().with_rank(ContentId::new("discount"), 1);
        let modifiers =
            SkillModifiers::derive(&catalog, &ranks).expect("stationary discount derives");
        let stationary = SkillContext {
            stationary: true,
            ..SkillContext::default()
        };
        let moving = SkillContext::default();
        let factor = modifiers.multiplier(SkillModifierTarget::PowerCost, &stationary);
        let effective = base * factor;
        assert!(effective < base, "fixture must discount the effective cost");

        let mut known = KnownPowers::default();
        known.learn(HEAL);
        known.set_active(Some(HEAL)).expect("heal active");

        // Exactly the effective price: ready with the discount while
        // stationary, resource shortage at catalog cost or once moving.
        let uumma = Uumma::new(effective, 1.0);
        assert_eq!(
            resolve_hud_view(
                &known,
                &uumma,
                powers,
                None,
                Some(&modifiers),
                &stationary,
                None,
                None
            ),
            PowerHudView::Visible {
                power: HEAL,
                cost: effective,
                base_cost: base,
                availability: PowerAvailability::Ready,
            }
        );
        assert_eq!(
            resolve_hud_view(&known, &uumma, powers, None, None, &stationary, None, None),
            PowerHudView::Visible {
                power: HEAL,
                cost: base,
                base_cost: base,
                availability: PowerAvailability::InsufficientUumma,
            }
        );
        assert_eq!(
            resolve_hud_view(
                &known,
                &uumma,
                powers,
                None,
                Some(&modifiers),
                &moving,
                None,
                None
            ),
            PowerHudView::Visible {
                power: HEAL,
                cost: base,
                base_cost: base,
                availability: PowerAvailability::InsufficientUumma,
            }
        );
    }

    #[test]
    fn affordability_uses_a_status_discount_without_spending_it() {
        let powers = test_powers();
        let catalog = test_statuses();
        let base = f64::from(powers.get(HEAL).expect("heal").cost);
        let discount = catalog
            .get(ContentId::new("next_cast_discount"))
            .expect("shipped discount");
        let group = catalog.group(discount.group).expect("discount group");
        let amount = f64::from(discount.strength.amount);
        let discounted = base * (1.0 - amount / 100.0);
        assert!(discounted < base, "fixture must discount the price");

        let mut statuses = ActorStatuses::default();
        let source = Entity::from_bits(1);
        let instance = statuses
            .admit(
                discount,
                group,
                StatusSourceKey {
                    effect_id: discount.id,
                    grant_id: ContentId::new("test_grant"),
                    source_actor: source,
                },
            )
            .expect("test grant admitted");

        let mut known = KnownPowers::default();
        known.learn(HEAL);
        known.set_active(Some(HEAL)).expect("heal active");
        let uumma = Uumma::new(discounted, 1.0);
        for _ in 0..2 {
            assert_eq!(
                resolve_hud_view(
                    &known,
                    &uumma,
                    powers,
                    None,
                    None,
                    &SkillContext::default(),
                    Some(&statuses),
                    Some(catalog),
                ),
                PowerHudView::Visible {
                    power: HEAL,
                    cost: discounted,
                    base_cost: base,
                    availability: PowerAvailability::Ready,
                },
                "exactly the discounted price is affordable"
            );
        }
        let live = statuses.instance(instance).expect("discount live");
        assert_eq!(live.reserved_uses, 0, "HUD previews reserve nothing");
        assert_eq!(live.remaining_uses, discount.uses);
    }

    #[test]
    fn hud_distinguishes_unmet_focus_resource_shortage_and_discounted_readiness() {
        let powers: Powers = ron::from_str(
            r#"[
                (id: "crystal_bolt", name: "Crystal Bolt", targeting: Projectile(
                    damage: 30, speed_mps: 18.0, travel_m: 45.0),
                    cost: 40, cast_s: 0.5, min_focus: 20),
            ]"#,
        )
        .expect("synthetic focus-gated Power catalog");
        let catalog = test_statuses();
        let discount = catalog
            .get(ContentId::new("next_cast_discount"))
            .expect("shipped discount");
        let group = catalog.group(discount.group).expect("discount group");
        let bolt = powers.get(CRYSTAL_BOLT).expect("bolt");
        let base = f64::from(bolt.cost);
        let min_focus = bolt.min_focus;
        let discounted = base * (1.0 - f64::from(discount.strength.amount) / 100.0);

        let mut statuses = ActorStatuses::default();
        statuses
            .admit(
                discount,
                group,
                StatusSourceKey {
                    effect_id: discount.id,
                    grant_id: ContentId::new("test_grant"),
                    source_actor: Entity::from_bits(7),
                },
            )
            .expect("admit discount");

        let mut known = KnownPowers::default();
        known.learn(CRYSTAL_BOLT);
        known.set_active(Some(CRYSTAL_BOLT)).expect("bolt active");

        let mut app = hud_test_app();
        app.insert_resource(powers);
        app.insert_resource(catalog.clone());
        let low_focus =
            AttributeRanks::default().with_rank(AttributeId::Focus, min_focus.saturating_sub(1));
        let high_focus = AttributeRanks::default().with_rank(AttributeId::Focus, min_focus);

        // Even with a status discount and low Uumma, unmet Focus takes priority
        // and renders with its own border and Focus-requirement badge.
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                known,
                low_focus,
                Uumma::new(discounted - 1.0, 1.0),
                statuses,
            ))
            .id();
        app.update();
        assert_eq!(
            displayed_power(app.world_mut()),
            Some(DisplayedPowerHud {
                power: CRYSTAL_BOLT,
                badge: format!("F{min_focus}"),
                state: DisplayedPowerState::UnmetFocus,
            })
        );

        // Meeting Focus while still short of the discounted cost shows shortage
        // with the discounted effective price, not the Focus warning.
        app.world_mut().entity_mut(player).insert(high_focus);
        app.update();
        assert_eq!(
            displayed_power(app.world_mut()),
            Some(DisplayedPowerHud {
                power: CRYSTAL_BOLT,
                badge: format_cost_badge(discounted),
                state: DisplayedPowerState::InsufficientUumma,
            })
        );

        // Raising Uumma to the discounted price flips to the discounted ready state.
        app.world_mut()
            .entity_mut(player)
            .insert(Uumma::new(discounted, 1.0));
        app.update();
        assert_eq!(
            displayed_power(app.world_mut()),
            Some(DisplayedPowerHud {
                power: CRYSTAL_BOLT,
                badge: format_cost_badge(discounted),
                state: DisplayedPowerState::Discounted,
            })
        );
    }

    #[test]
    fn clearing_statuses_while_hidden_invalidates_the_cached_power_cost() {
        let powers = test_powers().clone();
        let catalog = test_statuses().clone();
        let base = f64::from(powers.get(HEAL).expect("heal").cost);
        let discount = catalog
            .get(ContentId::new("next_cast_discount"))
            .expect("shipped discount");
        let group = catalog.group(discount.group).expect("discount group");
        let discounted = base * (1.0 - f64::from(discount.strength.amount) / 100.0);

        let mut statuses = ActorStatuses::default();
        statuses
            .admit(
                discount,
                group,
                StatusSourceKey {
                    effect_id: discount.id,
                    grant_id: ContentId::new("test_grant"),
                    source_actor: Entity::from_bits(9),
                },
            )
            .expect("admit discount");

        let mut known = KnownPowers::default();
        known.learn(HEAL);
        known.set_active(Some(HEAL)).expect("heal active");

        let mut app = hud_test_app();
        app.insert_resource(powers);
        app.insert_resource(catalog);
        let player = app
            .world_mut()
            .spawn((Player::default(), known, Uumma::new(base, 1.0), statuses))
            .id();
        app.update();
        assert_eq!(
            displayed_power(app.world_mut()),
            Some(DisplayedPowerHud {
                power: HEAL,
                badge: format_cost_badge(discounted),
                state: DisplayedPowerState::Discounted,
            })
        );

        // Regression guard: mutating ActorStatuses on a hidden frame (such as
        // Sleeping or Transferring) advances PowerHud's last_run tick without
        // consulting is_changed(); returning to Playing must not reuse the
        // stale discounted quote.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Sleeping);
        app.update();
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);
        app.world_mut()
            .get_mut::<ActorStatuses>(player)
            .expect("player statuses")
            .clear();
        app.update();

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert_eq!(
            displayed_power(app.world_mut()),
            Some(DisplayedPowerHud {
                power: HEAL,
                badge: format_cost_badge(base),
                state: DisplayedPowerState::Ready,
            })
        );
    }
}
