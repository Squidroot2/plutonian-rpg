use super::*;
use crate::{
    BASIN_PATROL_GROUP, HUNTING_CAMP_GROUP,
    test_support::{
        append_entry, read_shipped, read_shipped_text, test_enemies, test_items, test_npcs,
        test_placements,
    },
};

fn test_areas() -> Areas {
    read_shipped()
}

const DRY_HUSHCAP: &str = r#"
    (
        id: "dry_hushcap",
        level: 2,
        name: "Dry hushcap",
        health: 42,
        xp: 45,
        behavior: Hushcap(
            spit: (
                sight_m: 8.0,
                windup_seconds: 0.85,
                recovery_seconds: 1.25,
                speed_mps: 9.0,
                travel_m: 10.0,
                radius_m: 0.14,
                damage: 24,
                muzzle: (0.0, 1.01, 0.56),
            ),
        ),
    ),
"#;

fn route_with(stops: Vec<NpcRouteStopDefinition>, start_stop: usize) -> NpcRouteDefinition {
    NpcRouteDefinition {
        id: NpcRouteId::new("test_rounds"),
        area: AreaId::NivalisBasin,
        start_stop,
        stops,
    }
}

fn point(
    position_local: [f32; 2],
    facing_xz: [f32; 2],
    pause_seconds: f32,
) -> NpcRouteStopDefinition {
    NpcRouteStopDefinition::Point {
        position_local,
        facing_xz,
        pause_seconds,
    }
}

/// The full validation a catalog load runs over placements.
fn rejection(placements: &Placements, npcs: &Npcs) -> String {
    placements
        .validate(test_items(), test_enemies(), npcs)
        .and_then(|()| placements.validate_area_references(&test_areas()))
        .expect_err("invalid placements must fail validation")
}

#[test]
fn broken_placement_references_name_the_record_and_field() {
    fn npc_placement(id: &str, npc: NpcId, area: AreaId) -> NpcPlacement {
        NpcPlacement {
            id: ContentId::new(id),
            npc,
            area,
            position_local: [0.0, 0.0, 0.0],
            facing_xz: [0.0, 1.0],
            interaction_height_m: default_speaker_height(),
        }
    }
    let cases: [(fn(&mut Placements), &[&str]); 7] = [
        (
            |placements| {
                let mut entry = placements
                    .encounters
                    .iter()
                    .find(|entry| entry.defense_group.is_some())
                    .expect("a Clan encounter ships")
                    .clone();
                entry.id = ContentId::new("extra_camp");
                entry.speaker = None;
                entry.defense_group = Some(ContentId::new("no_such_group"));
                placements.encounters.push(entry);
            },
            &["extra_camp", "field defense_group", "no_such_group"],
        ),
        (
            |placements| {
                placements.pickups.push(PickupPlacement {
                    id: ContentId::new("extra_cache"),
                    area: AreaId::NivalisBasin,
                    position_local: [0.0, 0.0, 0.0],
                    stack: Pickup {
                        item: ItemKind::parse("missing_pike").expect("a valid key"),
                        quantity: 1,
                    },
                    renews: false,
                });
            },
            &["missing_pike"],
        ),
        (
            |placements| {
                let mut entry = placements.encounters[0].clone();
                entry.id = ContentId::new("extra_bad");
                entry.enemy = ContentId::new("no_such_enemy");
                placements.encounters.push(entry);
            },
            &["extra_bad", "field enemy", "no_such_enemy"],
        ),
        (
            |placements| {
                placements.npc_placements.push(npc_placement(
                    "qm_post",
                    NpcId::new("ghost"),
                    AreaId::NivalisBasin,
                ));
            },
            &["qm_post", "unknown NPC ghost"],
        ),
        (
            |placements| {
                placements.npc_placements.push(npc_placement(
                    "sella_dup",
                    NpcId::new("sella"),
                    AreaId::NivalisBasin,
                ));
            },
            &["sella_dup", "civilian", "sella"],
        ),
        (
            |placements| {
                placements.npc_placements.push(npc_placement(
                    "ilo_dup",
                    NpcId::Ilo,
                    AreaId::OldRelay,
                ));
            },
            &["ilo_dup", "field area", "ilo"],
        ),
        (
            |placements| {
                placements.npc_placements.push(npc_placement(
                    "nemi_dup",
                    NpcId::Nemi,
                    AreaId::NivalisBasin,
                ));
            },
            &["nemi_dup", "dedicated mechanic", "nemi"],
        ),
    ];
    for (mutate, expected) in cases {
        let mut placements = test_placements().clone();
        mutate(&mut placements);
        let error = rejection(&placements, &test_npcs());
        for needle in expected {
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }
}

#[test]
fn invalid_guard_posts_are_rejected_naming_the_post() {
    fn post(placements: &mut Placements, post: GuardPost) -> &mut GuardPostPlacement {
        placements
            .guard_posts
            .iter_mut()
            .find(|entry| entry.id == post.key())
            .expect("both posts ship")
    }
    let cases: [(fn(&mut Placements), &str, &str); 7] = [
        (
            |placements| {
                placements
                    .guard_posts
                    .retain(|entry| entry.id != GuardPost::East.key());
            },
            "guard_east",
            "Missing",
        ),
        (
            |placements| {
                let duplicate = post(placements, GuardPost::West).clone();
                placements.guard_posts.push(duplicate);
            },
            "guard_west",
            "Duplicate encounter",
        ),
        (
            |placements| {
                let mut entry = placements.encounters[0].clone();
                entry.id = GuardPost::West.key();
                placements.encounters.push(entry);
            },
            "guard_west",
            "Duplicate encounter",
        ),
        (
            |placements| {
                let west = post(placements, GuardPost::West).npc;
                post(placements, GuardPost::East).npc = west;
            },
            "guard_east",
            "repeats guard assignment",
        ),
        (
            |placements| post(placements, GuardPost::East).npc = NpcId::new("missing_guard"),
            "guard_east",
            "missing_guard",
        ),
        (
            |placements| post(placements, GuardPost::West).facing_xz = [f32::INFINITY, 0.0],
            "guard_west",
            "facing_xz",
        ),
        (
            |placements| post(placements, GuardPost::East).consequential = false,
            "guard_east",
            "must set consequential: true",
        ),
    ];
    for (mutate, entry, reason) in cases {
        let mut placements = test_placements().clone();
        mutate(&mut placements);
        let error = rejection(&placements, &test_npcs());
        assert!(error.contains(entry) && error.contains(reason), "{error}");
    }

    // A guard is spawned only by a post, so an unposted one never appears.
    let npcs: Npcs = ron::from_str(&append_entry(
        &plutonian_content::test_support::read_shipped_text::<Npcs>(),
        r#"(id: "relief", name: "Relief", role: guard, attributes: (vitality: 15, strength: 98),
            equipment: [(slot: MainHand, item: "guard_polearm")]),"#,
    ))
    .expect("an extra guard parses");
    let error = rejection(test_placements(), &npcs);
    for needle in ["relief", "no guard post"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}

#[test]
fn encounter_speaker_validation_rejects_invalid_configurations() {
    let mut placements = test_placements().clone();
    let valid_camp = |id: &str, speaker: &str| PlacedEncounter {
        id: ContentId::new(id),
        enemy: EnemyArchetype::ClanCaster.id(),
        area: AreaId::ClaraAbbey,
        position_local: [0.0, 0.0, 0.0],
        yaw_degrees: 0.0,
        consequential: true,
        chamber: None,
        defense_group: Some(HUNTING_CAMP_GROUP.id),
        speaker: Some(NpcId::new(speaker)),
    };
    let cases = [
        (
            "non_clan",
            PlacedEncounter {
                id: ContentId::new("test_speaker_worm"),
                enemy: EnemyArchetype::Worm.id(),
                area: AreaId::NivalisBasin,
                position_local: [0.0, 0.0, 0.0],
                yaw_degrees: 0.0,
                consequential: true,
                chamber: None,
                defense_group: None,
                speaker: Some(NpcId::new("test_worm_speaker")),
            },
            "only Clan encounters",
        ),
        (
            "disposable_clan",
            PlacedEncounter {
                consequential: false,
                ..valid_camp("test_speaker_disposable", "test_disposable_speaker")
            },
            "does not match this placement's Disposable classification",
        ),
        (
            "engage_on_sight_patrol",
            PlacedEncounter {
                area: AreaId::NivalisBasin,
                consequential: false,
                defense_group: Some(BASIN_PATROL_GROUP.id),
                ..valid_camp("test_speaker_patrol", "test_patrol_speaker")
            },
            "only consequential story camps",
        ),
        (
            "npc_collision",
            valid_camp("test_speaker_collision", NpcId::Nemi.key()),
            "collides with an NPC catalog entry",
        ),
        (
            "duplicate_speaker",
            valid_camp("test_speaker_duplicate", "clara_camp_leader"),
            "repeats speaker profile",
        ),
    ];
    let items = test_items();
    let enemies = test_enemies();
    let npcs = test_npcs();
    for (name, entry, expected) in cases {
        let mut candidate = placements.clone();
        candidate.encounters_mut().push(entry);
        let error = candidate
            .validate(items, enemies, &npcs)
            .expect_err(&format!("{name} must fail validation"));
        assert!(
            error.contains(expected),
            "{name}: expected {expected:?} in {error:?}"
        );
    }
    placements.encounters_mut().push(PlacedEncounter {
        id: ContentId::new("test_speaker_aggro_consequential"),
        enemy: EnemyArchetype::ClanCaster.id(),
        area: AreaId::NivalisBasin,
        position_local: [0.0, 0.0, 0.0],
        yaw_degrees: 0.0,
        consequential: true,
        chamber: None,
        defense_group: Some(BASIN_PATROL_GROUP.id),
        speaker: Some(NpcId::new("test_aggro_speaker")),
    });
    assert!(placements.validate(items, enemies, &npcs).is_err());
}

#[test]
fn unusable_patrol_definitions_are_rejected_naming_the_route_and_field() {
    let home = NpcRouteStopDefinition::Home { pause_seconds: 1.0 };
    let good_point = point([1.0, 2.0], [1.0, 0.0], 1.0);
    let cases: Vec<(&str, Vec<NpcRouteDefinition>, &[&str])> = vec![
        (
            "a duplicate route ID",
            vec![route_with(vec![home], 0), route_with(vec![home], 0)],
            &["Duplicate patrol route ID test_rounds"],
        ),
        (
            "no stops",
            vec![route_with(vec![], 0)],
            &["test_rounds", "field stops"],
        ),
        (
            "a start stop outside the list",
            vec![route_with(vec![good_point], 1)],
            &["test_rounds", "field start_stop"],
        ),
        (
            "two home stops",
            vec![route_with(vec![home, home], 0)],
            &["test_rounds", "home stops"],
        ),
        (
            "a zero facing",
            vec![route_with(vec![point([1.0, 2.0], [0.0, 0.0], 1.0)], 0)],
            &["test_rounds", "stops[0]", "facing"],
        ),
        (
            "a non-finite position",
            vec![route_with(
                vec![point([f32::INFINITY, 2.0], [1.0, 0.0], 1.0)],
                0,
            )],
            &["test_rounds", "stops[0]", "finite"],
        ),
        (
            "a negative pause",
            vec![route_with(
                vec![NpcRouteStopDefinition::Home {
                    pause_seconds: -1.0,
                }],
                0,
            )],
            &["test_rounds", "pause_seconds"],
        ),
        (
            "a NaN pause",
            vec![route_with(vec![point([1.0, 2.0], [1.0, 0.0], f32::NAN)], 0)],
            &["test_rounds", "pause_seconds"],
        ),
    ];
    for (label, routes, needles) in cases {
        let mut placements = test_placements().clone();
        *placements.npc_routes_mut() = routes;
        let error = placements
            .validate(test_items(), test_enemies(), &test_npcs())
            .expect_err("an unusable patrol definition must be rejected");
        for needle in needles {
            assert!(
                error.contains(needle),
                "{label} must name {needle}: {error}"
            );
        }
    }
}

#[test]
fn placements_in_an_unknown_area_are_rejected_naming_the_record_and_field() {
    let areas = test_areas();
    let nowhere = AreaId::new("no_such_area");
    let cases: [(fn(&mut Placements, AreaId), &str); 4] = [
        (
            |placements, area| placements.pickups[0].area = area,
            "Pickup",
        ),
        (
            |placements, area| placements.encounters[0].area = area,
            "Encounter",
        ),
        (
            |placements, area| placements.npc_placements[0].area = area,
            "NPC placement",
        ),
        (
            |placements, area| placements.npc_routes[0].area = area,
            "Patrol route",
        ),
    ];
    for (mutate, record) in cases {
        let mut placements = test_placements().clone();
        mutate(&mut placements, nowhere);
        let error = placements
            .validate_area_references(&areas)
            .expect_err("an unknown Area must be rejected");
        for needle in [record, "field area", "no_such_area"] {
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }
}

#[test]
fn placed_translations_that_overflow_name_the_record_and_field() {
    let mut areas = test_areas();
    for area in &mut areas.areas {
        area.origin = [f32::MAX; 3];
    }
    let mut placements = test_placements().clone();
    // Pickups are translated first and would report before the NPC records.
    placements.pickups.clear();

    let mut posts = placements.clone();
    let post = &mut posts.guard_posts_mut()[0];
    post.position_local = [f32::MAX; 3];
    let id = post.id;
    let error = posts
        .validate_area_references(&areas)
        .expect_err("an overflowing guard post must be rejected");
    for needle in [id.as_str(), "field position_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    let mut homes = placements.clone();
    homes.npc_placements[0].position_local = [f32::MAX; 3];
    let id = homes.npc_placements[0].id;
    let error = homes
        .validate_area_references(&areas)
        .expect_err("an overflowing home must be rejected");
    for needle in [id.as_str(), "field position_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    placements.npc_placements.clear();
    placements.npc_routes = vec![route_with(
        vec![
            NpcRouteStopDefinition::Home { pause_seconds: 1.0 },
            point([f32::MAX; 2], [1.0, 0.0], 1.0),
        ],
        0,
    )];
    let error = placements
        .validate_area_references(&areas)
        .expect_err("an overflowing patrol point must be rejected");
    for needle in ["test_rounds", "stops[1].position_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}

#[test]
fn placements_without_a_person_a_mechanic_needs_are_rejected() {
    for npc in [NpcId::Innkeeper, NpcId::Ilo] {
        let mut placements = test_placements().clone();
        let placed = placements.npc_placements_mut();
        let before = placed.len();
        placed.retain(|entry| entry.npc != npc);
        assert_eq!(placed.len(), before - 1, "the catalog places {npc}");
        let error = rejection(&placements, &test_npcs());
        assert!(error.contains(&npc.to_string()), "{error}");
    }
}

#[test]
fn hushcap_placements_without_mycelium_are_rejected() {
    let file = append_entry(&read_shipped_text::<Enemies>(), DRY_HUSHCAP);
    let enemies: Enemies = ron::from_str(&file).expect("variant enemies parse");
    enemies
        .validate(test_items())
        .expect("dry hushcap definition validates");
    let mut placements = test_placements().clone();
    let entry = &mut placements.encounters_mut()[0];
    entry.enemy = ContentId::new("dry_hushcap");
    entry.defense_group = None;
    entry.speaker = None;
    entry.chamber = None;
    let id = entry.id;
    let error = placements
        .validate(test_items(), &enemies, &test_npcs())
        .expect_err("a hushcap placement without mycelium loot must fail");
    assert!(error.contains(id.as_str()), "{error}");
    assert!(error.contains("field enemy"), "{error}");
}

#[test]
fn invalid_sawjaw_chambers_and_placements_are_rejected() {
    let cases: [(&str, fn(&mut Placements), &[&str]); 12] = [
        (
            "sawjaw missing chamber",
            |placements| {
                placements
                    .encounters_mut()
                    .iter_mut()
                    .find(|entry| entry.id == ContentId::new("bat_cave_west_sawjaw"))
                    .expect("west sawjaw")
                    .chamber = None;
            },
            &["bat_cave_west_sawjaw", "missing a chamber"],
        ),
        (
            "sawjaw unknown chamber",
            |placements| {
                placements
                    .encounters_mut()
                    .iter_mut()
                    .find(|entry| entry.id == ContentId::new("bat_cave_west_sawjaw"))
                    .expect("west sawjaw")
                    .chamber = Some(ContentId::new("missing_chamber"));
            },
            &["bat_cave_west_sawjaw", "missing_chamber"],
        ),
        (
            "sawjaw position outside chamber",
            |placements| {
                let min_x = placements.sawjaw_chambers()[0].chamber_local.min[0];
                placements
                    .encounters_mut()
                    .iter_mut()
                    .find(|entry| entry.id == ContentId::new("bat_cave_west_sawjaw"))
                    .expect("west sawjaw")
                    .position_local[0] = min_x - 5.0;
            },
            &["bat_cave_west_sawjaw", "outside chamber", "bat_cave"],
        ),
        (
            "sawjaw roosting in another Area's chamber",
            |placements| {
                placements.sawjaw_chambers_mut()[0].area = AreaId::OldRelay;
            },
            &["bat_cave_west_sawjaw", "bat_cave", "owned by"],
        ),
        (
            "non-sawjaw sets chamber",
            |placements| {
                placements
                    .encounters_mut()
                    .iter_mut()
                    .find(|entry| entry.id == ContentId::new("near_trail_worm"))
                    .expect("near trail worm")
                    .chamber = Some(ContentId::new("bat_cave"));
            },
            &["near_trail_worm", "only valid for Sawjaw"],
        ),
        (
            "duplicate chamber id",
            |placements| {
                let duplicate = placements.sawjaw_chambers()[0];
                placements.sawjaw_chambers_mut().push(duplicate);
            },
            &["bat_cave", "Duplicate Sawjaw chamber"],
        ),
        (
            "inverted chamber footprint",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.chamber_local.min[0] = entry.chamber_local.max[0];
            },
            &["bat_cave", "chamber_local.min < chamber_local.max"],
        ),
        (
            "inverted flight footprint",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.flight_xz_local.min[1] = entry.flight_xz_local.max[1];
            },
            &["bat_cave", "flight_xz_local.min < flight_xz_local.max"],
        ),
        (
            "flight_xz outside chamber",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.flight_xz_local.max[0] = entry.chamber_local.max[0] + 1.0;
            },
            &["bat_cave", "within chamber_local"],
        ),
        (
            "floor_y not below min_y",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.floor_y_local = entry.min_y_local;
            },
            &["bat_cave", "floor_y_local", "min_y_local"],
        ),
        (
            "min_y not below max_y",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.min_y_local = entry.max_y_local;
            },
            &["bat_cave", "min_y_local", "max_y_local"],
        ),
        (
            "non-finite bound",
            |placements| {
                placements.sawjaw_chambers_mut()[0].max_y_local = f32::NAN;
            },
            &["bat_cave", "max_y_local", "finite"],
        ),
    ];

    for (name, mutate, expected) in cases {
        let mut placements = test_placements().clone();
        mutate(&mut placements);
        let error = rejection(&placements, &test_npcs());
        for needle in expected {
            assert!(
                error.contains(needle),
                "{name}: expected {needle:?} in {error}"
            );
        }
    }
}

#[test]
fn sawjaw_limits_that_collapse_in_world_space_are_rejected() {
    let mut placements = test_placements().clone();
    // Ordered locally, but indistinct once rounded at the Relay's depth.
    let mut unused = placements.sawjaw_chambers()[0];
    unused.id = ContentId::new("collapsed_chamber");
    unused.area = AreaId::OldRelay;
    unused.max_y_local = unused.min_y_local.next_up();
    placements.sawjaw_chambers_mut().push(unused);
    let error = rejection(&placements, &test_npcs());
    for needle in [
        "collapsed_chamber",
        "world bounds",
        "min_y_local",
        "max_y_local",
    ] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}

#[test]
fn unused_sawjaw_chamber_with_an_unknown_area_is_rejected() {
    let mut placements = test_placements().clone();
    let mut unused = placements.sawjaw_chambers()[0];
    unused.id = ContentId::new("unused_chamber");
    unused.area = AreaId::new("missing_area");
    placements.sawjaw_chambers_mut().push(unused);
    let error = placements
        .validate_area_references(&test_areas())
        .expect_err("unknown owner must be rejected");
    for needle in ["unused_chamber", "missing_area"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}

#[test]
fn coordinate_validation_names_the_nested_field() {
    // A pickup's non-finite position is reported on its own, standalone.
    let mut placements = test_placements().clone();
    placements.pickups[0].position_local[0] = f32::NAN;
    let id = placements.pickups[0].id;
    let error = rejection(&placements, &test_npcs());
    for needle in [id.as_str(), "position_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    // An encounter's bad yaw is distinguished from a bad position.
    let mut placements = test_placements().clone();
    placements.encounters[0].yaw_degrees = f32::NAN;
    let id = placements.encounters[0].id;
    let error = rejection(&placements, &test_npcs());
    for needle in [id.as_str(), "yaw_degrees"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
    assert!(!error.contains("position_local"), "{error}");

    let mut placements = test_placements().clone();
    placements.encounters[0].position_local[0] = f32::NAN;
    let id = placements.encounters[0].id;
    let error = rejection(&placements, &test_npcs());
    for needle in [id.as_str(), "position_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
    assert!(!error.contains("yaw_degrees"), "{error}");

    // Guard posts and NPC placements name position_local standalone.
    let mut placements = test_placements().clone();
    placements.guard_posts_mut()[0].position_local[1] = f32::INFINITY;
    let id = placements.guard_posts_mut()[0].id;
    let error = rejection(&placements, &test_npcs());
    for needle in [id.as_str(), "position_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    let mut placements = test_placements().clone();
    placements.npc_placements[0].position_local[2] = f32::NAN;
    let id = placements.npc_placements[0].id;
    let error = rejection(&placements, &test_npcs());
    for needle in [id.as_str(), "position_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    // A patrol point beyond the first stop uses its zero-based index.
    let mut placements = test_placements().clone();
    *placements.npc_routes_mut() = vec![route_with(
        vec![
            NpcRouteStopDefinition::Home { pause_seconds: 1.0 },
            point([f32::NAN, 0.0], [1.0, 0.0], 1.0),
        ],
        0,
    )];
    let error = rejection(&placements, &test_npcs());
    for needle in ["test_rounds", "stops[1].position_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    // Sawjaw chambers name the failing corner or height standalone.
    let mut placements = test_placements().clone();
    placements.sawjaw_chambers_mut()[0].chamber_local.min[0] = f32::NAN;
    let id = placements.sawjaw_chambers_mut()[0].id;
    let error = rejection(&placements, &test_npcs());
    for needle in [id.as_str(), "chamber_local.min"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    let mut placements = test_placements().clone();
    placements.sawjaw_chambers_mut()[0].floor_y_local = f32::NAN;
    let id = placements.sawjaw_chambers_mut()[0].id;
    let error = rejection(&placements, &test_npcs());
    for needle in [id.as_str(), "floor_y_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    // Resolve names a corner or height whose finite inputs overflow.
    let mut areas = test_areas();
    for area in &mut areas.areas {
        area.origin = [f32::MAX; 3];
    }
    let mut chamber = test_placements().sawjaw_chambers()[0];
    chamber.chamber_local.min = [f32::MAX, f32::MAX];
    let error = chamber
        .resolve(&areas)
        .expect_err("overflowing chamber corner must be rejected");
    for needle in [chamber.id.as_str(), "chamber_local.min"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    let mut chamber = test_placements().sawjaw_chambers()[0];
    chamber.chamber_local = Footprint {
        min: [0.0, 0.0],
        max: [1.0, 1.0],
    };
    chamber.flight_xz_local = chamber.chamber_local;
    chamber.min_y_local = f32::MAX;
    chamber.max_y_local = f32::MAX;
    chamber.floor_y_local = 0.0;
    let error = chamber
        .resolve(&areas)
        .expect_err("overflowing chamber height must be rejected");
    for needle in [chamber.id.as_str(), "min_y_local"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}

#[test]
fn bad_starter_stock_is_rejected_naming_the_chest_and_field() {
    let cases: [(fn(&mut Placements), &[&str]); 3] = [
        (
            |placements| {
                let duplicate = placements.starter_stock[0].clone();
                placements.starter_stock.push(duplicate);
            },
            &["Duplicate starter stock", "starter_stock.chest"],
        ),
        (
            |placements| {
                placements.starter_stock.pop();
            },
            &["Starter stock must list"],
        ),
        (
            |placements| {
                placements.starter_stock[0].stacks = vec![Pickup {
                    item: ItemKind::CellarKey,
                    quantity: 1,
                }];
            },
            &["Lamp chest", "field stacks[0].item", "cellar_key"],
        ),
    ];
    for (mutate, expected) in cases {
        let mut placements = test_placements().clone();
        mutate(&mut placements);
        let error = rejection(&placements, &test_npcs());
        for needle in expected {
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }
}
