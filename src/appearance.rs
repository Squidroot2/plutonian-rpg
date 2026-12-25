//! The shared Plutonian appearance binder.
//!
//! Every character visual child (the player's, Nemi's, the guards', the
//! stationed speakers', and the caravan villagers') carries a resolved
//! [`NpcAppearance`]. When its scene becomes ready, this binder sets the
//! instance's own weights for the profile's body build, then clones the
//! source material for each requested surface role, changes only the base
//! colour, and assigns the clone to the matching instance meshes. Cloning
//! from the source — never mutating a shared asset — is what keeps one
//! person's tint from recolouring a neighbour or the player.
//!
//! A profile may also name a crystalline head growth: one rigid child of
//! the animated head bone, hidden while a helmet is worn. It is anatomy,
//! so it has no equipment slot, stats, loot, or saved state.
use crate::{
    body_build,
    combat::CombatSystems,
    content::{GrowthStyle, NpcAppearance, SurfaceRole},
    equipment::{Equipment, EquipmentSlot, HEAD_BONE, equipment_bones, sync_worn},
    inventory::ItemKind,
    loading::{GameAssets, PendingScene, scene_ready},
};
use bevy::{
    ecs::system::SystemParam, gltf::Gltf, gltf::GltfMaterialName, mesh::morph::MorphWeights,
    prelude::*, world_serialization::WorldInstanceReady,
};

/// Helmet and growth pairs checked together in motion and cleared to show
/// at once. Every pair absent from this list conflicts.
const CLEARED_HELMET_PAIRS: &[(GrowthStyle, ItemKind)] = &[];

pub(crate) struct AppearancePlugin;

impl Plugin for AppearancePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AppearanceTintCache>()
            .add_observer(bind_growth_mount)
            .add_systems(
                Update,
                sync_growths.after(CombatSystems::Detect).before(sync_worn),
            );
    }
}

/// Marks a character's head bone with the visual child whose profile it
/// serves, and tracks the one growth mounted there.
#[derive(Component)]
struct GrowthMount {
    visual: Entity,
    growth: Option<Entity>,
}

/// The mounted growth model.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeadGrowth {
    visual: Entity,
    pub(crate) style: GrowthStyle,
    tint: Option<[f32; 3]>,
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

/// Bind the visual child's [`NpcAppearance`] build and tints onto its ready
/// scene instance, alongside sole contact, animation, and equipment.
/// Visuals without the component keep the neutral body, and profiles with
/// no tints keep their original materials untouched.
pub(crate) fn bind_actor_appearance(
    ready: On<WorldInstanceReady>,
    appearances: Query<&NpcAppearance>,
    mut tints: SceneTints,
    mut morphs: Query<&mut MorphWeights>,
    meshes: Res<Assets<Mesh>>,
) {
    let Ok(appearance) = appearances.get(ready.entity) else {
        return;
    };
    body_build::apply(
        appearance.build(),
        tints.hierarchy.iter_descendants(ready.entity),
        &mut morphs,
        &meshes,
    );
    tints.apply(ready.entity, appearance);
}

/// The same tint rule for a growth, whose scene is ready on its own.
fn bind_growth_tint(
    ready: On<WorldInstanceReady>,
    growths: Query<&HeadGrowth>,
    appearances: Query<&NpcAppearance>,
    mut tints: SceneTints,
) {
    if let Ok(growth) = growths.get(ready.entity)
        && let Ok(appearance) = appearances.get(growth.visual)
    {
        tints.apply(ready.entity, appearance);
    }
}

#[derive(SystemParam)]
pub(crate) struct SceneTints<'w, 's> {
    hierarchy: Query<'w, 's, &'static Children>,
    parts: Query<
        'w,
        's,
        (
            &'static GltfMaterialName,
            &'static mut MeshMaterial3d<StandardMaterial>,
        ),
    >,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    cache: ResMut<'w, AppearanceTintCache>,
}

impl SceneTints<'_, '_> {
    fn apply(&mut self, scene: Entity, appearance: &NpcAppearance) {
        if !appearance.has_tints() {
            return;
        }
        let mut targets = Vec::new();
        for child in self.hierarchy.iter_descendants(scene) {
            let Ok((name, material)) = self.parts.get_mut(child) else {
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
        let assignments = tinted_assignments(&targets, &mut self.materials, &mut self.cache);
        for (entity, variant) in assignments {
            if let Ok((_, mut material)) = self.parts.get_mut(entity) {
                material.0 = variant;
            }
        }
    }
}

/// Mark the head bone of a ready character scene, and mount its growth in
/// the same flush, so Area readiness counts the growth scene before the
/// character stops being pending.
fn bind_growth_mount(
    ready: On<WorldInstanceReady>,
    appearances: Query<(), With<NpcAppearance>>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut commands: Commands,
) {
    if !appearances.contains(ready.entity) {
        return;
    }
    let Some(&head) = equipment_bones(ready.entity, &children, &names).get(HEAD_BONE) else {
        return;
    };
    commands.entity(head).insert_if_new(GrowthMount {
        visual: ready.entity,
        growth: None,
    });
    commands.run_system_cached(sync_growths);
}

/// Reconcile each mounted growth with its profile and its actor's helmet,
/// when the mount is new or either of those changes.
/// A change only triggers it: the result comes from current state, so late
/// readiness and restored kit land on the same single child.
fn sync_growths(
    mut commands: Commands,
    assets: Option<Res<GameAssets>>,
    gltfs: Res<Assets<Gltf>>,
    visuals: Query<(Ref<NpcAppearance>, &ChildOf)>,
    actors: Query<Ref<Equipment>>,
    mut mounts: Query<(Entity, &mut GrowthMount)>,
    growths: Query<(&HeadGrowth, &Visibility)>,
) {
    let Some(assets) = assets else {
        return;
    };
    for (head, mut mount) in &mut mounts {
        let Ok((appearance, actor)) = visuals.get(mount.visual) else {
            continue;
        };
        let equipment = actors.get(actor.parent()).ok();
        let kit_changed = equipment.as_ref().is_some_and(|kit| kit.is_changed());
        if !mount.is_added() && !appearance.is_changed() && !kit_changed {
            continue;
        }
        let desired = appearance.growth().map(|style| HeadGrowth {
            visual: mount.visual,
            style,
            tint: appearance.tint(SurfaceRole::Growth),
        });
        let helmet = equipment.and_then(|kit| kit.get(EquipmentSlot::Helmet));
        let visibility = desired.map_or(Visibility::Inherited, |growth| {
            growth_visibility(growth.style, helmet)
        });
        let existing = mount
            .growth
            .and_then(|entity| growths.get(entity).ok().map(|found| (entity, found)));
        if let Some((entity, (&growth, &shown))) = existing {
            if Some(growth) == desired {
                if shown != visibility {
                    commands.entity(entity).insert(visibility);
                }
                continue;
            }
            commands.entity(entity).despawn();
        }
        let spawned = desired.map(|growth| {
            let scene = gltfs
                .get(&assets.growths[&growth.style])
                .expect("referenced growth models must remain loaded after asset validation")
                .scenes[0]
                .clone();
            commands
                .spawn((
                    Name::new(format!("Head growth {}", growth.style.key())),
                    growth,
                    PendingScene,
                    WorldAssetRoot(scene),
                    Transform::default(),
                    visibility,
                    ChildOf(head),
                ))
                .observe(scene_ready)
                .observe(bind_growth_tint)
                .id()
        });
        if mount.growth != spawned {
            mount.growth = spawned;
        }
    }
}

fn growth_visibility(style: GrowthStyle, helmet: Option<ItemKind>) -> Visibility {
    match helmet {
        Some(helmet) if !CLEARED_HELMET_PAIRS.contains(&(style, helmet)) => Visibility::Hidden,
        _ => Visibility::Inherited,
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
    // Always start from the true source. A repeated binding hands us the
    // previously tinted variant: with the same tint it is already correct
    // and is reused as-is; with another tint its origin is the source to
    // clone, so the cache never grows variant-of-variant entries.
    let mut origin = source.clone();
    loop {
        match cache.variants.iter().find(|entry| entry.variant == origin) {
            Some(entry) if entry.tint == key => return Some(origin),
            Some(entry) => origin = entry.source.clone(),
            None => break,
        }
    }
    if let Some(entry) = cache
        .variants
        .iter()
        .find(|entry| entry.source == origin && entry.tint == key)
    {
        return Some(entry.variant.clone());
    }
    let mut variant = materials.get(&origin)?.clone();
    variant.base_color = Color::srgb(tint[0], tint[1], tint[2]);
    let handle = materials.add(variant);
    cache.variants.push(AppearanceVariant {
        source: origin,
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

        // Rebinding an already tinted mesh starts from the true source: the
        // same tint reuses the variant as-is instead of cloning it again,
        // and another tint resolves through the cached origin instead of
        // cloning the clone.
        let rebound = tinted_assignments(
            &[(first, tint_a, variant_a.clone())],
            &mut materials,
            &mut cache,
        );
        assert_eq!(
            rebound,
            [(first, variant_a.clone())],
            "rebinding with the same tint reuses the variant"
        );
        let retinted =
            tinted_assignments(&[(first, tint_b, variant_a)], &mut materials, &mut cache);
        assert_eq!(
            retinted,
            [(first, variant_b.clone())],
            "rebinding with another tint resolves from the true source"
        );
        let retinted_material = materials
            .get(&retinted[0].1)
            .expect("the retinted variant survives");
        assert_eq!(
            retinted_material.base_color,
            Color::srgb(tint_b[0], tint_b[1], tint_b[2]),
            "rebinding never compounds a tint"
        );
        assert_eq!(
            retinted_material.perceptual_roughness, 0.37,
            "rebinding still preserves unrelated properties"
        );
    }
}
