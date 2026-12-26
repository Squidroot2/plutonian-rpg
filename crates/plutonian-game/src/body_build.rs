//! Body builds: authored volume presets over the one shared Plutonian body.
//!
//! A profile names a [`BodyBuild`]; this module owns how that key deforms
//! the character. Each build is a recipe of exported morph targets, so
//! actors share the mesh, skin, and clips and differ only in their own
//! [`MorphWeights`]. Nothing here touches the actor: collision, reach, and
//! sockets stay independent of the build.
use crate::{content::BodyBuild, loading::CHARACTER_MODEL};
use bevy::{
    asset::RenderAssetUsages,
    gltf::{Gltf, GltfMesh},
    mesh::{
        PrimitiveTopology, VertexAttributeValues, morph::MorphWeights, skinning::SkinnedMeshBounds,
    },
    prelude::*,
    shape::{Aabb3d, BoundingVolume},
};
use strum::VariantArray;

/// Check that every registered build resolves against the loaded character
/// and widen its culling bounds to cover them all. Runs before world spawn,
/// so a missing target fails loading instead of leaving a person neutral.
pub(crate) fn prepare(
    character: &Gltf,
    gltf_meshes: &Assets<GltfMesh>,
    meshes: &mut Assets<Mesh>,
) -> Result<(), String> {
    let mut morphed = Vec::new();
    for handle in &character.meshes {
        let model = gltf_meshes
            .get(handle)
            .expect("the character's meshes must be present after loading validation");
        for primitive in &model.primitives {
            let mesh = meshes
                .get(&primitive.mesh)
                .expect("the character's primitives must be present after loading validation");
            if mesh.has_morph_targets() {
                morphed.push(primitive.mesh.clone());
            }
        }
    }
    for build in BodyBuild::VARIANTS {
        for (target, _) in build.morph_recipe() {
            let resolves = morphed.iter().any(|handle| {
                meshes
                    .get(handle)
                    .and_then(Mesh::morph_target_names)
                    .is_some_and(|names| names.iter().any(|name| name == target))
            });
            if !resolves {
                return Err(format!(
                    "{CHARACTER_MODEL} is missing morph target {target} for the {} build",
                    build.key()
                ));
            }
        }
    }
    for handle in morphed {
        let mesh = meshes
            .get(&handle)
            .expect("the morphed primitive was just resolved");
        let bounds = bounds_across_builds(mesh)?;
        // The assets outlive a session. Skip the write, and the re-upload
        // it causes, when an earlier load already widened this mesh.
        if mesh.skinned_mesh_bounds() != Some(&bounds)
            && let Some(mut mesh) = meshes.get_mut(&handle)
        {
            mesh.set_skinned_mesh_bounds(Some(bounds));
        }
    }
    Ok(())
}

/// Give one visual its own weights for `build`. Weights are assigned
/// absolutely, so repeating this, or changing the build, never compounds.
pub fn apply(
    build: BodyBuild,
    visual: impl Iterator<Item = Entity>,
    morphs: &mut Query<&mut MorphWeights>,
    meshes: &Assets<Mesh>,
) -> bool {
    let mut applied = false;
    for entity in visual {
        let Ok(mut morph) = morphs.get_mut(entity) else {
            continue;
        };
        let Some(names) = morph
            .first_mesh()
            .and_then(|handle| meshes.get(handle))
            .and_then(Mesh::morph_target_names)
        else {
            continue;
        };
        let weights: Vec<f32> = names.iter().map(|name| build.morph_weight(name)).collect();
        if morph.weights() != weights {
            morph.weights_mut().copy_from_slice(&weights);
        }
        applied = true;
    }
    applied
}

/// Per-joint bounds that enclose the mesh under every registered build.
///
/// Bevy derives a skinned mesh's bounds from its undeformed vertices, so a
/// build that adds volume would be culled while still at the edge of the
/// view. Enclosing each joint's displaced vertices covers every pose, since
/// a skinned vertex stays within the hull of its joints' transforms.
fn bounds_across_builds(mesh: &Mesh) -> Result<SkinnedMeshBounds, String> {
    let mut merged: Option<SkinnedMeshBounds> = None;
    for &build in BodyBuild::VARIANTS {
        let mut shaped = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        for attribute in [Mesh::ATTRIBUTE_JOINT_INDEX, Mesh::ATTRIBUTE_JOINT_WEIGHT] {
            if let Some(values) = mesh.attribute(attribute) {
                shaped.insert_attribute(attribute, values.clone());
            }
        }
        shaped.insert_attribute(Mesh::ATTRIBUTE_POSITION, shaped_positions(mesh, build)?);
        let bounds = SkinnedMeshBounds::from_mesh(&shaped)
            .map_err(|error| format!("{CHARACTER_MODEL} has no skinned bounds: {error}"))?;
        match &mut merged {
            None => merged = Some(bounds),
            // Every build shares the same influences, so joints line up.
            Some(merged) => {
                for (total, aabb) in merged.aabbs.iter_mut().zip(&bounds.aabbs) {
                    *total = Aabb3d::from(*total).merge(&Aabb3d::from(*aabb)).into();
                }
            }
        }
    }
    Ok(merged.expect("the neutral build is always registered"))
}

fn shaped_positions(mesh: &Mesh, build: BodyBuild) -> Result<Vec<[f32; 3]>, String> {
    let (Some(VertexAttributeValues::Float32x3(base)), Some(names), Some(targets)) = (
        mesh.attribute(Mesh::ATTRIBUTE_POSITION),
        mesh.morph_target_names(),
        mesh.morph_targets(),
    ) else {
        return Err(format!("{CHARACTER_MODEL} has unreadable morph targets"));
    };
    if targets.len() != names.len() * base.len() {
        return Err(format!(
            "{CHARACTER_MODEL} has {} morph vertices for {} targets of {}",
            targets.len(),
            names.len(),
            base.len()
        ));
    }
    let mut positions: Vec<Vec3> = base.iter().copied().map(Vec3::from).collect();
    for (name, deltas) in names.iter().zip(targets.chunks_exact(base.len().max(1))) {
        let weight = build.morph_weight(name);
        for (position, delta) in positions.iter_mut().zip(deltas) {
            *position += delta.position * weight;
        }
    }
    Ok(positions.into_iter().map(|p| p.to_array()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        appearance::{AppearancePlugin, bind_actor_appearance},
        content::PlutonianAppearance,
        loading::{PendingScene, scene_ready},
        test_app,
    };
    use bevy::{
        mesh::skinning::{InfluenceIterator, JointAabb},
        world_serialization::WorldInstanceReady,
    };

    fn app_with_character() -> (App, Handle<Gltf>) {
        let mut app = test_app::app();
        app.init_asset::<StandardMaterial>()
            .add_plugins(AppearancePlugin);
        app.finish();
        app.cleanup();
        let character: Handle<Gltf> = app.world().resource::<AssetServer>().load(CHARACTER_MODEL);
        test_app::step_until(&mut app, 10_000, |world| {
            world
                .resource::<AssetServer>()
                .is_loaded_with_dependencies(&character)
        });
        (app, character)
    }

    fn prepare_character(app: &mut App, character: &Handle<Gltf>) -> Result<(), String> {
        app.world_mut()
            .resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                let model = world
                    .resource::<Assets<Gltf>>()
                    .get(character)
                    .expect("the character is loaded");
                prepare(model, world.resource::<Assets<GltfMesh>>(), &mut meshes)
            })
    }

    fn weights(world: &World, visual: Entity) -> Vec<f32> {
        let mut stack = vec![visual];
        while let Some(entity) = stack.pop() {
            if let Some(morph) = world.get::<MorphWeights>(entity) {
                return morph.weights().to_vec();
            }
            if let Some(children) = world.get::<Children>(entity) {
                stack.extend(children.iter());
            }
        }
        panic!("the visual carries no morph weights");
    }

    #[test]
    fn simultaneous_actors_keep_independent_builds_through_repeated_readiness() {
        let (mut app, character) = app_with_character();
        prepare_character(&mut app, &character).expect("the shipped builds resolve");
        let scene = app
            .world()
            .resource::<Assets<Gltf>>()
            .get(&character)
            .expect("the character is loaded")
            .scenes[0]
            .clone();
        let visuals: Vec<(BodyBuild, Entity)> = BodyBuild::VARIANTS
            .iter()
            // A repeated build must not alias its twin's weights either.
            .chain(BodyBuild::VARIANTS)
            .map(|&build| {
                let visual = app
                    .world_mut()
                    .spawn((
                        WorldAssetRoot(scene.clone()),
                        PendingScene,
                        PlutonianAppearance::with_build(build),
                    ))
                    .observe(scene_ready)
                    .observe(bind_actor_appearance)
                    .id();
                (build, visual)
            })
            .collect();
        let all: Vec<Entity> = visuals.iter().map(|&(_, visual)| visual).collect();
        test_app::step_until(&mut app, 100, |world| {
            all.iter()
                .all(|&visual| world.get::<PendingScene>(visual).is_none())
        });

        let settled: Vec<Vec<f32>> = all
            .iter()
            .map(|&visual| weights(app.world(), visual))
            .collect();
        for (index, (build, _)) in visuals.iter().enumerate() {
            assert_eq!(
                settled[index].iter().any(|&weight| weight != 0.0),
                *build != BodyBuild::Neutral,
                "{build:?} deforms the body only when it is authored"
            );
            for (other, (other_build, _)) in visuals.iter().enumerate() {
                assert_eq!(
                    settled[index] == settled[other],
                    build == other_build,
                    "{build:?} and {other_build:?} hold weights of their own"
                );
            }
        }

        // A changed profile rebinds one actor from the shared source.
        let (_, changed) = visuals[0];
        let (target, twin) = visuals[1];
        app.world_mut()
            .entity_mut(changed)
            .insert(PlutonianAppearance::with_build(target));
        for _ in 0..2 {
            let instance_id = **app
                .world()
                .get::<bevy::world_serialization::WorldInstance>(changed)
                .expect("the visual is instantiated");
            app.world_mut().trigger(WorldInstanceReady {
                entity: changed,
                instance_id,
            });
            app.world_mut().flush();
            assert_eq!(weights(app.world(), changed), weights(app.world(), twin));
        }
        for (&visual, before) in all.iter().zip(&settled).skip(1) {
            assert_eq!(&weights(app.world(), visual), before);
        }
    }

    #[test]
    fn culling_bounds_enclose_every_build() {
        let (mut app, character) = app_with_character();
        prepare_character(&mut app, &character).expect("the shipped builds resolve");
        // A second session prepares the same cached assets again.
        prepare_character(&mut app, &character).expect("preparing is repeatable");
        let mut widened = false;
        for (_, mesh) in app.world().resource::<Assets<Mesh>>().iter() {
            if !mesh.has_morph_targets() {
                continue;
            }
            let bounds = mesh.skinned_mesh_bounds().expect("skinned bounds");
            let neutral = SkinnedMeshBounds::from_mesh(mesh).expect("skinned mesh");
            widened |= *bounds != neutral;
            for &build in BodyBuild::VARIANTS {
                let positions = shaped_positions(mesh, build).expect("readable targets");
                for influence in InfluenceIterator::new(mesh).expect("skinned mesh") {
                    let (_, aabb) = bounds
                        .iter()
                        .find(|(joint, _)| **joint == influence.joint_index)
                        .expect("every influencing joint has bounds");
                    let point = Vec3::from(positions[influence.vertex_index]);
                    assert!(
                        contains(aabb, point),
                        "{build:?} leaves joint {:?} at {point}",
                        influence.joint_index
                    );
                }
            }
        }
        assert!(
            widened,
            "a build adds volume outside the neutral joint bounds"
        );
    }

    fn contains(aabb: &JointAabb, point: Vec3) -> bool {
        const ROUNDING_M: f32 = 1e-5;
        (point - aabb.center)
            .abs()
            .cmple(aabb.half_size + ROUNDING_M)
            .all()
    }

    #[test]
    fn a_build_without_its_exported_target_fails_loading_by_name() {
        let (mut app, character) = app_with_character();
        let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
        for (_, mesh) in meshes.iter_mut() {
            if mesh.has_morph_targets() {
                mesh.set_morph_target_names(vec!["Renamed".into(), "Slim".into()]);
            }
        }
        let error = prepare_character(&mut app, &character).expect_err("a renamed target fails");
        assert!(
            error.contains(CHARACTER_MODEL) && error.contains(BodyBuild::Broad.key()),
            "{error}"
        );
    }
}
