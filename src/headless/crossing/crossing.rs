use super::super::{outpost::place_player, playing_game};
use super::{geometry, petting};
use crate::headless_harness::{
    SleepMenuChoice, encounter, load_session, sleep_through_menu, step_until, tap_key,
};
use crate::{
    GameState,
    appearance::MountedPiece,
    combat::{Dead, Health, Hit},
    content::{
        AppearancePiece, BARE_MARKING_FIT, ContentId, NpcId, Placements, PlutonianAppearance,
        SurfaceRole, marking_fit, test_npcs,
    },
    crossing::{Caravan, CrossingGate, GATE_CENTER, village::Homebound},
    dialogue::{Dialogue, Screen, Speaker},
    dungeon::{DungeonTarget, ShippedMouth},
    equipment::{Equipment, EquipmentSlot, WornEquipment},
    guard::GuardPost,
    inventory::{Inventory, ItemKind},
    player::{ActorVisual, NpcGait, Player, PlayerWorldExt},
    quest::{
        CONTAIN_THE_HUSHCAPS, GREET_THE_CARAVAN, MYCELIUM_GOAL, QuestAction, QuestEvent,
        QuestJournal, QuestStatus, TOVANS_MYCELIUM,
    },
    save::{EncounterId, RunSave},
    trading::{ActiveMerchant, Merchant, Scrip, ShopUnlocks},
    ui::trade_ui::{TradeSide, TradeUiState},
    world::WorldLayout,
};
use avian3d::prelude::*;
use bevy::{
    ecs::system::RunSystemOnce,
    gltf::GltfMaterialName,
    prelude::*,
    world_serialization::{WorldInstance, WorldInstanceReady},
};
use strum::VariantArray;

/// Listening Flats basin floor height (`FLOOR` in `scripts/blender/crossing.py`).
pub(super) const FLATS_FLOOR: f32 = -1.46;

const EARLY_HUSHCAP: &str = "cave_gallery_far_hushcap";
const ELIGIBLE: [&str; 5] = [
    "cave_first_west_hushcap",
    "cave_first_east_hushcap",
    "cave_split_west_hushcap",
    "cave_split_east_hushcap",
    "cave_split_far_hushcap",
];
pub(super) const HOMES: [(NpcId, Vec2); 4] = [
    (NpcId::Isera, Vec2::new(-8.15, -1.0)),
    (NpcId::Vey, Vec2::new(-5.8, -2.65)),
    (NpcId::Tovan, Vec2::new(-11.70, 7.22)),
    (NpcId::Orla, Vec2::new(8.55, 9.0)),
];

#[test]
fn shipped_crossing_opens_settles_and_restores_from_a_bed_checkpoint() {
    let mut app = playing_game();
    assert_closed_crossing(app.world_mut());
    app.world_mut()
        .run_system_once(geometry::check_rim)
        .expect("the shipped rim is ready for collision probes");
    open_crossing(&mut app);
    {
        let mut gate = app.world_mut().query::<&CrossingGate>();
        step_until(&mut app, 300, |world| {
            gate.single(world).is_ok_and(CrossingGate::open)
        });
        let mut velliks = app
            .world_mut()
            .query_filtered::<Entity, With<crate::crossing::TameVellik>>();
        step_until(&mut app, 30, |world| velliks.iter(world).count() == 2);
    }
    petting::assert_velliks_not_pettable(&mut app);
    round_trip_during_convoy_movement(&mut app);
    wait_for_caravan(&mut app);

    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let world = app.world_mut();
    assert!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("the arrival checkpoint")
            .journal
            .has_occurred(QuestAction::CaravanArrived)
    );
    assert_waiting_residents(world);
    watch_residents_walk_home(&mut app);
    assert_villager_appearances(app.world_mut());
    exercise_helmet_over_growth(&mut app);
    exercise_growth_tint(&mut app);
    petting::exercise_parked_velliks(&mut app);
    app.world_mut()
        .run_system_once(geometry::check_village_rooms)
        .expect("the five village rooms are ready for collision probes");

    trade_with_tovan(&mut app);
    geometry::walk_flats_road(&mut app);
    save_casualty_and_reload(&mut app);
    assert_villager_appearances(app.world_mut());
    reenter_surface(&mut app);
    assert_villager_appearances(app.world_mut());
}

fn reenter_surface(app: &mut App) {
    use super::super::{use_dungeon, use_portal, wait_for_transfer};
    use_dungeon(app, DungeonTarget::Hatch);
    wait_for_transfer(app, crate::world::AreaId::OldRelay);
    use_portal(app, ShippedMouth::EXIT);
    wait_for_transfer(app, crate::world::AreaId::NivalisBasin);
}

/// Every growth and marking mounted under one actor, with its visibility.
fn pieces_under(world: &World, actor: Entity) -> Vec<(Entity, MountedPiece, Visibility)> {
    descendants(world, actor)
        .into_iter()
        .filter_map(|entity| {
            Some((
                entity,
                *world.get::<MountedPiece>(entity)?,
                *world.get::<Visibility>(entity)?,
            ))
        })
        .collect()
}

pub(in crate::headless) fn descendants(world: &World, root: Entity) -> Vec<Entity> {
    let mut found = vec![root];
    let mut next = 0;
    while let Some(&entity) = found.get(next) {
        next += 1;
        if let Some(children) = world.get::<Children>(entity) {
            found.extend(children.iter());
        }
    }
    found
}

/// The catalog profile of one NPC, mounted on `actor`.
pub(super) fn assert_pieces(world: &World, actor: Entity, id: NpcId) {
    assert_profile_pieces(world, actor, &test_npcs().appearance(id), id.key());
}

/// Exactly the profile's growth and marking, loaded and riding their bones.
/// A worn helmet hides the growth and nothing else.
pub(in crate::headless) fn assert_profile_pieces(
    world: &World,
    actor: Entity,
    profile: &PlutonianAppearance,
    who: &str,
) {
    let worn = |slot| {
        world
            .get::<Equipment>(actor)
            .and_then(|kit: &Equipment| kit.get(slot))
    };
    let helmet = worn(EquipmentSlot::Helmet).is_some();
    let body = worn(EquipmentSlot::Body);
    let mut mounted = pieces_under(world, actor);
    mounted.sort_by_key(|(_, mounted, _)| mounted.piece);
    assert_eq!(
        mounted
            .iter()
            .map(|(_, mounted, _)| mounted.piece)
            .collect::<Vec<_>>(),
        profile
            .growth()
            .into_iter()
            .chain(profile.marking())
            .collect::<Vec<_>>(),
        "{who} mounts each profile piece once"
    );
    for (entity, mounted, visibility) in mounted {
        let (bone, hidden) = match mounted.piece {
            AppearancePiece::Growth(_) => ("head", helmet),
            AppearancePiece::Marking(_) => ("spine", false),
        };
        assert_eq!(
            visibility == Visibility::Hidden,
            hidden,
            "{who}'s {} visibility",
            mounted.piece.key()
        );
        let mount = world
            .get::<ChildOf>(entity)
            .expect("a mounted piece")
            .parent();
        assert_eq!(
            world.get::<Name>(mount).map(Name::as_str),
            Some(bone),
            "{who}'s {} rides its bone",
            mounted.piece.key()
        );
        assert!(
            descendants(world, entity)
                .iter()
                .any(|&part| world.get::<Mesh3d>(part).is_some()),
            "{who}'s {} model is instantiated",
            mounted.piece.key()
        );
        assert_fit(world, entity, body, who);
    }
}

/// A piece with fits shows only the one made for the worn body item.
fn assert_fit(world: &World, piece: Entity, body: Option<ItemKind>, who: &str) {
    let fits: Vec<(&str, Visibility)> = descendants(world, piece)
        .into_iter()
        .filter_map(|node| {
            let fit = marking_fit(world.get::<Name>(node)?)?;
            Some((fit, *world.get::<Visibility>(node)?))
        })
        .collect();
    if fits.is_empty() {
        return;
    }
    let shown: Vec<&str> = fits
        .iter()
        .filter(|(_, visibility)| *visibility != Visibility::Hidden)
        .map(|&(fit, _)| fit)
        .collect();
    let expected = body.as_ref().map_or(BARE_MARKING_FIT, ItemKind::as_str);
    assert_eq!(shown, [expected], "{who}'s marking fits their kit");
}

/// A helmet hides the growth for as long as it is worn, through a repeated
/// scene readiness, without ever duplicating either child.
fn exercise_helmet_over_growth(app: &mut App) {
    let [_, vey, ..] = residents(app.world_mut());
    let growth = pieces_under(app.world(), vey);
    let [(growth, ..)] = growth.as_slice() else {
        panic!("Vey wears one growth: {growth:?}");
    };
    let growth = *growth;
    let helmets = |world: &World| {
        descendants(world, vey)
            .into_iter()
            .filter(|&entity| world.get::<WornEquipment>(entity).is_some())
            .count()
    };
    let shown = |world: &World| {
        pieces_under(world, vey)
            .iter()
            .map(|&(entity, _, visibility)| (entity, visibility))
            .collect::<Vec<_>>()
    };

    app.world_mut()
        .get_mut::<Equipment>(vey)
        .expect("Vey's kit")
        .slots
        .insert(EquipmentSlot::Helmet, ItemKind::ReinforcedHelmet);
    app.update();
    assert_eq!(shown(app.world()), [(growth, Visibility::Hidden)]);
    assert_eq!(helmets(app.world()), 1);

    let visual = descendants(app.world(), vey)
        .into_iter()
        .find(|&entity| app.world().get::<ActorVisual>(entity).is_some())
        .expect("Vey's visual child");
    let instance_id = **app
        .world()
        .get::<WorldInstance>(visual)
        .expect("a spawned scene");
    app.world_mut().trigger(WorldInstanceReady {
        entity: visual,
        instance_id,
    });
    app.update();
    assert_eq!(shown(app.world()), [(growth, Visibility::Hidden)]);
    assert_eq!(helmets(app.world()), 1, "readiness keeps one helmet");

    app.world_mut()
        .get_mut::<Equipment>(vey)
        .expect("Vey's kit")
        .slots
        .remove(&EquipmentSlot::Helmet);
    app.update();
    assert_eq!(shown(app.world()), [(growth, Visibility::Inherited)]);
    assert_eq!(helmets(app.world()), 0);
}

/// A changed growth tint recolours the mounted growth without replacing it.
fn exercise_growth_tint(app: &mut App) {
    const TINT: [f32; 3] = [0.8, 0.4, 0.2];
    const READY_BUDGET: usize = 500;
    let [_, vey, ..] = residents(app.world_mut());
    let before = pieces_under(app.world(), vey);
    assert_eq!(before.len(), 1);
    let visual = descendants(app.world(), vey)
        .into_iter()
        .find(|&entity| app.world().get::<ActorVisual>(entity).is_some())
        .expect("Vey's visual child");
    app.world_mut()
        .get_mut::<PlutonianAppearance>(visual)
        .expect("Vey's profile")
        .set_tint(SurfaceRole::Growth, TINT);

    step_until(app, READY_BUDGET, |world| {
        descendants(world, vey).into_iter().any(|part| {
            world
                .get::<GltfMaterialName>(part)
                .is_some_and(|name| name.0 == SurfaceRole::Growth.material_name())
                && world
                    .get::<MeshMaterial3d<StandardMaterial>>(part)
                    .and_then(|material| {
                        world
                            .resource::<Assets<StandardMaterial>>()
                            .get(&material.0)
                    })
                    .is_some_and(|material| {
                        material.base_color == Color::srgb(TINT[0], TINT[1], TINT[2])
                    })
        })
    });
    assert_eq!(pieces_under(app.world(), vey), before, "the same growth");
}

fn round_trip_during_convoy_movement(app: &mut App) {
    use super::super::{assert_resident, use_dungeon, use_portal, wait_for_transfer};
    use crate::world::AreaId;
    let mut caravans = app.world_mut().query::<(Entity, &Caravan)>();
    step_until(app, 250, |world| {
        caravans
            .single(world)
            .is_ok_and(|(_, caravan)| caravan.snapshot().distance > 0.0 && !caravan.is_parked())
    });
    let (old, caravan) = caravans.single(app.world()).expect("moving convoy");
    let distance = caravan.snapshot().distance;
    use_dungeon(app, DungeonTarget::Hatch);
    wait_for_transfer(app, AreaId::OldRelay);
    assert!(
        caravans.single(app.world()).is_err(),
        "convoy cannot tick while absent"
    );
    use_portal(app, ShippedMouth::EXIT);
    wait_for_transfer(app, AreaId::NivalisBasin);
    assert_resident(app.world_mut(), AreaId::NivalisBasin);
    let (rebuilt, caravan) = caravans.single(app.world()).expect("restored convoy");
    assert_ne!(old, rebuilt);
    let resumed = caravan.snapshot().distance;
    assert!(
        (distance..distance + 0.5).contains(&resumed),
        "{distance} restarted at {resumed}"
    );
    assert!(!caravan.is_parked());
}

fn open_crossing(app: &mut App) {
    defeat_hushcap(app, EARLY_HUSHCAP);
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .defeat_progress(
                CONTAIN_THE_HUSHCAPS,
                crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
            )
            .expect("cavern defeat requirement")
            .0,
        0
    );
    assert_closed_crossing(app.world_mut());

    // Seed the preceding Relay story; the cavern defeats go through combat and quest tracking.
    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    for action in [QuestAction::TalkedToNemi, QuestAction::RecoveredCore] {
        journal.record(action);
    }
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("returned_beacon_core"),
        )
        .expect("shipped fact");
    for action in [
        QuestAction::EnteredRelay,
        QuestAction::OpenedArchiveGate,
        QuestAction::ReadSurveyLog,
    ] {
        journal.record(action);
    }
    journal.offer_cavern_report();
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("reported_archive_hushcap"),
        )
        .expect("shipped fact");
    assert_eq!(
        journal.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );

    let (fifth, first_four) = ELIGIBLE.split_last().expect("five authored defeats");
    for (index, id) in first_four.iter().enumerate() {
        defeat_hushcap(app, id);
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(
            journal
                .defeat_progress(
                    CONTAIN_THE_HUSHCAPS,
                    crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
                )
                .expect("cavern defeat requirement")
                .0,
            index + 1
        );
        assert_eq!(
            journal.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active)
        );
        assert_closed_crossing(app.world_mut());
    }
    // Stay within the approach radius so the staged caravan starts moving.
    place_player(app, Vec3::new(-17.0, 0.2, 19.0));
    defeat_hushcap(app, fifth);
    {
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(
            journal
                .defeat_progress(
                    CONTAIN_THE_HUSHCAPS,
                    crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
                )
                .expect("cavern defeat requirement")
                .0,
            ELIGIBLE.len()
        );
        // The fifth defeat opens the gate but leaves the return to Nemi current.
        assert_eq!(
            journal.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active)
        );
        assert!(journal.expects_fact(crate::quest::FactId::new("reported_cavern_hushcaps")));
    }
    report_cavern_hushcaps_to_nemi(app);
}

/// Seed the relay story so *Contain the Hushcaps* is active at its
/// defeat objective, as `open_crossing` does before its combat defeats.
fn seed_cavern_defeat_objective(app: &mut App) {
    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    for action in [QuestAction::TalkedToNemi, QuestAction::RecoveredCore] {
        journal.record(action);
    }
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("returned_beacon_core"),
        )
        .expect("shipped fact");
    for action in [
        QuestAction::EnteredRelay,
        QuestAction::OpenedArchiveGate,
        QuestAction::ReadSurveyLog,
    ] {
        journal.record(action);
    }
    journal.offer_cavern_report();
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("reported_archive_hushcap"),
        )
        .expect("shipped fact");
    assert_eq!(
        journal.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );
}

fn cavern_credit(app: &App) -> usize {
    app.world()
        .resource::<QuestJournal>()
        .defeat_progress(
            CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
        .expect("cavern defeat requirement")
        .0
}

fn assert_gate_open(app: &mut App) {
    let mut gate = app.world_mut().query::<&CrossingGate>();
    step_until(app, 300, |world| {
        gate.single(world).is_ok_and(CrossingGate::open)
    });
}

#[test]
fn cavern_credit_and_gate_persist_across_sleep_renewal_save_load_and_rollback() {
    let mut app = playing_game();
    seed_cavern_defeat_objective(&mut app);
    let requirement = app
        .world()
        .resource::<QuestJournal>()
        .defeat_requirement(
            CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
        .expect("cavern defeat requirement");
    let placements = requirement.placements;
    let threshold = usize::try_from(requirement.threshold).expect("threshold fits usize");

    for id in placements.iter().take(threshold) {
        let target = encounter(app.world_mut(), EncounterId::Added(*id));
        defeat(&mut app, target);
    }
    assert_gate_open(&mut app);
    assert_eq!(cavern_credit(&app), threshold);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_complete(CONTAIN_THE_HUSHCAPS),
        "the gate opens before the report completes the quest"
    );

    // Sleep without saving through a renewal: the disposable Hushcaps
    // return, but the earned credit and the open gate stay.
    for _ in 0..crate::save::RESPAWN_DAYS {
        sleep_through_menu(
            &mut app,
            Vec3::new(9.45, 0.08, -3.55),
            "tent cot",
            SleepMenuChoice::Sleep,
        );
    }
    let renewed = encounter(app.world_mut(), EncounterId::Added(placements[0]));
    assert!(
        app.world().get::<Dead>(renewed).is_none(),
        "the renewed Hushcap lives again after sleep"
    );
    assert_eq!(cavern_credit(&app), threshold);
    assert_gate_open(&mut app);

    // Defeating the renewed placement again earns nothing twice.
    defeat(&mut app, renewed);
    assert_eq!(cavern_credit(&app), threshold);

    // A bed save keeps the credit across load; a defeat after the
    // checkpoint rolls back with the checkpoint on death.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let sixth = encounter(app.world_mut(), EncounterId::Added(placements[threshold]));
    defeat(&mut app, sixth);
    assert_eq!(cavern_credit(&app), threshold + 1);

    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    load_session(&mut app);
    assert_eq!(
        cavern_credit(&app),
        threshold,
        "death rolls back to the bed checkpoint credit"
    );
    let sixth_after = encounter(app.world_mut(), EncounterId::Added(placements[threshold]));
    assert!(
        app.world().get::<Dead>(sixth_after).is_none(),
        "the post-checkpoint defeat must roll back"
    );
    assert_gate_open(&mut app);
    let journal = app.world().resource::<QuestJournal>();
    assert_eq!(
        journal.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active),
        "the hunt is still unreported after rollback"
    );
}

fn report_cavern_hushcaps_to_nemi(app: &mut App) {
    place_player(
        app,
        WorldLayout::Campaign.keeper() + Vec3::new(0.0, 0.905, 1.65),
    );
    tap_key(app, KeyCode::KeyE, "e");
    // The directions topic precedes the report in Nemi's profile.
    tap_key(app, KeyCode::ArrowDown, "");
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("report_cavern_hushcaps")
    );
    tap_key(app, KeyCode::Enter, "");
    {
        let journal = app.world().resource::<QuestJournal>();
        assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
        assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
        assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
    }
    tap_key(app, KeyCode::Escape, "");
    // Return to the gate approach so the staged caravan starts moving.
    place_player(app, Vec3::new(-17.0, 0.2, 19.0));
}

fn defeat_hushcap(app: &mut App, id: &'static str) {
    let target = encounter(app.world_mut(), EncounterId::Added(ContentId::new(id)));
    defeat(app, target);
}

pub(super) fn defeat(app: &mut App, target: Entity) {
    let world = app.world_mut();
    assert!(world.get::<Dead>(target).is_none());
    world.write_message(Hit {
        source: world.player_entity(),
        target,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    assert!(
        app.world().get::<Dead>(target).is_some(),
        "{target} must be defeated"
    );
}

fn assert_closed_crossing(world: &mut World) {
    let (gate, state) = world
        .query::<(Entity, &CrossingGate)>()
        .single(world)
        .expect("one gate across the road");
    assert!(!state.open());
    assert_eq!(
        world
            .run_system_once(geometry::gate_obstruction)
            .expect("gate cast"),
        Some(gate)
    );
    assert_eq!(world.query::<&Caravan>().iter(world).count(), 0);
    assert_eq!(
        world.resource::<QuestJournal>().status(TOVANS_MYCELIUM),
        None
    );
}

fn wait_for_caravan(app: &mut App) {
    let mut gate = app.world_mut().query::<&CrossingGate>();
    step_until(app, 300, |world| {
        gate.single(world).is_ok_and(CrossingGate::open)
    });
    let world = app.world_mut();
    assert_eq!(
        world
            .run_system_once(geometry::gate_obstruction)
            .expect("gate cast"),
        None
    );
    world
        .run_system_once(geometry::check_flats_route_and_lookout)
        .expect("the open passage and Flats are ready for collision probes");

    let mut caravans = world.query::<(Entity, &Caravan)>();
    let (original, _) = caravans
        .single(world)
        .expect("one caravan staged at the open gate");
    assert!(lead_wagon_z(world, original) > GATE_CENTER.z);
    step_until(app, 1_000, |world| {
        let (entity, caravan) = caravans
            .single(world)
            .expect("one caravan must leave staging");
        assert_eq!(entity, original);
        assert!(
            !caravan.is_parked(),
            "the caravan must move through the gate before parking"
        );
        assert_eq!(
            world.resource::<QuestJournal>().status(TOVANS_MYCELIUM),
            None
        );
        lead_wagon_z(world, entity) < GATE_CENTER.z
    });
    petting::assert_only_lead_stopped_is_insufficient(app);
    step_until(app, 1_000, |world| {
        let (entity, caravan) = caravans
            .single(world)
            .expect("one caravan must reach the village");
        assert_eq!(entity, original);
        let journal = world.resource::<QuestJournal>();
        let arrived = journal.has_occurred(QuestAction::CaravanArrived);
        assert_eq!(caravan.is_parked(), arrived);
        // Arrival alone no longer starts the quest; Tovan's greeting does.
        assert_eq!(journal.status(TOVANS_MYCELIUM), None);
        arrived
    });
    assert_waiting_residents(app.world_mut());
}

fn lead_wagon_z(world: &World, caravan: Entity) -> f32 {
    world
        .get::<Children>(caravan)
        .expect("the caravan carries wagons")
        .iter()
        .map(|wagon| {
            world
                .get::<Transform>(wagon)
                .expect("wagon pose")
                .translation
                .z
        })
        .min_by(f32::total_cmp)
        .expect("at least one wagon is staged")
}

fn residents(world: &mut World) -> [Entity; HOMES.len()] {
    let mut actors = world.query::<(Entity, &NpcId)>();
    HOMES.map(|(id, _)| {
        let mut matching = actors.iter(world).filter(|(_, npc)| **npc == id);
        let (entity, _) = matching
            .next()
            .unwrap_or_else(|| panic!("{id:?} must be spawned"));
        assert!(matching.next().is_none(), "duplicate resident {id:?}");
        entity
    })
}

fn assert_waiting_residents(world: &mut World) {
    for entity in residents(world) {
        assert!(world.get::<Homebound>(entity).is_some());
        assert!(world.get::<Speaker>(entity).is_none());
    }
}

/// Settled and restored villagers keep their catalog appearance on the
/// visual child through the real scene binder: scale on the child (never
/// the actor), a tinted cloak clone when the profile authors one, and the
/// neutral player untouched beside them. Expectations are read from the
/// catalog fixture, so retuning a profile cannot break this check.
fn assert_villager_appearances(world: &mut World) {
    fn visual_child(world: &World, actor: Entity, player: bool) -> Entity {
        world
            .get::<Children>(actor)
            .expect("the actor carries its visual child")
            .iter()
            .find(|child| {
                world
                    .get::<ActorVisual>(*child)
                    .is_some_and(|kind| matches!(kind, ActorVisual::Player) == player)
            })
            .expect("the actor carries its visual child")
    }

    fn cloak(world: &World, visual: Entity) -> (Handle<StandardMaterial>, Color) {
        let mut stack = vec![visual];
        while let Some(entity) = stack.pop() {
            if let Some(children) = world.get::<Children>(entity) {
                stack.extend(children.iter());
            }
            if world
                .get::<GltfMaterialName>(entity)
                .is_some_and(|name| name.0 == SurfaceRole::Cloak.material_name())
            {
                let handle = world
                    .get::<MeshMaterial3d<StandardMaterial>>(entity)
                    .expect("the cloak mesh carries a material")
                    .0
                    .clone();
                let color = world
                    .resource::<Assets<StandardMaterial>>()
                    .get(&handle)
                    .expect("the cloak material asset survives")
                    .base_color;
                return (handle, color);
            }
        }
        panic!("the visual child carries no cloak mesh");
    }

    let npcs = test_npcs();
    let mut everyone = world.query::<(Entity, &NpcId)>();
    let everyone: Vec<_> = everyone
        .iter(world)
        .map(|(entity, &id)| (entity, id))
        .collect();
    for (actor, id) in everyone {
        assert_pieces(world, actor, id);
    }
    // HOMES order: Isera then Vey lead the comparison pair.
    let actors = residents(world);
    let mut players = world.query_filtered::<Entity, With<Player>>();
    let player = players.single(world).expect("one player");
    assert!(
        pieces_under(world, player).is_empty(),
        "the neutral player grows nothing"
    );
    let (player_handle, _) = cloak(world, visual_child(world, player, true));

    let mut tinted: Vec<(NpcId, [f32; 3], Color)> = Vec::new();
    for (actor, id) in [actors[0], actors[1]]
        .into_iter()
        .zip([NpcId::Isera, NpcId::Vey])
    {
        let profile = npcs.appearance(id);
        let visual = visual_child(world, actor, false);
        assert_eq!(
            world.get::<Transform>(actor).expect("resident pose").scale,
            Vec3::ONE,
            "{id:?} keeps appearance scale off the actor"
        );
        assert_eq!(
            world.get::<Transform>(visual).expect("visual pose").scale,
            Vec3::splat(profile.scale()),
            "{id:?} keeps its catalog scale on the visual child"
        );
        let (handle, color) = cloak(world, visual);
        if let Some(tint) = profile.tint(SurfaceRole::Cloak) {
            assert_ne!(
                handle, player_handle,
                "{id:?}'s tint must not recolour the neutral player"
            );
            assert_eq!(
                color,
                Color::srgb(tint[0], tint[1], tint[2]),
                "{id:?}'s cloak keeps its catalog tint"
            );
            tinted.push((id, tint, color));
        }
    }
    if let [(first, tint_a, color_a), (second, tint_b, color_b)] = tinted.as_slice()
        && tint_a != tint_b
    {
        assert_ne!(color_a, color_b, "{first:?} and {second:?} stay distinct");
    }
}

fn watch_residents_walk_home(app: &mut App) {
    let actors = residents(app.world_mut());
    let mut walked = [false; HOMES.len()];
    let mut staggered = false;
    let mut guards = app
        .world_mut()
        .query::<(&GuardPost, &Transform, &NpcGait)>();
    const SETTLE_BUDGET: usize = 2_500;
    for _ in 0..SETTLE_BUDGET {
        app.update();
        let world = app.world();
        let mut walking = 0;
        let mut waiting_to_depart = 0;
        let mut settled = 0;
        for (index, ((id, home), entity)) in HOMES.into_iter().zip(actors).enumerate() {
            let gait = world.get::<NpcGait>(entity).expect("resident has a gait");
            let speaker = world.get::<Speaker>(entity);
            if world.get::<Homebound>(entity).is_some() {
                assert!(speaker.is_none(), "{id:?} must reach home before talking");
                if matches!(gait, NpcGait::Walk(_)) {
                    walked[index] = true;
                    walking += 1;
                } else if !walked[index] {
                    waiting_to_depart += 1;
                }
            } else {
                let at = world
                    .get::<Transform>(entity)
                    .expect("resident has a pose")
                    .translation;
                assert!(
                    at.xz().distance(home) < 0.25,
                    "{id:?} stopped short at {at}"
                );
                assert_eq!(*gait, NpcGait::Idle);
                assert_eq!(speaker.map(|speaker| speaker.profile), Some(id));
                settled += 1;
            }
        }
        assert_eq!(guards.iter(world).count(), GuardPost::VARIANTS.len());
        let placements = world.resource::<Placements>();
        for (post, pose, gait) in guards.iter(world) {
            let home = placements.guard_post(*post).home();
            assert_eq!(*gait, NpcGait::Idle);
            assert!(pose.translation.xz().distance(home.translation.xz()) < 0.25);
        }
        staggered |= walking > 0 && waiting_to_depart > 0;
        if settled == HOMES.len() {
            assert!(
                walked.into_iter().all(|walked| walked),
                "every resident must walk home"
            );
            assert!(
                staggered,
                "some residents must depart while others still wait"
            );
            return;
        }
    }
    panic!("residents had not reached their homes within {SETTLE_BUDGET} steps");
}

fn trade_with_tovan(app: &mut App) {
    let [_, _, tovan, _] = residents(app.world_mut());
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        ItemKind::Mycelium,
        MYCELIUM_GOAL,
        crate::content::test_items()
    ));
    place_player(app, Vec3::new(-10.65, 0.2, 8.0));
    tap_key(app, KeyCode::KeyE, "e");
    assert!(matches!(
        app.world().resource::<Dialogue>().screen(),
        Some(Screen::Conversation {
            profile: NpcId::Tovan,
            ..
        })
    ));
    tap_key(app, KeyCode::Enter, ""); // Greetings: accept the quest.
    {
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert_eq!(journal.status(TOVANS_MYCELIUM), Some(QuestStatus::Active));
        assert!(world.actor_data::<Inventory>().count(ItemKind::Mycelium) > 0);
        assert!(
            !world
                .resource::<ShopUnlocks>()
                .is_unlocked(plutonian_game::content::ShopId::new("tovan"))
        );
    }
    tap_key(app, KeyCode::Enter, ""); // Back to topics.
    tap_key(app, KeyCode::Enter, ""); // Show the samples.
    let world = app.world();
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(TOVANS_MYCELIUM)
    );
    assert_eq!(world.actor_data::<Inventory>().count(ItemKind::Mycelium), 0);
    assert!(
        world
            .resource::<ShopUnlocks>()
            .is_unlocked(plutonian_game::content::ShopId::new("tovan"))
    );
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("trade")
    );
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Trading
    );
    assert_eq!(app.world().resource::<ActiveMerchant>().0, Some(tovan));

    let world = app.world();
    let merchant = world
        .get::<Merchant>(tovan)
        .expect("Tovan runs a workshop shop");
    let stock = merchant.stock_of(ItemKind::Scrap);
    let scrap = world.actor_data::<Inventory>().count(ItemKind::Scrap);
    let scrip = world.actor_data::<Scrip>().get();
    assert_eq!(merchant.stock_of(ItemKind::Mycelium), 0);
    assert_eq!(
        world.resource::<TradeUiState>().selected(),
        Some((TradeSide::Merchant, ItemKind::Scrap))
    );
    tap_key(app, KeyCode::Enter, ""); // Select one Scrap.
    tap_key(app, KeyCode::Enter, ""); // Confirm.
    let world = app.world();
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::Scrap),
        scrap + 1
    );
    assert!(world.actor_data::<Scrip>().get() < scrip);
    assert_eq!(
        world
            .get::<Merchant>(tovan)
            .expect("live merchant")
            .stock_of(ItemKind::Scrap)
            + 1,
        stock
    );
    tap_key(app, KeyCode::Escape, "");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
}

fn save_casualty_and_reload(app: &mut App) {
    let [isera, _, tovan, _] = residents(app.world_mut());
    defeat(app, isera);
    app.world_mut()
        .get_mut::<Health>(tovan)
        .expect("Tovan health")
        .set_current(1.0);
    sleep_through_menu(
        app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let world = app.world_mut();
    let player = world.player_entity();
    let expected_merchant = world.get::<Merchant>(tovan).expect("live merchant").clone();
    let expected_scrip = *world.actor_data::<Scrip>();
    let expected_scrap = world.actor_data::<Inventory>().count(ItemKind::Scrap);
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .remove(ItemKind::Scrap, 1)
    );

    defeat(app, player);
    step_until(app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    // The death screen's Continue action requests Loading, which restores the checkpoint.
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    step_until(app, 100, |world| world.actor_data::<Player>().grounded);

    let world = app.world_mut();
    assert_ne!(world.player_entity(), player);
    assert!(
        world
            .actor_data::<Transform>()
            .translation
            .distance(WorldLayout::Campaign.initial_spawn())
            < 0.1
    );
    assert_restored_crossing(world);
    let [isera, _, tovan, _] = residents(world);
    assert_eq!(
        world
            .get::<Health>(isera)
            .expect("restored Isera")
            .current(),
        0.0
    );
    assert!(world.get::<Dead>(isera).is_some());
    assert!(world.get::<Collider>(isera).is_none());
    let health = world.get::<Health>(tovan).expect("restored Tovan");
    assert_eq!(health.current(), health.maximum());
    assert_eq!(world.get::<Merchant>(tovan), Some(&expected_merchant));
    assert_eq!(*world.actor_data::<Scrip>(), expected_scrip);
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::Scrap),
        expected_scrap
    );
    assert_eq!(world.actor_data::<Inventory>().count(ItemKind::Mycelium), 0);
    petting::exercise_reloaded_pair(app);
}

fn assert_restored_crossing(world: &mut World) {
    assert!(
        world
            .query::<&CrossingGate>()
            .single(world)
            .expect("restored gate")
            .open()
    );
    assert_eq!(
        world
            .run_system_once(geometry::gate_obstruction)
            .expect("gate cast"),
        None
    );
    assert!(
        world
            .query::<&Caravan>()
            .single(world)
            .expect("one restored caravan")
            .is_parked()
    );
    for ((id, _), entity) in HOMES.into_iter().zip(residents(world)) {
        assert!(world.get::<Homebound>(entity).is_none());
        assert_eq!(
            world.get::<Speaker>(entity).map(|speaker| speaker.profile),
            Some(id)
        );
        assert_eq!(world.get::<Dead>(entity).is_some(), id == NpcId::Isera);
    }
    let journal = world.resource::<QuestJournal>();
    assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
    assert_eq!(
        journal
            .defeat_progress(
                CONTAIN_THE_HUSHCAPS,
                crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
            )
            .expect("cavern defeat requirement")
            .0,
        ELIGIBLE.len()
    );
    assert!(journal.is_complete(TOVANS_MYCELIUM));
    assert!(
        world
            .resource::<ShopUnlocks>()
            .is_unlocked(plutonian_game::content::ShopId::new("tovan"))
    );
}
