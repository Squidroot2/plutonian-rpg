//! Body builds: the morph data behind each registered key on the character.
use super::{Failures, Model, MorphTarget};
use plutonian_asset_contracts::models::CHARACTER_MODEL;
use plutonian_game::runtime::content::BodyBuild;

/// A build must displace something visible at gameplay distance.
const MIN_BUILD_DISPLACEMENT_M: f32 = 0.02;
/// Builds stay modest: rigid armour is authored around the neutral body.
const MAX_BUILD_DISPLACEMENT_M: f32 = 0.10;
/// Soles and crown keep their neutral height, so every build stays grounded.
const HEIGHT_TOLERANCE_M: f32 = 1e-4;

/// Every registered build must resolve to named targets on the character
/// that rest at zero, leave the body's height alone, and are never keyed by
/// a clip. A keyed weight would overwrite each actor's build during play.
pub(super) fn check(character: &Model, failures: &mut Failures) {
    for clip in &character.animations {
        failures.require(
            !clip.drives_morph_weights,
            CHARACTER_MODEL,
            format!("{}: clips must not animate body builds", clip.name),
        );
    }
    for target in character.morph_targets.iter().flatten() {
        failures.require(
            target.default_weight == 0.0,
            CHARACTER_MODEL,
            format!("morph target {} must rest at zero", target.name),
        );
        failures.require(
            target.bounds.iter().all(Option::is_some),
            CHARACTER_MODEL,
            format!("morph target {} must cover every primitive", target.name),
        );
    }
    for build in BodyBuild::ALL {
        for (name, _) in build.morph_recipe() {
            let found = character
                .morph_targets
                .iter()
                .enumerate()
                .find_map(|(mesh, targets)| {
                    let target = targets.iter().find(|target| target.name == *name)?;
                    Some((mesh, target))
                });
            let Some((mesh, target)) = found else {
                failures.add(
                    CHARACTER_MODEL,
                    format!("expected morph target {name:?} for build {:?}", build.key()),
                );
                continue;
            };
            check_target(character, mesh, target, failures);
        }
    }
}

fn check_target(character: &Model, mesh: usize, target: &MorphTarget, failures: &mut Failures) {
    let name = &target.name;
    failures.require(
        (MIN_BUILD_DISPLACEMENT_M..=MAX_BUILD_DISPLACEMENT_M).contains(&target.max_displacement_m),
        CHARACTER_MODEL,
        format!(
            "morph target {name} moves the body {:.3} m, outside {MIN_BUILD_DISPLACEMENT_M}..={MAX_BUILD_DISPLACEMENT_M}",
            target.max_displacement_m
        ),
    );
    for (primitive, (neutral, morphed)) in character.meshes[mesh]
        .iter()
        .zip(&target.bounds)
        .enumerate()
    {
        let Some(morphed) = morphed else {
            continue;
        };
        failures.require(
            (neutral.min[1] - morphed.min[1]).abs() <= HEIGHT_TOLERANCE_M
                && (neutral.max[1] - morphed.max[1]).abs() <= HEIGHT_TOLERANCE_M,
            CHARACTER_MODEL,
            format!("morph target {name} changes the height of primitive {primitive}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Animation, Bounds};
    use super::*;

    const BODY: Bounds = Bounds {
        min: [-0.5, 0.0, -0.3],
        max: [0.5, 2.0, 0.3],
    };

    fn character() -> Model {
        let morph_targets = BodyBuild::ALL
            .iter()
            .flat_map(|build| build.morph_recipe())
            .map(|&(name, _)| MorphTarget {
                name: name.to_owned(),
                default_weight: 0.0,
                bounds: vec![Some(BODY)],
                max_displacement_m: MIN_BUILD_DISPLACEMENT_M,
            })
            .collect();
        Model {
            world_triangles: Vec::new(),
            scenes: vec![vec![]],
            meshes: vec![vec![BODY]],
            mesh_primitive_materials: vec![vec![Some(0)]],
            morph_targets: vec![morph_targets],
            materials: vec![],
            nodes: vec![],
            has_skin: true,
            has_external_images: false,
            has_external_buffers: false,
            animations: vec![Animation {
                name: "Idle".into(),
                duration_s: Some(1.0),
                tracks: vec![],
                drives_morph_weights: false,
            }],
            decode_failures: vec![],
        }
    }

    #[test]
    fn body_builds_must_survive_export_as_resting_grounded_targets() {
        type Mutation = fn(&mut Model);
        let cases: [(&str, Mutation, &str); 7] = [
            (
                "a dropped target",
                |m| m.morph_targets.clear(),
                "expected morph target",
            ),
            (
                "a non-zero default",
                |m| m.morph_targets[0][0].default_weight = 0.5,
                "rest at zero",
            ),
            (
                "a primitive without the target",
                |m| m.morph_targets[0][0].bounds[0] = None,
                "every primitive",
            ),
            (
                "an empty target",
                |m| m.morph_targets[0][0].max_displacement_m = 0.0,
                "moves the body",
            ),
            (
                "an extreme target",
                |m| {
                    m.morph_targets[0][0].max_displacement_m = MAX_BUILD_DISPLACEMENT_M * 2.0;
                },
                "moves the body",
            ),
            (
                "a sunken sole",
                |m| {
                    m.morph_targets[0][0].bounds[0]
                        .as_mut()
                        .expect("the fixture covers its primitive")
                        .min[1] -= 0.01;
                },
                "changes the height",
            ),
            (
                "a clip that keys the weights",
                |m| m.animations[0].drives_morph_weights = true,
                "must not animate",
            ),
        ];
        let mut failures = Failures::default();
        check(&character(), &mut failures);
        assert!(failures.0.is_empty(), "{:?}", failures.0);
        for (label, mutate, expected) in cases {
            let mut model = character();
            mutate(&mut model);
            let mut failures = Failures::default();
            check(&model, &mut failures);
            assert!(
                failures.0.iter().any(|failure| failure.contains(expected)),
                "{label} must be reported: {:?}",
                failures.0
            );
        }
    }
}
