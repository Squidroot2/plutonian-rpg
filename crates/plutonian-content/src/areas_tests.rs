use super::*;

fn shipped() -> Areas {
    ron::from_str(include_str!("../../../data/areas/catalog.area.ron"))
        .expect("shipped Area catalog parses")
}

#[test]
fn shipped_areas_parse_validate_and_preserve_borders_without_bevy() {
    let areas = shipped();
    areas.validate().expect("shipped Area catalog validates");
    areas
        .validate_transition_portals(&ShippedMouth::ALL)
        .expect("shipped mouth fixtures match transitions");

    let nivalis_borders: Vec<_> = areas.sheet_borders(AreaId::NivalisBasin).collect();
    assert_eq!(nivalis_borders.len(), 2);
    assert!(
        nivalis_borders
            .iter()
            .any(|border| border.neighbor == AreaId::ClaraAbbey)
    );
    assert!(
        nivalis_borders
            .iter()
            .any(|border| border.neighbor == AreaId::TrapperRidge)
    );

    let encoded = serde_json::to_string(&AreaId::TrapperRidge).expect("AreaId serializes");
    assert_eq!(encoded, r#""trapper_ridge""#);
    let schema = schemars::schema_for!(AreaId);
    let schema_json = serde_json::to_value(schema).expect("AreaId schema serializes");
    assert_eq!(schema_json["type"], "string");
    assert_eq!(schema_json["format"], "area-id");
}

#[test]
fn validation_and_portal_fixture_cases() {
    let base = shipped();

    let area_cases: Vec<(&str, Box<dyn Fn(&mut Areas)>, &[&str])> = vec![
        (
            "empty label",
            Box::new(|areas| areas.areas[0].hud_label.clear()),
            &["hud_label"],
        ),
        (
            "missing scenes",
            Box::new(|areas| areas.areas[0].scenes.clear()),
            &["scenes"],
        ),
        (
            "nonfinite origin",
            Box::new(|areas| areas.areas[0].origin[0] = f32::NAN),
            &["origin"],
        ),
        (
            "interior missing entrance",
            Box::new(|areas| {
                areas
                    .areas
                    .iter_mut()
                    .find(|definition| definition.kind == AreaKind::Interior)
                    .expect("an interior")
                    .entrance_area = None;
            }),
            &["entrance_area"],
        ),
        (
            "entrance cycle",
            Box::new(|areas| {
                let first = areas
                    .areas
                    .iter()
                    .find(|definition| definition.kind == AreaKind::Interior)
                    .expect("first interior")
                    .id;
                let second = areas
                    .areas
                    .iter()
                    .find(|definition| {
                        definition.kind == AreaKind::Interior && definition.id != first
                    })
                    .expect("second interior")
                    .id;
                areas
                    .areas
                    .iter_mut()
                    .find(|definition| definition.id == first)
                    .expect("first")
                    .entrance_area = Some(second);
                areas
                    .areas
                    .iter_mut()
                    .find(|definition| definition.id == second)
                    .expect("second")
                    .entrance_area = Some(first);
            }),
            &["cycles"],
        ),
        (
            "outdoor missing map sheet",
            Box::new(|areas| areas.areas[0].map_sheet = false),
            &["map_sheet"],
        ),
        (
            "disconnected outdoor",
            Box::new(|areas| {
                areas.transitions.retain(|transition| {
                    transition
                        .ends
                        .iter()
                        .all(|end| end.area != AreaId::ClaraAbbey)
                });
            }),
            &["clara_abbey", "transition"],
        ),
        (
            "duplicate portal",
            Box::new(|areas| {
                let duplicate = areas.transitions[0].ends[0].clone();
                areas.transitions.push(AreaTransition {
                    id: ContentId::new("duplicate_portal_test"),
                    ends: vec![
                        duplicate,
                        TransitionEnd {
                            area: AreaId::ClaraAbbey,
                            portal: "duplicate_other_end".to_owned(),
                            landing: [0.0, 0.0, 0.0],
                            yaw: 0.0,
                        },
                    ],
                });
            }),
            &["duplicate portal"],
        ),
    ];

    for (label, mutate, needles) in area_cases {
        let mut broken = base.clone();
        mutate(&mut broken);
        let error = broken.validate().expect_err(label);
        for needle in needles {
            assert!(
                error.contains(needle),
                "{label}: expected {needle:?} in {error}"
            );
        }
    }

    assert_portal_fixture_cases(&base);
}

fn assert_portal_fixture_cases(base: &Areas) {
    enum PortalCase {
        TransitionWithoutFixture,
        FixtureWithoutTransition,
        WrongOwner,
    }

    for (label, case, needles) in [
        (
            "transition without fixture",
            PortalCase::TransitionWithoutFixture,
            &["clara_abbey", "clara_pass_exit"][..],
        ),
        (
            "fixture without transition",
            PortalCase::FixtureWithoutTransition,
            &["clara_abbey", "clara_pass_exit"][..],
        ),
        (
            "wrong owner",
            PortalCase::WrongOwner,
            &["old_relay", "clara_pass_exit"][..],
        ),
    ] {
        let mut areas = base.clone();
        let mut fixtures = ShippedMouth::ALL.to_vec();
        match case {
            PortalCase::TransitionWithoutFixture => {
                fixtures.retain(|mouth| *mouth != ShippedMouth::CLARA_PASS_EXIT);
            }
            PortalCase::FixtureWithoutTransition => {
                let exit = areas
                    .transitions
                    .iter_mut()
                    .find(|transition| transition.id.as_str() == "clara_pass")
                    .expect("clara pass transition")
                    .ends
                    .iter_mut()
                    .find(|end| end.portal == "clara_pass_exit")
                    .expect("clara exit end");
                exit.portal = "clara_pass_exitt".to_owned();
            }
            PortalCase::WrongOwner => {
                let fixture = fixtures
                    .iter_mut()
                    .find(|mouth| **mouth == ShippedMouth::CLARA_PASS_EXIT)
                    .expect("clara exit fixture");
                fixture.area = AreaId::OldRelay;
            }
        }
        let error = areas
            .validate_transition_portals(&fixtures)
            .expect_err(label);
        for needle in needles {
            assert!(
                error.contains(needle),
                "{label}: expected {needle:?} in {error}"
            );
        }
    }
}

#[test]
fn a_small_test_area_needs_only_a_definition() {
    let mut areas = shipped();
    let mut definition = areas.expect(AreaId::ClaraAbbey).clone();
    definition.id = AreaId::new("test_area");
    definition.hud_label = "TEST AREA".to_owned();
    definition.entrance_area = None;
    areas.areas.push(definition);
    areas.transitions.push(AreaTransition {
        id: ContentId::new("test_area_border"),
        ends: vec![
            TransitionEnd {
                area: AreaId::NivalisBasin,
                portal: "test_border".to_owned(),
                landing: [0.0, 3.0, 0.0],
                yaw: 0.0,
            },
            TransitionEnd {
                area: AreaId::new("test_area"),
                portal: "test_border_return".to_owned(),
                landing: [0.0, 3.0, 0.0],
                yaw: std::f32::consts::PI,
            },
        ],
    });
    areas.validate().expect("test Area validates");
    let mut fixtures = ShippedMouth::ALL.to_vec();
    fixtures.push(ShippedMouth {
        key: "test_border",
        area: AreaId::NivalisBasin,
    });
    fixtures.push(ShippedMouth {
        key: "test_border_return",
        area: AreaId::new("test_area"),
    });
    validate_transition_portals(&areas, &fixtures)
        .expect("test Area passes the boot validation path");
    let test_area = AreaId::new("test_area");
    assert!(areas.is_outdoor(test_area));
    assert_eq!(areas.hud_label(test_area), "TEST AREA");
    let (_, destination) = areas
        .transition_from(AreaId::NivalisBasin, "test_border")
        .expect("test border resolves");
    assert_eq!(destination, test_area);
    let (_, back) = areas
        .transition_from(test_area, "test_border_return")
        .expect("test border resolves from its far end");
    assert_eq!(back, AreaId::NivalisBasin);
}
