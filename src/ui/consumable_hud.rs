use super::{
    BAR_TRACK_COLOR, HUD_SLOT_BG_ALPHA, HUD_TEXT_BACKING, STATUS_BAR_STACK_HEIGHT_PX,
    bottom_hud_side_spacer, bottom_hud_track_spacer, hud_slot_glyph, hud_slot_node,
    menu_ui::PlayerMenu, spawn_bottom_hud_row, text_style,
};
use crate::{
    GameState,
    combat::{CombatSystems, Dead},
    content::Items,
    dialogue::Dialogue,
    interaction::InteractionSystems,
    inventory::{EquippedConsumable, Inventory, ItemKind},
    player::Player,
    save::BedSaveSet,
};
use bevy::prelude::*;
use std::collections::BTreeMap;

/// Horizontal gap between the pool-bar stack and the consumable icon,
/// mirroring the Power icon's gap on the opposite side.
const CONSUMABLE_ICON_GAP_PX: f32 = 12.0;
/// Square side length matching the three stacked pool bars and the Power icon.
const ICON_SIZE_PX: f32 = STATUS_BAR_STACK_HEIGHT_PX;
const COUNT_TEXT_SIZE_PX: f32 = 12.0;
const EMPTY_BG_ALPHA: f32 = 0.65;
const AVAILABLE_BORDER: Color = Color::srgb(0.36, 0.78, 0.88);
const EMPTY_BORDER: Color = Color::srgb(0.34, 0.38, 0.42);
const EMPTY_GLYPH_TINT: Color = Color::srgba(0.42, 0.44, 0.48, 0.45);
const EMPTY_COUNT_COLOR: Color = Color::srgba(0.62, 0.66, 0.70, 0.65);

/// Canonical mapping from consumable item kind to its HUD icon asset path.
/// Each consumable carries its own glyph derived from the item;
/// a Power's faceted glyph is never reused here.
const CONSUMABLE_ICONS: &[(ItemKind, &str)] =
    &[(ItemKind::HealingPotion, "ui/consumable_healing_potion.png")];

pub(crate) struct ConsumableHudPlugin;

impl Plugin for ConsumableHudPlugin {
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

/// Complete HUD readout for the equipped consumable on one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConsumableHudView {
    Hidden,
    Visible { item: ItemKind, count: u32 },
}

/// Resolve what the consumable HUD should display from the player's state.
/// The count always comes from the bag stack, so an emptied stack stays
/// visible at zero instead of unequipping.
pub(crate) fn resolve_hud_view(
    equipped: &EquippedConsumable,
    bag: &Inventory,
    items: &Items,
) -> ConsumableHudView {
    let Some(item) = equipped.kind() else {
        return ConsumableHudView::Hidden;
    };
    if EquippedConsumable::validate_kind(items, item).is_err() {
        return ConsumableHudView::Hidden;
    }
    ConsumableHudView::Visible {
        item,
        count: bag.count(item),
    }
}

#[derive(Resource)]
struct ConsumableIconAssets {
    icons: BTreeMap<ItemKind, Handle<Image>>,
}

impl ConsumableIconAssets {
    fn load(assets: Option<&AssetServer>) -> Self {
        let icons = CONSUMABLE_ICONS
            .iter()
            .map(|&(id, path)| {
                let handle = assets.map_or_else(Handle::default, |server| server.load(path));
                (id, handle)
            })
            .collect();
        Self { icons }
    }

    fn handle(&self, id: ItemKind) -> Option<&Handle<Image>> {
        self.icons.get(&id)
    }
}

#[derive(Component)]
pub(crate) struct ConsumableHudSlot;

#[derive(Component)]
struct ConsumableHudGlyph;

/// Bag-count badge carried on the consumable icon slot.
#[derive(Component)]
pub(crate) struct ConsumableHudCount;

/// Read the displayed consumable, its bag count, and whether any remain,
/// or `None` when the slot is hidden.
#[cfg(test)]
pub(crate) fn displayed_consumable(world: &mut World) -> Option<(ItemKind, u32, bool)> {
    let slot_display = world
        .query_filtered::<&Node, With<ConsumableHudSlot>>()
        .single(world)
        .expect("consumable HUD slot")
        .display;
    if slot_display == Display::None {
        return None;
    }
    let glyph = world
        .query_filtered::<&ImageNode, With<ConsumableHudGlyph>>()
        .single(world)
        .expect("consumable HUD glyph");
    let icons = world.resource::<ConsumableIconAssets>();
    let (&id, _) = icons
        .icons
        .iter()
        .find(|(_, handle)| **handle == glyph.image)
        .expect("displayed consumable HUD glyph matches a mapped icon");
    let available = if glyph.color == Color::WHITE {
        true
    } else if glyph.color == EMPTY_GLYPH_TINT {
        false
    } else {
        panic!("unexpected consumable HUD glyph tint: {:?}", glyph.color);
    };
    let count_text = world
        .query_filtered::<&Text, With<ConsumableHudCount>>()
        .single(world)
        .expect("consumable HUD count");
    let count = count_text
        .as_str()
        .strip_prefix('×')
        .and_then(|digits| digits.parse::<u32>().ok())
        .expect("consumable HUD count text");
    Some((id, count, available))
}

fn setup(mut commands: Commands, assets: Option<Res<AssetServer>>) {
    commands.insert_resource(ConsumableIconAssets::load(assets.as_deref()));

    let root = spawn_bottom_hud_row(&mut commands);
    commands.spawn((ChildOf(root), bottom_hud_side_spacer(), Pickable::IGNORE));
    commands.spawn((ChildOf(root), bottom_hud_track_spacer(), Pickable::IGNORE));
    // Mirror the Power icon's placement on the opposite side of the centered
    // pool-bar stack, so both commitments flank the bars at a fixed offset
    // across all window widths, even while individual pool bars fade out.
    // The ranged HUD already reserves the space past this slot, so the two
    // never collide.
    let right = commands
        .spawn((
            ChildOf(root),
            Node {
                padding: UiRect::left(px(CONSUMABLE_ICON_GAP_PX)),
                align_items: AlignItems::Center,
                ..bottom_hud_side_spacer()
            },
            Pickable::IGNORE,
        ))
        .id();
    let slot = commands
        .spawn((
            ChildOf(right),
            ConsumableHudSlot,
            hud_slot_node(ICON_SIZE_PX, Display::None),
            BackgroundColor(BAR_TRACK_COLOR.with_alpha(HUD_SLOT_BG_ALPHA)),
            BorderColor::all(AVAILABLE_BORDER),
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(slot),
        ConsumableHudGlyph,
        hud_slot_glyph(Handle::default()),
    ));
    commands.spawn((
        ChildOf(slot),
        ConsumableHudCount,
        Node {
            position_type: PositionType::Absolute,
            right: px(2),
            bottom: px(2),
            padding: UiRect::axes(px(4), px(1)),
            border_radius: BorderRadius::all(px(2)),
            ..default()
        },
        BackgroundColor(HUD_TEXT_BACKING),
        Text::new("×0"),
        text_style(COUNT_TEXT_SIZE_PX),
        Pickable::IGNORE,
    ));
}

fn refresh(
    state: Res<State<GameState>>,
    items: Option<Res<Items>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    icons: Res<ConsumableIconAssets>,
    player: Query<(&EquippedConsumable, &Inventory), (With<Player>, Without<Dead>)>,
    slot: Single<
        (&mut Node, &mut BackgroundColor, &mut BorderColor),
        (
            With<ConsumableHudSlot>,
            Without<ConsumableHudGlyph>,
            Without<ConsumableHudCount>,
        ),
    >,
    glyph: Single<&mut ImageNode, With<ConsumableHudGlyph>>,
    count_text: Single<(&mut Text, &mut TextColor), With<ConsumableHudCount>>,
    mut shown: Local<Option<(ItemKind, u32)>>,
) {
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    let view = items
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing)
        .map_or(ConsumableHudView::Hidden, |(items, (equipped, bag))| {
            resolve_hud_view(equipped, bag, items)
        });

    let (mut slot_node, mut bg, mut border) = slot.into_inner();
    let mut glyph = glyph.into_inner();
    let ConsumableHudView::Visible { item, count } = view else {
        *shown = None;
        hide_slot(&mut slot_node, &mut glyph, count_text);
        return;
    };
    let Some(handle) = icons.handle(item) else {
        *shown = None;
        hide_slot(&mut slot_node, &mut glyph, count_text);
        return;
    };
    let available = count > 0;

    if slot_node.display != Display::Flex {
        slot_node.display = Display::Flex;
    }
    let (bg_alpha, border_color, tint, count_color) = if available {
        (
            HUD_SLOT_BG_ALPHA,
            AVAILABLE_BORDER,
            Color::WHITE,
            text_style(COUNT_TEXT_SIZE_PX).1.0,
        )
    } else {
        (
            EMPTY_BG_ALPHA,
            EMPTY_BORDER,
            EMPTY_GLYPH_TINT,
            EMPTY_COUNT_COLOR,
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
    let (mut text, mut color) = count_text.into_inner();
    color.set_if_neq(TextColor(count_color));
    if *shown != Some((item, count)) {
        **text = format!("×{count}");
        *shown = Some((item, count));
    }
}

fn hide_slot(
    slot_node: &mut Mut<Node>,
    glyph: &mut Mut<ImageNode>,
    count_text: Single<(&mut Text, &mut TextColor), With<ConsumableHudCount>>,
) {
    if slot_node.display != Display::None {
        slot_node.display = Display::None;
    }
    let empty = Handle::default();
    if glyph.image != empty {
        glyph.image = empty;
    }
    let (mut text, _) = count_text.into_inner();
    if text.as_str() != "×0" {
        **text = "×0".to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::test_items,
        inventory::Inventory as Bag,
        test_app::{base_app, finish_app},
        ui::{STATUS_BAR_TRACK_WIDTH_PX, menu_ui::MenuTab},
    };
    use std::{collections::BTreeSet, path::Path, time::Duration};

    const POTION: ItemKind = ItemKind::HealingPotion;

    fn hud_test_app() -> App {
        let mut app = base_app(Duration::from_millis(20));
        app.init_resource::<PlayerMenu>()
            .init_resource::<Dialogue>()
            .add_plugins(ConsumableHudPlugin);
        finish_app(&mut app, 0);
        app
    }

    fn bag_with_potions(count: u32) -> Bag {
        let mut bag = Bag::default();
        if count > 0 {
            assert!(bag.add(POTION, count, test_items()));
        }
        bag
    }

    fn spawn_equipped_potions(app: &mut App, equipped: Option<ItemKind>, potions: u32) -> Entity {
        app.world_mut()
            .spawn((
                Player::default(),
                EquippedConsumable::from_checkpoint(equipped),
                bag_with_potions(potions),
            ))
            .id()
    }

    #[test]
    fn every_shipped_consumable_maps_to_a_unique_existing_sprite() {
        let items = test_items();
        let catalog_ids: BTreeSet<ItemKind> = items
            .ids()
            .filter(|&id| items[id].consumable_effect().is_some())
            .collect();
        let mapped_ids: BTreeSet<ItemKind> = CONSUMABLE_ICONS.iter().map(|&(id, _)| id).collect();
        assert_eq!(
            mapped_ids, catalog_ids,
            "every shipped consumable must have a HUD icon mapping and no stale entries may remain"
        );
        let mut seen_paths = BTreeSet::new();
        let assets_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        for &(id, rel_path) in CONSUMABLE_ICONS {
            assert!(
                seen_paths.insert(rel_path),
                "Consumable {id} must not share icon sprite {rel_path} with another consumable"
            );
            let full_path = assets_root.join(rel_path);
            assert!(
                full_path.is_file(),
                "Consumable {id} icon sprite is missing at {}",
                full_path.display()
            );
        }
    }

    #[test]
    fn hidden_without_player_or_equipped_consumable() {
        let mut app = hud_test_app();
        app.update();
        assert_eq!(displayed_consumable(app.world_mut()), None);

        spawn_equipped_potions(&mut app, None, 2);
        app.update();
        assert_eq!(displayed_consumable(app.world_mut()), None);
    }

    #[test]
    fn shows_bag_count_greys_at_zero_and_hides_when_unequipped() {
        let mut app = hud_test_app();
        let player = spawn_equipped_potions(&mut app, Some(POTION), 2);
        app.update();
        assert_eq!(
            displayed_consumable(app.world_mut()),
            Some((POTION, 2, true))
        );

        // Drinking spends one from the bag: the next refresh shows the new
        // count, and reaching zero leaves the icon visible and greyed.
        assert!(
            app.world_mut()
                .get_mut::<Bag>(player)
                .expect("player bag")
                .remove(POTION, 1)
        );
        app.update();
        assert_eq!(
            displayed_consumable(app.world_mut()),
            Some((POTION, 1, true))
        );
        assert!(
            app.world_mut()
                .get_mut::<Bag>(player)
                .expect("player bag")
                .remove(POTION, 1)
        );
        app.update();
        assert_eq!(
            displayed_consumable(app.world_mut()),
            Some((POTION, 0, false)),
            "an emptied stack stays equipped, visible, and greyed"
        );

        // Unequipping hides the slot and drops the old image handle.
        *app.world_mut()
            .get_mut::<EquippedConsumable>(player)
            .expect("player equipped consumable") = EquippedConsumable::from_checkpoint(None);
        app.update();
        assert_eq!(displayed_consumable(app.world_mut()), None);
        let glyph = app
            .world_mut()
            .query_filtered::<&ImageNode, With<ConsumableHudGlyph>>()
            .single(app.world())
            .expect("consumable HUD glyph");
        assert_eq!(glyph.image, Handle::default());
    }

    #[test]
    fn visibility_follows_gameplay_gates() {
        let mut app = hud_test_app();
        let player = spawn_equipped_potions(&mut app, Some(POTION), 3);
        app.update();
        assert_eq!(
            displayed_consumable(app.world_mut()),
            Some((POTION, 3, true))
        );

        // Open player menu -> hidden.
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        app.update();
        assert_eq!(displayed_consumable(app.world_mut()), None);

        // Close menu -> visible again.
        *app.world_mut().resource_mut::<PlayerMenu>() = PlayerMenu::default();
        app.update();
        assert_eq!(
            displayed_consumable(app.world_mut()),
            Some((POTION, 3, true))
        );

        // Pause game -> hidden.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        app.update();
        assert_eq!(displayed_consumable(app.world_mut()), None);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert_eq!(
            displayed_consumable(app.world_mut()),
            Some((POTION, 3, true))
        );

        // Dead player -> hidden.
        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert_eq!(displayed_consumable(app.world_mut()), None);
    }

    #[test]
    fn slot_sits_right_of_the_pool_bars_at_power_slot_size() {
        let mut app = hud_test_app();
        app.update();
        let world = app.world_mut();

        let slot = world
            .query_filtered::<Entity, With<ConsumableHudSlot>>()
            .single(world)
            .expect("consumable HUD slot");
        let slot_node = world.get::<Node>(slot).expect("slot node");
        assert_eq!(slot_node.width, px(ICON_SIZE_PX));
        assert_eq!(slot_node.height, px(ICON_SIZE_PX));

        let right = world.get::<ChildOf>(slot).expect("slot parent").parent();
        let right_node = world.get::<Node>(right).expect("right spacer node");
        assert_eq!(
            right_node.padding.left,
            px(CONSUMABLE_ICON_GAP_PX),
            "the slot keeps the Power icon's gap, mirrored to the right side"
        );

        let root = world.get::<ChildOf>(right).expect("row parent").parent();
        let siblings = world
            .get::<Children>(root)
            .expect("bottom HUD row children");
        let position = |entity| siblings.iter().position(|child| child == entity);
        let track = siblings
            .iter()
            .find(|&child| {
                world
                    .get::<Node>(child)
                    .is_some_and(|node| node.width == px(STATUS_BAR_TRACK_WIDTH_PX))
            })
            .expect("pool-bar track spacer");
        assert!(
            position(right) > position(track),
            "the consumable slot is laid out after the pool-bar track, to its right"
        );

        let count_parent = world
            .query_filtered::<Entity, With<ConsumableHudCount>>()
            .single(world)
            .expect("consumable HUD count");
        assert_eq!(
            world.get::<ChildOf>(count_parent).map(ChildOf::parent),
            Some(slot),
            "the bag count badge is carried on the icon slot itself"
        );
    }

    #[test]
    fn resolve_hud_view_reads_the_bag_stack_and_rejects_non_consumables() {
        let items = test_items();
        let bag = bag_with_potions(4);
        assert_eq!(
            resolve_hud_view(
                &EquippedConsumable::from_checkpoint(Some(POTION)),
                &bag,
                items,
            ),
            ConsumableHudView::Visible {
                item: POTION,
                count: 4,
            }
        );
        assert_eq!(
            resolve_hud_view(
                &EquippedConsumable::from_checkpoint(Some(POTION)),
                &Bag::default(),
                items,
            ),
            ConsumableHudView::Visible {
                item: POTION,
                count: 0,
            },
            "zero in the bag does not unequip"
        );
        assert_eq!(
            resolve_hud_view(&EquippedConsumable::from_checkpoint(None), &bag, items,),
            ConsumableHudView::Hidden
        );
        assert_eq!(
            resolve_hud_view(
                &EquippedConsumable::from_checkpoint(Some(ItemKind::MethanePouch)),
                &bag,
                items,
            ),
            ConsumableHudView::Hidden,
            "a non-consumable kind never shows"
        );
        let missing = ItemKind::parse("stream_potion").expect("synthetic missing kind parses");
        assert_eq!(
            resolve_hud_view(
                &EquippedConsumable::from_checkpoint(Some(missing)),
                &bag,
                items,
            ),
            ConsumableHudView::Hidden,
            "a kind missing from the catalog never shows"
        );
    }
}
