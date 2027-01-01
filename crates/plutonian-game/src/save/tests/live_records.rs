use super::super::sections::ActorRecord;
use super::common::*;
use crate::content::enemy_melee;
use crate::guard::guard_home;
use crate::sawjaw::sawjaw_bounds;

#[test]
fn dead_sawjaw_corpse_drop_resumes_and_falls_back_on_area_restore() {
    use crate::sawjaw::{CORPSE_GROUND_OFFSET, Sawjaw, SawjawFlight};

    let mut world = World::new();
    world.insert_resource(crate::content::test_npcs());
    world.init_resource::<LiveAreaRecords>();
    let chamber = crate::content::test_placements()
        .sawjaw_chamber(ContentId::new("bat_cave"))
        .expect("shipped bat_cave chamber");
    let areas = crate::content::test_areas();
    let floor_y = chamber
        .resolve(&areas)
        .expect("shipped bounds resolve")
        .floor_y;
    let bite = enemy_melee(
        crate::content::test_enemies()
            .get(crate::content::EnemyArchetype::Sawjaw.id())
            .expect("shipped sawjaw"),
        0.0,
    )
    .bite;
    let roost_home = Transform::from_xyz(-19.0, 5.26, 196.0);
    let make_flight =
        || SawjawFlight::with_bounds(roost_home, bite, 3.8, sawjaw_bounds(chamber, &areas));

    let falling_id = EncounterId::Added(ContentId::new("sawjaw_falling"));
    let hanging_id = EncounterId::Added(ContentId::new("sawjaw_hanging"));
    let settled_id = EncounterId::Added(ContentId::new("sawjaw_settled"));
    let settled_y = floor_y + CORPSE_GROUND_OFFSET;

    let spawn_bat = |world: &mut World, id: EncounterId, y: f32| {
        world
            .spawn((
                id,
                EncounterClass::Disposable,
                Sawjaw,
                make_flight(),
                Transform::from_xyz(-19.0, y, 196.0),
                Health::new(30.0),
                CorpseLoot {
                    stacks: vec![Pickup {
                        item: ItemKind::GulletMembrane,
                        quantity: 1,
                    }],
                    scrip: 0,
                    area: AreaId::NivalisBasin,
                },
                ExperienceReward::new(45),
                Collider::sphere(0.3),
            ))
            .id()
    };

    // 1. Capture a dead falling Sawjaw (with active CorpseDrop), a dead hanging Sawjaw
    //    (without CorpseDrop, exercising the restore fallback), and an already-settled corpse.
    let falling = spawn_bat(&mut world, falling_id, 2.5);
    world.entity_mut(falling).insert((
        Dead,
        crate::enemy::CorpseDrop {
            start_y: roost_home.translation.y,
            target_y: settled_y,
            elapsed: 0.25,
            duration: 0.65,
        },
    ));
    let hanging = spawn_bat(&mut world, hanging_id, roost_home.translation.y);
    world.entity_mut(hanging).insert(Dead);
    let settled = spawn_bat(&mut world, settled_id, settled_y);
    world.entity_mut(settled).insert(Dead);

    capture_area_records(&mut world, AreaId::NivalisBasin);
    for entity in [falling, hanging, settled] {
        world.despawn(entity);
    }

    // 2. Rebuild fresh living entities at the roost and restore live records.
    let fresh_falling = spawn_bat(&mut world, falling_id, roost_home.translation.y);
    let fresh_hanging = spawn_bat(&mut world, hanging_id, roost_home.translation.y);
    let fresh_settled = spawn_bat(&mut world, settled_id, roost_home.translation.y);
    restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Reentry);

    let resumed = world
        .get::<crate::enemy::CorpseDrop>(fresh_falling)
        .expect("interrupted sawjaw fall must resume");
    assert_eq!(resumed.start_y, roost_home.translation.y);
    assert_eq!(resumed.target_y, settled_y);
    assert_eq!(resumed.elapsed, 0.25);
    assert!(
        world
            .get::<crate::combat::RestoredCorpse>(fresh_falling)
            .is_some()
    );
    assert!(world.get::<Collider>(fresh_falling).is_none());

    let fallback = world
        .get::<crate::enemy::CorpseDrop>(fresh_hanging)
        .expect("dead hanging sawjaw without saved drop must fall to floor");
    assert_eq!(fallback.start_y, roost_home.translation.y);
    assert_eq!(fallback.target_y, settled_y);
    assert_eq!(fallback.elapsed, 0.0);
    assert!(
        world
            .get::<crate::combat::RestoredCorpse>(fresh_hanging)
            .is_some()
    );
    assert!(world.get::<Collider>(fresh_hanging).is_none());

    assert!(
        world
            .get::<crate::enemy::CorpseDrop>(fresh_settled)
            .is_none(),
        "already-settled sawjaw corpse must not start a second drop"
    );
    assert!(
        world
            .get::<crate::combat::RestoredCorpse>(fresh_settled)
            .is_some()
    );
}

#[test]
fn live_records_rebuild_absent_areas_without_awarding_credit() {
    let mut world = live_world();
    let fixture = stage_live_originals(&mut world);
    let mut defeats = world
        .resource::<Messages<ActorDefeated>>()
        .get_cursor_current();

    capture_area_records(&mut world, AreaId::WormNest);
    capture_area_records(&mut world, AreaId::NivalisBasin);
    for entity in [
        fixture.worm,
        fixture.moth,
        fixture.settled_moth,
        fixture.guard,
        fixture.nemi,
        fixture.isera,
        fixture.vey,
        fixture.tovan,
        fixture.caravan,
        fixture.gate,
    ] {
        world.despawn(entity);
    }
    let fresh = spawn_live_fresh(&mut world, &fixture);

    restore_area_records(&mut world, AreaId::WormNest, LiveRestoreMode::Reentry);
    restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Reentry);

    assert_live_rebuilt(&world, &fixture, &fresh);
    assert_live_people_rebuilt(&world, &fixture, &fresh, &mut defeats);
    let records = world.resource::<LiveAreaRecords>();
    assert!(!records.is_absent(AreaId::WormNest));
    assert!(!records.is_absent(AreaId::NivalisBasin));
}

/// Area re-entry follows the same assignment-based restart policy as
/// checkpoint restore: a calm living patroller rebuilds at their
/// authored post, while an unassigned NPC, a fleeing patroller, and a
/// corpse keep the captured pose.
#[test]
fn reentry_resets_only_calm_assigned_patrollers_to_their_posts() {
    use crate::{content::WorldRules, npc_flight::FleeState};

    // (actor, NPC the rules assign the route to, fleeing, dead, resets)
    let cases = [
        (NpcId::Innkeeper, NpcId::Innkeeper, false, false, true),
        (NpcId::Ilo, NpcId::Innkeeper, false, false, false),
        (NpcId::Innkeeper, NpcId::Innkeeper, true, false, false),
        (NpcId::Innkeeper, NpcId::Innkeeper, false, true, false),
    ];
    for (npc, assigned, fleeing, dead, resets) in cases {
        let mut world = live_world();
        let rules: WorldRules = ron::from_str(&format!(
            r#"[
                (id: "patrol", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: "{}", route: "ilo_waystone_rounds")),
                (id: "door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen),
            ]"#,
            assigned.key()
        ))
        .expect("fixture world rules parse");
        world.insert_resource(rules);
        let post = test_placements()
            .npc_post(npc, &crate::content::test_areas())
            .expect("the actor is placed");
        let offset = post + Vec3::new(3.0, 0.0, 4.0);
        let mut flee = FleeState::civilian();
        if fleeing {
            flee.flee();
        }
        let original = world
            .spawn((
                npc,
                Transform::from_translation(offset),
                Health::new(100.0),
                flee,
                CorpseLoot::empty(AreaId::NivalisBasin),
            ))
            .id();
        if dead {
            world.entity_mut(original).insert(Dead);
        }
        capture_area_records(&mut world, AreaId::NivalisBasin);
        assert!(world.despawn(original));

        let fresh = world
            .spawn((
                npc,
                Transform::from_translation(post),
                Health::new(100.0),
                FleeState::civilian(),
                CorpseLoot::empty(AreaId::NivalisBasin),
            ))
            .id();
        restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Reentry);

        let rebuilt = world
            .get::<Transform>(fresh)
            .expect("rebuilt actor pose")
            .translation;
        assert_eq!(
            rebuilt,
            if resets { post } else { offset },
            "{npc} assigned={assigned} fleeing={fleeing} dead={dead}"
        );
    }
}

#[test]
fn live_recovery_restores_exact_health_and_pose_without_reentry_resets() {
    use crate::combat::HealthRecovery;
    let mut world = live_world();
    let placements = crate::content::test_placements().clone();
    let worm_id = ContentId::new("worm_nest_vestibule_west_worm");
    let worm_home = authored_transform(&placements, worm_id);
    let worm_pose = worm_home.translation + Vec3::new(3.0, 0.5, 2.0);
    let worm = world
        .spawn((
            EncounterId::Added(worm_id),
            EncounterClass::Disposable,
            Transform::from_translation(worm_pose),
            Health::new(51.0),
            CorpseLoot::empty(AreaId::WormNest),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(worm)
        .expect("worm health")
        .set_current(7.5);
    let guard_home = guard_home(
        &crate::content::test_areas(),
        placements.guard_post(GuardPost::West),
    );
    let guard_pose = guard_home.translation + Vec3::X * 2.0;
    let guard = world
        .spawn((
            EncounterId::Guard(GuardPost::West),
            EncounterClass::Consequential,
            Transform::from_translation(guard_pose),
            Health::new(140.0),
            HealthRecovery::character(2.0),
            CorpseLoot::empty(AreaId::NivalisBasin),
            ExperienceReward::new(50),
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(guard)
        .expect("guard health")
        .set_current(33.0);

    capture_area_records(&mut world, AreaId::WormNest);
    capture_area_records(&mut world, AreaId::NivalisBasin);
    world.despawn(worm);
    world.despawn(guard);

    let fresh_worm = fresh_encounter(
        &mut world,
        EncounterId::Added(worm_id),
        EncounterClass::Disposable,
        worm_home,
        51.0,
        AreaId::WormNest,
    );
    let fresh_guard = fresh_encounter(
        &mut world,
        EncounterId::Guard(GuardPost::West),
        EncounterClass::Consequential,
        guard_home,
        140.0,
        AreaId::NivalisBasin,
    );
    world
        .entity_mut(fresh_guard)
        .insert(HealthRecovery::character(2.0));

    restore_area_records(&mut world, AreaId::WormNest, LiveRestoreMode::Recovery);
    restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Recovery);

    assert_eq!(
        world
            .get::<Health>(fresh_worm)
            .expect("worm health")
            .current(),
        7.5
    );
    assert_eq!(
        world
            .get::<Transform>(fresh_worm)
            .expect("worm pose")
            .translation,
        worm_pose
    );
    assert_eq!(
        world
            .get::<Health>(fresh_guard)
            .expect("guard health")
            .current(),
        33.0
    );
    assert_eq!(
        world
            .get::<Transform>(fresh_guard)
            .expect("guard pose")
            .translation,
        guard_pose
    );
}

#[test]
fn live_reentry_restores_only_the_requested_area_pickups_and_keeps_collected_stock_gone() {
    let mut world = live_world();
    let shared = Vec3::new(1.0, 2.0, 3.0);
    let shared_stack = Pickup {
        item: ItemKind::Scrap,
        quantity: 2,
    };
    let surface_drop = world
        .spawn((
            shared_stack,
            PickupArea(AreaId::NivalisBasin),
            Transform::from_translation(shared),
        ))
        .id();
    let nest_drop = world
        .spawn((
            shared_stack,
            PickupArea(AreaId::WormNest),
            Transform::from_translation(shared),
        ))
        .id();
    // An initial loose supply the player gathered before leaving: the
    // record must not bring it back on re-entry.
    let nest_supply = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 1,
            },
            PickupArea(AreaId::WormNest),
            Transform::from_xyz(4.0, 2.0, 3.0),
        ))
        .id();
    let authored = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 3,
            },
            PickupArea(AreaId::WormNest),
            PlacedPickup {
                id: ContentId::new("worm_nest_batteries"),
                area: AreaId::WormNest,
                renews: false,
            },
            Transform::from_xyz(5.0, 2.0, 3.0),
        ))
        .id();
    world.despawn(nest_supply);
    capture_area_records(&mut world, AreaId::WormNest);
    capture_area_records(&mut world, AreaId::NivalisBasin);
    for entity in [surface_drop, nest_drop, authored] {
        world.despawn(entity);
    }

    // A fresh build that replays the Nivalis Basin stack at the shared pose
    // and re-seeds the collected supply, but misses the nest drop.
    let fresh_surface = world
        .spawn((
            shared_stack,
            PickupArea(AreaId::NivalisBasin),
            Transform::from_translation(shared),
        ))
        .id();
    let fresh_supply = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 1,
            },
            PickupArea(AreaId::WormNest),
            Transform::from_xyz(4.0, 2.0, 3.0),
        ))
        .id();
    let fresh_authored = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 3,
            },
            PickupArea(AreaId::WormNest),
            PlacedPickup {
                id: ContentId::new("worm_nest_batteries"),
                area: AreaId::WormNest,
                renews: false,
            },
            Transform::from_xyz(5.0, 2.0, 3.0),
        ))
        .id();

    restore_area_records(&mut world, AreaId::WormNest, LiveRestoreMode::Reentry);
    world.flush();

    let records = world.resource::<LiveAreaRecords>();
    assert_eq!(
        records.state(AreaId::WormNest).pickups,
        vec![SavedPickup {
            stack: shared_stack,
            area: AreaId::WormNest,
            position: shared.to_array(),
        }],
        "only the nest drop at the shared pose was recorded for the nest"
    );
    assert!(
        world.get_entity(fresh_supply).is_err(),
        "collected initial supply stays gone"
    );
    assert!(
        world.get_entity(fresh_surface).is_ok(),
        "the other Area is untouched"
    );
    assert!(
        world.get_entity(fresh_authored).is_ok(),
        "authored left alone"
    );
    // The recorded nest drop the fresh build missed respawns as a full
    // pickup entity under its owning Area, scene attached.
    let restored_nest = {
        let mut query = world.query::<(Entity, &Pickup, &PickupArea, Option<&PlacedPickup>)>();
        query
            .iter(&world)
            .find_map(|(entity, stack, owner, placed)| {
                (placed.is_none() && owner.0 == AreaId::WormNest && *stack == shared_stack)
                    .then_some(entity)
            })
            .expect("recorded nest drop respawned")
    };
    assert_eq!(
        world.get::<PickupArea>(restored_nest).map(|owner| owner.0),
        Some(AreaId::WormNest)
    );
    assert!(
        world.get::<WorldAssetRoot>(restored_nest).is_some(),
        "restored with its pickup scene"
    );

    restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Reentry);
    // A second restore of the same Area changes nothing.
    restore_area_records(&mut world, AreaId::WormNest, LiveRestoreMode::Reentry);
    let loose: Vec<_> = {
        let mut query = world.query::<(&Pickup, &PickupArea, Option<&PlacedPickup>, &Transform)>();
        query
            .iter(&world)
            .filter_map(|(stack, owner, placed, transform)| {
                placed
                    .is_none()
                    .then_some((*stack, owner.0, transform.translation.to_array()))
            })
            .collect()
    };
    assert_eq!(
        loose.len(),
        2,
        "one remaining stack per Area, no duplicates"
    );
    assert!(loose.contains(&(shared_stack, AreaId::NivalisBasin, shared.to_array())));
    assert!(loose.contains(&(shared_stack, AreaId::WormNest, shared.to_array())));
}

#[test]
fn bed_save_merges_absent_records_and_failed_save_preserves_live_state() {
    let dir = TestDirectory::new();
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), placements);
    let broodmother_id = EncounterId::Added(ContentId::new("worm_nest_broodmother"));
    let broodmother = find_encounter(&mut world, broodmother_id);
    let brood_loot = vec![Pickup {
        item: ItemKind::Mycelium,
        quantity: 2,
    }];
    world
        .get_mut::<Health>(broodmother)
        .expect("broodmother health")
        .set_current(0.0);
    world.entity_mut(broodmother).insert((
        Dead,
        CorpseLoot {
            stacks: brood_loot.clone(),
            scrip: 25,
            area: AreaId::WormNest,
        },
    ));
    let trail_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    let trail = find_encounter(&mut world, trail_id);
    world
        .get_mut::<Health>(trail)
        .expect("trail worm health")
        .set_current(9.0);
    world
        .get_mut::<ExperienceReward>(trail)
        .expect("trail worm reward")
        .player_contributed = true;
    // Loose stacks carry no identity: equal ones must neither merge nor
    // double, whether their Area is absent or resident at the save.
    let twin = (
        Pickup {
            item: ItemKind::Scrap,
            quantity: 7,
        },
        Transform::from_xyz(1.0, 2.0, 3.0),
    );
    world.spawn((twin, PickupArea(AreaId::WormNest)));
    world.spawn((twin, PickupArea(AreaId::WormNest)));
    capture_area_records(&mut world, AreaId::WormNest);
    capture_area_records(&mut world, AreaId::NivalisBasin);
    despawn_area(&mut world, AreaId::WormNest);
    world.despawn(trail);
    world.spawn((twin, PickupArea(AreaId::NivalisBasin)));
    world.spawn((twin, PickupArea(AreaId::NivalisBasin)));

    // A failed save comes first, while the absent records still carry
    // their pre-sleep wounds: committing live sleep effects here would
    // heal the trail worm's record even though no checkpoint was written.
    let records_before = world.resource::<LiveAreaRecords>().clone();
    world.insert_resource(SaveSlot::open(None));
    interact_with(&mut world, bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(
        world.resource::<LiveAreaRecords>(),
        &records_before,
        "a failed save must not commit live sleep effects"
    );
    assert_eq!(world.resource::<RespawnClock>().day, 0);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));

    interact_with(&mut world, bed);
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save succeeds")
        .clone();
    assert!(checkpoint.actors.encounters[&broodmother_id].actor.dead);
    assert_eq!(
        checkpoint.actors.corpse_loot[&broodmother_id],
        SavedCorpseLoot {
            stacks: brood_loot.clone(),
            scrip: 25,
        }
    );
    assert!(!checkpoint.actors.encounters[&trail_id].actor.dead);
    assert!(
        checkpoint
            .actors
            .experience
            .encounter_contributions
            .contains(&trail_id)
    );

    for area in [AreaId::WormNest, AreaId::NivalisBasin] {
        let twins = checkpoint
            .world
            .pickups
            .iter()
            .filter(|saved| saved.area == area && saved.stack == twin.0)
            .count();
        assert_eq!(twins, 2, "{area:?}");
    }

    // The merged checkpoint also survives the disk round trip and
    // rebuilds the absent actors on load.
    let loaded = read_save(&dir.path()).expect("disk checkpoint reloads");
    assert!(loaded.actors.encounters[&broodmother_id].actor.dead);
    assert_eq!(
        loaded.actors.corpse_loot[&broodmother_id],
        SavedCorpseLoot {
            stacks: brood_loot.clone(),
            scrip: 25,
        }
    );
    assert!(
        loaded
            .actors
            .experience
            .encounter_contributions
            .contains(&trail_id)
    );
    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world_with_placements(fresh_dir.path(), placements);
    fresh.insert_resource(RunSave(Some(Arc::new(loaded))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors");
    let fresh_brood = find_encounter(&mut fresh, broodmother_id);
    assert!(fresh.get::<Dead>(fresh_brood).is_some());
    assert_eq!(
        fresh
            .get::<CorpseLoot>(fresh_brood)
            .expect("broodmother loot")
            .stacks,
        brood_loot
    );
    assert_eq!(
        fresh
            .get::<CorpseLoot>(fresh_brood)
            .expect("broodmother loot")
            .scrip,
        25,
        "absent-area scrip survives the area change and checkpoint"
    );
    let fresh_trail = find_encounter(&mut fresh, trail_id);
    assert!(
        fresh
            .get::<ExperienceReward>(fresh_trail)
            .expect("trail worm reward")
            .player_contributed
    );
}

/// Stage one absent Nivalis Basin record set (a dead disposable, a dead
/// consequential guard, a wounded NPC, and a restocked-due merchant)
/// plus the collected set holding one renewing and one one-time pickup.
fn staged_absent_basin() -> (
    LiveAreaRecords,
    CollectedPickups,
    Placements,
    ContentId,
    ContentId,
    EncounterId,
    EncounterId,
) {
    let mut world = live_world();
    let placements = crate::content::test_placements().clone();
    let disposable_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    let disposable = world
        .spawn((
            disposable_id,
            EncounterClass::Disposable,
            Transform::default(),
            Health::new(40.0),
            CorpseLoot::new(ItemKind::Scrap, AreaId::NivalisBasin),
            ExperienceReward::new(10),
            Dead,
        ))
        .id();
    let guard_id = EncounterId::Guard(GuardPost::West);
    let guard = world
        .spawn((
            guard_id,
            EncounterClass::Consequential,
            Transform::default(),
            Health::new(140.0),
            CorpseLoot::new(ItemKind::Scrap, AreaId::NivalisBasin),
            ExperienceReward::new(50),
            Dead,
        ))
        .id();
    let npc = world
        .spawn((
            NpcId::Isera,
            Transform::default(),
            Health::new(64.0),
            FleeState::civilian(),
        ))
        .id();
    world
        .get_mut::<Health>(npc)
        .expect("NPC health")
        .set_current(8.0);
    let mut merchant = crate::crossing::tovan_merchant();
    merchant.apply_saved(&SavedMerchant {
        stock: BTreeMap::from([(ItemKind::Scrap, 1)]),
        purse: 999,
        restock_started_day: Some(0),
    });
    let trader = world.spawn(merchant).id();

    capture_area_records(&mut world, AreaId::NivalisBasin);
    for entity in [disposable, guard, npc, trader] {
        world.despawn(entity);
    }
    let renewing = placements
        .renewing_pickups(AreaId::NivalisBasin)
        .next()
        .expect("a renewing Nivalis Basin pickup")
        .id;
    let kept = placements
        .pickups()
        .find(|entry| !entry.renews)
        .expect("a non-renewing pickup")
        .id;
    (
        world.resource::<LiveAreaRecords>().clone(),
        CollectedPickups(BTreeSet::from([renewing, kept])),
        placements,
        renewing,
        kept,
        disposable_id,
        guard_id,
    )
}

#[test]
fn apply_sleep_renews_absent_records_and_pickups_without_touching_consequential() {
    // The two due sets are independent: a due pickup is forgotten (so
    // the next visit regrows it) whether or not its Area renews, and a
    // renewed Area's disposable records drop whether or not any pickup
    // is due.
    for (area_due, pickup_due) in [(true, true), (false, true), (true, false)] {
        let (mut records, mut collected, placements, renewing, kept, disposable_id, _) =
            staged_absent_basin();
        let due_areas: &[AreaId] = if area_due {
            &[AreaId::NivalisBasin]
        } else {
            &[]
        };
        let due_pickups: &[ContentId] = if pickup_due { &[renewing] } else { &[] };
        records.apply_sleep(
            RESTOCK_DAYS,
            due_areas,
            due_pickups,
            &placements,
            &mut collected,
        );
        assert_eq!(
            collected.0.contains(&renewing),
            !pickup_due,
            "area_due={area_due} pickup_due={pickup_due}: due pickups are forgotten"
        );
        assert!(
            collected.0.contains(&kept),
            "area_due={area_due} pickup_due={pickup_due}: one-time pickups stay collected"
        );
        assert_eq!(
            records
                .state(AreaId::NivalisBasin)
                .encounters
                .contains_key(&disposable_id),
            !area_due,
            "area_due={area_due} pickup_due={pickup_due}: disposable records follow Area renewal"
        );
    }

    // With both due, consequential records, NPC healing, and merchant
    // restock keep their existing behavior.
    let (mut records, mut collected, placements, renewing, kept, disposable_id, guard_id) =
        staged_absent_basin();
    assert!(collected.0.contains(&renewing) && collected.0.contains(&kept));
    assert!(
        records
            .state(AreaId::NivalisBasin)
            .encounters
            .contains_key(&disposable_id)
    );
    records.apply_sleep(
        RESTOCK_DAYS,
        &[AreaId::NivalisBasin],
        &[renewing],
        &placements,
        &mut collected,
    );

    assert!(!collected.0.contains(&renewing));
    assert!(collected.0.contains(&kept));
    let state = records.state(AreaId::NivalisBasin);
    assert!(!state.encounters.contains_key(&disposable_id));
    let guard_record = state
        .encounters
        .get(&guard_id)
        .expect("consequential record survives renewal");
    assert_eq!(
        guard_record.corpse_loot,
        SavedCorpseLoot {
            stacks: vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 1
            }],
            scrip: 0,
        }
    );
    let npc_record = state.npcs.get(&NpcId::Isera).expect("NPC record healed");
    let ActorRecord::Captured(healed) = &npc_record.actor else {
        panic!("a captured NPC stays captured across sleep");
    };
    assert_eq!(healed.health, healed.maximum);
    let merchant_record = state
        .merchants
        .get(&ShopId::new("tovan"))
        .expect("merchant record restocked");
    let baseline = crate::crossing::tovan_merchant();
    assert_eq!(
        merchant_record.stock_of(ItemKind::MethanePouch),
        baseline.stock_of(ItemKind::MethanePouch)
    );
    assert_eq!(merchant_record.purse(), baseline.base_purse());
    assert_eq!(merchant_record.restock_started_day(), None);
}

#[test]
fn failed_transfer_recovery_keeps_the_remaining_health_recovery_delay() {
    use crate::combat::HealthRecovery;
    let mut world = live_world();
    let id = EncounterId::Guard(GuardPost::West);
    let spawn_guard = |world: &mut World| {
        world
            .spawn((
                id,
                EncounterClass::Consequential,
                Transform::default(),
                Health::new(140.0),
                HealthRecovery::character(2.0),
                CorpseLoot::empty(AreaId::NivalisBasin),
                ExperienceReward::new(50),
            ))
            .id()
    };
    let wait = std::time::Duration::from_secs(4);
    let guard = spawn_guard(&mut world);
    world
        .get_mut::<HealthRecovery>(guard)
        .expect("guard recovery")
        .set_wait(wait);
    capture_area_records(&mut world, AreaId::NivalisBasin);
    world.despawn(guard);
    let rebuilt = spawn_guard(&mut world);
    restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Recovery);
    assert_eq!(
        world
            .get::<HealthRecovery>(rebuilt)
            .expect("guard recovery")
            .wait(),
        wait
    );
}

#[test]
fn checkpoint_actors_rebuild_alike_on_startup_and_first_visit_until_recaptured() {
    let dir = TestDirectory::new();
    let (mut startup, bed, _, _) = bed_world(dir.path());
    interact_with(&mut startup, bed);
    let mut checkpoint = read_save(&dir.path()).expect("tent checkpoint");
    let guard_id = EncounterId::Guard(GuardPost::West);
    let roach_id = EncounterId::Added(ContentId::new("inn_storeroom_roach"));
    let saved_pose = Vec3::new(1.0, 2.0, 3.0);
    for id in [guard_id, roach_id] {
        checkpoint.actors.encounters.insert(
            id,
            SavedEncounter {
                actor: SavedActor {
                    position: saved_pose.to_array(),
                    rotation: Quat::IDENTITY.to_array(),
                    dead: false,
                },
            },
        );
    }
    let spawned_loot = vec![Pickup {
        item: ItemKind::Scrap,
        quantity: 1,
    }];
    let post = Transform::from_xyz(8.0, 0.0, 8.0);
    let spawn = |world: &mut World, id: EncounterId| {
        let stale: Vec<Entity> = world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .filter_map(|(entity, &found)| (found == id).then_some(entity))
            .collect();
        for entity in stale {
            world.despawn(entity);
        }
        let entity = fresh_encounter(
            world,
            id,
            EncounterClass::Consequential,
            post,
            140.0,
            AreaId::NivalisBasin,
        );
        world
            .get_mut::<CorpseLoot>(entity)
            .expect("spawned loot")
            .stacks
            .clone_from(&spawned_loot);
        world
            .get_mut::<Health>(entity)
            .expect("spawned health")
            .set_current(10.0);
        entity
    };
    let check = |world: &World, entity: Entity, position: Vec3, label: &str| {
        let health = world.get::<Health>(entity).expect("health");
        assert_eq!(health.current(), health.maximum(), "{label}: full pools");
        assert_eq!(
            world.get::<Transform>(entity).expect("pose").translation,
            position,
            "{label}: pose"
        );
        assert_eq!(
            world.get::<CorpseLoot>(entity).expect("loot").stacks,
            spawned_loot,
            "{label}: a living actor keeps its spawned loot"
        );
    };

    let guard = spawn(&mut startup, guard_id);
    let roach = spawn(&mut startup, roach_id);
    startup
        .resource_mut::<RunSave>()
        .set_checkpoint(checkpoint.clone());
    startup
        .run_system_once(restore_actors)
        .expect("startup restore");
    check(&startup, guard, post.translation, "startup guard");
    check(&startup, roach, saved_pose, "startup roach");

    let mut world = live_world();
    let records = LiveAreaRecords::for_new_session(
        Some(&checkpoint),
        &crate::content::test_npcs(),
        test_placements(),
        &crate::content::test_areas().ids().collect::<Vec<_>>(),
        &[],
        AreaId::WormNest,
    );
    world.insert_resource(records);
    let guard = spawn(&mut world, guard_id);
    let roach = spawn(&mut world, roach_id);
    restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Reentry);
    check(&world, guard, post.translation, "first visit guard");
    check(&world, roach, saved_pose, "first visit roach");

    // A capture replaces the seed, so no checkpoint rule outlives it.
    world
        .get_mut::<Health>(roach)
        .expect("health")
        .set_current(9.0);
    capture_area_records(&mut world, AreaId::NivalisBasin);
    let rebuilt = spawn(&mut world, roach_id);
    restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Reentry);
    assert_eq!(
        world.get::<Health>(rebuilt).expect("health").current(),
        9.0,
        "the captured wound survives re-entry"
    );
    assert_eq!(
        world.get::<Transform>(rebuilt).expect("pose").translation,
        post.translation,
        "re-entry keeps the fresh post"
    );
}

fn stage_morning_equivalence_fixture(
    fixture: &mut InteriorBedFixture,
    twin: Pickup,
    twin_pose: Vec3,
    kept: ContentId,
) {
    let merchant_id = fixture.staging.merchant_id;
    let world = &mut fixture.world;
    for _ in 0..2 {
        world.spawn((
            twin,
            PickupArea(AreaId::WormNest),
            Transform::from_translation(twin_pose),
        ));
    }
    world
        .resource_mut::<LiveAreaRecords>()
        .state_mut(AreaId::NivalisBasin)
        .pickups
        .extend([
            SavedPickup {
                stack: twin,
                area: AreaId::NivalisBasin,
                position: twin_pose.to_array(),
            },
            SavedPickup {
                stack: twin,
                area: AreaId::NivalisBasin,
                position: twin_pose.to_array(),
            },
        ]);
    world.resource_mut::<CollectedPickups>().0.insert(kept);
    world
        .resource_mut::<Hostility>()
        .raise(crate::clan::BASIN_PATROL_GROUP);
    world
        .resource_mut::<LiveAreaRecords>()
        .state_mut(AreaId::NivalisBasin)
        .merchants
        .get_mut(&merchant_id)
        .expect("absent merchant")
        .apply_saved(&SavedMerchant {
            stock: BTreeMap::from([(ItemKind::Scrap, 1)]),
            purse: 999,
            restock_started_day: Some(0),
        });
}

#[test]
fn morning_matches_reloaded_checkpoint_across_resident_and_absent_areas() {
    let dir = TestDirectory::new();
    let mut fixture = interior_bed_world(dir.path());
    let merchant_id = fixture.staging.merchant_id;
    let renewing = fixture.staging.renewing_pickup;
    let kept = fixture
        .world
        .resource::<Placements>()
        .pickups()
        .find(|entry| !entry.renews)
        .expect("a one-time pickup")
        .id;
    let twin = Pickup {
        item: ItemKind::Scrap,
        quantity: 7,
    };
    let twin_pose = Vec3::new(3.0, 4.0, 5.0);
    stage_morning_equivalence_fixture(&mut fixture, twin, twin_pose, kept);

    // A failed save leaves both resident and absent turnover unapplied.
    let clock_before = fixture.world.resource::<RespawnClock>().clone();
    let hostility_before = fixture.world.resource::<Hostility>().clone();
    let collected_before = fixture.world.resource::<CollectedPickups>().0.clone();
    let records_before = fixture.world.resource::<LiveAreaRecords>().clone();
    fixture.world.insert_resource(SaveSlot::open(None));
    interact_with(&mut fixture.world, fixture.interior_bed);
    assert_eq!(
        fixture.world.resource::<SaveNotice>().text,
        Some("Could not save.")
    );
    assert_eq!(
        fixture.world.resource::<RespawnClock>().day,
        clock_before.day
    );
    assert_eq!(
        fixture.world.resource::<RespawnClock>().last_kill_days,
        clock_before.last_kill_days
    );
    assert_eq!(
        fixture
            .world
            .resource::<RespawnClock>()
            .gathered_pickup_days,
        clock_before.gathered_pickup_days
    );
    assert_eq!(fixture.world.resource::<Hostility>(), &hostility_before);
    assert_eq!(
        fixture.world.resource::<CollectedPickups>().0,
        collected_before
    );
    assert_eq!(fixture.world.resource::<LiveAreaRecords>(), &records_before);

    // Committing the night applies the same Turnover to live state and checkpoint.
    fixture
        .world
        .insert_resource(SaveSlot::open(Some(dir.0.clone())));
    interact_with(&mut fixture.world, fixture.interior_bed);
    let live_clock = fixture.world.resource::<RespawnClock>().clone();
    let live_hostility = fixture.world.resource::<Hostility>().clone();
    let live_collected = fixture.world.resource::<CollectedPickups>().0.clone();
    let live_merchant = fixture
        .world
        .resource::<LiveAreaRecords>()
        .state(AreaId::NivalisBasin)
        .merchants[&merchant_id]
        .clone();
    assert_eq!(live_clock.day, RESTOCK_DAYS);
    assert_eq!(live_clock.last_kill(AreaId::NivalisBasin), None);
    assert_eq!(
        live_clock.last_kill(AreaId::OldRelay),
        Some(RESTOCK_DAYS - 2)
    );
    assert_eq!(live_clock.gathered_pickup_day(renewing), None);
    assert!(live_hostility.is_hostile(OUTPOST_GROUP));
    assert!(!live_hostility.is_hostile(crate::clan::BASIN_PATROL_GROUP));
    assert!(!live_collected.contains(&renewing));
    assert!(live_collected.contains(&kept));
    assert_eq!(live_merchant.stock_of(ItemKind::Scrap), 3);
    assert_eq!(live_merchant.purse(), 77);
    assert_eq!(live_merchant.restock_started_day(), None);

    // Load the written checkpoint into a fresh session and compare morning state.
    let saved = read_save(&dir.path()).expect("morning checkpoint reloads");
    for area in [AreaId::WormNest, AreaId::NivalisBasin] {
        assert_eq!(
            saved
                .world
                .pickups
                .iter()
                .filter(|p| p.area == area && p.stack == twin)
                .count(),
            2,
            "{area:?} preserves twin loose stacks"
        );
    }
    let fresh = assert_reloaded_morning_matches_live(
        saved,
        &live_clock,
        &live_hostility,
        &live_collected,
        merchant_id,
    );
    assert_second_sleep_does_not_renew_twice(fresh);
}

fn assert_reloaded_morning_matches_live(
    saved: Snapshot,
    live_clock: &RespawnClock,
    live_hostility: &Hostility,
    live_collected: &BTreeSet<ContentId>,
    merchant_id: ShopId,
) -> (World, Entity, Entity) {
    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, fresh_player, _) = bed_world_with_placements(
        fresh_dir.path(),
        crate::content::test_consequential_placements(),
    );
    init_session_reset_resources(&mut fresh);
    insert_pickup_stubs(&mut fresh);
    fresh.insert_resource(RunSave(Some(Arc::new(saved))));
    reset_session(&mut fresh);
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors");
    assert_eq!(fresh.resource::<RespawnClock>().day, live_clock.day);
    assert_eq!(
        fresh.resource::<RespawnClock>().last_kill_days,
        live_clock.last_kill_days
    );
    assert_eq!(
        fresh.resource::<RespawnClock>().gathered_pickup_days,
        live_clock.gathered_pickup_days
    );
    assert_eq!(fresh.resource::<Hostility>(), live_hostility);
    assert_eq!(&fresh.resource::<CollectedPickups>().0, live_collected);

    let merchant_entity = fresh
        .spawn(Merchant::new(
            merchant_id,
            BTreeMap::from([(ItemKind::Scrap, 3)]),
            77,
        ))
        .id();
    fresh
        .get_mut::<Merchant>(merchant_entity)
        .expect("fresh merchant")
        .apply_saved(&SavedMerchant {
            stock: BTreeMap::from([(ItemKind::Scrap, 1)]),
            purse: 999,
            restock_started_day: Some(0),
        });
    for _ in 0..2 {
        restore_area_records(&mut fresh, AreaId::NivalisBasin, LiveRestoreMode::Reentry);
        let restored = fresh.get::<Merchant>(merchant_entity).expect("merchant");
        assert_eq!(restored.stock_of(ItemKind::Scrap), 3);
        assert_eq!(restored.purse(), 77);
        assert_eq!(restored.restock_started_day(), None);
    }
    (fresh, fresh_player, merchant_entity)
}

fn assert_second_sleep_does_not_renew_twice(
    (mut fresh, fresh_player, merchant_entity): (World, Entity, Entity),
) {
    let fresh_bed = crate::save::test_support::spawn_owned_checkpoint_bed(
        &mut fresh,
        AreaId::WormNest,
        TEST_WORM_NEST_BED,
    );
    fresh.get_mut::<Player>(fresh_player).expect("player").area = AreaId::WormNest;
    let mut area_cursor = fresh.resource::<Messages<RenewArea>>().get_cursor_current();
    let mut pickup_cursor = fresh
        .resource::<Messages<RenewPickup>>()
        .get_cursor_current();
    fresh.write_message(SleepWithoutSaving::new(fresh_bed));
    fresh
        .run_system_once(coordinate_rest)
        .expect("following night plain sleep");
    assert!(
        area_cursor
            .read(fresh.resource::<Messages<RenewArea>>())
            .next()
            .is_none(),
        "already-renewed Area must not renew twice"
    );
    assert!(
        pickup_cursor
            .read(fresh.resource::<Messages<RenewPickup>>())
            .next()
            .is_none(),
        "already-regrown pickup must not renew twice"
    );
    assert_eq!(
        fresh
            .get::<Merchant>(merchant_entity)
            .expect("merchant after second night")
            .restock_started_day(),
        None
    );
}
