use super::{
    OutputDir, SETTLE_FRAMES, basin_world_point, capture_to, place_player,
    runner::{DriverSystems, track},
};
use crate::{
    GameState,
    camera::Orbit,
    content::{
        Areas, ContentId, ItemKind, Items, Recipe, RecipeStack, RecipeStation, Recipes, Skills,
    },
    crafting::{CraftAmount, KnownRecipes, effective_ingredient_quantity},
    desktop_automation::click,
    interaction::{InteractionTarget, Nearby},
    inventory::Inventory,
    player::{Dodge, Player},
    skills::{SkillModifiers, SkillRanks},
    ui::crafting_ui::{CraftControl, RecipeCounts},
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

const POUCH: ContentId = ContentId::new("methane_pouch");
const FOOD_FIXTURE: ContentId = ContentId::new("capture_cooking_recipe");
/// The shipped Noncombat perk whose first rank conserves a quarter of
/// every ingredient quantity (minimum one per batch).
const BATCH_WORK: ContentId = ContentId::new("batch_work");
const LIMITING_BATCHES: u32 = 3;
const FOOD_INGREDIENT_STOCK: u32 = 3;
const CAMP_BENCH_APPROACH: Vec3 = Vec3::new(11.45, 0.40, -3.50);
const CAMP_POT_APPROACH: Vec3 = Vec3::new(11.05, 0.40, -2.25);
const WORKSHOP_BENCH_APPROACH: Vec3 = Vec3::new(-10.70, 0.40, 6.65);
const WORKSHOP_POT_APPROACH: Vec3 = Vec3::new(-11.00, 0.40, 9.05);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Visit {
    Empty,
    CampPot,
    Bench,
    CraftedOne,
    CraftedAll,
    /// At the camp pot with Batch Work learned and no roach meat: the
    /// discounted need is one, and a craft attempt fails without consuming.
    SavingsFailed,
    /// The failed attempt left the bag untouched.
    SavingsRetry,
    /// Stocking exactly the discounted need makes the retry succeed.
    Savings,
    WorkshopPot,
}

impl Visit {
    fn destination(self) -> (Vec3, RecipeStation) {
        match self {
            Self::Empty => (CAMP_BENCH_APPROACH, RecipeStation::CraftingStation),
            Self::CampPot | Self::SavingsFailed | Self::SavingsRetry | Self::Savings => {
                (CAMP_POT_APPROACH, RecipeStation::CookingPot)
            }
            Self::WorkshopPot => (WORKSHOP_POT_APPROACH, RecipeStation::CookingPot),
            _ => (WORKSHOP_BENCH_APPROACH, RecipeStation::CraftingStation),
        }
    }
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Place(Visit),
    Approach(Visit, u8),
    Inspect(Visit, u8),
    Captured(Visit, Entity),
    ConfirmAll,
}

/// Installs the crafting driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::Place(Visit::Empty));
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::AnyStateInput));
}

#[derive(SystemParam)]
struct Drive<'w, 's> {
    state: Res<'w, State<GameState>>,
    step: ResMut<'w, Step>,
    out: Res<'w, OutputDir>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    nearby: Res<'w, Nearby>,
    items: Option<Res<'w, Items>>,
    recipes: Option<ResMut<'w, Recipes>>,
    skills: Option<Res<'w, Skills>>,
    areas: Res<'w, Areas>,
    spatial: SpatialQuery<'w, 's>,
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
            &'static mut KnownRecipes,
            &'static mut SkillRanks,
            &'static mut SkillModifiers,
            &'static mut Inventory,
        ),
    >,
    stations: Query<'w, 's, (&'static RecipeStation, &'static Transform), Without<Player>>,
    counts: Query<'w, 's, (&'static RecipeCounts, &'static Text)>,
    controls: Query<'w, 's, (Entity, &'static CraftControl)>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive(mut drive: Drive) {
    let phase = *drive.step;
    drive.keys.reset_all();
    *drive.step = match phase {
        Step::Place(visit) if *drive.state.get() == GameState::Playing => {
            place(&mut drive, visit);
            Step::Approach(visit, SETTLE_FRAMES)
        }
        Step::Approach(visit, frames) if frames > 0 => Step::Approach(visit, frames - 1),
        Step::Approach(visit, _) => {
            let (_, station) = visit.destination();
            assert_eq!(
                drive.nearby.0.map(|(_, target)| target),
                Some(InteractionTarget::Craft(station))
            );
            drive.keys.press(KeyCode::KeyE);
            Step::Inspect(visit, SETTLE_FRAMES)
        }
        Step::Inspect(visit, frames) if frames > 0 => Step::Inspect(visit, frames - 1),
        Step::Inspect(visit, _) => {
            assert_eq!(*drive.state.get(), GameState::Crafting);
            inspect(&drive, visit);
            let filename = match visit {
                Visit::Empty => "crafting-empty.png",
                Visit::CampPot => "crafting-cooking-pot.png",
                Visit::Bench => "crafting-before.png",
                Visit::CraftedOne => "crafting-one.png",
                Visit::CraftedAll => "crafting-as-many.png",
                Visit::SavingsFailed => "crafting-savings-failed.png",
                Visit::SavingsRetry => "crafting-savings-before-retry.png",
                Visit::Savings => "crafting-savings.png",
                Visit::WorkshopPot => {
                    println!("CRAFTING CAPTURE PASS");
                    drive.exit.write(AppExit::Success);
                    return;
                }
            };
            Step::Captured(
                visit,
                capture_to(&mut drive.commands, &drive.out.0, filename),
            )
        }
        Step::Captured(visit, entity) if drive.captures.get(entity).is_err() => {
            after_capture(&mut drive, visit)
        }
        Step::ConfirmAll => {
            drive.keys.press(KeyCode::Enter);
            Step::Inspect(Visit::CraftedAll, SETTLE_FRAMES)
        }
        _ => phase,
    };
}

fn place(drive: &mut Drive, visit: Visit) {
    let (
        entity,
        mut player,
        mut dodge,
        mut transform,
        mut known,
        mut ranks,
        mut modifiers,
        mut bag,
    ) = drive
        .player
        .single_mut()
        .expect("a player in the surface world");
    let (local_probe, kind) = visit.destination();
    let probe = basin_world_point(&drive.areas, local_probe);
    let target = drive
        .stations
        .iter()
        .filter(|(station, _)| **station == kind)
        .map(|(_, transform)| transform.translation)
        .min_by(|a, b| {
            a.distance_squared(probe)
                .total_cmp(&b.distance_squared(probe))
        })
        .expect("station is placed in the shipped world");
    place_player(
        &drive.spatial,
        &SpatialQueryFilter::from_excluded_entities([entity]),
        &mut player,
        &mut dodge,
        &mut transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        probe,
        target,
        0.2,
        2.25,
    );
    if visit == Visit::CampPot {
        let items = drive.items.as_deref().expect("loaded items");
        let recipes = drive.recipes.as_mut().expect("loaded recipes");
        recipes.insert_fixture(Recipe {
            id: FOOD_FIXTURE,
            station: RecipeStation::CookingPot,
            ingredients: vec![RecipeStack {
                item: ItemKind::RoachMeat,
                quantity: 2,
            }],
            output: RecipeStack {
                item: ItemKind::WormMeat,
                quantity: 1,
            },
            requires_skill: None,
        });
        known.learn(FOOD_FIXTURE);
        known.learn(POUCH);
        assert!(bag.add(ItemKind::RoachMeat, FOOD_INGREDIENT_STOCK, items));
        let recipe = recipes.get(POUCH).expect("methane pouch recipe");
        for (index, ingredient) in recipe.ingredients.iter().enumerate() {
            assert!(bag.add(
                ingredient.item,
                ingredient.quantity * starting_batches(index),
                items,
            ));
        }
    }
    if visit == Visit::SavingsFailed {
        // Learn Batch Work's first rank and empty the roach-meat stock, so
        // the discounted one-meat cost cannot be paid on the first attempt.
        ranks.set_rank(BATCH_WORK, 1);
        let skills = drive.skills.as_deref().expect("loaded skills");
        *modifiers = SkillModifiers::derive(skills, &ranks).expect("Batch Work derives");
        let stocked = bag.count(ItemKind::RoachMeat);
        assert!(bag.remove(ItemKind::RoachMeat, stocked));
    }
}

fn inspect(drive: &Drive, visit: Visit) {
    if visit == Visit::Empty {
        assert!(
            drive.counts.is_empty(),
            "no known recipes should mean no rows"
        );
        return;
    }
    let (row, text) = drive
        .counts
        .single()
        .expect("only the station's own recipe should be listed");
    let (_, _, _, _, _, _, modifiers, bag) = drive.player.single().expect("player backpack");
    let pot = visit.destination().1 == RecipeStation::CookingPot;
    let id = if pot { FOOD_FIXTURE } else { POUCH };
    assert_eq!(row.0, id);
    let recipe = drive
        .recipes
        .as_ref()
        .and_then(|recipes| recipes.get(id))
        .expect("visible recipe");
    let items = drive.items.as_ref().expect("loaded items");
    let crafted = match visit {
        // The workshop pot still lists the capture dish, whose one output
        // from the savings retry remains in the backpack.
        Visit::CraftedOne | Visit::Savings | Visit::WorkshopPot => 1,
        Visit::CraftedAll => LIMITING_BATCHES,
        _ => 0,
    };
    let output = crafted * recipe.output.quantity;
    assert_eq!(bag.count(recipe.output.item), output);
    assert!(text.starts_with(&format!("In backpack: {output} ")));
    for (index, ingredient) in recipe.ingredients.iter().enumerate() {
        let needed = effective_ingredient_quantity(ingredient.quantity, Some(modifiers));
        let have = if pot {
            match visit {
                Visit::CampPot => FOOD_INGREDIENT_STOCK,
                _ => 0,
            }
        } else {
            (starting_batches(index) - crafted) * ingredient.quantity
        };
        assert_eq!(bag.count(ingredient.item), have);
        assert!(text.lines().any(|line| line == format!("{}: {have} / {needed}", items[ingredient.item].name())));
    }
}

fn starting_batches(index: usize) -> u32 {
    match index {
        0 => LIMITING_BATCHES,
        1 => LIMITING_BATCHES + 2,
        _ => LIMITING_BATCHES + 1,
    }
}

fn after_capture(drive: &mut Drive, visit: Visit) -> Step {
    match visit {
        Visit::Bench => {
            click(
                &mut drive.commands,
                CraftControl::Craft(POUCH, CraftAmount::One),
                &drive.controls,
            );
            Step::Inspect(Visit::CraftedOne, SETTLE_FRAMES)
        }
        Visit::CraftedOne => {
            drive.keys.press(KeyCode::ArrowDown);
            Step::ConfirmAll
        }
        Visit::CraftedAll => {
            drive.keys.press(KeyCode::Escape);
            Step::Place(Visit::SavingsFailed)
        }
        Visit::SavingsFailed => {
            // The discounted cost is one roach meat and none is carried:
            // the attempt must leave the bag untouched.
            click(
                &mut drive.commands,
                CraftControl::Craft(FOOD_FIXTURE, CraftAmount::One),
                &drive.controls,
            );
            Step::Inspect(Visit::SavingsRetry, SETTLE_FRAMES)
        }
        Visit::SavingsRetry => {
            // Stock exactly the discounted need and retry the same craft.
            let items = drive.items.as_deref().expect("loaded items");
            {
                let (_, _, _, _, _, _, _, mut bag) =
                    drive.player.single_mut().expect("player backpack");
                assert!(bag.add(ItemKind::RoachMeat, 1, items));
            }
            click(
                &mut drive.commands,
                CraftControl::Craft(FOOD_FIXTURE, CraftAmount::One),
                &drive.controls,
            );
            Step::Inspect(Visit::Savings, SETTLE_FRAMES)
        }
        _ => {
            drive.keys.press(KeyCode::Escape);
            Step::Place(match visit {
                Visit::Empty => Visit::CampPot,
                Visit::CampPot => Visit::Bench,
                _ => Visit::WorkshopPot,
            })
        }
    }
}
