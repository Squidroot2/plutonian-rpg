use super::common::*;
use crate::{
    clan::{BASIN_PATROL_GROUP, HUNTING_CAMP_GROUP, renew_clan_encounters},
    content::{ContentId, PlacedEncounter, Placements, test_enemies, test_placements},
    hostility::DefenseGroup,
};

fn clan_placements() -> Placements {
    let mut placements = test_placements().clone();
    placements.encounters_mut().push(PlacedEncounter {
        id: ContentId::new("test_clan_camp_caster"),
        enemy: ContentId::new("clan_caster"),
        area: AreaId::ClaraAbbey,
        // The world origin, as local to the Abbey.
        position_local: [110.0, 0.0, -545.0],
        yaw_degrees: 0.0,
        consequential: true,
        chamber: None,
        defense_group: Some(HUNTING_CAMP_GROUP.id),
        speaker: None,
    });
    placements.encounters_mut().push(PlacedEncounter {
        id: ContentId::new("test_clan_patrol_hunter"),
        enemy: ContentId::new("clan_hunter"),
        area: AreaId::NivalisBasin,
        position_local: [5.0, 0.0, 5.0],
        yaw_degrees: 0.0,
        consequential: false,
        chamber: None,
        defense_group: Some(BASIN_PATROL_GROUP.id),
        speaker: None,
    });
    placements
}

fn camp_caster() -> EncounterId {
    EncounterId::Added(ContentId::new("test_clan_camp_caster"))
}

fn patrol_hunter() -> EncounterId {
    EncounterId::Added(ContentId::new("test_clan_patrol_hunter"))
}

fn camp_loot() -> Vec<Pickup> {
    vec![
        Pickup {
            item: ItemKind::HealingPotion,
            quantity: 1,
        },
        Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        },
    ]
}

fn stage_clan_corpse(world: &mut World, actor: Entity, area: AreaId) {
    world
        .get_mut::<Health>(actor)
        .expect("clan health")
        .set_current(0.0);
    world.entity_mut(actor).insert((
        Dead,
        CorpseLoot {
            stacks: camp_loot(),
            scrip: 0,
            area,
        },
    ));
}

/// A defeated story camp keeps its death, its loot, and its alarm
/// through plain sleep and a bed checkpoint alike.
#[test]
fn consequential_clan_camp_persists_through_sleep_and_checkpoint() {
    let dir = TestDirectory::new();
    let placements = clan_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), &placements);
    let caster = find_encounter(&mut world, camp_caster());
    assert_eq!(
        world.get::<DefenseGroup>(caster),
        Some(&HUNTING_CAMP_GROUP),
        "the camp caster carries its camp"
    );
    stage_clan_corpse(&mut world, caster, AreaId::ClaraAbbey);
    world.resource_mut::<Hostility>().raise(HUNTING_CAMP_GROUP);

    world.write_message(SleepWithoutSaving::new(bed));
    world.run_system_once(coordinate_rest).expect("plain sleep");
    assert!(world.get::<Dead>(caster).is_some(), "the corpse stays");
    assert_eq!(
        world.get::<CorpseLoot>(caster).expect("camp corpse").stacks,
        camp_loot(),
        "sleep keeps consequential loot"
    );
    assert!(
        world.resource::<Hostility>().is_hostile(HUNTING_CAMP_GROUP),
        "the camp stays hostile through sleep"
    );

    interact_with(&mut world, bed);
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("camp checkpoint")
        .clone();
    assert!(snapshot.actors.encounters[&camp_caster()].actor.dead);
    assert_eq!(
        snapshot.actors.corpse_loot[&camp_caster()].stacks,
        camp_loot()
    );
    assert!(
        snapshot
            .world
            .world
            .hostile_groups
            .is_hostile(HUNTING_CAMP_GROUP),
        "the checkpoint records the camp alarm"
    );

    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world_with_placements(fresh_dir.path(), &placements);
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore camp checkpoint");
    let restored = find_encounter(&mut fresh, camp_caster());
    assert!(fresh.get::<Dead>(restored).is_some());
    assert_eq!(
        fresh
            .get::<CorpseLoot>(restored)
            .expect("restored camp corpse")
            .stacks,
        camp_loot()
    );
    assert!(
        fresh.resource::<Hostility>().is_hostile(HUNTING_CAMP_GROUP),
        "the restored camp is still hostile"
    );
}

/// A disposable patrol returns fresh after quiet days while the
/// consequential story camp beside it is untouched.
#[test]
fn disposable_clan_patrol_renews_without_touching_the_story_camp() {
    let dir = TestDirectory::new();
    let placements = clan_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), &placements);
    world.insert_resource(test_enemies().clone());
    let caster = find_encounter(&mut world, camp_caster());
    let patrol = find_encounter(&mut world, patrol_hunter());
    assert_eq!(
        world.get::<DefenseGroup>(patrol),
        Some(&BASIN_PATROL_GROUP),
        "the patrol hunter carries its patrol"
    );
    stage_clan_corpse(&mut world, caster, AreaId::ClaraAbbey);
    stage_clan_corpse(&mut world, patrol, AreaId::NivalisBasin);
    {
        let mut hostility = world.resource_mut::<Hostility>();
        hostility.raise(HUNTING_CAMP_GROUP);
        hostility.raise(BASIN_PATROL_GROUP);
    }
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = RESPAWN_DAYS - 1;
        clock.last_kill_days.insert(AreaId::NivalisBasin, 0);
    }

    interact_with(&mut world, bed);
    let hostility = world.resource::<Hostility>();
    assert!(
        hostility.is_hostile(HUNTING_CAMP_GROUP),
        "the story camp never forgets"
    );
    assert!(
        !hostility.is_hostile(BASIN_PATROL_GROUP),
        "the patrol forgets at renewal"
    );

    world.write_message(RenewArea(AreaId::NivalisBasin));
    world
        .run_system_once(renew_clan_encounters)
        .expect("clan renewal system");

    let rebuilt = find_encounter(&mut world, patrol_hunter());
    assert_ne!(rebuilt, patrol, "the patrol member is replaced");
    assert!(
        world.get::<Dead>(rebuilt).is_none(),
        "the patrol returns alive"
    );
    let rebuilt_health = world.get::<Health>(rebuilt).expect("rebuilt health");
    assert_eq!(
        rebuilt_health.current(),
        rebuilt_health.maximum(),
        "the patrol returns at full health"
    );
    assert_eq!(
        world.get::<DefenseGroup>(rebuilt),
        Some(&BASIN_PATROL_GROUP),
        "the fresh patrol still carries its group"
    );

    assert_eq!(
        find_encounter(&mut world, camp_caster()),
        caster,
        "the story camp is untouched by renewal"
    );
    assert!(world.get::<Dead>(caster).is_some());
    assert_eq!(
        world.get::<CorpseLoot>(caster).expect("camp corpse").stacks,
        camp_loot(),
        "the story camp corpse keeps its loot"
    );
}

#[test]
fn consequential_ally_death_persists_through_checkpoint_reload() {
    use crate::allied::{AlliedSpawnParams, spawn_allied_fighter};
    use crate::hostility::Faction;

    let spawn_test_allies = |world: &mut World| {
        let items = crate::content::test_items().clone();
        let npcs = crate::content::test_npcs();
        let (ranks, bag, equipment) =
            crate::content::npc_loadout(&npcs, crate::content::NpcId::Sella, &items);
        let dead_id = ContentId::new("test_checkpoint_dead_ally");
        let living_id = ContentId::new("test_checkpoint_living_ally");
        let dead_entity = spawn_allied_fighter(
            &mut world.commands(),
            AlliedSpawnParams {
                name: "Fallen Miner".to_owned(),
                area: AreaId::NivalisBasin,
                id: EncounterId::Added(dead_id),
                class: EncounterClass::Consequential,
                group: None,
                faction: Faction::Nivalis,
                home: Transform::IDENTITY,
                speed_mps: 5.5,
                sight_m: 14.0,
                leash_m: 18.0,
                xp: 25,
            },
            ranks.clone(),
            bag.clone(),
            equipment.clone(),
        );
        let living_entity = spawn_allied_fighter(
            &mut world.commands(),
            AlliedSpawnParams {
                name: "Surviving Miner".to_owned(),
                area: AreaId::NivalisBasin,
                id: EncounterId::Added(living_id),
                class: EncounterClass::Consequential,
                group: None,
                faction: Faction::Nivalis,
                home: Transform::from_xyz(2.0, 0.0, 0.0),
                speed_mps: 5.5,
                sight_m: 14.0,
                leash_m: 18.0,
                xp: 25,
            },
            ranks,
            bag,
            equipment,
        );
        world.flush();
        (dead_entity, living_entity)
    };

    let dir = TestDirectory::new();
    let placements = clan_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), &placements);
    let (dead_ally, living_ally) = spawn_test_allies(&mut world);
    let caster = find_encounter(&mut world, camp_caster());
    stage_clan_corpse(&mut world, caster, AreaId::ClaraAbbey);
    world
        .get_mut::<Health>(dead_ally)
        .expect("ally hp")
        .set_current(0.0);
    world.entity_mut(dead_ally).insert(Dead);

    interact_with(&mut world, bed);
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("checkpoint")
        .clone();
    let dead_id = EncounterId::Added(ContentId::new("test_checkpoint_dead_ally"));
    let living_id = EncounterId::Added(ContentId::new("test_checkpoint_living_ally"));
    assert!(snapshot.actors.encounters[&dead_id].actor.dead);
    assert!(!snapshot.actors.encounters[&living_id].actor.dead);
    assert!(snapshot.actors.encounters[&camp_caster()].actor.dead);
    assert!(world.get::<Dead>(living_ally).is_none());

    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world_with_placements(fresh_dir.path(), &placements);
    let (fresh_dead_ally, fresh_living_ally) = spawn_test_allies(&mut fresh);
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore checkpoint");
    assert!(fresh.get::<Dead>(fresh_dead_ally).is_some());
    assert!(fresh.get::<Dead>(fresh_living_ally).is_none());
    let fresh_caster = find_encounter(&mut fresh, camp_caster());
    assert!(fresh.get::<Dead>(fresh_caster).is_some());
}
