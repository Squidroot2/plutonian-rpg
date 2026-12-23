//! The shared Plutonian appearance binder.
//!
//! Every character visual child (the player's, Nemi's, the guards', the
//! stationed speakers', and the caravan villagers') carries a resolved
//! [`NpcAppearance`]. When its scene becomes ready, this binder clones the
//! source material for each requested surface role, changes only the base
//! colour, and assigns the clone to the matching instance meshes. Cloning
//! from the source — never mutating a shared asset — is what keeps one
//! person's tint from recolouring a neighbour or the player.
use crate::content::{NpcAppearance, SurfaceRole};
use bevy::{gltf::GltfMaterialName, prelude::*, world_serialization::WorldInstanceReady};

pub(crate) struct AppearancePlugin;

impl Plugin for AppearancePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AppearanceTintCache>();
    }
}

/// Immutable tinted variants cached by source handle and resolved tint for
/// the asset lifetime, so repeated spawns and repeated readiness share one
/// clone instead of minting a new asset per binding.
#[derive(Resource, Default)]
pub(crate) struct AppearanceTintCache {
    variants: Vec<AppearanceVariant>,
}

struct AppearanceVariant {
    source: Handle<StandardMaterial>,
    tint: [u32; 3],
    variant: Handle<StandardMaterial>,
}

/// Bind the tints of the visual child's [`NpcAppearance`] onto its ready
/// scene instance, alongside sole contact, animation, and equipment.
/// Visuals without the component (and neutral profiles with no tints) keep
/// their original materials untouched.
pub(crate) fn bind_actor_appearance(
    ready: On<WorldInstanceReady>,
    appearances: Query<&NpcAppearance>,
    hierarchy: Query<&Children>,
    mut parts: Query<(&GltfMaterialName, &mut MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cache: ResMut<AppearanceTintCache>,
) {
    let Ok(appearance) = appearances.get(ready.entity) else {
        return;
    };
    if !appearance.has_tints() {
        return;
    }
    let mut targets = Vec::new();
    for child in hierarchy.iter_descendants(ready.entity) {
        let Ok((name, material)) = parts.get_mut(child) else {
            continue;
        };
        let Some(role) = SurfaceRole::from_material_name(&name.0) else {
            continue;
        };
        let Some(tint) = appearance.tint(role) else {
            continue;
        };
        targets.push((child, tint, material.0.clone()));
    }
    let assignments = tinted_assignments(&targets, &mut materials, &mut cache);
    for (entity, variant) in assignments {
        if let Ok((_, mut material)) = parts.get_mut(entity) {
            material.0 = variant;
        }
    }
}

/// Resolve one tinted clone per target mesh, preserving every material
/// property except the base colour. Targets already carrying a tint
/// resolve from that clone by absolute colour assignment, so rebinding
/// can never compound a tint.
fn tinted_assignments(
    targets: &[(Entity, [f32; 3], Handle<StandardMaterial>)],
    materials: &mut Assets<StandardMaterial>,
    cache: &mut AppearanceTintCache,
) -> Vec<(Entity, Handle<StandardMaterial>)> {
    let mut assignments = Vec::with_capacity(targets.len());
    for (entity, tint, source) in targets {
        let Some(variant) = tinted_variant(cache, materials, source, *tint) else {
            continue;
        };
        assignments.push((*entity, variant));
    }
    assignments
}

fn tinted_variant(
    cache: &mut AppearanceTintCache,
    materials: &mut Assets<StandardMaterial>,
    source: &Handle<StandardMaterial>,
    tint: [f32; 3],
) -> Option<Handle<StandardMaterial>> {
    let key = tint.map(f32::to_bits);
    if let Some(entry) = cache
        .variants
        .iter()
        .find(|entry| &entry.source == source && entry.tint == key)
    {
        return Some(entry.variant.clone());
    }
    let mut variant = materials.get(source)?.clone();
    variant.base_color = Color::srgb(tint[0], tint[1], tint[2]);
    let handle = materials.add(variant);
    cache.variants.push(AppearanceVariant {
        source: source.clone(),
        tint: key,
        variant: handle.clone(),
    });
    Some(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn differently_tinted_instances_never_alter_one_another_the_source_or_the_player() {
        let mut materials = Assets::<StandardMaterial>::default();
        let source = materials.add(StandardMaterial {
            base_color: Color::srgb(0.07, 0.065, 0.095),
            perceptual_roughness: 0.37,
            metallic: 0.55,
            emissive: LinearRgba::new(0.1, 0.2, 0.3, 1.0),
            ..default()
        });
        let mut world = World::new();
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let respawned = world.spawn_empty().id();
        let player_mesh = world.spawn_empty().id();
        // Every character mesh starts on the one shared source material.
        let mut meshes: BTreeMap<Entity, Handle<StandardMaterial>> = [
            (first, source.clone()),
            (second, source.clone()),
            (respawned, source.clone()),
            (player_mesh, source.clone()),
        ]
        .into_iter()
        .collect();

        let tint_a = [0.42, 0.27, 0.18];
        let tint_b = [0.22, 0.37, 0.37];
        let mut cache = AppearanceTintCache::default();
        let assignments = tinted_assignments(
            &[
                (first, tint_a, source.clone()),
                (second, tint_b, source.clone()),
            ],
            &mut materials,
            &mut cache,
        );
        for (entity, variant) in assignments {
            meshes.insert(entity, variant);
        }

        let variant_a = meshes[&first].clone();
        let variant_b = meshes[&second].clone();
        assert_ne!(variant_a, source, "a tint owns its material clone");
        assert_ne!(
            variant_a, variant_b,
            "different tints never share a variant"
        );
        for (variant, tint) in [(&variant_a, tint_a), (&variant_b, tint_b)] {
            let material = materials.get(variant).expect("the tinted variant survives");
            assert_eq!(
                material.base_color,
                Color::srgb(tint[0], tint[1], tint[2]),
                "only the intended colour changes"
            );
            assert_eq!(
                material.perceptual_roughness, 0.37,
                "roughness is preserved"
            );
            assert_eq!(material.metallic, 0.55, "metallic is preserved");
            assert_eq!(
                material.emissive,
                LinearRgba::new(0.1, 0.2, 0.3, 1.0),
                "emissive is preserved"
            );
        }
        let original = materials
            .get(&source)
            .expect("the source material survives");
        assert_eq!(original.base_color, Color::srgb(0.07, 0.065, 0.095));
        assert_eq!(
            meshes[&player_mesh], source,
            "the neutral player keeps the untouched source material"
        );

        // Repeated spawning and repeated readiness reuse the cached variant
        // for the same source and tint, in a fresh instance.
        let respawned_assignments = tinted_assignments(
            &[(respawned, tint_a, source.clone())],
            &mut materials,
            &mut cache,
        );
        assert_eq!(
            respawned_assignments,
            [(respawned, variant_a.clone())],
            "a respawn with the same tint reuses the cached variant"
        );

        // Rebinding an already tinted mesh from its clone cannot compound
        // the tint: the colour is assigned absolutely from the source tint.
        let rebound = tinted_assignments(&[(first, tint_a, variant_a)], &mut materials, &mut cache);
        let rebound_material = materials
            .get(&rebound[0].1)
            .expect("the rebound variant survives");
        assert_eq!(
            rebound_material.base_color,
            Color::srgb(tint_a[0], tint_a[1], tint_a[2]),
            "rebinding never compounds a tint"
        );
        assert_eq!(
            rebound_material.perceptual_roughness, 0.37,
            "rebinding still preserves unrelated properties"
        );
    }
}
