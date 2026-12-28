use super::common::*;

#[test]
fn confirmed_perk_ranks_round_trip_including_after_catalog_reordering() {
    use crate::skills::SkillModifiers;

    let catalog = crate::content::test_skills();
    let reordered = reordered_skills(catalog);
    let footwork = ContentId::new("footwork");
    let wide_sweep = ContentId::new("wide_sweep");

    // Fresh player starts with no learned ranks, zero balance, and no modifiers.
    let mut fresh_world = World::new();
    let fresh = fresh_world.spawn((
        Player::default(),
        SavedProgress::default().player_components(Meal::default(), catalog),
    ));
    assert_eq!(fresh.get::<SkillRanks>(), Some(&SkillRanks::default()));
    assert_eq!(
        fresh.get::<SkillModifiers>(),
        Some(&SkillModifiers::default())
    );
    assert_eq!(
        fresh
            .get::<CharacterProgress>()
            .expect("fresh progress")
            .skill_unspent,
        0
    );

    let partly_spent = SkillRanks::default()
        .with_rank(footwork, 1)
        .with_rank(wide_sweep, 1);
    let cases = [
        (
            partly_spent.clone(),
            serde_json::json!({"footwork": 1, "wide_sweep": 1}),
            1u32,
        ),
        (SkillRanks::default(), serde_json::json!({}), 3u32),
    ];
    for (skills, expected_json, expected_balance) in cases {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        let progress = CharacterProgress {
            level: crate::level::Level::new(6).expect("valid test level"),
            unspent: 5,
            skill_unspent: expected_balance,
            granted_skill_points: 0,
        };
        let ranks = attribute_ranks_meeting(catalog, &skills);
        world
            .entity_mut(player)
            .insert((ranks.clone(), progress, Experience(0), skills.clone()));
        interact_with(&mut world, bed);
        let file = dir.path();
        assert_progression_json_shape(&file, expected_json);

        for candidate in [catalog, &reordered] {
            let mut slot = SaveSlot::open(Some(dir.0.clone()));
            let mut run = RunSave::default();
            assert!(slot.load_into(
                0,
                &mut run,
                SaveCatalogs {
                    items: test_items(),
                    shops: crate::content::test_shops(),
                    npcs: &crate::content::test_npcs(),
                    placements: test_placements(),
                    powers: test_powers(),
                    recipes: test_recipes(),
                    skills: candidate,
                },
            ));
            let loaded = run.checkpoint().expect("loaded checkpoint");
            assert_eq!(loaded.progression.skill_ranks(), skills);
            assert_eq!(loaded.progression.skill_balance(), expected_balance);

            let mut check = World::new();
            let restored = check.spawn((
                Player::default(),
                loaded.progression.player_components(loaded.meal, candidate),
            ));
            let expected_modifiers =
                SkillModifiers::derive(catalog, &skills).expect("valid modifiers");
            assert_eq!(restored.get::<SkillRanks>(), Some(&skills));
            assert_eq!(restored.get::<SkillModifiers>(), Some(&expected_modifiers));
            assert_eq!(
                restored
                    .get::<CharacterProgress>()
                    .expect("restored progress")
                    .skill_unspent,
                expected_balance
            );
        }
    }
}

#[test]
fn invalid_skill_builds_reject_checkpoint_without_editing_file_or_live_state() {
    use crate::skills::SkillModifiers;

    let catalog = crate::content::test_skills();
    let footwork = ContentId::new("footwork");
    let battlemage = ContentId::new("battlemage");
    let footwork_def = catalog.get(footwork).expect("footwork exists");
    let footwork_over_cap = u8::try_from(footwork_def.max_rank() + 1).expect("cap fits in u8");
    let footwork_req = footwork_def.ranks[0].requirements[0];
    let baseline_skills = SkillRanks::default().with_rank(footwork, 1);
    let baseline_progress = CharacterProgress {
        level: crate::level::Level::new(4).expect("valid level"),
        unspent: 2,
        // Two earned points, one spent on the baseline rank.
        skill_unspent: 1,
        granted_skill_points: 0,
    };
    let baseline_ranks = attribute_ranks_meeting(catalog, &baseline_skills);
    let baseline_mods =
        SkillModifiers::derive(catalog, &baseline_skills).expect("baseline modifiers");

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.entity_mut(player).insert((
        baseline_ranks.clone(),
        baseline_progress,
        Experience(0),
        baseline_skills.clone(),
        baseline_mods.clone(),
    ));
    interact_with(&mut world, bed);
    let baseline_checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("baseline checkpoint")
        .clone();

    let mut unknown = baseline_checkpoint.clone();
    unknown.progression = SavedProgress::capture(
        &baseline_ranks,
        baseline_progress,
        &SkillRanks::default().with_rank(ContentId::new("removed_perk"), 1),
    );
    let mut over_cap = baseline_checkpoint.clone();
    over_cap.progression = SavedProgress::capture(
        &baseline_ranks,
        baseline_progress,
        &SkillRanks::default().with_rank(footwork, footwork_over_cap),
    );
    let mut unmet = baseline_checkpoint.clone();
    unmet.progression = SavedProgress::capture(
        &baseline_ranks
            .clone()
            .with_rank(footwork_req.attribute, footwork_req.minimum - 1),
        baseline_progress,
        &baseline_skills,
    );
    let bm_skills = SkillRanks::default().with_rank(battlemage, 1);
    let mut disconnected = baseline_checkpoint.clone();
    disconnected.progression = SavedProgress::capture(
        &attribute_ranks_meeting(catalog, &bm_skills),
        baseline_progress,
        &bm_skills,
    );
    let overspent_skills = SkillRanks::default().with_rank(footwork, 2);
    let mut overspent = baseline_checkpoint.clone();
    overspent.progression = SavedProgress::capture(
        &attribute_ranks_meeting(catalog, &overspent_skills),
        CharacterProgress {
            level: crate::level::Level::new(2).expect("valid level"),
            unspent: 0,
            skill_unspent: 0,
            granted_skill_points: 0,
        },
        &overspent_skills,
    );
    // A pool inflated by one point without a recorded grant no longer
    // accounts for the earned total, so the same validation that rejects
    // overspent builds rejects the tampered pool.
    let mut inflated_pool = baseline_checkpoint.clone();
    let mut inflated_progress = baseline_progress;
    inflated_progress.skill_unspent += 1;
    inflated_pool.progression =
        SavedProgress::capture(&baseline_ranks, inflated_progress, &baseline_skills);

    assert_bypassed_builds_load(
        &world,
        &[("unmet-attr", unmet), ("disconnected", disconnected)],
    );

    let cases: [(&str, Option<(&str, u8)>, Snapshot, Option<&str>); 6] = [
        (
            "bad-id",
            Some(("Bad ID", 1)),
            baseline_checkpoint.clone(),
            None,
        ),
        ("unknown", None, unknown, Some("unknown skill removed_perk")),
        (
            "zero-rank",
            Some(("footwork", 0)),
            baseline_checkpoint.clone(),
            None,
        ),
        ("over-cap", None, over_cap, Some("exceeds its cap")),
        ("overspent", None, overspent, Some("spent 2 skill points")),
        (
            "inflated-pool",
            None,
            inflated_pool,
            Some("does not account for"),
        ),
    ];
    for (label, raw_wire, snapshot, expected_error) in cases {
        let bad_dir = TestDirectory::new();
        let bad_path = bad_dir.0.join(format!("{label}.save"));
        if let Some((raw_id, rank)) = raw_wire {
            write_raw_skill_save(&bad_path, &snapshot, raw_id, rank);
        } else {
            write_save(&bad_path, &snapshot).expect("write invalid skill checkpoint");
        }
        let before = fs::read(&bad_path).expect("read invalid file before load");
        let mut slot = SaveSlot::open(Some(bad_dir.0.clone()));
        let mut run = RunSave(world.resource::<RunSave>().0.clone());
        assert!(
            !slot.load_into(
                0,
                &mut run,
                SaveCatalogs {
                    items: test_items(),
                    shops: crate::content::test_shops(),
                    npcs: &crate::content::test_npcs(),
                    placements: test_placements(),
                    powers: test_powers(),
                    recipes: test_recipes(),
                    skills: catalog,
                },
            ),
            "{label} must be rejected"
        );
        if let Some(expected) = expected_error {
            let error = slot.error().expect("catalog rejection error");
            assert!(error.contains(expected), "{label}: {error}");
        } else {
            assert!(slot.entries[0].name.is_none(), "{label} is unreadable");
        }
        assert_eq!(fs::read(&bad_path).expect("invalid file untouched"), before);
        assert_eq!(
            run.checkpoint().expect("baseline retained").progression,
            baseline_checkpoint.progression
        );
        assert_eq!(world.get::<SkillRanks>(player), Some(&baseline_skills));
        assert_eq!(world.get::<SkillModifiers>(player), Some(&baseline_mods));
    }

    assert_saving_invalid_live_build_is_refused(
        &mut world,
        bed,
        player,
        SkillRanks::default().with_rank(footwork, 2),
    );
}
