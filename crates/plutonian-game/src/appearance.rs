//! The shared Plutonian appearance binder.
//!
//! Every character visual child (the player's, Nemi's, the guards', the
//! stationed speakers', and the caravan villagers') carries a resolved
//! [`PlutonianAppearance`]. When its scene becomes ready, this binder sets the
//! instance's own weights for the profile's body build, then clones the
//! source material for each requested surface role, changes only the base
//! colour, and assigns the clone to the matching instance meshes. Cloning
//! from the source — never mutating a shared asset — is what keeps one
//! person's tint from recolouring a neighbour or the player.
//!
//! A profile may also name a crystalline head growth, hidden while a helmet
//! is worn, and a body marking, worn over any armour. Each is one rigid
//! child of an animated bone. Neither is equipment, so they have no slot,
//! stats, loot, or saved state.
use crate::{
    body_build,
    combat::CombatSystems,
    content::{AppearancePiece, GrowthStyle, PlutonianAppearance, SurfaceRole},
    equipment::{Equipment, EquipmentSlot, HEAD_BONE, SPINE_BONE, equipment_bones, sync_worn},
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

pub struct AppearancePlugin;

impl Plugin for AppearancePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AppearanceTintCache>()
            .add_observer(bind_piece_mounts)
            .add_systems(
                Update,
                sync_pieces.after(CombatSystems::Detect).before(sync_worn),
            );
    }
}

/// The bones that carry a profile's pieces, with the piece each one takes.
const PIECE_MOUNTS: [(&str, PieceChoice); 2] = [
    (HEAD_BONE, PlutonianAppearance::growth),
    (SPINE_BONE, PlutonianAppearance::marking),
];

type PieceChoice = fn(&PlutonianAppearance) -> Option<AppearancePiece>;

/// Marks a character's bone with the visual child whose profile it
/// serves, and tracks the one piece mounted there.
#[derive(Component)]
struct PieceMount {
    visual: Entity,
    choose: PieceChoice,
    mounted: Option<Entity>,
}

/// A mounted growth or marking model.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MountedPiece {
    visual: Entity,
    pub piece: AppearancePiece,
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

/// Bind the visual child's [`PlutonianAppearance`] build and tints onto its ready
/// scene instance, alongside sole contact, animation, and equipment.
/// Visuals without the component keep the neutral body, and profiles with
/// no tints keep their original materials untouched.
pub fn bind_actor_appearance(
    ready: On<WorldInstanceReady>,
    appearances: Query<&PlutonianAppearance>,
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

/// The same tint rule for a mounted piece, whose scene is ready on its own.
fn bind_piece_tint(
    ready: On<WorldInstanceReady>,
    pieces: Query<&MountedPiece>,
    appearances: Query<&PlutonianAppearance>,
    mut tints: SceneTints,
) {
    if let Ok(mounted) = pieces.get(ready.entity)
        && let Ok(appearance) = appearances.get(mounted.visual)
    {
        tints.apply(ready.entity, appearance);
    }
}

#[derive(SystemParam)]
pub struct SceneTints<'w, 's> {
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
    fn apply(&mut self, scene: Entity, appearance: &PlutonianAppearance) {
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

/// Mark the mount bones of a ready character scene, and mount its pieces in
/// the same flush, so Area readiness counts their scenes before the
/// character stops being pending.
fn bind_piece_mounts(
    ready: On<WorldInstanceReady>,
    appearances: Query<(), With<PlutonianAppearance>>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut commands: Commands,
) {
    if !appearances.contains(ready.entity) {
        return;
    }
    let bones = equipment_bones(ready.entity, &children, &names);
    for (name, choose) in PIECE_MOUNTS {
        if let Some(&bone) = bones.get(name) {
            commands.entity(bone).insert_if_new(PieceMount {
                visual: ready.entity,
                choose,
                mounted: None,
            });
        }
    }
    commands.run_system_cached(sync_pieces);
}

/// Reconcile each mounted piece with its profile and its actor's helmet,
/// when the mount is new or either of those changes.
/// A change only triggers it: the result comes from current state, so late
/// readiness and restored kit land on the same single child.
fn sync_pieces(
    mut commands: Commands,
    assets: Option<Res<GameAssets>>,
    gltfs: Res<Assets<Gltf>>,
    visuals: Query<(Ref<PlutonianAppearance>, &ChildOf)>,
    actors: Query<Ref<Equipment>>,
    mut mounts: Query<(Entity, &mut PieceMount)>,
    pieces: Query<(&MountedPiece, &Visibility)>,
) {
    let Some(assets) = assets else {
        return;
    };
    for (bone, mut mount) in &mut mounts {
        let Ok((appearance, actor)) = visuals.get(mount.visual) else {
            continue;
        };
        let equipment = actors.get(actor.parent()).ok();
        let kit_changed = equipment.as_ref().is_some_and(|kit| kit.is_changed());
        if !mount.is_added() && !appearance.is_changed() && !kit_changed {
            continue;
        }
        let desired = (mount.choose)(&appearance).map(|piece| MountedPiece {
            visual: mount.visual,
            piece,
            tint: appearance.tint(piece.surface_role()),
        });
        let helmet = equipment.and_then(|kit| kit.get(EquipmentSlot::Helmet));
        let visibility = desired.map_or(Visibility::Inherited, |mounted| {
            piece_visibility(mounted.piece, helmet)
        });
        let existing = mount
            .mounted
            .and_then(|entity| pieces.get(entity).ok().map(|found| (entity, found)));
        if let Some((entity, (&mounted, &shown))) = existing {
            if Some(mounted) == desired {
                if shown != visibility {
                    commands.entity(entity).insert(visibility);
                }
                continue;
            }
            commands.entity(entity).despawn();
        }
        let spawned = desired.map(|mounted| {
            let scene = gltfs
                .get(&assets.appearance_pieces[&mounted.piece])
                .expect("referenced appearance models must remain loaded after asset validation")
                .scenes[0]
                .clone();
            commands
                .spawn((
                    Name::new(format!("Appearance {}", mounted.piece.key())),
                    mounted,
                    PendingScene,
                    WorldAssetRoot(scene),
                    Transform::default(),
                    visibility,
                    ChildOf(bone),
                ))
                .observe(scene_ready)
                .observe(bind_piece_tint)
                .id()
        });
        if mount.mounted != spawned {
            mount.mounted = spawned;
        }
    }
}

/// Only growths share the helmet's space; markings always show.
fn piece_visibility(piece: AppearancePiece, helmet: Option<ItemKind>) -> Visibility {
    match (piece, helmet) {
        (AppearancePiece::Growth(style), Some(helmet))
            if !CLEARED_HELMET_PAIRS.contains(&(style, helmet)) =>
        {
            Visibility::Hidden
        }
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
