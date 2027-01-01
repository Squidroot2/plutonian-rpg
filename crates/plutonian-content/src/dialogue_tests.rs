use super::*;
use crate::{
    DialogueReferences, FactCatalog, INN_INFESTATION, Locations, Npcs, QuestCatalog, QuestId,
    compose_from_root,
    test_support::{
        TempDataRoot, read_shipped, shipped_data_root, test_items, test_npcs, test_placements,
        test_powers, test_recipes, test_shops, test_skills,
    },
};

fn shipped_catalog() -> DialogueCatalog {
    compose_from_root(&shipped_data_root()).expect("shipped dialogue composes")
}

fn shipped_references() -> DialogueReferences<'static> {
    static FACTS: std::sync::OnceLock<FactCatalog> = std::sync::OnceLock::new();
    static QUESTS: std::sync::OnceLock<QuestCatalog> = std::sync::OnceLock::new();
    static NPCS: std::sync::OnceLock<Npcs> = std::sync::OnceLock::new();
    static LOCATIONS: std::sync::OnceLock<Locations> = std::sync::OnceLock::new();
    DialogueReferences {
        npcs: NPCS.get_or_init(test_npcs),
        shops: test_shops(),
        items: test_items(),
        recipes: test_recipes(),
        skills: test_skills(),
        powers: test_powers(),
        quests: QUESTS.get_or_init(|| {
            compose_from_root(&shipped_data_root()).expect("shipped quests compose")
        }),
        facts: FACTS.get_or_init(|| {
            compose_from_root(&shipped_data_root()).expect("shipped facts compose")
        }),
        locations: LOCATIONS.get_or_init(read_shipped),
        placements: test_placements(),
    }
}

/// Validate the shipped catalogue with one of Nemi's topics replaced.
fn validate_with_topic(authored: &str) -> Result<(), String> {
    let topic = ron::from_str(authored)
        .unwrap_or_else(|error| panic!("fixture topic must parse: {error}\n{authored}"));
    let mut catalog = shipped_catalog();
    profile_mut(&mut catalog, NpcId::Nemi).topics = vec![topic];
    catalog.validate_content()?;
    catalog.validate_references(shipped_references())
}

#[test]
fn invalid_inn_bed_refusals_are_rejected_by_name() {
    let cases: Vec<(&str, Box<dyn Fn(&mut DialogueCatalog)>, &[&str])> = vec![
        (
            "missing fallback",
            Box::new(|catalog: &mut DialogueCatalog| {
                catalog.bed_refusals.pop();
            }),
            &["available fallback"],
        ),
        (
            "refusing fallback",
            Box::new(|catalog: &mut DialogueCatalog| {
                catalog.bed_refusals.last_mut().expect("fallback").outcome =
                    BedRefusalOutcome::Refuse(NoticeId::InnBedTalkToKeeper);
            }),
            &["available fallback"],
        ),
        (
            "unreachable after fallback",
            Box::new(|catalog: &mut DialogueCatalog| {
                let extra = catalog.bed_refusals[0].clone();
                catalog.bed_refusals.push(extra);
            }),
            &["unreachable", "available"],
        ),
        (
            "duplicate refusal ID",
            Box::new(|catalog: &mut DialogueCatalog| {
                catalog.bed_refusals[1].id = catalog.bed_refusals[0].id.clone();
            }),
            &["blank or duplicate"],
        ),
        (
            "unknown keeper",
            Box::new(|catalog: &mut DialogueCatalog| {
                let refusal = catalog
                    .bed_refusals
                    .iter_mut()
                    .find(|refusal| refusal.id == "keeper_gone")
                    .expect("shipped keeper-gone refusal");
                refusal.when = Some(QuestPredicate::NpcDead(NpcId::new("missing_keeper")));
            }),
            &["keeper_gone", "missing_keeper"],
        ),
        (
            "unknown quest",
            Box::new(|catalog: &mut DialogueCatalog| {
                let refusal = catalog
                    .bed_refusals
                    .iter_mut()
                    .find(|refusal| refusal.id == "talk_to_keeper")
                    .expect("shipped talk refusal");
                refusal.when = Some(QuestPredicate::QuestUnstarted(QuestId::new(
                    "missing_quest",
                )));
            }),
            &["talk_to_keeper", "missing_quest"],
        ),
        (
            "objective without a defeat requirement",
            Box::new(|catalog: &mut DialogueCatalog| {
                let refusal = catalog
                    .bed_refusals
                    .iter_mut()
                    .find(|refusal| refusal.id == "return_to_keeper")
                    .expect("shipped return refusal");
                refusal.when = Some(QuestPredicate::Defeated {
                    quest: INN_INFESTATION,
                    objective: "report_keeper".to_owned(),
                });
            }),
            &["return_to_keeper", "report_keeper"],
        ),
    ];
    for (label, mutate, needles) in cases {
        let mut catalog = shipped_catalog();
        mutate(&mut catalog);
        let error = catalog
            .validate_content()
            .and_then(|()| catalog.validate_references(shipped_references()))
            .expect_err("invalid inn bed refusals must be rejected");
        for needle in needles {
            assert!(
                error.contains(needle),
                "{label}: expected {needle:?} in {error}"
            );
        }
    }
}

#[test]
fn shared_predicates_validate_shape_and_references_in_dialogue() {
    let empty = ron::from_str("Predicate(Not(Any([])))").expect("predicate parses");
    let error = validate_conditions(&[empty]).expect_err("content rejects empty Any");
    assert!(error.contains("empty Any or All"), "{error}");

    for (condition, expected) in [
        (r#"Predicate(Not(QuestCompleted("last_light")))"#, None),
        (
            r#"Predicate(All([Not(QuestActive("missing_quest"))]))"#,
            Some(
                "field Predicate.All[0].Not.QuestActive has an invalid quest reference: missing_quest",
            ),
        ),
        (
            r#"Predicate(HasFact("missing_fact"))"#,
            Some("field Predicate.HasFact: Unknown fact missing_fact"),
        ),
        // Mixed dialogue groups check the predicates nested inside them.
        (
            r#"Any([CanTrade, Predicate(HasFact("missing_fact"))])"#,
            Some("field Predicate.HasFact: Unknown fact missing_fact"),
        ),
        (
            "Any([CanTrade, Predicate(All([]))])",
            Some("empty Any or All"),
        ),
    ] {
        let authored =
            format!(r#"(id: "t", label: "Ask", when: [{condition}], reply: Text("Done."))"#);
        let result = validate_with_topic(&authored);
        if let Some(expected) = expected {
            let error = result.expect_err("unknown reference");
            assert!(
                error.contains("nemi/t") && error.contains(expected),
                "{error}"
            );
        } else {
            result.expect("known reference");
        }
    }
}

#[test]
fn shared_checks_and_context_guards_parse_only_where_they_belong() {
    // Shared checks have one spelling in dialogue: inside `Predicate`.
    for retired in [
        r#"QuestActive("last_light")"#,
        r#"QuestComplete("last_light")"#,
        "Occurred(AttackedNemi)",
        r#"Remembered(Greeted("ilo"))"#,
        r#"HasFact("met_ilo")"#,
        r#"LocationDiscovered("inn")"#,
        r#"Defeated(quest: "inn_infestation", objective: "clear_cellar")"#,
        r#"Predicate(QuestComplete("last_light"))"#,
        r#"Not(Predicate(All([QuestComplete("last_light")])))"#,
    ] {
        assert!(
            ron::from_str::<DialogueCondition>(retired).is_err(),
            "{retired}"
        );
    }

    // World rules, the inn bed and quests read `QuestPredicate` alone.
    for context_only in [
        r#"CanStart(quest: "last_light", action: AttackedNemi)"#,
        "Expects(AttackedNemi)",
        r#"CanStartOnFact(quest: "last_light", fact: "met_ilo")"#,
        r#"ExpectsFact("met_ilo")"#,
        "BeaconPowered",
        r#"HasItem(item: "scrap", count: 1)"#,
        r#"UniqueItemIssued("cellar_key")"#,
        r#"CanCarry(item: "scrap", count: 1)"#,
        r#"KnowsPower("heal")"#,
        "OrderRankAtLeast(novice)",
        "Background(mystic)",
        "CanTrade",
        "GuardsHostile",
        r#"Predicate(HasFact("met_ilo"))"#,
    ] {
        for authored in [context_only.to_owned(), format!("All([{context_only}])")] {
            assert!(
                ron::from_str::<QuestPredicate>(&authored).is_err(),
                "{authored}"
            );
        }
    }
}

#[test]
fn malformed_rules_fail_validation_and_name_the_topic() {
    let topic = |when: &str, outcomes: &str| {
        format!(r#"(id: "t", label: "Ask", when: [{when}], reply: Outcomes([{outcomes}]))"#)
    };
    let plain = r#"(id: "done", text: "Done.")"#;
    let applying = |effects: &str| format!(r#"(id: "done", effects: [{effects}], text: "Done.")"#);
    let core = r#"HasItem(item: "beacon_core", count: 1)"#;
    let take_core = applying(r#"TakeItem(item: "beacon_core", count: 1)"#);
    let give_core = applying(r#"EnsureItem(item: "beacon_core", count: 1)"#);
    let give_battery = applying(r#"GiveItem(item: "battery", count: 1)"#);

    for valid in [
        topic(
            r#"Predicate(Not(Remembered(Greeted("ilo")))), Predicate(Not(HasFact("met_ilo")))"#,
            &applying(r#"Emit(Greeted("ilo")), RecordFact("met_ilo")"#),
        ),
        topic("", plain),
        topic(core, &take_core),
        topic(
            &format!("Any([All([CanTrade, {core}]), {core}])"),
            &take_core,
        ),
        topic(r#"CanCarry(item: "beacon_core", count: 1)"#, &give_core),
        topic(r#"CanCarry(item: "battery", count: 1)"#, &give_battery),
    ] {
        assert_eq!(validate_with_topic(&valid), Ok(()), "{valid}");
    }

    let cases = [
        // Shape: a reply is always reachable and always says something.
        (topic("", ""), "at least one outcome"),
        (
            topic("", r#"(id: "a", when: [CanTrade], text: "A.")"#),
            "unconditional final outcome",
        ),
        (
            topic("", &format!(r#"(id: "a", text: "A."), {plain}"#)),
            "unreachable",
        ),
        (
            topic(
                "",
                &format!(r#"(id: "done", when: [CanTrade], text: "A."), {plain}"#),
            ),
            "duplicate outcome",
        ),
        (topic("", r#"(id: "done", text: " ")"#), "blank text"),
        (topic("Not(Any([]))", plain), "empty Any or All"),
        // Safety: an effect that moves items is proved possible first.
        (topic("", &take_core), "without a HasItem"),
        (
            topic(&format!("Not({core})"), &take_core),
            "without a HasItem",
        ),
        (
            topic(&format!("Any([CanTrade, {core}])"), &take_core),
            "without a HasItem",
        ),
        (
            topic(r#"CanCarry(item: "beacon_core", count: 1)"#, &take_core),
            "without a HasItem",
        ),
        (topic("", &give_battery), "without a HasItem"),
        (
            topic(r#"HasItem(item: "battery", count: 1)"#, &give_battery),
            "without a HasItem",
        ),
        (
            topic(
                r#"HasItem(item: "scrap", count: 1)"#,
                &applying(r#"TakeItem(item: "scrap", count: 2)"#),
            ),
            "without a HasItem",
        ),
        (
            topic(
                r#"HasItem(item: "scrap", count: 1)"#,
                &applying(
                    r#"TakeItem(item: "scrap", count: 1), SellItem(item: "scrap", count: 1)"#,
                ),
            ),
            "more than once",
        ),
        (
            topic(r#"HasItem(item: "beacon_core", count: 2)"#, plain),
            "needs a count",
        ),
        // References: every borrowed ID exists and can matter.
        (
            topic(r#"Predicate(QuestActive("no_such_quest"))"#, plain),
            "no_such_quest",
        ),
        (
            topic(
                r#"CanStart(quest: "last_light", action: AttackedNemi)"#,
                plain,
            ),
            "can never hold",
        ),
        (topic("Not(Expects(AttackedNemi))", plain), "can never hold"),
        (
            topic(r#"HasItem(item: "no_such_item", count: 1)"#, plain),
            "no_such_item",
        ),
        (
            topic("", &applying(r#"LearnRecipe("no_such_recipe")"#)),
            "no_such_recipe",
        ),
        (
            topic(
                core,
                &applying(r#"SellItem(item: "beacon_core", count: 1)"#),
            ),
            "no trade value",
        ),
        (
            topic(r#"KnowsPower("no_such_power")"#, plain),
            "no_such_power",
        ),
        (
            topic(r#"Predicate(Remembered(Greeted("missing_npc")))"#, plain),
            "field Predicate.Remembered: Greeted names unknown NPC missing_npc",
        ),
        (
            topic("", &applying(r#"Emit(Greeted("missing_npc"))"#)),
            "effect Emit: Greeted names unknown NPC missing_npc",
        ),
        (
            topic(r#"Predicate(HasFact("missing_fact"))"#, plain),
            "field Predicate.HasFact: Unknown fact missing_fact",
        ),
        (
            topic("", &applying(r#"RecordFact("missing_fact")"#)),
            "effect RecordFact: Unknown fact missing_fact",
        ),
        (topic("OrderRankAtLeast(none)", plain), "always holds"),
        (
            r#"(id: "t", label: "Ask", requires_skill: Some((id: "missing_perk", minimum_rank: 1)), reply: Text("Yes."))"#
                .to_owned(),
            "requires skill: unknown skill missing_perk",
        ),
    ];
    for (authored, expected) in cases {
        let error = validate_with_topic(&authored).expect_err(&authored);
        assert!(
            error.contains("nemi/t") && error.contains(expected),
            "{authored}\nexpected {expected:?}, got: {error}"
        );
    }
}

/// Transfer effects validate against the speaking profile:
/// only the item's initial holder may perform the handover,
/// and a transferable copy moves through no other effect.
/// (`validate_with_topic` authors on Nemi's profile.)
#[test]
fn transfer_effects_validate_the_speaker_as_holder() {
    for (effect, expected) in [
        (
            r#"TransferUniqueItem(item: "cellar_key")"#,
            "held by innkeeper, not by speaker nemi",
        ),
        (
            r#"GiveItem(item: "cellar_key", count: 1)"#,
            "use TransferUniqueItem",
        ),
    ] {
        let authored = format!(
            r#"(id: "t", label: "Ask", when: [CanCarry(item: "cellar_key", count: 1)], reply: Outcomes([(id: "done", effects: [{effect}], text: "Done.")]))"#
        );
        let error = validate_with_topic(&authored).expect_err(effect);
        assert!(error.contains(expected), "{effect}: {error}");
    }
}

#[test]
fn unknown_actions_and_shops_fail_deserialization() {
    for unknown in [
        "when: [Predicate(Occurred(NoSuchAction))],",
        "when: [NoSuchCondition],",
    ] {
        let authored = format!(r#"(id: "t", label: "Ask", {unknown} reply: Text("Yes."))"#);
        assert!(
            ron::from_str::<DialogueTopic>(&authored).is_err(),
            "{authored}"
        );
    }
    let shop = r#"(id: "t", label: "Ask", reply: Outcomes([
        (id: "done", effects: [UnlockShop(nemi)], text: "Done."),
    ]))"#;
    assert!(ron::from_str::<DialogueTopic>(shop).is_err());
    let unknown_shop = r#"(id: "t", label: "Ask", reply: Outcomes([
        (id: "done", effects: [UnlockShop("nemi")], text: "Done."),
    ]))"#;
    let error = validate_with_topic(unknown_shop)
        .expect_err("an NPC key without a matching shop must fail validation");
    assert!(
        error.contains("UnlockShop") && error.contains("unknown shop nemi"),
        "{error}"
    );
}

#[test]
fn duplicate_and_blank_authored_lines_report_their_ids() {
    let mut catalog = shipped_catalog();
    let first = catalog.notices[0].clone();
    catalog.notices.push(first.clone());
    let error = catalog
        .validate_content()
        .expect_err("duplicate notice IDs must fail loading");
    assert!(error.contains(first.id.key()));
    catalog.notices.pop();

    catalog.notices[0].text.clear();
    let blank_id = catalog.notices[0].id;
    let error = catalog
        .validate_content()
        .expect_err("blank notice text must fail loading");
    assert!(error.contains(blank_id.key()));
    catalog.notices[0].text = first.text.clone();

    let malformed: Result<DialogueCatalog, _> =
        ron::from_str("(notices: [(id: \"Not A Notice\", text: \"x\")])");
    let error = malformed.err().expect("malformed notice IDs must fail");
    assert!(error.to_string().contains("Invalid content ID"), "{error}");

    catalog
        .notices
        .retain(|line| line.id != NoticeId::OldRelaySurveyLog);
    let error = catalog
        .validate_content()
        .expect_err("a missing notice must fail loading");
    assert!(error.contains(NoticeId::OldRelaySurveyLog.key()), "{error}");

    let mut catalog = shipped_catalog();
    let nemi = profile_mut(&mut catalog, NpcId::Nemi).clone();
    catalog.profiles.push(nemi);
    let error = catalog
        .validate_content()
        .expect_err("duplicate speaker profiles must fail loading");
    assert!(error.contains("Duplicate") && error.contains("nemi"));

    let mut catalog = shipped_catalog();
    catalog.profiles.retain(|profile| profile.id != NpcId::Vey);
    let error = catalog
        .validate_references(shipped_references())
        .expect_err("a missing speaker profile must fail loading");
    assert!(error.contains("Missing") && error.contains("vey"));

    let mut catalog = shipped_catalog();
    let vey = profile_mut(&mut catalog, NpcId::Vey);
    let speaker_name = vey.name.clone();
    vey.id = NpcId::new("missing_speaker");
    let error = catalog
        .validate_references(shipped_references())
        .expect_err("a profile for nobody must fail loading");
    assert!(
        error.contains(&format!("Speaker {speaker_name}"))
            && error.contains("field id")
            && error.contains("missing_speaker"),
        "{error}"
    );
}

#[test]
fn inn_refusals_resolve_notices_across_modules_in_any_order() {
    let temp = TempDataRoot::copy_shipped("dialogue-notice-keys");
    let folder = temp.path().join("dialogue");
    let write = |name: &str, contents: &str| {
        std::fs::write(folder.join(name), contents).expect("fixture module writes");
    };
    write(
        "catalog.dialogue.ron",
        r#"Modules(["first.dialogue.ron", "campaign.dialogue.ron", "waystone_road.dialogue.ron", "later.dialogue.ron"])"#,
    );
    write(
        "first.dialogue.ron",
        r#"(bed_refusals: [(id: "fresh", when: Some(NpcDead("innkeeper")), outcome: Refuse("fresh_notice"))])"#,
    );
    write(
        "later.dialogue.ron",
        r#"(notices: [(id: "fresh_notice", text: "Fresh."), (id: "other_notice", text: "Other.")])"#,
    );
    let fresh = NoticeId::new("fresh_notice");

    let mut catalog: DialogueCatalog = compose_from_root(temp.path()).expect("modules compose");
    assert_eq!(catalog.notice_text(fresh), "Fresh.");
    catalog.notices.reverse();
    assert_eq!(catalog.notice_text(fresh), "Fresh.");

    write("later.dialogue.ron", "()");
    let error = compose_from_root::<DialogueCatalog>(temp.path())
        .err()
        .expect("a refusal naming no notice must fail loading");
    for needle in [
        "dialogue/first.dialogue.ron",
        "fresh",
        "Refuse",
        "fresh_notice",
    ] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}

#[test]
fn a_minimum_charm_outside_the_rank_range_fails_validation() {
    let mut catalog = shipped_catalog();
    profile_mut(&mut catalog, NpcId::Nemi).topics[0].min_charm = Some(0);
    assert!(catalog.validate_content().is_err());
    profile_mut(&mut catalog, NpcId::Nemi).topics[0].min_charm = Some(MAX_RANK + 1);
    assert!(catalog.validate_content().is_err());
}

fn profile_mut(catalog: &mut DialogueCatalog, id: NpcId) -> &mut DialogueProfile {
    catalog
        .profiles
        .iter_mut()
        .find(|profile| profile.id == id)
        .expect("test dialogue profile must exist")
}

#[test]
fn rejects_hardcoded_quest_banners_in_dialogue_text() {
    for (slot, sample, should_pass) in [
        ("outcome", "Good work.\n\nQUEST STARTED / TEST", false),
        ("outcome", "Well done.\n\nQUEST COMPLETE / TEST", false),
        ("outcome", "Too late.\n\nquest failed / test", false),
        ("outcome", "Notes saved.\n\nRECIPE LEARNED / BATTERY", false),
        ("reply", "Keep moving.\n\nQUEST STARTED / TEST", false),
        ("reply", "Done.\n\nQUEST COMPLETE / TEST", false),
        ("reply", "Saved.\n\nrecipe learned / battery", false),
        ("opening", "Listen.\n\nQUEST STARTED / TEST", false),
        ("opening", "Listen.\n\nRECIPE LEARNED / TEST", false),
        ("refusal", "Not now.\n\nQUEST FAILED / TEST", false),
        ("refusal", "Not now.\n\nRECIPE LEARNED / TEST", false),
        ("notice", "Alert.\n\nQUEST COMPLETE / TEST", false),
        ("notice", "Alert.\n\nRECIPE LEARNED / TEST", false),
        ("notice", "Clean text with no suffix.", true),
    ] {
        let mut catalog = shipped_catalog();
        match slot {
            "outcome" => {
                let topic = profile_mut(&mut catalog, NpcId::Nemi)
                    .topics
                    .iter_mut()
                    .find(|topic| matches!(topic.reply, DialogueReply::Outcomes(_)))
                    .expect("outcome topic");
                if let DialogueReply::Outcomes(outcomes) = &mut topic.reply {
                    outcomes[0].text = sample.into();
                }
            }
            "reply" => {
                let topic = profile_mut(&mut catalog, NpcId::Nemi)
                    .topics
                    .iter_mut()
                    .find(|topic| matches!(topic.reply, DialogueReply::Text(_)))
                    .expect("text reply topic");
                topic.reply = DialogueReply::Text(sample.into());
            }
            "opening" => {
                profile_mut(&mut catalog, NpcId::Nemi).topics[0].opening = sample.into();
            }
            "refusal" => {
                profile_mut(&mut catalog, NpcId::Nemi).refusal = Some(sample.into());
            }
            "notice" => {
                catalog.notices[0].text = sample.into();
            }
            _ => unreachable!("unexpected slot {slot}"),
        }
        let result = catalog.validate_content();
        assert_eq!(
            result.is_ok(),
            should_pass,
            "slot={slot} sample={sample:?} result={result:?}"
        );
        if !should_pass {
            let error = result.expect_err("expected banner rejection");
            let expected = if sample.to_ascii_uppercase().contains("RECIPE LEARNED /") {
                "hardcodes recipe banner"
            } else {
                "hardcodes quest banner"
            };
            assert!(
                error.contains(expected),
                "unexpected error for slot={slot} sample={sample:?}: {error}"
            );
        }
    }
}

#[test]
fn a_modular_conversation_keeps_authored_order_and_names_the_defining_file() {
    let temp = TempDataRoot::empty("dialogue-modules");
    let folder = temp.path().join("dialogue");
    std::fs::create_dir_all(&folder).expect("dialogue folder");
    let write = |name: &str, contents: &str| {
        std::fs::write(folder.join(name), contents).expect("fixture module writes");
    };
    write(
        "catalog.dialogue.ron",
        r#"Modules(["first.dialogue.ron", "second.dialogue.ron"])"#,
    );
    let notices: Vec<_> = shipped_catalog()
        .notices
        .iter()
        .map(|line| format!("(id: \"{}\", text: \"Notice.\")", line.id))
        .collect();
    write(
        "first.dialogue.ron",
        &format!(
            r#"(
                notices: [{}],
                bed_refusals: [
                    (id: "guarded", when: Some(Occurred(AttackedNemi)), outcome: Available),
                ],
                profiles: [(id: "nemi", name: "Nemi", topics: [
                    (id: "zulu", label: "Ask", reply: Text("Yes.")),
                    (id: "alpha", label: "Ask", reply: Text("No.")),
                ])],
            )"#,
            notices.join(",")
        ),
    );
    let second = |label: &str| {
        format!(
            r#"(
                bed_refusals: [(id: "fallback", outcome: Available)],
                profiles: [(id: "ilo", name: "Ilo", topics: [
                    (id: "rounds", label: "{label}", reply: Text("Later.")),
                ])],
            )"#
        )
    };
    write("second.dialogue.ron", &second("Ask"));

    let catalog: DialogueCatalog = compose_from_root(temp.path()).expect("modules compose");
    assert_eq!(
        catalog.authored_order(),
        ["nemi/zulu", "nemi/alpha", "ilo/rounds"]
    );
    let refusals: Vec<_> = catalog
        .bed_refusals
        .iter()
        .map(|refusal| refusal.id.as_str())
        .collect();
    assert_eq!(refusals, ["guarded", "fallback"]);

    write("second.dialogue.ron", &second(" "));
    let error = compose_from_root::<DialogueCatalog>(temp.path())
        .err()
        .expect("a blank label fails");
    for needle in ["dialogue/second.dialogue.ron", "ilo/rounds", "label"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}
