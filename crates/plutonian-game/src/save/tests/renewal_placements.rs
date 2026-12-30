use super::common::*;

#[test]
fn current_save_restores_nemi_credit_but_not_disposable_credit() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, corpse) = bed_world(dir.path());
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    let worm = world
        .query::<(Entity, &EncounterId)>()
        .iter(&world)
        .find_map(|(entity, id)| {
            (*id == EncounterId::Added(crate::content::ContentId::new("near_trail_worm")))
                .then_some(entity)
        })
        .expect("near trail encounter");
    for actor in [nemi, worm, corpse] {
        world
            .get_mut::<ExperienceReward>(actor)
            .expect("actor XP")
            .player_contributed = true;
    }
    interact_with(&mut world, bed);
    let loaded = read_save(&dir.path()).expect("valid XP checkpoint");
    world.insert_resource(RunSave(Some(Arc::new(loaded))));
    for actor in [nemi, worm] {
        world
            .get_mut::<ExperienceReward>(actor)
            .expect("actor XP")
            .player_contributed = false;
    }
    world
        .run_system_once(restore_actors)
        .expect("restore actors");
    for (actor, credited) in [(nemi, true), (worm, false), (corpse, false)] {
        assert_eq!(
            world
                .get::<ExperienceReward>(actor)
                .expect("actor XP")
                .player_contributed,
            credited
        );
    }
}

#[test]
fn consequential_placement_deaths_do_not_start_the_renewal_clock() {
    let dir = TestDirectory::new();
    let (mut world, _, _, _) =
        bed_world_with_placements(dir.path(), crate::content::test_consequential_placements());
    world.init_resource::<Messages<ActorDefeated>>();
    let individual = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    let population = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("far_trail_worm")),
    );
    world.resource_mut::<RespawnClock>().day = 3;

    world.write_message(ActorDefeated(individual));
    world
        .run_system_once(record_disposable_deaths)
        .expect("death clock system");
    assert_eq!(
        world
            .resource::<RespawnClock>()
            .last_kill(AreaId::NivalisBasin),
        None
    );

    world.write_message(ActorDefeated(population));
    world
        .run_system_once(record_disposable_deaths)
        .expect("death clock system");
    assert_eq!(
        world
            .resource::<RespawnClock>()
            .last_kill(AreaId::NivalisBasin),
        Some(3)
    );
}

#[test]
fn due_area_sleep_heals_consequential_placement_and_preserves_pose_and_credit() {
    let dir = TestDirectory::new();
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), placements);
    let individual = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    let population = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("far_trail_worm")),
    );
    let pose = Vec3::new(1.5, 2.0, -2.5);
    world
        .get_mut::<Health>(individual)
        .expect("individual health")
        .set_current(21.0);
    world
        .get_mut::<Transform>(individual)
        .expect("individual pose")
        .translation = pose;
    world
        .get_mut::<ExperienceReward>(individual)
        .expect("individual reward")
        .player_contributed = true;
    world
        .get_mut::<Health>(population)
        .expect("population health")
        .set_current(1.0);
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = 5;
        clock.last_kill_days.insert(AreaId::NivalisBasin, 0);
    }

    interact_with(&mut world, bed);
    let healed = world.get::<Health>(individual).expect("individual health");
    assert_eq!(healed.current(), healed.maximum());
    let snapshot = read_save(&dir.path()).expect("due-area save");
    assert!(
        !snapshot.actors.encounters[&EncounterId::Added(ContentId::new("near_trail_worm"))]
            .actor
            .dead
    );
    assert!(
        !snapshot
            .actors
            .encounters
            .contains_key(&EncounterId::Added(ContentId::new("far_trail_worm")))
    );
    assert!(
        snapshot
            .actors
            .experience
            .encounter_contributions
            .contains(&EncounterId::Added(ContentId::new("near_trail_worm")))
    );
    assert!(
        !snapshot
            .actors
            .corpse_loot
            .contains_key(&EncounterId::Added(ContentId::new("near_trail_worm")))
    );

    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world_with_placements(fresh_dir.path(), placements);
    let fresh_population = find_encounter(
        &mut fresh,
        EncounterId::Added(ContentId::new("far_trail_worm")),
    );
    let population_health = fresh
        .get::<Health>(fresh_population)
        .expect("fresh population health")
        .maximum();
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore due-area save");

    let fresh_individual = find_encounter(
        &mut fresh,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    let health = fresh
        .get::<Health>(fresh_individual)
        .expect("restored individual health");
    assert_eq!(health.current(), health.maximum());
    assert_eq!(
        fresh
            .get::<Transform>(fresh_individual)
            .expect("restored individual pose")
            .translation,
        pose
    );
    assert!(
        fresh
            .get::<ExperienceReward>(fresh_individual)
            .expect("restored individual reward")
            .player_contributed
    );
    assert!(fresh.get::<Dead>(fresh_population).is_none());
    assert_eq!(
        fresh
            .get::<Health>(fresh_population)
            .expect("renewed population health")
            .current(),
        population_health
    );
}

#[test]
fn consequential_placement_corpse_and_loot_survive_due_renewal_until_looted() {
    let dir = TestDirectory::new();
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), placements);
    let individual = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    let loot = vec![
        Pickup {
            item: ItemKind::WormMeat,
            quantity: 2,
        },
        Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        },
    ];
    world
        .get_mut::<Health>(individual)
        .expect("individual health")
        .set_current(1.0);
    world.entity_mut(individual).insert((
        Dead,
        CorpseLoot {
            stacks: loot.clone(),
            scrip: 9,
            area: AreaId::NivalisBasin,
        },
    ));
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = 5;
        clock.last_kill_days.insert(AreaId::NivalisBasin, 0);
    }

    interact_with(&mut world, bed);
    // Death is determined by the marker, and sleep leaves the corpse's health alone.
    assert_eq!(
        world
            .get::<Health>(individual)
            .expect("corpse health")
            .current(),
        1.0
    );
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("dead individual save")
        .clone();
    let id = EncounterId::Added(ContentId::new("near_trail_worm"));
    assert!(snapshot.actors.encounters[&id].actor.dead);
    assert_eq!(
        snapshot.actors.corpse_loot[&id],
        SavedCorpseLoot {
            stacks: loot.clone(),
            scrip: 9,
        }
    );

    let fresh_dir = TestDirectory::new();
    let (mut fresh, fresh_bed, _, _) = bed_world_with_placements(fresh_dir.path(), placements);
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore dead individual");
    let restored = find_encounter(&mut fresh, id);
    assert!(fresh.get::<Dead>(restored).is_some());
    assert_eq!(
        fresh
            .get::<CorpseLoot>(restored)
            .expect("restored corpse")
            .stacks,
        loot
    );
    assert_eq!(
        fresh
            .get::<CorpseLoot>(restored)
            .expect("restored corpse")
            .scrip,
        9
    );
    assert!(fresh.get::<Visibility>(restored).is_none());

    {
        let mut looted = fresh
            .get_mut::<CorpseLoot>(restored)
            .expect("looted corpse");
        looted.stacks.clear();
        looted.scrip = 0;
    }
    interact_with(&mut fresh, fresh_bed);
    let looted = fresh
        .resource::<RunSave>()
        .checkpoint()
        .expect("looted save")
        .clone();
    assert!(!looted.actors.corpse_loot.contains_key(&id));

    let reloaded_dir = TestDirectory::new();
    let (mut reloaded, _, _, _) = bed_world_with_placements(reloaded_dir.path(), placements);
    reloaded.insert_resource(RunSave(Some(Arc::new(looted))));
    reloaded
        .run_system_once(restore_actors)
        .expect("restore looted individual");
    let hidden = find_encounter(&mut reloaded, id);
    assert!(reloaded.get::<Dead>(hidden).is_some());
    assert!(
        reloaded
            .get::<CorpseLoot>(hidden)
            .expect("hidden corpse")
            .is_empty()
    );
    assert_eq!(
        reloaded.get::<Visibility>(hidden),
        Some(&Visibility::Hidden)
    );
}
