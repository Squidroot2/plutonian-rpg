use super::{
    BAR_TRACK_COLOR, HUD_SLOT_BG_ALPHA, HUD_SLOT_BORDER, HUD_SLOT_UNAVAILABLE_BG_ALPHA,
    HUD_SLOT_UNAVAILABLE_BORDER, HUD_SLOT_UNAVAILABLE_GLYPH_TINT, STATUS_BAR_STACK_HEIGHT_PX,
    bottom_hud_side_spacer, bottom_hud_track_spacer, hud_slot_glyph, hud_slot_node,
    menu_ui::PlayerMenu, spawn_bottom_hud_row,
};
use crate::{
    GameState,
    combat::{CombatSystems, Dead, Uumma},
    content::{ContentId, Powers, Statuses},
    dialogue::Dialogue,
    interaction::InteractionSystems,
    player::Player,
    powers::{KnownPowers, power_cast_context, quote_power_cost},
    save::BedSaveSet,
    skills::{SkillContext, SkillModifiers},
    statuses::ActorStatuses,
};
use bevy::prelude::*;
use std::collections::BTreeMap;

/// Horizontal gap between the active Power icon and the left edge of the
/// centered pool-bar stack.
const POWER_ICON_GAP_PX: f32 = 12.0;
/// Square side length matching the three stacked pool bars and one-handed
/// ranged weapon slots.
const ICON_SIZE_PX: f32 = STATUS_BAR_STACK_HEIGHT_PX;

/// Canonical mapping from stable Power content ID to its HUD icon asset path.
const POWER_ICONS: &[(ContentId, &str)] = &[
    (ContentId::new("heal"), "ui/power_heal.png"),
    (ContentId::new("crystal_bolt"), "ui/power_crystal_bolt.png"),
];

pub(crate) struct PowerHudPlugin;

impl Plugin for PowerHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(
            Update,
            refresh
                .after(InteractionSystems)
                .after(CombatSystems::Resolve)
                .after(BedSaveSet),
        );
    }
}

/// Complete HUD readout for the player's active Power on one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerHudView {
    Hidden,
    Visible { power: ContentId, affordable: bool },
}

/// Last quoted cost reused across frames until an input that can change it
/// (active Power, stationary fact, or a changed catalog, modifier set or
/// status state) moves. Affordability itself is still compared against
/// current Uumma every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HudQuoteCache {
    power: ContentId,
    stationary: bool,
    cost: f64,
}

/// Resolve what the active Power HUD should display from the player's state.
///
/// Affordability compares current Uumma against the same read-only quote
/// a cast would start from under `context`, never the bare catalog cost,
/// so the icon greys out exactly when starting a cast would refuse for
/// cost. Asking repeatedly spends and reserves nothing.
#[cfg(test)]
pub(crate) fn resolve_hud_view(
    known: &KnownPowers,
    uumma: &Uumma,
    powers: &Powers,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
    statuses: Option<&ActorStatuses>,
    catalog: Option<&Statuses>,
) -> PowerHudView {
    quoted_hud_cost(known, powers, modifiers, context, statuses, catalog).map_or(
        PowerHudView::Hidden,
        |(power, cost)| PowerHudView::Visible {
            power,
            affordable: uumma.current() >= cost,
        },
    )
}

/// The active Power and its quoted cost, or `None` when there is nothing to
/// show. Shared by the pure view above and the refresh system's cache miss.
fn quoted_hud_cost(
    known: &KnownPowers,
    powers: &Powers,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
    statuses: Option<&ActorStatuses>,
    catalog: Option<&Statuses>,
) -> Option<(ContentId, f64)> {
    let power = known.active()?;
    let definition = powers.get(power).ok()?;
    Some((
        power,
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
pub(crate) struct PowerHudSlot;

#[derive(Component)]
struct PowerHudGlyph;

/// Read the currently displayed Power ID and affordability state, or `None` when hidden.
#[cfg(test)]
pub(crate) fn displayed_power(world: &mut World) -> Option<(ContentId, bool)> {
    let slot_display = world
        .query_filtered::<&Node, With<PowerHudSlot>>()
        .single(world)
        .expect("power HUD slot")
        .display;
    if slot_display == Display::None {
        return None;
    }
    let glyph = world
        .query_filtered::<&ImageNode, With<PowerHudGlyph>>()
        .single(world)
        .expect("power HUD glyph");
    let icons = world.resource::<PowerIconAssets>();
    let (&id, _) = icons
        .icons
        .iter()
        .find(|(_, handle)| **handle == glyph.image)
        .expect("displayed power HUD glyph matches a mapped icon");
    let affordable = if glyph.color == Color::WHITE {
        true
    } else if glyph.color == HUD_SLOT_UNAVAILABLE_GLYPH_TINT {
        false
    } else {
        panic!("unexpected power HUD glyph tint: {:?}", glyph.color);
    };
    Some((id, affordable))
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
            Option<Ref<SkillModifiers>>,
            Option<Ref<ActorStatuses>>,
        ),
        (With<Player>, Without<Dead>),
    >,
    slot: Single<
        (&mut Node, &mut BackgroundColor, &mut BorderColor),
        (With<PowerHudSlot>, Without<PowerHudGlyph>),
    >,
    glyph: Single<&mut ImageNode, With<PowerHudGlyph>>,
    mut quote_cache: Local<Option<HudQuoteCache>>,
) {
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    let view = powers
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing)
        .map_or(PowerHudView::Hidden, |(definitions, player)| {
            let (known, uumma, caster, modifiers, statuses) = player;
            let context = power_cast_context(caster);
            // Change ticks are only consulted on frames the HUD is visible,
            // so a change made while it is hidden still misses the cache.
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
            let cost = if cache_hit {
                quote_cache
                    .as_ref()
                    .expect("cache hit implies a cached quote")
                    .cost
            } else {
                let Some((_, cost)) = quoted_hud_cost(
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
                *quote_cache = Some(HudQuoteCache {
                    power,
                    stationary: context.stationary,
                    cost,
                });
                cost
            };
            PowerHudView::Visible {
                power,
                affordable: uumma.current() >= cost,
            }
        });

    let (mut slot_node, mut bg, mut border) = slot.into_inner();
    let mut glyph = glyph.into_inner();
    let PowerHudView::Visible { power, affordable } = view else {
        hide_slot(&mut slot_node, &mut glyph);
        return;
    };
    let Some(handle) = icons.handle(power) else {
        hide_slot(&mut slot_node, &mut glyph);
        return;
    };

    if slot_node.display != Display::Flex {
        slot_node.display = Display::Flex;
    }
    let (bg_alpha, border_color, tint) = if affordable {
        (HUD_SLOT_BG_ALPHA, HUD_SLOT_BORDER, Color::WHITE)
    } else {
        (
            HUD_SLOT_UNAVAILABLE_BG_ALPHA,
            HUD_SLOT_UNAVAILABLE_BORDER,
            HUD_SLOT_UNAVAILABLE_GLYPH_TINT,
        )
    };
    bg.set_if_neq(BackgroundColor(BAR_TRACK_COLOR.with_alpha(bg_alpha)));
    border.set_if_neq(BorderColor::all(border_color));
    if glyph.image != *handle {
        glyph.image = handle.clone();
    }
    if glyph.color != tint {
        glyph.color = tint;
    }
}

fn hide_slot(slot_node: &mut Mut<Node>, glyph: &mut Mut<ImageNode>) {
    if slot_node.display != Display::None {
        slot_node.display = Display::None;
    }
    let empty = Handle::default();
    if glyph.image != empty {
        glyph.image = empty;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::AttributeId,
        content::{
            ModifierPolicy, SkillBuilder, SkillCondition, SkillModifierTarget, SkillsBuilder,
            test_conditional_modifier, test_powers, test_requirement, test_statuses,
        },
        skills::SkillRanks,
        statuses::{ActorStatuses, StatusSourceKey},
        test_app::{base_app, finish_app},
        ui::menu_ui::MenuTab,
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
        assert_eq!(displayed_power(app.world_mut()), Some((HEAL, true)));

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
        let mut known = KnownPowers::default();
        known.learn(CRYSTAL_BOLT);
        known.set_active(Some(CRYSTAL_BOLT)).expect("bolt learned");
        let player = app
            .world_mut()
            .spawn((Player::default(), known, Uumma::new(100.0, 1.0)))
            .id();
        app.update();
        assert_eq!(displayed_power(app.world_mut()), Some((CRYSTAL_BOLT, true)));

        // Open player menu -> hidden.
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Powers);
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);

        // Close menu -> visible again.
        *app.world_mut().resource_mut::<PlayerMenu>() = PlayerMenu::default();
        app.update();
        assert_eq!(displayed_power(app.world_mut()), Some((CRYSTAL_BOLT, true)));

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
        assert_eq!(displayed_power(app.world_mut()), Some((CRYSTAL_BOLT, true)));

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

        // Exactly equal to cost is affordable; slightly below is unaffordable.
        let mut uumma = Uumma::new(heal_cost + 20.0, 1.0);
        uumma.spend(20.0);
        assert_eq!(
            resolve_hud_view(
                &known,
                &uumma,
                powers,
                None,
                &SkillContext::default(),
                None,
                None
            ),
            PowerHudView::Visible {
                power: HEAL,
                affordable: true,
            }
        );
        uumma.spend(0.01);
        assert_eq!(
            resolve_hud_view(
                &known,
                &uumma,
                powers,
                None,
                &SkillContext::default(),
                None,
                None
            ),
            PowerHudView::Visible {
                power: HEAL,
                affordable: false,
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

        // Exactly the effective price: affordable with the discount while
        // stationary, unaffordable at catalog cost or once moving.
        let uumma = Uumma::new(effective, 1.0);
        assert_eq!(
            resolve_hud_view(
                &known,
                &uumma,
                powers,
                Some(&modifiers),
                &stationary,
                None,
                None
            ),
            PowerHudView::Visible {
                power: HEAL,
                affordable: true,
            }
        );
        assert_eq!(
            resolve_hud_view(&known, &uumma, powers, None, &stationary, None, None),
            PowerHudView::Visible {
                power: HEAL,
                affordable: false,
            }
        );
        assert_eq!(
            resolve_hud_view(
                &known,
                &uumma,
                powers,
                Some(&modifiers),
                &moving,
                None,
                None
            ),
            PowerHudView::Visible {
                power: HEAL,
                affordable: false,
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
                    &SkillContext::default(),
                    Some(&statuses),
                    Some(catalog),
                ),
                PowerHudView::Visible {
                    power: HEAL,
                    affordable: true,
                },
                "exactly the discounted price is affordable"
            );
        }
        let live = statuses.instance(instance).expect("discount live");
        assert_eq!(live.reserved_uses, 0, "HUD previews reserve nothing");
        assert_eq!(live.remaining_uses, discount.uses);
    }
}
