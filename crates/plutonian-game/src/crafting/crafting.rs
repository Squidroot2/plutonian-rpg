use std::collections::BTreeSet;

use avian3d::prelude::SpatialQuery;
use az::SaturatingAs;
use bevy::{ecs::system::SystemParam, prelude::*};

use crate::{
    GameState,
    combat::Dead,
    content::{ContentId, ItemKind, Items, Recipe, RecipeStation, Recipes, SkillModifierTarget},
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::Inventory,
    player::Player,
    save::SessionReset,
    skills::{SkillModifiers, SkillRanks},
    world::{AreaId, AreaInstance, AreaMember},
};

#[allow(
    dead_code,
    reason = "used by tests to name the catalog recipe Rogue and Trapper start with"
)]
pub const METHANE_POUCH_RECIPE: ContentId = ContentId::new("methane_pouch");
#[cfg(any(test, feature = "test-support"))]
pub const BRAISED_WORM_RECIPE: ContentId = ContentId::new("braised_worm");
#[cfg(any(test, feature = "test-support"))]
pub const HEALING_POTION_RECIPE: ContentId = ContentId::new("healing_potion");

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownRecipes(pub BTreeSet<ContentId>);

impl KnownRecipes {
    pub fn learn(&mut self, id: ContentId) {
        self.0.insert(id);
    }

    pub fn knows(&self, id: ContentId) -> bool {
        self.0.contains(&id)
    }
}

/// Emitted once when the player newly learns a recipe during play.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct RecipeLearned {
    pub recipe_id: ContentId,
    pub title: String,
}

/// System set that emits [`RecipeLearned`] for newly learned recipes.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RecipeTransitionSystems;

#[derive(Resource, Default)]
struct KnownRecipeBaseline(Option<BTreeSet<ContentId>>);

fn reset_recipe_baseline(_reset: On<SessionReset>, mut baseline: ResMut<KnownRecipeBaseline>) {
    baseline.0 = None;
}

fn emit_recipe_learned(
    mut baseline: ResMut<KnownRecipeBaseline>,
    players: Query<Ref<KnownRecipes>, With<Player>>,
    recipes: Option<Res<Recipes>>,
    items: Option<Res<Items>>,
    mut writer: MessageWriter<RecipeLearned>,
) {
    let Ok(known) = players.single() else {
        return;
    };
    let Some(previous) = baseline.0.as_ref() else {
        baseline.0 = Some(known.0.clone());
        return;
    };
    if !known.is_changed() {
        return;
    }
    let newly_learned: Vec<ContentId> = known.0.difference(previous).copied().collect();
    if newly_learned.is_empty() && known.0.len() == previous.len() {
        return;
    }
    for recipe_id in newly_learned {
        let title = recipes
            .as_deref()
            .and_then(|recipes| recipes.get(recipe_id))
            .zip(items.as_deref())
            .map_or_else(
                || recipe_id.as_str().to_owned(),
                |(recipe, items)| items[recipe.output.item].name().to_owned(),
            );
        writer.write(RecipeLearned { recipe_id, title });
    }
    baseline.0 = Some(known.0.clone());
}

#[derive(Resource, Default)]
pub struct ActiveCraftingStation(pub Option<Entity>);

#[derive(SystemParam)]
pub struct StationAccess<'w, 's> {
    active: Res<'w, ActiveCraftingStation>,
    stations: Query<
        'w,
        's,
        (
            &'static RecipeStation,
            &'static Transform,
            &'static AreaMember,
        ),
    >,
    instances: Query<'w, 's, &'static AreaInstance>,
    spatial: SpatialQuery<'w, 's>,
}

impl StationAccess<'_, '_> {
    pub fn reachable(&self, player: Entity, area: AreaId, position: Vec3) -> Option<RecipeStation> {
        let station = self.active.0?;
        let (&kind, transform, member) = self.stations.get(station).ok()?;
        if self.instances.get(member.0).ok()?.area != area {
            return None;
        }
        let origin = position + Vec3::Y * INTERACT_HEIGHT;
        let delta = transform.translation - origin;
        let distance = delta.length();
        (distance < INTERACT_RANGE
            && unobstructed(&self.spatial, origin, delta, distance, player, station))
        .then_some(kind)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CraftAmount {
    One,
    All,
}

#[derive(Event)]
pub struct CraftRequest {
    pub recipe: ContentId,
    pub amount: CraftAmount,
}

/// Emitted only for successful crafting, never for purchases or other item gains.
#[derive(Event)]
pub struct Crafted {
    pub item: ItemKind,
    pub quantity: u32,
}

fn craft(
    request: On<CraftRequest>,
    state: Res<State<GameState>>,
    next: Res<NextState<GameState>>,
    station: StationAccess,
    recipes: Res<Recipes>,
    items: Res<Items>,
    mut players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &KnownRecipes,
            &SkillRanks,
            Option<&SkillModifiers>,
            &mut Inventory,
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    if *state.get() != GameState::Crafting || !matches!(*next, NextState::Unchanged) {
        return;
    }
    let Ok((entity, player, transform, known, ranks, modifiers, mut inventory)) =
        players.single_mut()
    else {
        return;
    };
    let Some(recipe) = recipes.get(request.recipe).filter(|recipe| {
        known.knows(recipe.id)
            && recipe.skill_requirement_met(ranks)
            && station.reachable(entity, player.area, transform.translation) == Some(recipe.station)
    }) else {
        return;
    };
    if let Some(crafted) = craft_recipe(recipe, request.amount, &mut inventory, &items, modifiers) {
        commands.trigger(crafted);
    }
}

/// The one effective per-batch quantity of an ingredient under the
/// crafter's confirmed passive [`SkillModifiers`].
///
/// This is the single calculation behind the station display, the
/// craftable-batch count, and the amount consumed, so preview and payment
/// can never disagree. The catalog quantity is scaled by the
/// `CraftingCost` multiplier with fractional ingredients conserved
/// (floor), but every batch pays at least one of each ingredient: batches
/// stay finite and payable even under a maximum-saving modifier, and the
/// shared recipe definition is never rewritten. Actors without modifiers
/// pay the catalog quantity.
pub fn effective_ingredient_quantity(quantity: u32, modifiers: Option<&SkillModifiers>) -> u32 {
    let factor = modifiers.map_or(1.0, |modifiers| {
        modifiers.unconditional_multiplier(SkillModifierTarget::CraftingCost)
    });
    let scaled = (f64::from(quantity) * factor.max(0.0)).floor();
    scaled.saturating_as::<u32>().max(1)
}

/// Whole recipe runs supported by the current bag, including room for the result.
/// The catalog validates that ingredient quantities are positive and items are distinct.
pub fn craftable_count(
    recipe: &Recipe,
    inventory: &Inventory,
    modifiers: Option<&SkillModifiers>,
) -> u32 {
    let by_ingredients = recipe
        .ingredients
        .iter()
        .map(|ingredient| {
            inventory.count(ingredient.item)
                / effective_ingredient_quantity(ingredient.quantity, modifiers)
        })
        .min()
        .unwrap_or(0);
    let output = recipe.output;
    let spent_output = recipe
        .ingredients
        .iter()
        .find(|ingredient| ingredient.item == output.item)
        .map_or(0, |ingredient| {
            effective_ingredient_quantity(ingredient.quantity, modifiers)
        });
    let room = Inventory::kind_limit(output.item).saturating_sub(inventory.count(output.item));
    let by_capacity = room
        .checked_div(output.quantity.saturating_sub(spent_output))
        .unwrap_or(u32::MAX);
    by_ingredients
        .min(by_capacity)
        .min(u32::MAX / output.quantity)
}

fn craft_recipe(
    recipe: &Recipe,
    amount: CraftAmount,
    inventory: &mut Inventory,
    items: &Items,
    modifiers: Option<&SkillModifiers>,
) -> Option<Crafted> {
    let available = craftable_count(recipe, inventory, modifiers);
    let runs = match amount {
        CraftAmount::One => available.min(1),
        CraftAmount::All => available,
    };
    if runs == 0 {
        return None;
    }
    let mut result = inventory.clone();
    for ingredient in &recipe.ingredients {
        let needed = effective_ingredient_quantity(ingredient.quantity, modifiers) * runs;
        if !result.remove(ingredient.item, needed) {
            return None;
        }
    }
    let quantity = recipe.output.quantity * runs;
    if !result.add(recipe.output.item, quantity, items) {
        return None;
    }
    *inventory = result;
    Some(Crafted {
        item: recipe.output.item,
        quantity,
    })
}

/// Synthetic perk-crafting fixture shared by the crafting and station-UI
/// tests: an ungated recipe and a rank-two-gated twin, both consuming four
/// scrap, plus a three-rank `artisan` perk whose `CraftingCost` effect
/// scales from -25% through -50% to -100%.
#[cfg(any(test, feature = "test-support"))]
pub fn test_perk_crafting_catalogs() -> (Recipes, crate::content::Skills) {
    use crate::{
        attributes::AttributeId,
        content::{
            ModifierPolicy, SkillBuilder, SkillModifierTarget, SkillsBuilder, test_modifier,
            test_requirement,
        },
    };
    let recipes: Recipes = ron::from_str(
        r#"[
            (
                id: "plain_pouch",
                station: CraftingStation,
                ingredients: [(item: "scrap", quantity: 4)],
                output: (item: "methane_pouch", quantity: 1),
            ),
            (
                id: "artisan_pouch",
                station: CraftingStation,
                ingredients: [(item: "scrap", quantity: 4)],
                output: (item: "methane_pouch", quantity: 1),
                requires_skill: Some((id: "artisan", minimum_rank: 2)),
            ),
        ]"#,
    )
    .expect("synthetic perk crafting recipes parse");
    recipes
        .validate(crate::content::test_items())
        .expect("synthetic perk crafting recipes validate");
    let rank = |minimum: u8, percent: i32| {
        (
            vec![test_requirement(AttributeId::Strength, minimum)],
            vec![test_modifier(
                SkillModifierTarget::CraftingCost,
                "crafting_cost",
                percent,
            )],
        )
    };
    let (first_req, first_effects) = rank(5, -25);
    let (second_req, second_effects) = rank(10, -50);
    let (third_req, third_effects) = rank(15, -100);
    let skills = SkillsBuilder::new()
        .centre_link("artisan")
        .modifier_group(
            "crafting_cost",
            SkillModifierTarget::CraftingCost,
            ModifierPolicy::Additive,
        )
        .skill(
            SkillBuilder::new("artisan")
                .rank(first_req, first_effects)
                .rank(second_req, second_effects)
                .rank(third_req, third_effects),
        )
        .build_validated();
    (recipes, skills)
}

pub struct CraftingPlugin;

impl Plugin for CraftingPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<RecipeLearned>()
            .init_resource::<KnownRecipeBaseline>()
            .add_observer(craft)
            .add_observer(reset_recipe_baseline)
            .add_systems(
                Update,
                emit_recipe_learned
                    .in_set(RecipeTransitionSystems)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                OnExit(GameState::Crafting),
                |mut active: ResMut<ActiveCraftingStation>| active.0 = None,
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::{Skills, test_items, test_recipes},
        player::PlayerWorldExt as _,
        save::reset_session,
        test_app::{
            add_session_reset_resources, base_app, finish_app, spawn_crafting_station, spawn_player,
        },
    };
    use std::time::Duration;

    #[derive(Resource, Default)]
    struct Crafts(Vec<(ItemKind, u32)>);

    fn activate_station(world: &mut World, kind: RecipeStation, area: AreaId) -> Entity {
        let station = spawn_crafting_station(world, kind, area, Vec3::new(0.0, 0.75, -2.0));
        world.resource_mut::<ActiveCraftingStation>().0 = Some(station);
        station
    }

    #[test]
    fn only_successful_crafts_consume_and_emit() {
        let recipes = test_recipes();
        let id = METHANE_POUCH_RECIPE;
        let recipe = recipes.get(id).expect("methane pouch recipe");
        let mut app = base_app(Duration::from_millis(20));
        app.insert_resource(recipes.clone())
            .init_resource::<ActiveCraftingStation>()
            .init_resource::<Crafts>()
            .add_plugins(CraftingPlugin)
            .add_observer(|event: On<Crafted>, mut crafts: ResMut<Crafts>| {
                crafts.0.push((event.item, event.quantity));
            });
        let player = spawn_player(&mut app);
        let station = activate_station(app.world_mut(), recipe.station, AreaId::default());
        finish_app(&mut app, 2);
        for ingredient in &recipe.ingredients {
            assert!(
                app.world_mut()
                    .get_mut::<Inventory>(player)
                    .expect("inventory")
                    .add(
                        ingredient.item,
                        ingredient.quantity,
                        crate::content::test_items()
                    )
            );
        }
        let before = app
            .world()
            .get::<Inventory>(player)
            .expect("inventory")
            .clone();
        let craft_one = |app: &mut App| {
            app.world_mut().trigger(CraftRequest {
                recipe: id,
                amount: CraftAmount::One,
            });
            app.world_mut().flush();
        };
        app.world_mut().actor_data_mut::<KnownRecipes>().learn(id);
        craft_one(&mut app);
        assert_eq!(app.world().actor_data::<Inventory>(), &before);
        app.world_mut().actor_data_mut::<KnownRecipes>().0.clear();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Crafting);
        app.update();
        craft_one(&mut app);
        assert_eq!(app.world().actor_data::<Inventory>(), &before);
        app.world_mut().actor_data_mut::<KnownRecipes>().learn(id);
        app.world_mut()
            .entity_mut(station)
            .insert(Transform::from_xyz(0.0, 0.75, -4.0));
        craft_one(&mut app);
        assert_eq!(app.world().actor_data::<Inventory>(), &before);
        app.world_mut().entity_mut(station).insert((
            RecipeStation::CookingPot,
            Transform::from_xyz(0.0, 0.75, -2.0),
        ));
        craft_one(&mut app);
        assert_eq!(app.world().actor_data::<Inventory>(), &before);
        app.world_mut().entity_mut(station).insert(recipe.station);
        for short in &recipe.ingredients {
            let before = {
                let mut bag = app
                    .world_mut()
                    .get_mut::<Inventory>(player)
                    .expect("inventory");
                assert!(bag.remove(short.item, short.quantity));
                bag.clone()
            };
            craft_one(&mut app);
            let mut bag = app
                .world_mut()
                .get_mut::<Inventory>(player)
                .expect("inventory");
            assert_eq!(*bag, before);
            assert!(bag.add(short.item, short.quantity, crate::content::test_items()));
        }
        assert!(app.world().resource::<Crafts>().0.is_empty());
        craft_one(&mut app);
        let bag = app.world().get::<Inventory>(player).expect("inventory");
        for ingredient in &recipe.ingredients {
            assert_eq!(bag.count(ingredient.item), 0);
        }
        assert_eq!(bag.count(recipe.output.item), recipe.output.quantity);
        assert_eq!(
            app.world().resource::<Crafts>().0,
            vec![(recipe.output.item, recipe.output.quantity)]
        );
        craft_one(&mut app);
        assert_eq!(app.world().resource::<Crafts>().0.len(), 1);
        assert!(
            app.world_mut()
                .get_mut::<Inventory>(player)
                .expect("inventory")
                .add(recipe.output.item, 1, crate::content::test_items())
        );
        assert_eq!(app.world().resource::<Crafts>().0.len(), 1);
    }

    #[test]
    fn bulk_crafting_stops_at_the_limiting_ingredient_and_preserves_leftovers() {
        let mut recipe = test_recipes()
            .get(METHANE_POUCH_RECIPE)
            .expect("methane pouch recipe")
            .clone();
        recipe.ingredients[0].quantity = 2;
        let mut bag = Inventory::default();
        let limiting = recipe.ingredients[0];
        for ingredient in &recipe.ingredients {
            assert!(bag.add(
                ingredient.item,
                ingredient.quantity * 4,
                crate::content::test_items()
            ));
        }
        assert!(bag.remove(limiting.item, limiting.quantity + 1));

        let crafted = craft_recipe(
            &recipe,
            CraftAmount::All,
            &mut bag,
            crate::content::test_items(),
            None,
        )
        .expect("ingredients for two batches");
        assert_eq!(crafted.quantity, recipe.output.quantity * 2);
        assert_eq!(bag.count(crafted.item), crafted.quantity);
        for ingredient in &recipe.ingredients[1..] {
            assert_eq!(bag.count(ingredient.item), ingredient.quantity * 2);
        }
        assert_eq!(bag.count(limiting.item), limiting.quantity - 1);
        assert!(
            craft_recipe(
                &recipe,
                CraftAmount::All,
                &mut bag,
                crate::content::test_items(),
                None,
            )
            .is_none()
        );
    }

    #[test]
    fn batch_crafting_individual_items_preserves_totals_and_rolls_back_when_full() {
        use crate::{content::RecipeStack, equipment::Equipment};

        let items = crate::content::test_items();
        let item = ItemKind::FieldArmor;
        let recipe = Recipe {
            id: ContentId::new("fixture_armor"),
            station: RecipeStation::CookingPot,
            ingredients: vec![RecipeStack {
                item: ItemKind::Scrap,
                quantity: 1,
            }],
            output: RecipeStack { item, quantity: 2 },
            requires_skill: None,
        };
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Scrap, 2, items));
        assert!(bag.add(item, 1, items));
        let mut full = bag.clone();
        full.next_key = u32::MAX - 1;
        let before = full.clone();
        assert!(craft_recipe(&recipe, CraftAmount::All, &mut full, items, None).is_none());
        assert_eq!(full, before);

        let crafted = craft_recipe(&recipe, CraftAmount::All, &mut bag, items, None)
            .expect("two batches fit");
        assert_eq!(crafted.quantity, 4);
        assert_eq!(bag.count(item), 5);
        assert_eq!(bag.entries().count(), 5);
        assert_eq!(
            bag.carried_weight_hg(&Equipment::default(), items),
            items[item].stack_weight_hg(5)
        );
    }

    #[test]
    fn first_dishes_use_the_cooking_pot_and_consume_their_ingredients() {
        let recipes = test_recipes();
        let mut app = base_app(Duration::from_millis(20));
        app.insert_resource(recipes.clone())
            .init_resource::<ActiveCraftingStation>()
            .add_plugins(CraftingPlugin);
        spawn_player(&mut app);
        let world = app.world_mut();
        // A station authored in another outdoor Area works there too.
        let area = AreaId::ClaraAbbey;
        world.actor_data_mut::<Player>().area = area;
        activate_station(world, RecipeStation::CookingPot, area);
        finish_app(&mut app, 2);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Crafting);
        app.update();

        for (id, ingredients) in [
            ("braised_worm", &[ItemKind::WormMeat][..]),
            ("cooked_roach", &[ItemKind::RoachMeat][..]),
            (
                "worm_shroom_soup",
                &[ItemKind::WormMeat, ItemKind::Mycelium][..],
            ),
        ] {
            let recipe = recipes
                .get(ContentId::new(id))
                .expect("shipped dish recipe");
            assert_eq!(recipe.station, RecipeStation::CookingPot);
            assert!(
                recipe
                    .ingredients
                    .iter()
                    .map(|stack| stack.item)
                    .eq(ingredients.iter().copied())
            );
            let mut bag = Inventory::default();
            for stack in &recipe.ingredients {
                assert!(bag.add(stack.item, stack.quantity, crate::content::test_items()));
            }
            let world = app.world_mut();
            world.set_player_data(bag);
            world.actor_data_mut::<KnownRecipes>().learn(recipe.id);
            world.trigger(CraftRequest {
                recipe: recipe.id,
                amount: CraftAmount::One,
            });
            world.flush();
            let output = ItemKind::parse(id).expect("dish ID");
            assert!(test_items()[output].food_effects().is_some());
            let bag = world.actor_data::<Inventory>();
            assert_eq!(bag.count(output), recipe.output.quantity);
            for &item in ingredients {
                assert_eq!(bag.count(item), 0);
            }
        }
    }

    fn confirm_rank(app: &mut App, skills: &Skills, rank: u8) {
        let ranks = SkillRanks::default().with_rank(ContentId::new("artisan"), rank);
        let modifiers =
            SkillModifiers::derive(skills, &ranks).expect("confirmed fixture ranks derive");
        let world = app.world_mut();
        *world.actor_data_mut::<SkillRanks>() = ranks;
        *world.actor_data_mut::<SkillModifiers>() = modifiers;
    }

    fn stock_scrap(app: &mut App, scrap: u32) {
        let mut bag = Inventory::default();
        if scrap > 0 {
            assert!(bag.add(ItemKind::Scrap, scrap, crate::content::test_items()));
        }
        app.world_mut().set_player_data(bag);
    }

    fn craft(app: &mut App, recipe: ContentId, amount: CraftAmount) {
        app.world_mut().trigger(CraftRequest { recipe, amount });
        app.world_mut().flush();
    }

    fn bag_count(app: &App, item: ItemKind) -> u32 {
        app.world().actor_data::<Inventory>().count(item)
    }

    fn batches(app: &App, recipes: &Recipes, id: ContentId) -> u32 {
        let world = app.world();
        craftable_count(
            recipes.get(id).expect("fixture recipe"),
            world.actor_data::<Inventory>(),
            Some(world.actor_data::<SkillModifiers>()),
        )
    }

    fn craft_events(app: &App) -> Vec<(ItemKind, u32)> {
        app.world().resource::<Crafts>().0.clone()
    }

    #[test]
    fn perk_gate_and_ingredient_savings_agree_at_every_cost_boundary() {
        use crate::{
            attributes::{AttributeAllocationDraft, AttributeId, AttributeRanks},
            level::Level,
            skills::SkillRanks,
        };

        const ARTISAN: ContentId = ContentId::new("artisan");
        const PLAIN: ContentId = ContentId::new("plain_pouch");
        const GATED: ContentId = ContentId::new("artisan_pouch");
        const POUCH: ItemKind = ItemKind::MethanePouch;

        let (recipes, skills) = test_perk_crafting_catalogs();
        let mut app = base_app(Duration::from_millis(20));
        app.insert_resource(recipes.clone())
            .init_resource::<ActiveCraftingStation>()
            .init_resource::<Crafts>()
            .add_plugins(CraftingPlugin)
            .add_observer(|event: On<Crafted>, mut crafts: ResMut<Crafts>| {
                crafts.0.push((event.item, event.quantity));
            });
        spawn_player(&mut app);
        activate_station(
            app.world_mut(),
            RecipeStation::CraftingStation,
            AreaId::default(),
        );
        finish_app(&mut app, 2);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Crafting);
        app.update();

        let world = app.world_mut();
        world.actor_data_mut::<KnownRecipes>().learn(PLAIN);
        world.actor_data_mut::<KnownRecipes>().learn(GATED);

        // Ordinary build: below the catalog cost nothing is consumed, and
        // the failed attempt credits nothing; stocking the exact catalog
        // cost makes the retry succeed at that cost.
        confirm_rank(&mut app, &skills, 0);
        stock_scrap(&mut app, 3);
        assert_eq!(batches(&app, &recipes, PLAIN), 0);
        craft(&mut app, PLAIN, CraftAmount::One);
        assert_eq!(bag_count(&app, ItemKind::Scrap), 3);
        assert_eq!(bag_count(&app, POUCH), 0);
        assert!(craft_events(&app).is_empty());
        stock_scrap(&mut app, 4);
        assert_eq!(batches(&app, &recipes, PLAIN), 1);
        craft(&mut app, PLAIN, CraftAmount::One);
        assert_eq!(bag_count(&app, ItemKind::Scrap), 0);
        assert_eq!(bag_count(&app, POUCH), 1);
        assert_eq!(craft_events(&app), vec![(POUCH, 1)]);

        // Rank one conserves a quarter of the four-scrap cost: two scrap
        // is below the effective boundary, three is exact.
        confirm_rank(&mut app, &skills, 1);
        stock_scrap(&mut app, 2);
        assert_eq!(batches(&app, &recipes, PLAIN), 0);
        craft(&mut app, PLAIN, CraftAmount::One);
        assert_eq!(bag_count(&app, ItemKind::Scrap), 2);
        assert_eq!(bag_count(&app, POUCH), 0);
        assert_eq!(craft_events(&app), vec![(POUCH, 1)]);
        stock_scrap(&mut app, 3);
        assert_eq!(batches(&app, &recipes, PLAIN), 1);
        craft(&mut app, PLAIN, CraftAmount::One);
        assert_eq!(bag_count(&app, ItemKind::Scrap), 0);
        assert_eq!(bag_count(&app, POUCH), 1);
        assert_eq!(craft_events(&app), vec![(POUCH, 1), (POUCH, 1)]);

        // Below the gated recipe's confirmed rank nothing crafts — and a
        // rest draft proposing that rank unlocks nothing either, because
        // only the confirmed component on the player is read.
        let mut draft = AttributeAllocationDraft::new_with_skills(
            AttributeRanks::default().with_rank(AttributeId::Strength, 15),
            0,
            SkillRanks::default().with_rank(ARTISAN, 1),
            Level::new(4).expect("level four exists"),
            1,
            0,
            &skills,
        )
        .expect("the draft starts from a legal build");
        draft
            .buy_skill(&skills, ARTISAN)
            .expect("the second rank is affordable in the draft");
        assert_eq!(draft.proposed_skill_rank(ARTISAN), 2);
        stock_scrap(&mut app, 10);
        craft(&mut app, GATED, CraftAmount::All);
        assert_eq!(bag_count(&app, ItemKind::Scrap), 10);
        assert_eq!(bag_count(&app, POUCH), 0);
        assert_eq!(craft_events(&app).len(), 2);

        // At the confirmed rank the gate opens and bulk crafting stops at
        // the effective-cost boundary, preserving the leftover scrap and
        // crediting only the actual output.
        confirm_rank(&mut app, &skills, 2);
        stock_scrap(&mut app, 5);
        assert_eq!(batches(&app, &recipes, GATED), 2);
        craft(&mut app, GATED, CraftAmount::All);
        assert_eq!(bag_count(&app, ItemKind::Scrap), 1);
        assert_eq!(bag_count(&app, POUCH), 2);
        assert_eq!(craft_events(&app).last(), Some(&(POUCH, 2)));

        // Insufficient capacity rolls the whole batch back: inventory and
        // credit are exactly as before the attempt.
        let mut full = Inventory::default();
        assert!(full.add(ItemKind::Scrap, 10, crate::content::test_items()));
        // No key remains for the output's new stack entry.
        full.next_key = u32::MAX;
        let before = full.clone();
        app.world_mut().set_player_data(full);
        craft(&mut app, GATED, CraftAmount::All);
        assert_eq!(app.world().actor_data::<Inventory>(), &before);
        assert_eq!(craft_events(&app).len(), 3);

        // Even a maximum-saving rank pays one ingredient per batch, so
        // bulk crafting stays finite and payable.
        confirm_rank(&mut app, &skills, 3);
        stock_scrap(&mut app, 3);
        assert_eq!(batches(&app, &recipes, GATED), 3);
        craft(&mut app, GATED, CraftAmount::All);
        assert_eq!(bag_count(&app, ItemKind::Scrap), 0);
        assert_eq!(bag_count(&app, POUCH), 3);
        assert_eq!(craft_events(&app).last(), Some(&(POUCH, 3)));

        // The shared recipe definitions are never rewritten by savings.
        for id in [PLAIN, GATED] {
            let recipe = app
                .world()
                .resource::<Recipes>()
                .get(id)
                .expect("fixture recipe remains catalogued");
            assert_eq!(recipe.ingredients[0].quantity, 4);
        }
    }

    #[test]
    fn recipe_learned_fires_once_per_new_recipe_and_stays_silent_on_restore() {
        #[derive(Resource, Default)]
        struct Recorded(Vec<RecipeLearned>);

        fn record(mut reader: MessageReader<RecipeLearned>, mut recorded: ResMut<Recorded>) {
            recorded.0.extend(reader.read().cloned());
        }

        let recipes = test_recipes();
        let items = test_items();
        let starting = METHANE_POUCH_RECIPE;
        let unlocked = HEALING_POTION_RECIPE;
        let expected_title = items[recipes.get(unlocked).expect("healing potion").output.item]
            .name()
            .to_owned();

        let mut app = base_app(Duration::from_millis(20));
        add_session_reset_resources(&mut app);
        app.insert_resource(recipes.clone())
            .init_resource::<ActiveCraftingStation>()
            .init_resource::<Recorded>()
            .add_plugins(CraftingPlugin)
            .add_systems(Update, record.after(RecipeTransitionSystems));

        let player = spawn_player(&mut app);
        app.world_mut()
            .entity_mut(player)
            .get_mut::<KnownRecipes>()
            .expect("player recipes")
            .learn(starting);
        finish_app(&mut app, 2);
        assert!(
            app.world().resource::<Recorded>().0.is_empty(),
            "starting recipes must not emit a banner"
        );

        // Learning a new recipe emits once with the output item name.
        app.world_mut()
            .entity_mut(player)
            .get_mut::<KnownRecipes>()
            .expect("player recipes")
            .learn(unlocked);
        app.update();
        assert_eq!(
            app.world().resource::<Recorded>().0,
            vec![RecipeLearned {
                recipe_id: unlocked,
                title: expected_title,
            }]
        );

        // Re-learning an already-known recipe must not emit again.
        app.world_mut().resource_mut::<Recorded>().0.clear();
        app.world_mut()
            .entity_mut(player)
            .get_mut::<KnownRecipes>()
            .expect("player recipes")
            .learn(unlocked);
        app.update();
        assert!(app.world().resource::<Recorded>().0.is_empty());

        // Queue a stale message before reset_session, replace the player with a
        // fresh entity carrying restored recipes, and verify the first Playing
        // update neither delivers the stale message nor emits for restored recipes.
        app.world_mut().write_message(RecipeLearned {
            recipe_id: unlocked,
            title: "Stale".to_owned(),
        });
        app.world_mut().despawn(player);
        reset_session(app.world_mut());
        assert_eq!(
            app.world().resource::<Messages<RecipeLearned>>().len(),
            0,
            "reset_session must clear buffered RecipeLearned messages"
        );
        assert!(
            app.world().resource::<KnownRecipeBaseline>().0.is_none(),
            "reset_session must clear the recipe baseline"
        );
        let restored = spawn_player(&mut app);
        {
            let mut restored_entity = app.world_mut().entity_mut(restored);
            let mut known = restored_entity
                .get_mut::<KnownRecipes>()
                .expect("restored player recipes");
            known.learn(starting);
            known.learn(unlocked);
            known.learn(BRAISED_WORM_RECIPE);
        }
        app.update();
        assert!(
            app.world().resource::<Recorded>().0.is_empty(),
            "restoring a save must not emit recipe banners"
        );
    }
}
