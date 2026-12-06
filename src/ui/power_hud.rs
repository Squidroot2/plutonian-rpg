use super::{
    BAR_TRACK_COLOR, STATUS_BAR_BOTTOM_PX, STATUS_BAR_STACK_HEIGHT_PX, STATUS_BAR_TRACK_WIDTH_PX,
    menu_ui::PlayerMenu,
};
use crate::{
    GameState,
    combat::{CombatSystems, Dead, Uumma},
    content::{ContentId, Powers},
    dialogue::Dialogue,
    interaction::InteractionSystems,
    player::Player,
    powers::KnownPowers,
    save::BedSaveSet,
};
use bevy::prelude::*;
use std::collections::BTreeMap;

/// Horizontal gap between the active Power icon and the left edge of the
/// centered pool-bar stack.
const POWER_ICON_GAP_PX: f32 = 12.0;
/// Square side length matching the three stacked pool bars and one-handed
/// ranged weapon slots.
const ICON_SIZE_PX: f32 = STATUS_BAR_STACK_HEIGHT_PX;
const SLOT_BG_ALPHA: f32 = 0.90;
const UNAFFORDABLE_BG_ALPHA: f32 = 0.65;
const AFFORDABLE_BORDER: Color = Color::srgb(0.36, 0.78, 0.88);
const UNAFFORDABLE_BORDER: Color = Color::srgb(0.34, 0.38, 0.42);
const UNAFFORDABLE_GLYPH_TINT: Color = Color::srgba(0.42, 0.44, 0.48, 0.45);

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

/// Resolve what the active Power HUD should display from the player's state.
pub(crate) fn resolve_hud_view(
    known: &KnownPowers,
    uumma: &Uumma,
    powers: &Powers,
) -> PowerHudView {
    let Some(power) = known.active() else {
        return PowerHudView::Hidden;
    };
    let Ok(definition) = powers.get(power) else {
        return PowerHudView::Hidden;
    };
    let affordable = uumma.current() >= f64::from(definition.cost);
    PowerHudView::Visible { power, affordable }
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
struct PowerHudSlot;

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
    } else if glyph.color == UNAFFORDABLE_GLYPH_TINT {
        false
    } else {
        panic!("unexpected power HUD glyph tint: {:?}", glyph.color);
    };
    Some((id, affordable))
}

fn setup(mut commands: Commands, assets: Option<Res<AssetServer>>) {
    commands.insert_resource(PowerIconAssets::load(assets.as_deref()));

    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                bottom: px(STATUS_BAR_BOTTOM_PX),
                height: px(ICON_SIZE_PX),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    // Mirror the centered pool-bar stack so the active Power icon stays anchored
    // at a fixed offset to the left of the bars across all window widths, even
    // while individual pool bars fade out.
    let left = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_basis: px(0),
                flex_grow: 1.0,
                min_width: px(0),
                padding: UiRect::right(px(POWER_ICON_GAP_PX)),
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let slot = commands
        .spawn((
            ChildOf(left),
            PowerHudSlot,
            Node {
                display: Display::None,
                width: px(ICON_SIZE_PX),
                height: px(ICON_SIZE_PX),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(2)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(BAR_TRACK_COLOR.with_alpha(SLOT_BG_ALPHA)),
            BorderColor::all(AFFORDABLE_BORDER),
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(slot),
        PowerHudGlyph,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            ..default()
        },
        ImageNode::default().with_mode(NodeImageMode::Stretch),
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(root),
        Node {
            width: px(STATUS_BAR_TRACK_WIDTH_PX),
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(root),
        Node {
            flex_basis: px(0),
            flex_grow: 1.0,
            min_width: px(0),
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn refresh(
    state: Res<State<GameState>>,
    powers: Option<Res<Powers>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    icons: Res<PowerIconAssets>,
    player: Query<(&KnownPowers, &Uumma), (With<Player>, Without<Dead>)>,
    mut slot: Single<
        (&mut Node, &mut BackgroundColor, &mut BorderColor),
        (With<PowerHudSlot>, Without<PowerHudGlyph>),
    >,
    mut glyph: Single<&mut ImageNode, With<PowerHudGlyph>>,
) {
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    let view = powers
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing)
        .map_or(PowerHudView::Hidden, |(powers, (known, uumma))| {
            resolve_hud_view(known, uumma, powers)
        });

    let (slot_node, bg, border) = &mut *slot;
    let PowerHudView::Visible { power, affordable } = view else {
        hide_slot(slot_node, &mut glyph);
        return;
    };
    let Some(handle) = icons.handle(power) else {
        hide_slot(slot_node, &mut glyph);
        return;
    };

    if slot_node.display != Display::Flex {
        slot_node.display = Display::Flex;
    }
    let (bg_alpha, border_color, tint) = if affordable {
        (SLOT_BG_ALPHA, AFFORDABLE_BORDER, Color::WHITE)
    } else {
        (
            UNAFFORDABLE_BG_ALPHA,
            UNAFFORDABLE_BORDER,
            UNAFFORDABLE_GLYPH_TINT,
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

fn hide_slot(slot_node: &mut Node, glyph: &mut ImageNode) {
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
        content::test_powers,
        test_app::{base_app, finish_app},
        ui::menu_ui::MenuTab,
    };
    use std::{collections::BTreeSet, path::Path, time::Duration};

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
    fn every_shipped_power_maps_to_a_unique_existing_sprite() {
        let catalog_ids: BTreeSet<ContentId> = test_powers().ids().collect();
        let mapped_ids: BTreeSet<ContentId> = POWER_ICONS.iter().map(|&(id, _)| id).collect();
        assert_eq!(
            mapped_ids, catalog_ids,
            "every shipped Power must have a HUD icon mapping and no stale entries may remain"
        );
        let mut seen_paths = BTreeSet::new();
        let assets_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        for &(id, rel_path) in POWER_ICONS {
            assert!(
                seen_paths.insert(rel_path),
                "Power {id} must not share icon sprite {rel_path} with another Power"
            );
            let full_path = assets_root.join(rel_path);
            assert!(
                full_path.is_file(),
                "Power {id} icon sprite is missing at {}",
                full_path.display()
            );
        }
    }

    #[test]
    fn hidden_without_player_or_active_power_and_clears_stale_glyph() {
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

        // Clearing the active power hides the slot and drops the old image handle.
        app.world_mut()
            .get_mut::<KnownPowers>(player)
            .expect("player powers")
            .set_active(None)
            .expect("clearing active power succeeds");
        app.update();
        assert_eq!(displayed_power(app.world_mut()), None);
        let glyph = app
            .world_mut()
            .query_filtered::<&ImageNode, With<PowerHudGlyph>>()
            .single(app.world())
            .expect("power HUD glyph");
        assert_eq!(glyph.image, Handle::default());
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
        let bolt_cost = f64::from(powers.get(CRYSTAL_BOLT).expect("crystal_bolt").cost);
        assert!(
            heal_cost > bolt_cost,
            "test assumes Heal costs more than Crystal Bolt so switching re-evaluates tint"
        );

        let mut known = KnownPowers::default();
        known.learn(HEAL);
        known.learn(CRYSTAL_BOLT);
        known.set_active(Some(HEAL)).expect("heal active");

        // Exactly equal to cost is affordable.
        let mut uumma = Uumma::new(heal_cost + 20.0, 1.0);
        uumma.spend(20.0);
        assert_eq!(
            resolve_hud_view(&known, &uumma, powers),
            PowerHudView::Visible {
                power: HEAL,
                affordable: true,
            }
        );

        // Slightly below Heal's cost is unaffordable for Heal, but affordable for Crystal Bolt.
        uumma.spend(0.01);
        assert_eq!(
            resolve_hud_view(&known, &uumma, powers),
            PowerHudView::Visible {
                power: HEAL,
                affordable: false,
            }
        );
        known.set_active(Some(CRYSTAL_BOLT)).expect("bolt active");
        assert_eq!(
            resolve_hud_view(&known, &uumma, powers),
            PowerHudView::Visible {
                power: CRYSTAL_BOLT,
                affordable: true,
            }
        );
    }
}
