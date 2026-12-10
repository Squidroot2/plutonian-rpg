use super::{
    BAR_TRACK_COLOR, HUD_SLOT_BG_ALPHA, STATUS_BAR_STACK_HEIGHT_PX, bottom_hud_side_spacer,
    bottom_hud_track_spacer, hud_slot_glyph, hud_slot_node, menu_ui::PlayerMenu,
    spawn_bottom_hud_row,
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
    } else if glyph.color == UNAFFORDABLE_GLYPH_TINT {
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
            BorderColor::all(AFFORDABLE_BORDER),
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
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    icons: Res<PowerIconAssets>,
    player: Query<(&KnownPowers, &Uumma), (With<Player>, Without<Dead>)>,
    slot: Single<
        (&mut Node, &mut BackgroundColor, &mut BorderColor),
        (With<PowerHudSlot>, Without<PowerHudGlyph>),
    >,
    glyph: Single<&mut ImageNode, With<PowerHudGlyph>>,
) {
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    let view = powers
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing)
        .map_or(PowerHudView::Hidden, |(powers, (known, uumma))| {
            resolve_hud_view(known, uumma, powers)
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
        (HUD_SLOT_BG_ALPHA, AFFORDABLE_BORDER, Color::WHITE)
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

        let mut known = KnownPowers::default();
        known.learn(HEAL);
        known.set_active(Some(HEAL)).expect("heal active");

        // Exactly equal to cost is affordable; slightly below is unaffordable.
        let mut uumma = Uumma::new(heal_cost + 20.0, 1.0);
        uumma.spend(20.0);
        assert_eq!(
            resolve_hud_view(&known, &uumma, powers),
            PowerHudView::Visible {
                power: HEAL,
                affordable: true,
            }
        );
        uumma.spend(0.01);
        assert_eq!(
            resolve_hud_view(&known, &uumma, powers),
            PowerHudView::Visible {
                power: HEAL,
                affordable: false,
            }
        );

        // Switching between two Powers with different costs re-evaluates affordability
        // without assuming any cost ordering in the shipped catalog.
        let synthetic: Powers = ron::from_str(
            r#"[
                (id: "expensive", name: "Expensive", targeting: SelfHeal(strength: 10),
                    cost: 40, cast_s: 1.0, min_focus: 1),
                (id: "cheap", name: "Cheap", targeting: SelfHeal(strength: 10),
                    cost: 20, cast_s: 1.0, min_focus: 1),
            ]"#,
        )
        .expect("synthetic power catalog");
        let expensive = ContentId::new("expensive");
        let cheap = ContentId::new("cheap");
        let mut switch_known = KnownPowers::default();
        switch_known.learn(expensive);
        switch_known.learn(cheap);
        switch_known.set_active(Some(expensive)).expect("expensive");
        let mut mid_uumma = Uumma::new(40.0, 1.0);
        mid_uumma.spend(10.0);
        assert_eq!(
            resolve_hud_view(&switch_known, &mid_uumma, &synthetic),
            PowerHudView::Visible {
                power: expensive,
                affordable: false,
            }
        );
        switch_known.set_active(Some(cheap)).expect("cheap");
        assert_eq!(
            resolve_hud_view(&switch_known, &mid_uumma, &synthetic),
            PowerHudView::Visible {
                power: cheap,
                affordable: true,
            }
        );
    }
}
