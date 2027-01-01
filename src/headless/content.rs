use crate::{
    GameState,
    camera::Orbit,
    content::{
        Areas, CatalogSelection, ContentId, Items, NpcId, Npcs, Recipes, Skills, Statuses,
        WorldRules, load_catalogs,
        test_support::{TempDataRoot, UNKNOWN_AREA_LOCATIONS, append_entry},
    },
    dialogue::{Dialogue, DialogueCatalog},
    headless_harness::{game_with_data, load_session, place_player, step_until, tap_key},
    interaction::{InteractionTarget, Nearby, ReadableNotice},
    loading::LoadStatus,
    player::PLAYER_GROUND_OFFSET,
    quest::{FIND_YOUR_FOOTING, FactCatalog, QuestJournal},
    ui::StatusText,
};
use bevy::prelude::*;

/// The group of catalogs that is expected to reject a broken reference.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Boot,
    Session,
}

/// Boot the game, entering a session once the boot group succeeds,
/// and return the failure it reports.
fn loading_failure(app: &mut App, group: Group) -> String {
    let settled = |app: &mut App, goal: GameState| {
        step_until(app, 20_000, |world| {
            let state = *world.resource::<State<GameState>>().get();
            state == goal || state == GameState::Failed
        });
    };
    settled(app, GameState::Title);
    if group == Group::Session {
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title,
            "boot failed: {:?}",
            app.world().resource::<LoadStatus>().error
        );
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        settled(app, GameState::Playing);
    }
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Failed
    );
    app.world()
        .resource::<LoadStatus>()
        .error
        .clone()
        .expect("a failed load says why")
}

/// How a fault's authored text reaches its file.
enum Write {
    /// A self-contained replacement for the file.
    Replace(&'static str),
    /// One more entry for a shipped list the catalog cannot do without.
    Append(&'static str),
    /// One more entry at the head of the named list in a shipped record.
    Prepend {
        list: &'static str,
        entry: &'static str,
    },
}

/// A catalog file whose one broken reference fails `group`.
struct Fault {
    name: &'static str,
    path: &'static str,
    write: Write,
    group: Group,
    needles: &'static [&'static str],
}

const FAULTS: &[Fault] = &[
    // The status catalog owns the missing grant, though the check reads Powers.
    Fault {
        name: "status-grant",
        path: "statuses/catalog.status.ron",
        write: Write::Prepend {
            list: "statuses: [",
            entry: r#"(id: "ungranted_ward", name: "Ward", description: "Ward.",
                group: "defense_ward", trigger: ConfirmedCast, recipient: SourceActor,
                eligible_actors: [Player], required_capabilities: [Casting],
                strength: (direction: Increase, amount: 1.0, unit: Flat), duration_s: Some(1.0)),"#,
        },
        group: Group::Boot,
        needles: &["ungranted_ward", "field trigger", "no Power grants"],
    },
    Fault {
        name: "location-area",
        path: "locations/catalog.location.ron",
        write: Write::Replace(UNKNOWN_AREA_LOCATIONS),
        group: Group::Boot,
        needles: &["nowhere_port", "field area", "nonexistent_area"],
    },
    Fault {
        name: "quest-placement",
        path: "quests/clara_abbey.quest.ron",
        write: Write::Append(
            r#"(id: "waystone_overture", title: "Overture", summary: "Check.",
                completion: "Checked.", completion_xp: 10, starts_when: [SessionStart],
                first_objective: "hunt",
                objectives: [(id: "hunt", title: "Hunt", directions: "Hunt it.",
                    transitions: [(
                        when: Defeated(placements: ["no_such_roach"], window: Always),
                        to: Complete,
                    )])]),"#,
        ),
        group: Group::Boot,
        needles: &["waystone_overture", "no_such_roach"],
    },
    Fault {
        name: "dialogue-quest",
        path: "dialogue/waystone_road.dialogue.ron",
        write: Write::Replace(
            r#"(
            profiles: [(id: "ilo", name: "Ilo", topics: [(
                id: "lost_road", label: "Ask", reply: Text("No."),
                when: [CanStartOnFact(quest: "lost_road", fact: "accepted_waystone_repair")],
            )])],
            notices: [
                (id: "waystone_housing_empty", text: "Notice."),
                (id: "waystone_scrap_full", text: "Notice."),
                (id: "ilo_count_book", text: "Notice."),
            ],
        )"#,
        ),
        group: Group::Session,
        needles: &["ilo/lost_road"],
    },
    Fault {
        name: "readable-notice",
        path: "areas/catalog.area.ron",
        write: Write::Prepend {
            list: r#"id: "nivalis_basin","#,
            entry: r#"readable_notices: [(id: "lost_sign", name: "Lost sign", prompt: "Read",
                anchor_local: (0.0, 0.0, 0.0), notice: "no_such_notice")],"#,
        },
        group: Group::Session,
        needles: &["nivalis_basin", "lost_sign", "notice", "no_such_notice"],
    },
    // The second rule is the valid auditor-door rule from the world-rule
    // owner test, so the unknown route is the only broken reference.
    Fault {
        name: "world-rule-route",
        path: "world/catalog.world.ron",
        write: Write::Replace(
            r#"[
            (id: "ilo_rounds", when: Occurred(LitRoadWaystones),
                applies: NpcRoute(npc: "ilo", route: "no_such_rounds")),
            (id: "auditor_door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen),
        ]"#,
        ),
        group: Group::Session,
        needles: &["ilo_rounds", "applies.route", "no_such_rounds"],
    },
];

#[test]
fn broken_references_are_reported_alike_by_tools_and_loading() {
    for fault in FAULTS {
        let temp = TempDataRoot::copy_shipped(fault.name);
        let file = temp.path().join(fault.path);
        let contents = match fault.write {
            Write::Replace(contents) => contents.to_owned(),
            Write::Append(entry) => append_entry(
                &std::fs::read_to_string(&file).expect("shipped module reads"),
                entry,
            ),
            Write::Prepend { list, entry } => std::fs::read_to_string(&file)
                .expect("shipped catalog reads")
                .replacen(list, &format!("{list}{entry}"), 1),
        };
        std::fs::write(file, contents).expect("write broken catalog");

        // The needles pin the semantic failure, so a parse failure or an
        // unrelated earlier error fails the case instead of passing alike.
        let tool_error = load_catalogs(temp.path(), CatalogSelection::ALL)
            .err()
            .expect("the tool path rejects the reference")
            .to_string();
        for needle in std::iter::once(&fault.path).chain(fault.needles) {
            assert!(tool_error.contains(needle), "{needle}: {tool_error}");
        }
        assert_eq!(tool_error.matches(fault.path).count(), 1, "{tool_error}");
        assert!(!tool_error.contains("data://"), "{tool_error}");

        let mut app = game_with_data(temp.path());
        let loading_error = loading_failure(&mut app, fault.group);
        let world = app.world();
        match fault.group {
            Group::Boot => {
                assert_eq!(loading_error, tool_error);
                assert!(!world.contains_resource::<Areas>());
                assert!(!world.contains_resource::<Items>());
                assert!(!world.contains_resource::<Npcs>());
                assert!(!world.contains_resource::<Recipes>());
                assert!(!world.contains_resource::<Skills>());
                assert!(!world.contains_resource::<Statuses>());
                assert!(!world.contains_resource::<FactCatalog>());
            }
            Group::Session => {
                assert_eq!(
                    loading_error,
                    format!("Invalid session catalog: {tool_error}")
                );
                // The boot group stays published.
                assert!(world.contains_resource::<Npcs>());
                assert!(world.contains_resource::<Statuses>());
                assert!(world.contains_resource::<FactCatalog>());
                // The interaction plugin starts with an empty dialogue catalog.
                assert!(
                    world
                        .resource::<DialogueCatalog>()
                        .profile(NpcId::Nemi)
                        .is_none()
                );
                assert!(!world.contains_resource::<WorldRules>());
                assert_eq!(
                    world.resource::<QuestJournal>().status(FIND_YOUR_FOOTING),
                    None
                );
            }
        }
    }
}

/// The whole recipe for a new readable: one notice and one site in data.
#[test]
fn a_new_note_authored_only_in_data_can_be_read() {
    let temp = TempDataRoot::copy_shipped("new-note");
    let prepend = |path: &str, list: &str, entry: &str| {
        let file = temp.path().join(path);
        let shipped = std::fs::read_to_string(&file).expect("shipped catalog reads");
        assert!(shipped.contains(list), "{path}: {list}");
        std::fs::write(file, shipped.replacen(list, &format!("{list}{entry}"), 1))
            .expect("write extended catalog");
    };
    prepend(
        "dialogue/campaign.dialogue.ron",
        "notices: [",
        r#"(id: "trail_warning_text", text: "Mind the ice."),"#,
    );
    prepend(
        "areas/catalog.area.ron",
        r#"id: "nivalis_basin","#,
        r#"readable_notices: [(id: "trail_sign", name: "Trail sign", prompt: "Read the sign",
            anchor_local: (9.7, -0.4, -1.7), notice: "trail_warning_text")],"#,
    );

    let mut app = game_with_data(temp.path());
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    load_session(&mut app);
    let (entity, point) = app
        .world_mut()
        .query::<(Entity, &ReadableNotice, &Transform)>()
        .iter(app.world())
        .find_map(|(entity, site, pose)| {
            (site.id == ContentId::new("trail_sign")).then_some((entity, pose.translation))
        })
        .expect("authored site spawned");
    place_player(&mut app, point + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.0));
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    app.update();
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((entity, InteractionTarget::Read))
    );
    let prompt = app
        .world_mut()
        .query_filtered::<&Text, With<StatusText>>()
        .single(app.world())
        .expect("one prompt line");
    assert!(prompt.0.ends_with("Read the sign"), "{}", prompt.0);

    let revision = app.world().resource::<QuestJournal>().revision();
    for _ in 0..2 {
        tap_key(&mut app, KeyCode::KeyE, "e");
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some("Mind the ice.")
        );
        tap_key(&mut app, KeyCode::Escape, "");
        assert!(!app.world().resource::<Dialogue>().is_open());
        app.update();
    }
    assert_eq!(app.world().resource::<QuestJournal>().revision(), revision);
}
