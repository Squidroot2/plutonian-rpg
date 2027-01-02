//! The northeast shelf spur into The Ice Vault, its discovery and map sheet,
//! its always-occupied disposable Clan squad, and its one-time `cleared_ice_vault`
//! fact across partial clears, unloading, renewal, and checkpoint reload.

use super::{
    navigation::{ground, instance_of, route},
    outdoor_pass::*,
    *,
};
use crate::{
    camera::Orbit,
    clan::{ClanCaster, ClanHunter, ICE_VAULT_GROUP},
    content::{Areas, CLEARED_ICE_VAULT, ContentId, Enemies, EnemyArchetype, Placements},
    dialogue::{Dialogue, NoticeId},
    enemy::EncounterClass,
    experience::DiscoveredLocations,
    headless_harness::{SleepMenuChoice, place_player, sleep_through_menu, walkable_floor_below},
    hostility::Hostility,
    navigation::AgentSize,
    save::{RESPAWN_DAYS, RespawnClock, STARTING_TENT_BED, SaveSlot, checkpoint_origin},
};

const ICE_VAULT_LOCATION: ContentId = ContentId::new("ice_vault");
const ENTRANCE_PORTAL: &str = "ice_vault_entrance";
const EXIT_PORTAL: &str = "ice_vault_exit";

/// Interior floor points covering vestibule, both split-bay lanes, and staging room.
const WEST_CORRIDOR: Vec3 = Vec3::new(-3.2, -1.0, -15.5);
const EAST_CORRIDOR: Vec3 = Vec3::new(3.4, -1.0, -15.5);
const ARCHWAY: Vec3 = Vec3::new(0.0, -1.0, -23.0);
const STAGING_ROOM: Vec3 = Vec3::new(0.0, -1.0, -31.5);

fn stand_at(world: &World, area: AreaId, portal: &str) -> Vec3 {
    let areas = world.resource::<Areas>();
    let (end, anchor) = areas
        .transition_ends_in(area)
        .find(|(end, _)| end.portal.as_str() == portal)
        .expect("the Ice Vault doorway is authored");
    let offset = match end.area {
        AreaId::IceVault => Vec3::NEG_Z * 1.4,
        _ => Vec3::Z * 1.4,
    };
    Vec3::from_array(anchor) + offset
}

fn landing(world: &World, area: AreaId, portal: &str) -> (Vec3, f32) {
    let route = world
        .resource::<Areas>()
        .transition_from(area, portal)
        .expect("the Ice Vault doorway is authored");
    (Vec3::from_array(route.landing_world), route.yaw)
}

fn take(app: &mut App, area: AreaId, portal: &'static str) {
    let stand = stand_at(app.world(), area, portal);
    take_pass(app, stand, portal);
}

fn cross(app: &mut App, from: AreaId, portal: &'static str, to: AreaId) {
    let (probe, yaw) = landing(app.world(), from, portal);
    take(app, from, portal);
    wait_for_transfer(app, to);
    let floor = walkable_floor_below(app, probe, portal);
    assert_landed(app, to, floor, yaw);
}

fn cross_blocked(app: &mut App, from: AreaId, portal: &'static str, to: AreaId) {
    let (probe, _) = landing(app.world(), from, portal);
    take(app, from, portal);
    let departure = app.world().actor_data::<Transform>().translation;
    block_next_landing(app, to, probe.with_y(probe.y - 2.6));
    wait_for_transfer(app, from);
    let returned = app.world().actor_data::<Transform>().translation;
    assert!(
        returned.distance(departure) < LANDING_TOLERANCE_M,
        "{portal}"
    );
    assert_notice(app, NoticeId::PassageObstructed);
    tap_key(app, KeyCode::KeyE, "e");
    assert!(!app.world().resource::<Dialogue>().is_open());
}

fn discovered(app: &App) -> bool {
    app.world()
        .actor_data::<DiscoveredLocations>()
        .0
        .contains(&ICE_VAULT_LOCATION)
}

fn vault_squad(world: &mut World) -> Vec<(Entity, ContentId, bool)> {
    let mut members: Vec<_> = world
        .query::<(
            Entity,
            &EncounterId,
            &crate::hostility::DefenseGroup,
            Has<Dead>,
        )>()
        .iter(world)
        .filter_map(|(entity, id, group, dead)| {
            if *group != ICE_VAULT_GROUP {
                return None;
            }
            let EncounterId::Added(content_id) = *id else {
                return None;
            };
            Some((entity, content_id, dead))
        })
        .collect();
    members.sort_by_key(|(_, id, _)| *id);
    members
}

fn expected_vault_squad_counts(world: &World) -> (usize, usize, usize) {
    let placements = world.resource::<Placements>();
    let enemies = world.resource::<Enemies>();
    let mut total = 0;
    let mut hunters = 0;
    let mut casters = 0;
    for encounter in placements.encounters() {
        if encounter.defense_group() != Some(ICE_VAULT_GROUP) {
            continue;
        }
        total += 1;
        match enemies
            .get(encounter.enemy)
            .expect("authored Ice Vault enemy definition")
            .archetype()
        {
            EnemyArchetype::ClanHunter => hunters += 1,
            EnemyArchetype::ClanCaster => casters += 1,
            other => panic!("unexpected Ice Vault squad archetype {other:?}"),
        }
    }
    assert!(
        total >= 2,
        "Ice Vault squad must support partial-clear testing"
    );
    (total, hunters, casters)
}

fn defeat_entity(app: &mut App, target: Entity) {
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target,
        damage: 10_000,
        contact: None,
    });
    step_until(app, 60, |world| world.get::<Dead>(target).is_some());
}

#[test]
fn northeast_spur_discovers_vault_crosses_both_ways_navigates_rooms_and_charts_sheet() {
    let mut app = playing_game();
    let place = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|place| place.id == ICE_VAULT_LOCATION)
        .expect("shipped Ice Vault location")
        .clone();
    assert!(place.xp > 0);
    let start_xp = super::inn_cellar::earned_xp(app.world());

    // Sprint from the north shelf trail up the northeast spur to the vault entrance.
    let approach = area_point(
        app.world(),
        AreaId::NivalisBasin,
        Vec3::new(26.0, 4.0, -118.0),
    );
    place_player(&mut app, approach);
    assert!(!discovered(&app));
    let mouth_stand = stand_at(app.world(), AreaId::NivalisBasin, ENTRANCE_PORTAL);
    sprint_route(&mut app, mouth_stand + Vec3::Y * 2.0);
    assert!(
        discovered(&app),
        "approaching the spur mouth discovers the Ice Vault"
    );
    let once = start_xp + u64::from(place.xp);
    assert_eq!(super::inn_cellar::earned_xp(app.world()), once);
    assert!(sheet_names(&mut app).contains(&place.name));

    // Obstructed entry rolls back cleanly, then open entry lands inside.
    cross_blocked(
        &mut app,
        AreaId::NivalisBasin,
        ENTRANCE_PORTAL,
        AreaId::IceVault,
    );
    cross(
        &mut app,
        AreaId::NivalisBasin,
        ENTRANCE_PORTAL,
        AreaId::IceVault,
    );

    // The interior charts its own map sheet linked back to Nivalis Basin.
    let (shown, listed, marked) = read_map(&mut app);
    assert_eq!(shown, AreaId::IceVault);
    assert!(listed.contains(&AreaId::IceVault));
    assert_eq!(marked, [AreaId::NivalisBasin]);

    // Humanoid routes connect the arrival vestibule through both corridor lanes into the staging room.
    {
        let world = app.world_mut();
        let instance = instance_of(world, AreaId::IceVault);
        let entry_probe = world.actor_data::<Transform>().translation + Vec3::Y;
        let spot = |world: &mut World, local: Vec3| {
            let probe = area_point(world, AreaId::IceVault, local + Vec3::Y * 2.0);
            ground(world, instance, probe)
        };
        let entry = ground(world, instance, entry_probe);
        let west = spot(world, WEST_CORRIDOR);
        let east = spot(world, EAST_CORRIDOR);
        let arch = spot(world, ARCHWAY);
        let staging = spot(world, STAGING_ROOM);
        for (from, to) in [
            (entry, west),
            (entry, east),
            (west, arch),
            (east, arch),
            (arch, staging),
            (staging, entry),
        ] {
            route(world, AreaId::IceVault, AgentSize::Humanoid, from, to);
        }
    }

    // Fall recovery returns to the doorway landing inside the vault.
    let entered = app.world().actor_data::<Transform>().translation;
    app.world_mut().actor_data_mut::<Transform>().translation.y -= 60.0;
    step_until(&mut app, 200, |world| {
        let position = world.actor_data::<Transform>().translation;
        world.actor_data::<Player>().grounded
            && !world.resource::<crate::world::transfer::Transfer>().busy()
            && position.distance(entered) < LANDING_TOLERANCE_M
    });

    // Obstructed return rolls back cleanly, then open return lands on the forecourt.
    cross_blocked(
        &mut app,
        AreaId::IceVault,
        EXIT_PORTAL,
        AreaId::NivalisBasin,
    );
    cross(
        &mut app,
        AreaId::IceVault,
        EXIT_PORTAL,
        AreaId::NivalisBasin,
    );
    app.update();
    assert_eq!(super::inn_cellar::earned_xp(app.world()), once);

    // Standing south of the breach and looking toward the Ice Vault pins it on the compass.
    let vault_world = Vec3::from_array(
        place
            .position_world(app.world().resource::<Areas>())
            .expect("authored Ice Vault location position"),
    );
    let bearing = vault_world - approach;
    place_player(&mut app, approach);
    app.world_mut().resource_mut::<Orbit>().yaw = (-bearing.x).atan2(-bearing.z);
    app.update();
    assert!(pins(app.world_mut()).contains(&ICE_VAULT_LOCATION));
}

#[test]
fn ice_vault_squad_clear_fact_ignores_partial_or_split_kills_and_survives_renewal_and_reload() {
    let mut app = playing_game();
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(CLEARED_ICE_VAULT),
        "absent Ice Vault never counts as cleared"
    );
    let tent = checkpoint_origin(app.world().resource::<Areas>(), STARTING_TENT_BED)
        .expect("starting tent bed")
        .arrival;
    assert_partial_and_split_kills_earn_no_fact_before_full_clear(&mut app, tent);
    assert_clear_survives_renewal_reload_and_keeps_independent_clocks(&mut app, tent);

    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    std::fs::remove_dir_all(directory).expect("remove test saves");
}

fn assert_partial_and_split_kills_earn_no_fact_before_full_clear(app: &mut App, tent: Vec3) {
    // Enter Day 1: squad is present, disposable, and engages on sight.
    cross(app, AreaId::NivalisBasin, ENTRANCE_PORTAL, AreaId::IceVault);
    let (expected_total, expected_hunters, expected_casters) =
        expected_vault_squad_counts(app.world());
    let initial = vault_squad(app.world_mut());
    assert_eq!(
        initial.len(),
        expected_total,
        "full authored Ice Vault squad"
    );
    let hunters = app
        .world_mut()
        .query_filtered::<&EncounterClass, With<ClanHunter>>()
        .iter(app.world())
        .filter(|&&class| class == EncounterClass::Disposable)
        .count();
    let casters = app
        .world_mut()
        .query_filtered::<&EncounterClass, With<ClanCaster>>()
        .iter(app.world())
        .filter(|&&class| class == EncounterClass::Disposable)
        .count();
    assert_eq!((hunters, casters), (expected_hunters, expected_casters));

    // Stepping into sight of the corridor hunter provokes the engage-on-sight squad.
    let corridor_spot = area_point(app.world(), AreaId::IceVault, EAST_CORRIDOR + Vec3::Y * 1.0);
    place_player(app, corridor_spot);
    step_until(app, 120, |world| {
        world.resource::<Hostility>().is_hostile(ICE_VAULT_GROUP)
    });

    // Partial clear earns no fact, even after leaving and unloading the Area.
    let split = expected_total / 2;
    let first_half: Vec<ContentId> = initial.iter().take(split).map(|(_, id, _)| *id).collect();
    for &(entity, _, _) in initial.iter().take(split) {
        defeat_entity(app, entity);
    }
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(CLEARED_ICE_VAULT),
        "partial clear must not record cleared_ice_vault"
    );
    cross(app, AreaId::IceVault, EXIT_PORTAL, AreaId::NivalisBasin);
    app.update();
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(CLEARED_ICE_VAULT),
        "unloading after a partial clear must not record cleared_ice_vault"
    );

    // Sleep through renewal at Nivalis: alarm resets and the full squad returns.
    for _ in 0..RESPAWN_DAYS {
        sleep_through_menu(
            app,
            tent,
            STARTING_TENT_BED.as_str(),
            SleepMenuChoice::Sleep,
        );
    }
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(ICE_VAULT_GROUP),
        "renewal clears the disposable Ice Vault alarm"
    );

    // Re-enter after renewal: killing ONLY the other 2 members (split across renewals) earns no fact.
    cross(app, AreaId::NivalisBasin, ENTRANCE_PORTAL, AreaId::IceVault);
    let renewed = vault_squad(app.world_mut());
    assert_eq!(renewed.len(), expected_total);
    assert!(
        renewed.iter().all(|(_, _, dead)| !dead),
        "fresh squad renewed alive"
    );
    for &(entity, id, _) in &renewed {
        if !first_half.contains(&id) {
            defeat_entity(app, entity);
        }
    }
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(CLEARED_ICE_VAULT),
        "kills spread across separate renewals must not count as a clear"
    );

    // Finishing the remaining 2 members in this same visit records cleared_ice_vault once,
    // before any hideout quest is accepted.
    for &(entity, id, _) in &renewed {
        if first_half.contains(&id) {
            defeat_entity(app, entity);
        }
    }
    step_until(app, 30, |world| {
        world.resource::<QuestJournal>().has_fact(CLEARED_ICE_VAULT)
    });
}

fn assert_clear_survives_renewal_reload_and_keeps_independent_clocks(app: &mut App, tent: Vec3) {
    // Leave the vault; sleep 1 day, then kill an unrelated Nivalis Basin worm so Basin's
    // quiet-days clock resets while Ice Vault's clock keeps advancing independently.
    cross(app, AreaId::IceVault, EXIT_PORTAL, AreaId::NivalisBasin);
    let vault_last_kill_day = app
        .world()
        .resource::<RespawnClock>()
        .last_kill(AreaId::IceVault)
        .expect("Ice Vault recorded its kill day");
    sleep_through_menu(
        app,
        tent,
        STARTING_TENT_BED.as_str(),
        SleepMenuChoice::Sleep,
    );
    let worm = encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    defeat_entity(app, worm);
    let basin_last_kill_day = app
        .world()
        .resource::<RespawnClock>()
        .last_kill(AreaId::NivalisBasin)
        .expect("Basin recorded its own kill day");
    assert!(
        basin_last_kill_day > vault_last_kill_day,
        "unrelated Basin kills advance Basin's clock without resetting Ice Vault's clock"
    );
    assert_eq!(
        app.world()
            .resource::<RespawnClock>()
            .last_kill(AreaId::IceVault),
        Some(vault_last_kill_day),
        "Basin kill leaves Ice Vault's clock untouched"
    );

    // Sleep the remaining days for Ice Vault to renew, saving on the final night.
    for remaining in (0..(RESPAWN_DAYS - 1)).rev() {
        let choice = if remaining == 0 {
            SleepMenuChoice::SleepAndSave
        } else {
            SleepMenuChoice::Sleep
        };
        sleep_through_menu(app, tent, STARTING_TENT_BED.as_str(), choice);
    }
    // Basin's worm is still dead because Basin had 1 fewer quiet day than Ice Vault.
    let worm_after = encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    assert!(
        app.world().get::<Dead>(worm_after).is_some(),
        "Nivalis Basin keeps its own independent renewal clock"
    );

    // Reload from the saved checkpoint: cleared_ice_vault survives and a fresh hostile
    // squad can be fought again inside the Ice Vault.
    reload(app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(CLEARED_ICE_VAULT),
        "cleared_ice_vault survives renewal, save, and reload"
    );
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(ICE_VAULT_GROUP),
        "reloaded Ice Vault alarm starts calm until sighted"
    );
    cross(app, AreaId::NivalisBasin, ENTRANCE_PORTAL, AreaId::IceVault);
    let (expected_total, _, _) = expected_vault_squad_counts(app.world());
    let post_reload = vault_squad(app.world_mut());
    assert_eq!(post_reload.len(), expected_total);
    assert!(
        post_reload.iter().all(|(_, _, dead)| !dead),
        "reloaded Ice Vault holds a fresh living squad"
    );
    // Sighting them again makes them hostile and fightable.
    let corridor_spot = area_point(app.world(), AreaId::IceVault, EAST_CORRIDOR + Vec3::Y * 1.0);
    place_player(app, corridor_spot);
    step_until(app, 120, |world| {
        world.resource::<Hostility>().is_hostile(ICE_VAULT_GROUP)
    });
}
