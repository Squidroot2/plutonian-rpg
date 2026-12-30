use std::fmt::Write as _;

use bevy::{
    input::mouse::AccumulatedMouseScroll, picking::hover::PickingInteraction, prelude::*,
    ui::RelativeCursorPosition,
};

use crate::{
    menu_ui::{
        BUTTON, DISABLED, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, PANEL, SELECTED, binding_label,
        button, column, interaction_modal, menu_direction, scroll_hovered, scroll_row_into_view,
        scrollable_pane,
    },
    text_style,
};
use plutonian_game::{
    GameState,
    combat::Dead,
    content::{ContentId, Items, Recipe, Recipes},
    controls::{Control, Keybinds, binding_labels},
    crafting::{
        CraftAmount, CraftRequest, Crafted, KnownRecipes, StationAccess, craftable_count,
        effective_ingredient_quantity, recipe_skill_requirement_met,
    },
    inventory::Inventory,
    player::Player,
    skills::{SkillModifiers, SkillRanks},
};

pub struct CraftingUiPlugin;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CraftControl {
    Craft(ContentId, CraftAmount),
    Close,
}

#[derive(Resource, Default)]
struct CraftMenu {
    controls: Vec<CraftControl>,
    focus: usize,
}

#[derive(Component)]
struct RecipePane;

#[derive(Component)]
pub struct RecipeCounts(pub ContentId);

#[derive(Component)]
struct CraftNotice;

impl Plugin for CraftingUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CraftMenu>()
            .add_observer(show_crafted)
            .add_systems(OnEnter(GameState::Crafting), open)
            .add_systems(
                Update,
                (navigate, refresh_counts, style_controls, scroll)
                    .chain()
                    .run_if(in_state(GameState::Crafting)),
            );
    }
}

fn open(
    access: StationAccess,
    players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &KnownRecipes,
            &SkillRanks,
            Option<&SkillModifiers>,
            &Inventory,
        ),
        Without<Dead>,
    >,
    items: Res<Items>,
    recipes: Res<Recipes>,
    bindings: Res<Keybinds>,
    mut menu: ResMut<CraftMenu>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let Ok((entity, player, transform, known, ranks, modifiers, bag)) = players.single() else {
        next.set(GameState::Playing);
        return;
    };
    let Some(station) = access.reachable(entity, player.area, transform.translation) else {
        next.set(GameState::Playing);
        return;
    };
    menu.controls.clear();
    menu.focus = 0;
    let up = binding_label(&bindings, Control::MenuUp);
    let down = binding_label(&bindings, Control::MenuDown);
    let action = binding_labels(&bindings, Control::MenuAction);
    commands
        .spawn(interaction_modal(GameState::Crafting))
        .with_children(|screen| {
            screen
                .spawn((
                    Node {
                        width: percent(94),
                        max_width: px(720),
                        max_height: percent(80),
                        padding: UiRect::all(px(16)),
                        ..column()
                    },
                    BackgroundColor(PANEL),
                ))
                .with_children(|panel| {
                    panel
                        .spawn(Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|header| {
                            header.spawn((
                                Text::new(station.name()),
                                text_style(22.0),
                                Pickable::IGNORE,
                            ));
                            spawn_button(header, CraftControl::Close, "Close [Esc]");
                        });
                    panel
                        .spawn((RecipePane, scrollable_pane(percent(100))))
                        .with_children(|pane| {
                            for recipe in known
                                .0
                                .iter()
                                .filter_map(|&id| recipes.get(id))
                                .filter(|recipe| recipe.station == station)
                                .filter(|recipe| recipe_skill_requirement_met(recipe, ranks))
                            {
                                spawn_row(pane, recipe, &items, bag, modifiers);
                                menu.controls.extend([
                                    CraftControl::Craft(recipe.id, CraftAmount::One),
                                    CraftControl::Craft(recipe.id, CraftAmount::All),
                                ]);
                            }
                            if menu.controls.is_empty() {
                                pane.spawn((
                                    Text::new("You don't know any recipes for this station yet."),
                                    text_style(16.0),
                                    Pickable::IGNORE,
                                ));
                            }
                        });
                    menu.controls.push(CraftControl::Close);
                    panel.spawn((
                        CraftNotice,
                        Text::default(),
                        text_style(16.0),
                        Pickable::IGNORE,
                    ));
                    panel.spawn((
                        Text::new(format!(
                            "[{up} / {down}] Move   [{action}] Select   [Esc] Close"
                        )),
                        text_style(14.0),
                        Pickable::IGNORE,
                    ));
                });
        });
}

fn spawn_row(
    parent: &mut ChildSpawnerCommands,
    recipe: &Recipe,
    items: &Items,
    bag: &Inventory,
    modifiers: Option<&SkillModifiers>,
) {
    parent
        .spawn((
            Node {
                padding: UiRect::all(px(12)),
                flex_shrink: 0.0,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::FlexEnd,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(16),
                row_gap: px(8),
                border: UiRect::bottom(px(1)),
                ..default()
            },
            BorderColor::all(MENU_IDLE_BORDER),
        ))
        .with_children(|row| {
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                ..default()
            })
            .with_children(|details| {
                details.spawn((
                    Text::new(format!(
                        "{} × {}",
                        recipe.output.quantity,
                        items[recipe.output.item].name()
                    )),
                    text_style(20.0),
                    Pickable::IGNORE,
                ));
                details.spawn((
                    RecipeCounts(recipe.id),
                    counts_text(recipe, items, bag, modifiers),
                    text_style(16.0),
                    Pickable::IGNORE,
                ));
            });
            row.spawn(Node {
                column_gap: px(8),
                row_gap: px(6),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|actions| {
                spawn_button(
                    actions,
                    CraftControl::Craft(recipe.id, CraftAmount::One),
                    "Craft one",
                );
                spawn_button(
                    actions,
                    CraftControl::Craft(recipe.id, CraftAmount::All),
                    "Craft as many",
                );
            });
        });
}

fn spawn_button(parent: &mut ChildSpawnerCommands, control: CraftControl, label: &str) {
    parent
        .spawn((control, button(), BorderColor::all(MENU_IDLE_BORDER)))
        .insert(Node {
            min_height: px(34),
            padding: UiRect::axes(px(12), px(8)),
            border: UiRect::all(px(1)),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        })
        .observe(click)
        .with_child((Text::new(label), text_style(16.0), Pickable::IGNORE));
}

fn counts_text(
    recipe: &Recipe,
    items: &Items,
    bag: &Inventory,
    modifiers: Option<&SkillModifiers>,
) -> Text {
    let mut label = format!(
        "In backpack: {}    Craftable batches: {}\n\nIngredients (have / need)",
        bag.count(recipe.output.item),
        craftable_count(recipe, bag, modifiers)
    );
    for ingredient in &recipe.ingredients {
        write!(
            label,
            "\n{}: {} / {}",
            items[ingredient.item].name(),
            bag.count(ingredient.item),
            effective_ingredient_quantity(ingredient.quantity, modifiers)
        )
        .expect("writing to a String succeeds");
    }
    Text::new(label)
}

fn refresh_counts(
    items: Res<Items>,
    recipes: Res<Recipes>,
    players: Query<(Ref<Inventory>, Option<Ref<SkillModifiers>>), (With<Player>, Without<Dead>)>,
    mut counts: Query<(&RecipeCounts, &mut Text)>,
) {
    let Ok((bag, modifiers)) = players.single() else {
        return;
    };
    if bag.is_changed() || modifiers.as_ref().is_some_and(Ref::is_changed) {
        for (marker, mut text) in &mut counts {
            if let Some(recipe) = recipes.get(marker.0) {
                text.set_if_neq(counts_text(recipe, &items, &bag, modifiers.as_deref()));
            }
        }
    }
}

fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    access: StationAccess,
    players: Query<(Entity, &Player, &Transform), Without<Dead>>,
    mut menu: ResMut<CraftMenu>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
    mut pane: Query<(&ComputedNode, &UiGlobalTransform, &mut ScrollPosition), With<RecipePane>>,
    buttons: Query<(&CraftControl, &ComputedNode, &UiGlobalTransform)>,
) {
    if !matches!(*next, NextState::Unchanged) {
        return;
    }
    let reachable = players.single().is_ok_and(|(entity, player, transform)| {
        access
            .reachable(entity, player.area, transform.translation)
            .is_some()
    });
    if !reachable {
        next.set(GameState::Playing);
        return;
    }
    let direction = menu_direction(&bindings, &keys);
    if direction != 0 && !menu.controls.is_empty() {
        let index = isize::try_from(menu.focus).expect("focus index fits in isize");
        let len = isize::try_from(menu.controls.len()).expect("control count fits in isize");
        menu.focus = usize::try_from((index + direction).rem_euclid(len))
            .expect("wrapped focus index is non-negative");
        if let Some(control @ CraftControl::Craft(..)) = menu.controls.get(menu.focus)
            && let Some((_, node, transform)) =
                buttons.iter().find(|(button, _, _)| *button == control)
            && let Ok((list, list_transform, mut position)) = pane.single_mut()
        {
            scroll_row_into_view(list, list_transform, &mut position, node, transform);
        }
    }
    if bindings.just_pressed(Control::MenuAction, &keys)
        && let Some(&control) = menu.controls.get(menu.focus)
    {
        activate(control, &mut next, &mut commands);
    }
}

fn click(
    event: On<PointerClick>,
    state: Res<State<GameState>>,
    buttons: Query<&CraftControl>,
    mut menu: ResMut<CraftMenu>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    if *state.get() == GameState::Crafting
        && matches!(*next, NextState::Unchanged)
        && event.button == PointerButton::Primary
        && let Ok(&control) = buttons.get(event.entity)
        && let Some(index) = menu.controls.iter().position(|entry| *entry == control)
    {
        menu.focus = index;
        activate(control, &mut next, &mut commands);
    }
}

fn activate(control: CraftControl, next: &mut NextState<GameState>, commands: &mut Commands) {
    match control {
        CraftControl::Craft(recipe, amount) => commands.trigger(CraftRequest { recipe, amount }),
        CraftControl::Close => next.set(GameState::Playing),
    }
}

fn show_crafted(
    event: On<Crafted>,
    items: Res<Items>,
    mut notice: Query<&mut Text, With<CraftNotice>>,
) {
    if let Ok(mut text) = notice.single_mut() {
        text.set_if_neq(Text::new(format!(
            "Crafted: {} × {}",
            event.quantity,
            items[event.item].name()
        )));
    }
}

fn style_controls(
    recipes: Res<Recipes>,
    players: Query<(&Inventory, Option<&SkillModifiers>), (With<Player>, Without<Dead>)>,
    menu: Res<CraftMenu>,
    mut buttons: Query<(
        &CraftControl,
        Option<&PickingInteraction>,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    let Ok((bag, modifiers)) = players.single() else {
        return;
    };
    for (&control, interaction, mut background, mut border) in &mut buttons {
        let focused = menu.controls.get(menu.focus) == Some(&control);
        let hovered = matches!(
            interaction,
            Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
        );
        let color = match control {
            CraftControl::Craft(id, _)
                if recipes
                    .get(id)
                    .is_none_or(|recipe| craftable_count(recipe, bag, modifiers) == 0) =>
            {
                DISABLED
            }
            _ if hovered => SELECTED,
            _ => BUTTON,
        };
        background.set_if_neq(BackgroundColor(color));
        border.set_if_neq(BorderColor::all(if focused {
            MENU_SELECTED_BORDER
        } else {
            MENU_IDLE_BORDER
        }));
    }
}

fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut pane: Query<
        (&ComputedNode, &RelativeCursorPosition, &mut ScrollPosition),
        With<RecipePane>,
    >,
) {
    if wheel.delta.y != 0.0
        && let Ok((node, cursor, mut position)) = pane.single_mut()
    {
        scroll_hovered(wheel.delta.y, cursor, node, &mut position);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::mouse::AccumulatedMouseScroll;
    use plutonian_game::{
        content::{ItemKind, RecipeStation},
        crafting::{ActiveCraftingStation, test_perk_crafting_catalogs},
        player::PlayerWorldExt as _,
        test_app::{base_app, finish_app, spawn_crafting_station, spawn_player},
        world::AreaId,
    };
    use std::{collections::BTreeMap, time::Duration};

    /// Open the station UI over the shared perk-crafting fixture at one
    /// confirmed `artisan` rank, holding five scrap.
    fn open_station(rank: u8) -> BTreeMap<ContentId, String> {
        let (recipes, skills) = test_perk_crafting_catalogs();
        let mut app = base_app(Duration::from_millis(20));
        app.insert_resource(recipes)
            .init_resource::<ActiveCraftingStation>()
            .init_resource::<Keybinds>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<AccumulatedMouseScroll>()
            .add_plugins(CraftingUiPlugin);
        spawn_player(&mut app);
        let station = spawn_crafting_station(
            app.world_mut(),
            RecipeStation::CraftingStation,
            AreaId::default(),
            Vec3::new(0.0, 0.75, -2.0),
        );
        app.world_mut().resource_mut::<ActiveCraftingStation>().0 = Some(station);
        let artisan = ContentId::new("artisan");
        let ranks = SkillRanks::default().with_rank(artisan, rank);
        let world = app.world_mut();
        *world.actor_data_mut::<SkillRanks>() = ranks.clone();
        *world.actor_data_mut::<SkillModifiers>() =
            SkillModifiers::derive(&skills, &ranks).expect("fixture ranks derive");
        world
            .actor_data_mut::<KnownRecipes>()
            .learn(ContentId::new("plain_pouch"));
        world
            .actor_data_mut::<KnownRecipes>()
            .learn(ContentId::new("artisan_pouch"));
        assert!(world.actor_data_mut::<Inventory>().add(
            ItemKind::Scrap,
            5,
            plutonian_game::content::test_items()
        ));
        finish_app(&mut app, 2);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Crafting);
        app.update();
        app.update();
        let world = app.world_mut();
        let mut rows = BTreeMap::new();
        for (marker, text) in world.query::<(&RecipeCounts, &Text)>().iter(world) {
            rows.insert(marker.0, text.0.clone());
        }
        rows
    }

    #[test]
    fn station_rows_hide_below_the_confirmed_rank_and_show_effective_costs() {
        let scrap_name = plutonian_game::content::test_items()[ItemKind::Scrap].name();
        // (confirmed rank, gated recipe visible, effective need, batches)
        for (rank, gated_visible, need, batches) in [(0, false, 4, 1), (2, true, 2, 2)] {
            let rows = open_station(rank);
            let plain = rows
                .get(&ContentId::new("plain_pouch"))
                .expect("the ungated recipe always lists");
            assert!(
                plain
                    .lines()
                    .any(|line| line == format!("{scrap_name}: 5 / {need}")),
                "rank {rank} plain cost line: {plain}"
            );
            assert!(
                plain.contains(&format!("Craftable batches: {batches}")),
                "rank {rank} plain batches: {plain}"
            );
            let gated = rows.get(&ContentId::new("artisan_pouch"));
            assert_eq!(
                gated.is_some(),
                gated_visible,
                "rank {rank} gated row visibility"
            );
            if let Some(gated) = gated {
                assert!(
                    gated
                        .lines()
                        .any(|line| line == format!("{scrap_name}: 5 / {need}")),
                    "rank {rank} gated cost line: {gated}"
                );
                assert!(
                    gated.contains(&format!("Craftable batches: {batches}")),
                    "rank {rank} gated batches: {gated}"
                );
            }
        }
    }
}
