use super::*;

fn shipped() -> Areas {
    crate::test_support::read_shipped()
}

fn ordinary_mouth(name: &str, label: &str) -> TransitionMouth {
    TransitionMouth {
        anchor_local: [0.0, 0.0, 0.0],
        name: name.to_owned(),
        label: label.to_owned(),
        obstruction: MouthObstruction::Passage,
        visual: MouthVisual::Scene,
        gate: None,
    }
}

#[test]
fn shipped_areas_parse_validate_and_preserve_borders_without_bevy() {
    let areas = shipped();
    areas.validate().expect("shipped Area catalog validates");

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
fn point_light_profiles_and_sites_reject_invalid_records_with_context() {
    let base = shipped();
    let duplicate_record_field = format!(
        "point_lights[{}].record",
        base.expect(AreaId::OldRelay).point_lights.len()
    );
    let duplicate_record_needles = ["old_relay", duplicate_record_field.as_str(), "duplicate"];
    let cases: Vec<(&str, Box<dyn Fn(&mut Areas)>, &[&str])> = vec![
        (
            "duplicate point-light profile id",
            Box::new(|areas| {
                let duplicate = areas.point_light_profiles[0].clone();
                areas.point_light_profiles.push(duplicate);
            }),
            &["relay_cyan", "duplicate id"],
        ),
        (
            "unresolved point-light profile",
            Box::new(|areas| {
                area_mut(areas, AreaId::OldRelay).point_lights[0].profile =
                    ContentId::new("missing_profile");
            }),
            &["old_relay", "point_lights[0].profile", "missing_profile"],
        ),
        (
            "point-light tint outside sRGB range",
            Box::new(|areas| areas.point_light_profiles[0].srgb[0] = 1.01),
            &["relay_cyan", "srgb"],
        ),
        (
            "negative point-light radius",
            Box::new(|areas| areas.point_light_profiles[0].radius_m = -0.1),
            &["relay_cyan", "radius_m"],
        ),
        (
            "nonpositive point-light lumens",
            Box::new(|areas| area_mut(areas, AreaId::OldRelay).point_lights[0].lumens = 0.0),
            &["old_relay", "point_lights[0].lumens"],
        ),
        (
            "nonpositive point-light reach",
            Box::new(|areas| area_mut(areas, AreaId::OldRelay).point_lights[0].range_m = 0.0),
            &["old_relay", "point_lights[0].range_m"],
        ),
        (
            "nonfinite point-light position",
            Box::new(|areas| {
                area_mut(areas, AreaId::OldRelay).point_lights[0].position_local[1] = f32::NAN;
            }),
            &["old_relay", "point_lights[0].position_local"],
        ),
        (
            "point-light world position overflow",
            Box::new(|areas| {
                let relay = area_mut(areas, AreaId::OldRelay);
                relay.origin[0] = f32::MAX;
                relay.point_lights[0].position_local[0] = f32::MAX;
            }),
            &["old_relay", "point_lights[0].position_local", "overflowed"],
        ),
        (
            "duplicate point-light record",
            Box::new(|areas| {
                let relay = area_mut(areas, AreaId::OldRelay);
                let duplicate = relay.point_lights[0].clone();
                relay.point_lights.push(duplicate);
            }),
            &duplicate_record_needles,
        ),
        (
            "blank point-light name",
            Box::new(|areas| {
                area_mut(areas, AreaId::OldRelay).point_lights[0].name = Some("  ".to_owned());
            }),
            &["old_relay", "point_lights[0].name", "blank"],
        ),
    ];

    for (label, mutate, needles) in cases {
        let mut areas = base.clone();
        mutate(&mut areas);
        let error = areas.validate().expect_err(label);
        for needle in needles {
            assert!(
                error.contains(needle),
                "{label}: expected {needle:?} in {error}"
            );
        }
    }
}

#[test]
fn point_light_definitions_reject_unknown_fields() {
    let profile = crate::parse_ron::<PointLightProfileDefinition>(
        br#"(id: "test_profile", srgb: (0.2, 0.3, 0.4), radius_m: 0.5, contact_shadows: false, extra: true)"#,
    )
    .expect_err("point-light profiles reject unknown fields");
    assert!(profile.to_string().contains("extra"));

    let site = crate::parse_ron::<AreaPointLightDefinition>(
        br#"(profile: "test_profile", position_local: (0.0, 1.0, 2.0), lumens: 100.0, range_m: 5.0, extra: true)"#,
    )
    .expect_err("point-light sites reject unknown fields");
    assert!(site.to_string().contains("extra"));
}

#[test]
fn backdrop_rejects_invalid_records_with_context() {
    let base = shipped();
    assert!(base.expect(AreaId::NivalisBasin).backdrop.is_none());
    assert!(base.expect(AreaId::ClaraAbbey).backdrop.is_some());
    assert!(base.expect(AreaId::TrapperRidge).backdrop.is_some());

    let cases: Vec<(&str, Box<dyn Fn(&mut Areas)>, &[&str])> = vec![
        (
            "interior backdrop rejected",
            Box::new(|areas| {
                area_mut(areas, AreaId::OldRelay).backdrop = Some(AreaBackdropDefinition {
                    model: "models/outpost.glb".to_owned(),
                    center_local: [0.0, 0.0, 0.0],
                });
            }),
            &["old_relay", "backdrop", "outdoor"],
        ),
        (
            "bad backdrop model path",
            Box::new(|areas| {
                area_mut(areas, AreaId::ClaraAbbey)
                    .backdrop
                    .as_mut()
                    .expect("clara backdrop")
                    .model = "../outpost.glb".to_owned();
            }),
            &["clara_abbey", "backdrop.model", "../outpost.glb"],
        ),
        (
            "nonfinite backdrop center",
            Box::new(|areas| {
                area_mut(areas, AreaId::TrapperRidge)
                    .backdrop
                    .as_mut()
                    .expect("trapper backdrop")
                    .center_local[2] = f32::NAN;
            }),
            &["trapper_ridge", "backdrop.center_local"],
        ),
        (
            "overflowing resolved backdrop center",
            Box::new(|areas| {
                let clara = area_mut(areas, AreaId::ClaraAbbey);
                clara.origin[0] = f32::MAX;
                clara
                    .backdrop
                    .as_mut()
                    .expect("clara backdrop")
                    .center_local[0] = f32::MAX;
            }),
            &["clara_abbey", "backdrop.center_local", "overflowed"],
        ),
    ];

    for (label, mutate, needles) in cases {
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

    let extra_field = crate::parse_ron::<AreaBackdropDefinition>(
        br#"(model: "models/outpost.glb", center_local: (0.0, 0.0, 0.0), extra: true)"#,
    )
    .expect_err("backdrop records reject unknown fields");
    assert!(extra_field.to_string().contains("extra"));
}

#[test]
fn story_effects_match_only_the_required_directed_routes() {
    let areas = shipped();
    for binding in REQUIRED_STORY_BINDINGS {
        let route = areas
            .transition_from(
                binding.route.source_area,
                binding.route.source_portal.as_str(),
            )
            .expect("required story route resolves");
        assert!(binding.route.matches(&route));
        assert_eq!(areas.story_effect_for(&route), Some(binding.effect));
    }
    let worm_nest_return = areas
        .transition_from(AreaId::WormNest, "worm_nest_exit")
        .expect("Worm Nest return resolves");
    assert_eq!(
        areas.story_effect_for(&worm_nest_return),
        None,
        "the reverse Worm Nest route has no entry effect"
    );

    let mut areas_with_unrelated_exit = areas.clone();
    let unrelated_end = areas_with_unrelated_exit
        .transitions
        .iter_mut()
        .find(|transition| transition.id.as_str() == "trapper_pass")
        .expect("trapper pass")
        .ends
        .iter_mut()
        .find(|end| end.area == AreaId::TrapperRidge)
        .expect("trapper pass exit");
    unrelated_end.portal = ContentId::new("exit");
    let same_name_from_another_area = areas_with_unrelated_exit
        .transition_from(AreaId::TrapperRidge, "exit")
        .expect("unrelated exit resolves");
    assert_eq!(
        areas_with_unrelated_exit.story_effect_for(&same_name_from_another_area),
        None,
        "a different source Area with the same portal name has no effect"
    );

    let unrelated_route = areas
        .transition_from(AreaId::ClaraAbbey, "clara_pass_exit")
        .expect("Clara pass return resolves");
    assert_eq!(areas.story_effect_for(&unrelated_route), None);
}

#[test]
fn required_story_routes_reject_renamed_removed_or_redirected_ends() {
    let base = shipped();
    let cases: Vec<(&str, Box<dyn Fn(&mut Areas)>, &[&str])> = vec![
        (
            "renamed source mouth",
            Box::new(|areas| {
                let end = areas
                    .transitions
                    .iter_mut()
                    .find(|transition| transition.id.as_str() == "old_relay_hatch")
                    .expect("relay transition")
                    .ends
                    .iter_mut()
                    .find(|end| end.area == AreaId::NivalisBasin)
                    .expect("Nivalis end");
                end.portal = ContentId::new("renamed_hatch");
            }),
            &["old_relay_hatch", "nivalis_basin", "hatch"],
        ),
        (
            "renamed transition",
            Box::new(|areas| {
                areas
                    .transitions
                    .iter_mut()
                    .find(|transition| transition.id.as_str() == "old_relay_hatch")
                    .expect("relay transition")
                    .id = ContentId::new("renamed_old_relay_hatch");
            }),
            &["old_relay_hatch", "nivalis_basin", "hatch"],
        ),
        (
            "removed transition",
            Box::new(|areas| {
                areas
                    .transitions
                    .retain(|transition| transition.id.as_str() != "old_relay_hatch");
            }),
            &["old_relay_hatch", "nivalis_basin", "hatch"],
        ),
        (
            "redirected destination",
            Box::new(|areas| {
                let transition = areas
                    .transitions
                    .iter_mut()
                    .find(|transition| transition.id.as_str() == "old_relay_hatch")
                    .expect("relay transition");
                transition
                    .ends
                    .iter_mut()
                    .find(|end| end.area == AreaId::OldRelay)
                    .expect("Old Relay end")
                    .area = AreaId::ClaraAbbey;
            }),
            &["old_relay_hatch", "nivalis_basin/hatch", "old_relay"],
        ),
    ];

    for (label, mutate, needles) in cases {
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
                            portal: ContentId::new("duplicate_other_end"),
                            landing_local: [0.0, 0.0, 0.0],
                            yaw: 0.0,
                            mouth: ordinary_mouth("Duplicate other", "Take the passage"),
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

    assert_mouth_validation_cases(&base);
}

fn end_on(areas: &mut Areas, route: RouteIdentity) -> &mut TransitionEnd {
    transition_end_mut(areas, route.transition_id.as_str(), route.source_area)
}

fn gate_mut(areas: &mut Areas, kind: MouthGateKind) -> &mut MouthGate {
    end_on(areas, kind.required_route())
        .mouth
        .gate
        .as_mut()
        .expect("shipped gated mouth")
}

fn transition_end_mut<'a>(
    areas: &'a mut Areas,
    transition_id: &str,
    area: AreaId,
) -> &'a mut TransitionEnd {
    areas
        .transitions
        .iter_mut()
        .find(|transition| transition.id.as_str() == transition_id)
        .unwrap_or_else(|| panic!("missing transition {transition_id}"))
        .ends
        .iter_mut()
        .find(|end| end.area == area)
        .unwrap_or_else(|| panic!("missing end in {area} for transition {transition_id}"))
}

fn assert_mouth_validation_cases(base: &Areas) {
    let cases: Vec<(&str, Box<dyn Fn(&mut Areas)>, &[&str])> = vec![
        (
            "malformed portal key",
            Box::new(|areas| {
                transition_end_mut(areas, "worm_nest_burrow", AreaId::NivalisBasin).portal =
                    ContentId::new("Bad-Key");
            }),
            &["portal"],
        ),
        (
            "empty mouth name",
            Box::new(|areas| {
                transition_end_mut(areas, "worm_nest_burrow", AreaId::NivalisBasin)
                    .mouth
                    .name = "  ".to_owned();
            }),
            &["mouth.name"],
        ),
        (
            "empty mouth label",
            Box::new(|areas| {
                transition_end_mut(areas, "worm_nest_burrow", AreaId::NivalisBasin)
                    .mouth
                    .label = " \t ".to_owned();
            }),
            &["mouth.label"],
        ),
        (
            "empty blocked label",
            Box::new(|areas| {
                gate_mut(areas, MouthGateKind::CellarKeyHeld).blocked_label = "  ".to_owned();
            }),
            &["mouth.gate.blocked_label"],
        ),
        (
            "nonfinite anchor_local",
            Box::new(|areas| {
                transition_end_mut(areas, "worm_nest_burrow", AreaId::NivalisBasin)
                    .mouth
                    .anchor_local[0] = f32::NAN;
            }),
            &["mouth.anchor_local"],
        ),
        (
            "overflowing anchor_local",
            Box::new(|areas| {
                area_mut(areas, AreaId::WormNest).origin[2] = f32::MAX;
                transition_end_mut(areas, "worm_nest_burrow", AreaId::WormNest)
                    .mouth
                    .anchor_local[2] = f32::MAX;
            }),
            &["mouth.anchor_local", "overflow"],
        ),
        (
            "missing gate",
            Box::new(|areas| {
                end_on(areas, MouthGateKind::CellarKeyHeld.required_route())
                    .mouth
                    .gate = None;
            }),
            &["CellarKeyHeld", "missing"],
        ),
        (
            "duplicated gate",
            Box::new(|areas| {
                let gate = gate_mut(areas, MouthGateKind::BeaconPowered).clone();
                transition_end_mut(areas, "worm_nest_burrow", AreaId::NivalisBasin)
                    .mouth
                    .gate = Some(gate);
            }),
            &["BeaconPowered", "duplicate"],
        ),
        (
            "swapped gates",
            Box::new(|areas| {
                gate_mut(areas, MouthGateKind::BeaconPowered).kind = MouthGateKind::CellarKeyHeld;
                end_on(areas, MouthGateKind::CellarKeyHeld.required_route())
                    .mouth
                    .gate
                    .as_mut()
                    .expect("cellar gate")
                    .kind = MouthGateKind::BeaconPowered;
            }),
            &["CellarKeyHeld", "expected"],
        ),
        (
            "gate moved to the return end",
            Box::new(|areas| {
                let gate = end_on(areas, MouthGateKind::CellarKeyHeld.required_route())
                    .mouth
                    .gate
                    .take();
                let route = MouthGateKind::CellarKeyHeld.required_route();
                transition_end_mut(areas, route.transition_id.as_str(), route.destination)
                    .mouth
                    .gate = gate;
            }),
            &["CellarKeyHeld", "expected"],
        ),
    ];

    for (label, mutate, needles) in cases {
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

    for (label, snippet) in [
        (
            "unknown obstruction variant",
            r#"(area: "nivalis_basin", portal: "p", landing_local: (0.0, 0.0, 0.0), yaw: 0.0, mouth: (anchor_local: (0.0, 0.0, 0.0), name: "P", label: "Go", obstruction: Nope, visual: Scene))"#,
        ),
        (
            "unknown visual variant",
            r#"(area: "nivalis_basin", portal: "p", landing_local: (0.0, 0.0, 0.0), yaw: 0.0, mouth: (anchor_local: (0.0, 0.0, 0.0), name: "P", label: "Go", obstruction: Passage, visual: Nope))"#,
        ),
        (
            "unknown gate kind",
            r#"(area: "nivalis_basin", portal: "p", landing_local: (0.0, 0.0, 0.0), yaw: 0.0, mouth: (anchor_local: (0.0, 0.0, 0.0), name: "P", label: "Go", obstruction: Passage, visual: Scene, gate: Some((kind: Nope, blocked_label: "No"))))"#,
        ),
        (
            "unknown mouth field",
            r#"(area: "nivalis_basin", portal: "p", landing_local: (0.0, 0.0, 0.0), yaw: 0.0, mouth: (anchor_local: (0.0, 0.0, 0.0), name: "P", extra: 1, label: "Go", obstruction: Passage, visual: Scene))"#,
        ),
        (
            "missing mouth record",
            r#"(area: "nivalis_basin", portal: "p", landing_local: (0.0, 0.0, 0.0), yaw: 0.0)"#,
        ),
        (
            "malformed portal key in RON",
            r#"(area: "nivalis_basin", portal: "BadKey", landing_local: (0.0, 0.0, 0.0), yaw: 0.0, mouth: (anchor_local: (0.0, 0.0, 0.0), name: "P", label: "Go", obstruction: Passage, visual: Scene))"#,
        ),
    ] {
        assert!(
            ron::from_str::<TransitionEnd>(snippet).is_err(),
            "{label} should be rejected"
        );
    }
}

#[test]
fn a_small_test_area_needs_only_a_definition() {
    let mut areas = shipped();
    let mut definition = areas.expect(AreaId::ClaraAbbey).clone();
    definition.id = AreaId::new("test_area");
    definition.hud_label = "TEST AREA".to_owned();
    definition.entrance_area = None;
    definition.beds.clear();
    areas.areas.push(definition);
    areas.transitions.push(AreaTransition {
        id: ContentId::new("test_area_border"),
        ends: vec![
            TransitionEnd {
                area: AreaId::NivalisBasin,
                portal: ContentId::new("test_border"),
                landing_local: [0.0, 3.0, 0.0],
                yaw: 0.0,
                mouth: ordinary_mouth("Test border", "Take the test border"),
            },
            TransitionEnd {
                area: AreaId::new("test_area"),
                // Reuse an existing portal key from another Area (`exit` in Old Relay).
                portal: ContentId::new("exit"),
                landing_local: [0.0, 3.0, 0.0],
                yaw: std::f32::consts::PI,
                mouth: ordinary_mouth("Test border return", "Return from the test area"),
            },
        ],
    });
    areas.validate().expect(
        "new ordinary pair and reused key in another Area validate without Rust registration",
    );
    let test_area = AreaId::new("test_area");
    assert!(areas.is_outdoor(test_area));
    assert_eq!(areas.hud_label(test_area), "TEST AREA");
    let route = areas
        .transition_from(AreaId::NivalisBasin, "test_border")
        .expect("test border resolves");
    assert_eq!(route.destination, test_area);
    let back = areas
        .transition_from(test_area, "exit")
        .expect("reused key resolves independently in its own Area");
    assert_eq!(back.destination, AreaId::NivalisBasin);
    assert_eq!(
        areas.story_effect_for(&back),
        None,
        "reusing Old Relay's `exit` key in another Area triggers no story effect"
    );
}

fn assert_vec3_close(actual: [f32; 3], expected: [f32; 3], label: &str) {
    const EPS: f32 = 1e-4;
    for axis in 0..3 {
        assert!(
            (actual[axis] - expected[axis]).abs() < EPS,
            "{label} axis {axis}: expected {}, got {}",
            expected[axis],
            actual[axis]
        );
    }
}

#[test]
fn nonzero_origins_resolve_both_directions_and_moving_one_only_moves_arrivals_there() {
    let mut areas = shipped();
    let alpha = AreaId::new("test_alpha");
    let beta = AreaId::new("test_beta");
    let mut alpha_def = areas.expect(AreaId::ClaraAbbey).clone();
    alpha_def.id = alpha;
    alpha_def.beds.clear();
    alpha_def.origin = [100.0, -5.0, 200.0];
    let mut beta_def = areas.expect(AreaId::TrapperRidge).clone();
    beta_def.id = beta;
    beta_def.beds.clear();
    beta_def.origin = [-40.0, 12.0, 80.0];
    areas.areas.push(alpha_def);
    areas.areas.push(beta_def);
    areas.transitions.push(AreaTransition {
        id: ContentId::new("alpha_beta_link"),
        ends: vec![
            TransitionEnd {
                area: alpha,
                portal: ContentId::new("to_beta"),
                landing_local: [1.0, 2.0, 3.0],
                yaw: 0.5,
                mouth: ordinary_mouth("To beta", "Cross to beta"),
            },
            TransitionEnd {
                area: beta,
                portal: ContentId::new("to_alpha"),
                landing_local: [-2.0, 4.0, -6.0],
                yaw: -1.25,
                mouth: ordinary_mouth("To alpha", "Cross to alpha"),
            },
        ],
    });
    areas.validate().expect("test Areas validate");

    let to_beta = areas
        .transition_from(alpha, "to_beta")
        .expect("alpha -> beta resolves");
    assert_eq!(to_beta.destination, beta);
    assert_vec3_close(to_beta.landing_world, [-39.0, 14.0, 83.0], "to_beta");
    let to_alpha = areas
        .transition_from(beta, "to_alpha")
        .expect("beta -> alpha resolves");
    assert_eq!(to_alpha.destination, alpha);
    assert_vec3_close(to_alpha.landing_world, [98.0, -1.0, 194.0], "to_alpha");

    let beta_borders: Vec<_> = areas.sheet_borders(beta).collect();
    assert_eq!(beta_borders.len(), 1);
    assert_eq!(beta_borders[0].neighbor, alpha);
    assert_vec3_close(beta_borders[0].position, [-39.0, 14.0, 83.0], "beta border");

    // Move only beta's origin; only arrivals in beta and beta's border move.
    areas
        .areas
        .iter_mut()
        .find(|definition| definition.id == beta)
        .expect("beta definition")
        .origin = [-30.0, 22.0, 180.0];
    let to_beta_moved = areas
        .transition_from(alpha, "to_beta")
        .expect("alpha -> beta after move");
    assert_vec3_close(
        to_beta_moved.landing_world,
        [-29.0, 24.0, 183.0],
        "to_beta moved",
    );
    let to_alpha_moved = areas
        .transition_from(beta, "to_alpha")
        .expect("beta -> alpha after move");
    assert_vec3_close(
        to_alpha_moved.landing_world,
        [98.0, -1.0, 194.0],
        "to_alpha unchanged",
    );
    let alpha_borders: Vec<_> = areas.sheet_borders(alpha).collect();
    assert_eq!(alpha_borders.len(), 1);
    assert_vec3_close(
        alpha_borders[0].position,
        [98.0, -1.0, 194.0],
        "alpha border unchanged",
    );
    let beta_borders_moved: Vec<_> = areas.sheet_borders(beta).collect();
    assert_vec3_close(
        beta_borders_moved[0].position,
        [-29.0, 24.0, 183.0],
        "beta border moved",
    );
}

#[test]
fn landing_resolution_error_cases_name_context() {
    let base = shipped();

    let missing = base
        .local_to_world(AreaId::new("missing_area"), [0.0, 0.0, 0.0])
        .expect_err("missing Area fails");
    assert!(missing.contains("missing_area"), "{missing}");

    let invalid_local = base
        .local_to_world(AreaId::OldRelay, [f32::NAN, 0.0, 0.0])
        .expect_err("NaN local fails");
    assert!(invalid_local.contains("old_relay"), "{invalid_local}");
    assert!(invalid_local.contains("local"), "{invalid_local}");

    let mut overflow = base.clone();
    overflow
        .areas
        .iter_mut()
        .find(|definition| definition.id == AreaId::OldRelay)
        .expect("old_relay")
        .origin = [f32::MAX, 0.0, 0.0];
    overflow.transitions[0].ends[0].landing_local = [f32::MAX, 0.0, 0.0];
    let overflow_err = overflow.validate().expect_err("overflowed sum fails");
    assert!(overflow_err.contains("old_relay_hatch"), "{overflow_err}");
    assert!(overflow_err.contains("landing_local"), "{overflow_err}");
    assert!(overflow_err.contains("overflow"), "{overflow_err}");

    let mut bad_landing = base.clone();
    bad_landing.transitions[0].ends[0].landing_local[1] = f32::INFINITY;
    let bad_err = bad_landing.validate().expect_err("infinite landing fails");
    assert!(bad_err.contains("old_relay_hatch"), "{bad_err}");
    assert!(bad_err.contains("landing_local"), "{bad_err}");

    let stale_err = ron::from_str::<TransitionEnd>(
        r#"(area: "nivalis_basin", portal: "hatch", landing: (0.0, 2.6, -2.65), yaw: 0.0)"#,
    )
    .expect_err("stale landing field is rejected")
    .to_string();
    assert!(stale_err.contains("landing"), "{stale_err}");
}

#[test]
fn world_to_local_and_projected_conversions_round_trip_and_reject_invalid_inputs() {
    let mut areas = shipped();
    let area = AreaId::OldRelay;
    area_mut(&mut areas, area).origin = [100.0, -5.0, 200.0];

    let local = [1.5, 2.5, -3.5];
    let world = areas.local_to_world(area, local).expect("local converts");
    assert_vec3_close(world, [101.5, -2.5, 196.5], "local_to_world");
    let round_trip = areas
        .world_to_local(area, world)
        .expect("world converts back");
    assert_vec3_close(round_trip, local, "world_to_local round trip");

    // The second XZ component is Z (200.0), not Y (-5.0).
    assert_eq!(
        areas
            .local_xz_to_world(area, [1.5, -3.5])
            .expect("XZ converts"),
        [101.5, 196.5]
    );
    assert_eq!(areas.local_y_to_world(area, 2.5).expect("Y converts"), -2.5);

    let missing = AreaId::new("missing_area");
    for (label, error) in [
        (
            "world_to_local missing Area",
            areas.world_to_local(missing, [0.0, 0.0, 0.0]).map(|_| ()),
        ),
        (
            "local_xz_to_world missing Area",
            areas.local_xz_to_world(missing, [0.0, 0.0]).map(|_| ()),
        ),
        (
            "local_y_to_world missing Area",
            areas.local_y_to_world(missing, 0.0).map(|_| ()),
        ),
    ] {
        let error = error.expect_err(label);
        assert!(error.contains("missing_area"), "{label}: {error}");
    }

    for (label, error) in [
        (
            "world_to_local non-finite world",
            areas.world_to_local(area, [f32::NAN, 0.0, 0.0]).map(|_| ()),
        ),
        (
            "local_xz_to_world non-finite Z",
            areas
                .local_xz_to_world(area, [0.0, f32::INFINITY])
                .map(|_| ()),
        ),
        (
            "local_y_to_world non-finite Y",
            areas.local_y_to_world(area, f32::NAN).map(|_| ()),
        ),
    ] {
        let error = error.expect_err(label);
        assert!(error.contains("old_relay"), "{label}: {error}");
    }

    area_mut(&mut areas, area).origin = [f32::NAN, 0.0, 0.0];
    let error = areas
        .world_to_local(area, [0.0, 0.0, 0.0])
        .expect_err("non-finite origin fails");
    assert!(error.contains("origin"), "{error}");

    area_mut(&mut areas, area).origin = [-f32::MAX, 0.0, 0.0];
    let error = areas
        .world_to_local(area, [f32::MAX, 0.0, 0.0])
        .expect_err("finite subtraction overflow fails");
    assert!(error.contains("overflow"), "{error}");

    area_mut(&mut areas, area).origin = [f32::MAX, 0.0, 0.0];
    let error = areas
        .local_xz_to_world(area, [f32::MAX, 0.0])
        .expect_err("finite XZ addition overflow fails");
    assert!(error.contains("overflow"), "{error}");

    area_mut(&mut areas, area).origin = [0.0, f32::MAX, 0.0];
    let error = areas
        .local_y_to_world(area, f32::MAX)
        .expect_err("finite Y addition overflow fails");
    assert!(error.contains("overflow"), "{error}");
}

#[test]
fn shipped_resolved_transitions_match_pre_migration_world_probes() {
    let areas = shipped();
    let expected: [(&str, AreaId, &str, AreaId, [f32; 3], f32); 10] = [
        (
            "old_relay_hatch",
            AreaId::NivalisBasin,
            "hatch",
            AreaId::OldRelay,
            [0.0, -7.4, -10.65],
            0.0,
        ),
        (
            "old_relay_hatch",
            AreaId::OldRelay,
            "exit",
            AreaId::NivalisBasin,
            [-3.0, 3.0, 3.1],
            std::f32::consts::PI,
        ),
        (
            "worm_nest_burrow",
            AreaId::NivalisBasin,
            "worm_nest_entrance",
            AreaId::WormNest,
            [-98.0, -9.4, -71.5],
            0.0,
        ),
        (
            "worm_nest_burrow",
            AreaId::WormNest,
            "worm_nest_exit",
            AreaId::NivalisBasin,
            [-123.2, 3.0, -81.5],
            -std::f32::consts::FRAC_PI_2,
        ),
        (
            "inn_cellar_hatch",
            AreaId::NivalisBasin,
            "inn_cellar_entrance",
            AreaId::InnCellar,
            [-92.5, -7.6, 511.0],
            0.0,
        ),
        (
            "inn_cellar_hatch",
            AreaId::InnCellar,
            "inn_cellar_exit",
            AreaId::NivalisBasin,
            [-92.5, 1.14, 509.8],
            0.0,
        ),
        (
            "clara_pass",
            AreaId::NivalisBasin,
            "clara_pass_entrance",
            AreaId::ClaraAbbey,
            [-110.0, 3.0, 545.0],
            std::f32::consts::PI,
        ),
        (
            "clara_pass",
            AreaId::ClaraAbbey,
            "clara_pass_exit",
            AreaId::NivalisBasin,
            [-110.0, 1.54, 524.6],
            0.0,
        ),
        (
            "trapper_pass",
            AreaId::NivalisBasin,
            "trapper_pass_entrance",
            AreaId::TrapperRidge,
            [-47.0, 3.0, 481.0],
            -1.5707964,
        ),
        (
            "trapper_pass",
            AreaId::TrapperRidge,
            "trapper_pass_exit",
            AreaId::NivalisBasin,
            [-69.0, 1.54, 481.0],
            1.5707964,
        ),
    ];

    let resolved: Vec<_> = areas.resolved_transitions().collect();
    assert_eq!(resolved.len(), expected.len());
    for (route, (id, src, portal, dst, world, yaw)) in resolved.iter().zip(expected) {
        assert_eq!(route.transition_id.as_str(), id);
        assert_eq!(route.source_area, src);
        assert_eq!(route.source_portal, portal);
        assert_eq!(route.destination, dst);
        assert_vec3_close(route.landing_world, world, portal);
        assert!(
            (route.yaw - yaw).abs() < 1e-6,
            "{portal} yaw: expected {yaw}, got {}",
            route.yaw
        );

        let single = areas
            .transition_from(src, portal)
            .expect("single route lookup resolves");
        assert_eq!(&single, route);
    }
}

fn area_mut(areas: &mut Areas, id: AreaId) -> &mut AreaDefinition {
    areas
        .areas
        .iter_mut()
        .find(|definition| definition.id == id)
        .expect("shipped Area")
}

fn bed_mut<'a>(areas: &'a mut Areas, id: &str) -> &'a mut BedDefinition {
    areas
        .areas
        .iter_mut()
        .flat_map(|definition| &mut definition.beds)
        .find(|bed| bed.id == ContentId::new(id))
        .expect("shipped bed")
}

#[test]
fn shipped_beds_keep_their_identities_areas_and_points() {
    let expected: [(&str, AreaId, [f32; 3], [f32; 3]); 5] = [
        (
            "starting_tent_bed",
            AreaId::NivalisBasin,
            [9.45, -0.12, -4.40],
            [9.7, 0.08, -2.72],
        ),
        (
            "crossing_inn_bed",
            AreaId::NivalisBasin,
            [-117.5, -0.87, 514.0],
            [-116.6, -0.24, 514.0],
        ),
        (
            "ilo_camp_bed",
            AreaId::NivalisBasin,
            [-112.45, -0.82, 165.4],
            [-111.7, -0.24, 165.4],
        ),
        (
            "clara_abbey_bed",
            AreaId::ClaraAbbey,
            [-89.6, 15.64, 730.4],
            [-90.9, 16.24, 730.0],
        ),
        (
            "trapper_camp_bed",
            AreaId::TrapperRidge,
            [41.8, 7.64, 455.0],
            [43.0, 8.24, 455.6],
        ),
    ];
    let areas = shipped();
    assert_eq!(
        areas
            .areas
            .iter()
            .map(|area| area.beds.len())
            .sum::<usize>(),
        expected.len()
    );
    for (id, area, anchor, arrival) in expected {
        let bed = areas.bed(ContentId::new(id)).expect(id);
        assert_eq!(bed.area, area, "{id}");
        assert_vec3_close(bed.anchor, anchor, id);
        assert_vec3_close(bed.arrival, arrival, id);
    }
}

#[test]
fn moving_or_adding_a_bed_resolves_from_the_catalog_alone() {
    let mut areas = shipped();
    let id = ContentId::new("clara_abbey_bed");
    let before = areas.bed(id).expect("shipped bed").anchor;
    let arrival = areas.bed(id).expect("shipped bed").arrival;
    bed_mut(&mut areas, "clara_abbey_bed").anchor_local[0] += 3.0;
    let moved = areas.bed(id).expect("moved bed");
    assert_vec3_close(
        moved.anchor,
        [before[0] + 3.0, before[1], before[2]],
        "anchor",
    );
    assert_vec3_close(
        moved.arrival,
        [arrival[0] + 3.0, arrival[1], arrival[2]],
        "arrival",
    );

    // No Area is loaded here, so a new ID resolves from its record alone.
    area_mut(&mut areas, AreaId::WormNest)
        .beds
        .push(BedDefinition {
            id: ContentId::new("new_bed"),
            name: "New bed".to_owned(),
            anchor_local: [1.0, 2.0, 3.0],
            arrival_offset: [0.5, 0.0, 0.0],
        });
    areas.validate().expect("an added bed validates");
    let added = areas.bed(ContentId::new("new_bed")).expect("added bed");
    assert_eq!(added.area, AreaId::WormNest);
    assert_vec3_close(added.anchor, [-97.0, -10.0, -65.0], "new anchor");
    assert_vec3_close(added.arrival, [-96.5, -10.0, -65.0], "new arrival");
    assert!(areas.bed(ContentId::new("no_such_bed")).is_none());
}

#[test]
fn invalid_beds_are_rejected() {
    type Case = (&'static str, fn(&mut Areas), &'static [&'static str]);
    let cases: [Case; 7] = [
        (
            "duplicate across Areas",
            |areas| {
                let bed = bed_mut(areas, "starting_tent_bed").clone();
                area_mut(areas, AreaId::WormNest).beds.push(bed);
            },
            &["duplicate bed", "starting_tent_bed"],
        ),
        (
            "blank name",
            |areas| bed_mut(areas, "ilo_camp_bed").name = " ".to_owned(),
            &["ilo_camp_bed", "name"],
        ),
        (
            "nonfinite anchor",
            |areas| bed_mut(areas, "ilo_camp_bed").anchor_local[1] = f32::NAN,
            &["anchor_local"],
        ),
        (
            "nonfinite offset",
            |areas| bed_mut(areas, "ilo_camp_bed").arrival_offset[2] = f32::INFINITY,
            &["arrival_offset"],
        ),
        (
            "anchor overflow",
            |areas| {
                area_mut(areas, AreaId::ClaraAbbey).origin[0] = f32::MAX;
                bed_mut(areas, "clara_abbey_bed").anchor_local[0] = f32::MAX;
            },
            &["overflowed"],
        ),
        (
            "arrival overflow",
            |areas| {
                let bed = bed_mut(areas, "ilo_camp_bed");
                bed.anchor_local[0] = f32::MAX;
                bed.arrival_offset[0] = f32::MAX;
            },
            &["ilo_camp_bed", "overflowed"],
        ),
        (
            "wrong owner",
            |areas| {
                let bed = bed_mut(areas, "crossing_inn_bed").clone();
                let nivalis = area_mut(areas, AreaId::NivalisBasin);
                nivalis.beds.retain(|other| other.id != bed.id);
                area_mut(areas, AreaId::ClaraAbbey).beds.push(bed);
            },
            &["crossing_inn_bed", "nivalis_basin"],
        ),
    ];
    for (name, break_it, needles) in cases {
        let mut areas = shipped();
        break_it(&mut areas);
        let error = areas.validate().expect_err(name);
        for needle in needles {
            assert!(error.contains(needle), "{name}: {error}");
        }
    }

    for hook in [STARTING_TENT_BED, CROSSING_INN_BED] {
        let mut areas = shipped();
        area_mut(&mut areas, AreaId::NivalisBasin)
            .beds
            .retain(|bed| bed.id != hook);
        let error = areas.validate().expect_err("required bed");
        assert!(error.contains(hook.as_str()), "{error}");
    }

    let record = |id: &str, extra: &str| {
        format!(
            r#"(id: "{id}", name: "Bed", anchor_local: (0.0, 0.0, 0.0), arrival_offset: (0.0, 0.0, 0.0){extra})"#
        )
    };
    assert!(ron::from_str::<BedDefinition>(&record("a_bed", "")).is_ok());
    for (id, extra) in [("Bad Bed", ""), ("a_bed", ", yaw: 0.0")] {
        assert!(
            ron::from_str::<BedDefinition>(&record(id, extra)).is_err(),
            "{id}{extra}"
        );
    }
}

#[test]
fn station_sites_default_empty_and_reject_invalid_records_with_context() {
    let base = shipped();
    let without_stations = r#"(
        id: "empty_stations",
        hud_label: "EMPTY",
        scenes: [(visual: "models/old_relay.glb", collision: "models/old_relay_collision.glb")],
        lighting: old_relay,
    )"#;
    let parsed: AreaDefinition =
        crate::parse_ron(without_stations.as_bytes()).expect("stations defaults to empty");
    assert!(parsed.stations.is_empty());

    let invalid_kind = crate::parse_ron::<AreaStationDefinition>(
        br#"(kind: Forge, ground_local: (0.0, 0.0, 0.0))"#,
    )
    .expect_err("unknown station kind rejected");
    assert!(invalid_kind.to_string().contains("Forge"), "{invalid_kind}");

    let extra_field = crate::parse_ron::<AreaStationDefinition>(
        br#"(kind: CookingPot, ground_local: (0.0, 0.0, 0.0), id: "pot")"#,
    )
    .expect_err("unknown station field rejected");
    assert!(extra_field.to_string().contains("id"), "{extra_field}");

    let cases: Vec<(&str, Box<dyn Fn(&mut Areas)>, &[&str])> = vec![
        (
            "nonfinite local coordinate",
            Box::new(|areas| {
                area_mut(areas, AreaId::NivalisBasin).stations[0].ground_local[1] = f32::NAN;
            }),
            &["nivalis_basin", "stations[0].ground_local", "finite"],
        ),
        (
            "world coordinate overflow",
            Box::new(|areas| {
                let ridge = area_mut(areas, AreaId::TrapperRidge);
                ridge.origin[0] = f32::MAX;
                ridge.stations[0].ground_local[0] = f32::MAX;
            }),
            &["trapper_ridge", "stations[0].ground_local", "overflowed"],
        ),
        (
            "duplicate identical site",
            Box::new(|areas| {
                let ridge = area_mut(areas, AreaId::TrapperRidge);
                let duplicate = ridge.stations[0];
                ridge.stations.push(duplicate);
            }),
            &["trapper_ridge", "stations[1].ground_local", "duplicate"],
        ),
        (
            "duplicate location with different kind",
            Box::new(|areas| {
                let ridge = area_mut(areas, AreaId::TrapperRidge);
                let site = ridge.stations[0].ground_local;
                ridge.stations.push(AreaStationDefinition {
                    kind: RecipeStation::CookingPot,
                    ground_local: site,
                });
            }),
            &["trapper_ridge", "stations[1].ground_local", "duplicate"],
        ),
    ];

    for (label, mutate, needles) in cases {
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

    let mut empty_list = base;
    area_mut(&mut empty_list, AreaId::TrapperRidge)
        .stations
        .clear();
    empty_list.validate().expect("empty station list validates");
}

#[test]
fn readable_notice_sites_allow_reuse_and_reject_invalid_records() {
    let base = shipped();
    let without_notices = r#"(
        id: "empty_notices",
        hud_label: "EMPTY",
        scenes: [(visual: "models/old_relay.glb", collision: "models/old_relay_collision.glb")],
        lighting: old_relay,
    )"#;
    let parsed: AreaDefinition =
        crate::parse_ron(without_notices.as_bytes()).expect("readable notices default to empty");
    assert!(parsed.readable_notices.is_empty());

    for area in &base.areas {
        let shipped: &[&str] = match area.id {
            AreaId::NivalisBasin => &["ilo_count_book"],
            AreaId::OldRelay => &[
                "old_relay_airlock_slate",
                "old_relay_watch_ledger",
                "old_relay_maintenance_log",
                "old_relay_calibration_note",
            ],
            AreaId::ClaraAbbey => &[
                "fellow_first_note",
                "fellow_shelf_note",
                "fellow_last_note",
                "clan_hunting_note",
            ],
            _ => &[],
        };
        let ids: Vec<_> = area
            .readable_notices
            .iter()
            .map(|site| site.id.as_str())
            .collect();
        assert_eq!(
            ids, shipped,
            "{} ships its migrated readable sites",
            area.id
        );
    }

    let site = ReadableNoticeDefinition {
        id: ContentId::new("trail_sign"),
        name: "Trail sign".to_owned(),
        prompt: "Read the sign".to_owned(),
        anchor_local: [1.0, 2.0, 3.0],
        notice: NoticeId::OldRelaySurveyLog,
    };
    let mut valid = base;
    let second = ReadableNoticeDefinition {
        id: ContentId::new("other_sign"),
        ..site.clone()
    };
    area_mut(&mut valid, AreaId::NivalisBasin).readable_notices = vec![site.clone(), second];
    area_mut(&mut valid, AreaId::TrapperRidge).readable_notices = vec![site];
    valid
        .validate()
        .expect("shared names, IDs across Areas and notices are allowed");

    let cases: Vec<(&str, Box<dyn Fn(&mut AreaDefinition)>, &[&str])> = vec![
        (
            "duplicate site id",
            Box::new(|area| {
                let duplicate = area.readable_notices[0].clone();
                area.readable_notices.push(duplicate);
            }),
            &["trail_sign", "id: duplicate"],
        ),
        (
            "blank name",
            Box::new(|area| area.readable_notices[0].name = " ".to_owned()),
            &["trail_sign", "name"],
        ),
        (
            "blank prompt",
            Box::new(|area| area.readable_notices[0].prompt = "\t".to_owned()),
            &["trail_sign", "prompt"],
        ),
        (
            "nonfinite anchor",
            Box::new(|area| area.readable_notices[0].anchor_local[1] = f32::INFINITY),
            &["trail_sign", "anchor_local", "finite"],
        ),
        (
            "translation overflow",
            Box::new(|area| {
                area.origin[0] = f32::MAX;
                area.readable_notices[0].anchor_local[0] = f32::MAX;
            }),
            &["trail_sign", "anchor_local", "overflowed"],
        ),
    ];
    for (label, mutate, needles) in cases {
        let mut broken = valid.clone();
        // Trapper's Ridge has a non-zero origin and no other local fixture
        // check runs before the readable sites reject these.
        let ridge = area_mut(&mut broken, AreaId::TrapperRidge);
        ridge.point_lights.clear();
        ridge.stations.clear();
        mutate(ridge);
        let error = broken.validate().expect_err(label);
        for needle in needles.iter().chain(&["trapper_ridge"]) {
            assert!(error.contains(needle), "{label}: {needle:?} in {error}");
        }
    }
}
