//! The `caravan-arrived` scenario: the main sequence from a new game until the
//! caravan families have settled in Nivalis and Tovan has bought the Mycelium
//! from the caverns.
//! Every quest step comes from the gameplay that advances it in a real run.

use std::path::Path;

use super::{
    campaign::{
        close_dialogue, defeat_the_cavern_hushcaps, fresh_guard, report_the_archive_hushcap,
        report_the_cavern_hushcaps, require_complete, talk,
    },
    golden_capture::wait_for_combat_clear,
};
use crate::{
    campaign_sites,
    combat::Dead,
    content::{Areas, ContentId, NpcId, ShopId, world_point},
    crossing::{Caravan, CrossingGate, village::Homebound},
    dialogue::Speaker,
    headless_harness::{
        SleepMenuChoice, encounter, place_player, sleep_through_menu, take_corpse_item, tap_key,
    },
    interaction::{CorpseLoot, InteractionTarget, Nearby},
    inventory::{Inventory, ItemKind},
    player::{PLAYER_GROUND_OFFSET, PlayerWorldExt},
    quest::{QuestAction, QuestId, QuestJournal, QuestStatus},
    save::{EncounterId, RunSave, STARTING_TENT_BED},
    trading::ShopUnlocks,
    world::AreaId,
};
use bevy::prelude::*;

/// Horizontal distance from a Hushcap corpse to a spot in looting range.
const CORPSE_APPROACH_DISTANCE_M: f32 = 1.4;
/// Steps for a corpse to finish falling after its loot appears.
const CORPSE_SETTLE_STEPS: usize = 20;
/// Horizontal offset from the southwest gate to the Basin road inside it,
/// close enough that the staged caravan starts moving.
const GATE_APPROACH_OFFSET: Vec2 = Vec2::new(13.0, -8.2);
/// Ground height of the Basin at the gate approach.
const GATE_APPROACH_HEIGHT: f32 = 0.2;
/// Offset from Tovan to a spot in conversation range inside the workshop.
const TOVAN_APPROACH_OFFSET: Vec3 = Vec3::new(1.05, 0.0, 0.8);
/// Upper bound on the gate lift and on the caravan's drive into the village.
const CARAVAN_STEPS: usize = 5_000;
/// Upper bound on one resident's walk home.
const WALK_HOME_STEPS: usize = 20_000;
const RESIDENTS: [NpcId; 4] = [NpcId::Isera, NpcId::Vey, NpcId::Orla, NpcId::Tovan];
/// The named quest constant is only built for tests.
const TOVANS_MYCELIUM: QuestId = QuestId::new("tovans_mycelium");

pub(super) fn capture_caravan_arrived(save_dir: &Path) -> Result<(), String> {
    let mut app = fresh_guard("Caravan Arrived", save_dir);
    report_the_archive_hushcap(&mut app)?;
    let hushcaps = defeat_the_cavern_hushcaps(&mut app)?;
    for id in hushcaps {
        take_mycelium(&mut app, id)?;
    }
    report_the_cavern_hushcaps(&mut app)?;
    welcome_the_caravan(&mut app)?;
    sell_tovan_the_samples(&mut app)?;
    sleep_at_the_tent(&mut app)
}

/// Open the corpse of the Hushcap placed as `id` and take its Mycelium.
fn take_mycelium(app: &mut App, id: ContentId) -> Result<(), String> {
    let corpse = encounter(app.world_mut(), EncounterId::Added(id));
    wait_until(app, 100, &format!("loot on {id}"), |world| {
        world
            .get::<CorpseLoot>(corpse)
            .is_some_and(|loot| !loot.is_empty())
    })?;
    for _ in 0..CORPSE_SETTLE_STEPS {
        app.update();
    }
    approach_corpse(app, corpse).map_err(|error| format!("{id}: {error}"))?;
    tap_key(app, KeyCode::KeyE, "e");
    take_corpse_item(app, corpse, ItemKind::Mycelium);
    tap_key(app, KeyCode::Escape, "");
    Ok(())
}

/// Stand beside `corpse` on the first side that offers it,
/// since cavern rock can hide a corpse from one side.
fn approach_corpse(app: &mut App, corpse: Entity) -> Result<(), String> {
    let pose = live_position(app, corpse)?;
    close_dialogue(app);
    for side in [Vec3::NEG_X, Vec3::X, Vec3::Z, Vec3::NEG_Z] {
        place_player(
            app,
            pose + side * CORPSE_APPROACH_DISTANCE_M + Vec3::Y * PLAYER_GROUND_OFFSET,
        );
        if app.world().resource::<Nearby>().0 == Some((corpse, InteractionTarget::Corpse)) {
            return Ok(());
        }
    }
    Err(format!("no side of the corpse at {pose} offers it"))
}

/// Meet the caravan at the southwest gate and wait for every family member to
/// reach home.
fn welcome_the_caravan(app: &mut App) -> Result<(), String> {
    let world = app.world_mut();
    let gate = world
        .query_filtered::<&Transform, With<CrossingGate>>()
        .single(world)
        .map_err(|error| format!("no southwest gate: {error}"))?
        .translation;
    close_dialogue(app);
    let gate_height = world_point(
        app.world().resource::<Areas>(),
        AreaId::NivalisBasin,
        Vec3::Y * GATE_APPROACH_HEIGHT,
    )
    .y;
    place_player(
        app,
        Vec3::new(
            gate.x + GATE_APPROACH_OFFSET.x,
            gate_height,
            gate.z + GATE_APPROACH_OFFSET.y,
        ),
    );

    let mut gates = app.world_mut().query::<&CrossingGate>();
    wait_until(app, CARAVAN_STEPS, "the gate to open", |world| {
        gates.single(world).is_ok_and(CrossingGate::open)
    })?;
    let mut caravans = app.world_mut().query::<&Caravan>();
    wait_until(app, CARAVAN_STEPS, "the caravan to park", |world| {
        caravans.single(world).is_ok_and(Caravan::is_parked)
    })?;
    wait_until(app, CARAVAN_STEPS, "the caravan's arrival", |world| {
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::CaravanArrived)
    })?;

    for id in RESIDENTS {
        let mut residents = app
            .world_mut()
            .query_filtered::<&NpcId, (With<Speaker>, Without<Homebound>, Without<Dead>)>();
        wait_until(
            app,
            WALK_HOME_STEPS,
            &format!("{id:?} to settle at home"),
            |world| residents.iter(world).any(|&resident| resident == id),
        )?;
    }
    Ok(())
}

/// *Mycelium for the Workshop*: hear Tovan's request and sell them the samples,
/// leaving their crafting lesson and the later stories for the loaded save.
fn sell_tovan_the_samples(app: &mut App) -> Result<(), String> {
    let world = app.world_mut();
    let tovan = world
        .query::<(&NpcId, &Transform)>()
        .iter(world)
        .find_map(|(&npc, pose)| (npc == NpcId::Tovan).then_some(pose.translation))
        .ok_or("Tovan is not in the world")?;
    let approach = tovan + TOVAN_APPROACH_OFFSET;

    talk(app, NpcId::Tovan, approach, "greetings")?;
    if app
        .world()
        .resource::<QuestJournal>()
        .status(TOVANS_MYCELIUM)
        != Some(QuestStatus::Active)
    {
        return Err("Tovan's request did not become active".into());
    }

    let carried = mycelium(app);
    talk(app, NpcId::Tovan, approach, "show_mycelium")?;
    if mycelium(app) >= carried {
        return Err(format!("the samples were not sold: {carried} carried"));
    }
    require_complete(app, TOVANS_MYCELIUM)?;
    if !app
        .world()
        .resource::<ShopUnlocks>()
        .is_unlocked(ShopId::new("tovan"))
    {
        return Err("Tovan's shop is still locked".into());
    }
    Ok(())
}

/// Save at the starting tent, keeping every point unspent (the sleep menu's
/// allocation screen defaults to Spend Later).
fn sleep_at_the_tent(app: &mut App) -> Result<(), String> {
    close_dialogue(app);
    let approach = campaign_sites::tent_approach(app.world().resource::<Areas>());
    place_player(app, approach);
    wait_for_combat_clear(app)?;
    sleep_through_menu(app, approach, "tent cot", SleepMenuChoice::SleepAndSave);

    let world = app.world_mut();
    let dead: Vec<NpcId> = world
        .query_filtered::<&NpcId, With<Dead>>()
        .iter(world)
        .copied()
        .collect();
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .ok_or("bed save did not record a checkpoint")?;
    if checkpoint.checkpoint_bed() != STARTING_TENT_BED {
        return Err(format!(
            "bed save did not record the starting tent checkpoint: {:?}",
            checkpoint.checkpoint_bed()
        ));
    }
    let recorded_dead: Vec<NpcId> = checkpoint.dead_npcs().collect();
    if !dead.is_empty() || !recorded_dead.is_empty() {
        return Err(format!(
            "named NPCs died on the way: {dead:?}, {recorded_dead:?}"
        ));
    }
    Ok(())
}

fn mycelium(app: &App) -> u32 {
    app.world()
        .actor_data::<Inventory>()
        .count(ItemKind::Mycelium)
}

fn live_position(app: &App, entity: Entity) -> Result<Vec3, String> {
    app.world()
        .get::<Transform>(entity)
        .map(|pose| pose.translation)
        .ok_or_else(|| format!("{entity} has no pose"))
}

/// [`crate::headless_harness::step_until`], but with an error naming what never happened.
fn wait_until(
    app: &mut App,
    budget: usize,
    what: &str,
    mut condition: impl FnMut(&mut World) -> bool,
) -> Result<(), String> {
    for _ in 0..budget {
        app.update();
        if condition(app.world_mut()) {
            return Ok(());
        }
        std::thread::yield_now();
    }
    Err(format!("timed out after {budget} steps waiting for {what}"))
}
