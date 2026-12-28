//! The shared Plutonian appearance binder.
//!
//! Every character visual child (the player's, Nemi's, the guards', the
//! stationed speakers', and the caravan villagers') carries a resolved
//! [`PlutonianAppearance`]. When its scene becomes ready, and again whenever
//! the profile changes, this binder sets the instance's own weights for the
//! profile's body build, then gives each tinted surface role a recoloured
//! clone of its source material and every other role the source itself.
//! Cloning from the source — never mutating a shared asset — is what keeps
//! one person's tint from recolouring a neighbour or the player.
//!
//! A profile may also name a crystalline head growth, hidden while a helmet
//! is worn, and a body marking, worn over any armour and showing the fit
//! made for it. Each is one rigid child of an animated bone. Neither is equipment, so they have no slot,
//! stats, loot, or saved state.
use crate::{
    body_build,
    combat::CombatSystems,
    content::{
        AppearancePiece, BARE_MARKING_FIT, GrowthStyle, PlutonianAppearance, SurfaceRole,
        marking_fit,
    },
    equipment::{
        Equipment, EquipmentSlot, HEAD_BONE, SPINE_BONE, WornEquipment, equipment_bones, sync_worn,
    },
    inventory::ItemKind,
    loading::{PendingScene, scene_ready},
};
use bevy::{
    ecs::system::SystemParam, gltf::Gltf, gltf::GltfMaterialName, mesh::morph::MorphWeights,
    prelude::*, world_serialization::WorldInstanceReady,
};
use std::collections::BTreeMap;

/// Helmet and growth pairs checked together in motion and cleared to show
/// at once. Every pair absent from this list conflicts.
const CLEARED_HELMET_PAIRS: &[(GrowthStyle, ItemKind)] = &[];

/// Profile edits scheduled before this set reach the visual in the same frame.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RefreshAppearance;

pub struct AppearancePlugin;

impl Plugin for AppearancePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AppearanceTintCache>()
            .add_observer(bind_piece_mounts)
            .add_observer(bind_worn_tint)
            .add_systems(
                Update,
                (
                    refresh_appearances.in_set(RefreshAppearance),
                    sync_pieces.after(CombatSystems::Detect).before(sync_worn),
                ),
            );
    }

    /// Load every piece once the asset server exists, before any state
    /// runs, so the title's creation preview and Loading share one set.
    fn finish(&self, app: &mut App) {
        let models = AppearanceModels::load(app.world().resource::<AssetServer>());
        app.insert_resource(models);
    }
}

/// Every registered growth and marking model, since a player may choose any.
///
/// [`AppearancePlugin`] loads the set once for the whole app, and the binder
/// mounts pieces from it, so a character outside the world (such as the
/// character creation preview) can wear them before `GameAssets` exists.
/// Loading waits on these handles and reports a broken one.
#[derive(Resource)]
pub struct AppearanceModels(BTreeMap<AppearancePiece, Handle<Gltf>>);

impl AppearanceModels {
    pub fn load(server: &AssetServer) -> Self {
        Self(
            AppearancePiece::all()
                .map(|piece| (piece, server.load(piece.model_path())))
                .collect(),
        )
    }

    pub fn get(&self, piece: AppearancePiece) -> &Handle<Gltf> {
        self.0
            .get(&piece)
            .expect("every registered appearance piece has a model handle")
    }

    pub fn handles(&self) -> impl Iterator<Item = &Handle<Gltf>> + Clone {
        self.0.values()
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
/// `waiting` holds a chosen piece whose model has not loaded yet, so the
/// mount is reconciled again each frame until it can be spawned.
#[derive(Component)]
struct PieceMount {
    visual: Entity,
    choose: PieceChoice,
    mounted: Option<Entity>,
    waiting: bool,
}

/// A mounted growth or marking model.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MountedPiece {
    visual: Entity,
    pub piece: AppearancePiece,
}

/// Immutable tinted variants cached by source handle and resolved tint for
/// the session, so repeated spawns and repeated readiness share one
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
/// Visuals without the component keep the neutral body and their original
/// materials.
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

/// Bring a visual back in line with its changed profile, in place. Mounted
/// pieces are among its descendants, so they recolour here too; only another
/// style replaces a piece, in [`sync_pieces`]. A scene still loading has no
/// parts to change yet, and [`bind_actor_appearance`] finishes it.
fn refresh_appearances(
    mut changed: Query<
        (Entity, &PlutonianAppearance, &mut Transform),
        Changed<PlutonianAppearance>,
    >,
    mut tints: SceneTints,
    mut morphs: Query<&mut MorphWeights>,
    meshes: Res<Assets<Mesh>>,
) {
    for (visual, appearance, mut transform) in &mut changed {
        let scale = Vec3::splat(appearance.scale());
        if transform.scale != scale {
            transform.scale = scale;
        }
        body_build::apply(
            appearance.build(),
            tints.hierarchy.iter_descendants(visual),
            &mut morphs,
            &meshes,
        );
        tints.apply(visual, appearance);
    }
}

/// The same tint rule for a mounted piece, whose scene is ready on its own,
/// and the fit for whatever its actor already wears.
fn bind_piece(
    ready: On<WorldInstanceReady>,
    pieces: Query<&MountedPiece>,
    visuals: Query<(&PlutonianAppearance, &ChildOf)>,
    actors: Query<&Equipment>,
    mut tints: SceneTints,
    mut fits: MarkingFits,
) {
    if let Ok(mounted) = pieces.get(ready.entity)
        && let Ok((appearance, actor)) = visuals.get(mounted.visual)
    {
        tints.apply(ready.entity, appearance);
        fits.show(ready.entity, actors.get(actor.parent()).ok());
    }
}

#[derive(SystemParam)]
struct MarkingFits<'w, 's> {
    hierarchy: Query<'w, 's, &'static Children>,
    nodes: Query<'w, 's, (&'static Name, &'static mut Visibility), Without<MountedPiece>>,
}

impl MarkingFits<'_, '_> {
    /// Show only the fit made for the body item in `kit`. A piece without
    /// fits, or one whose scene is still loading, has nothing to switch.
    fn show(&mut self, piece: Entity, kit: Option<&Equipment>) {
        let body = kit.and_then(|kit| kit.get(EquipmentSlot::Body));
        let worn = body.as_ref().map_or(BARE_MARKING_FIT, ItemKind::as_str);
        for node in self.hierarchy.iter_descendants(piece) {
            let Ok((name, mut visibility)) = self.nodes.get_mut(node) else {
                continue;
            };
            if let Some(fit) = marking_fit(name) {
                visibility.set_if_neq(if fit == worn {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
    }
}

/// The same tint rule for worn gear, so vestments that cover the body's own
/// cloak still take its colour.
fn bind_worn_tint(
    ready: On<WorldInstanceReady>,
    worn: Query<(), With<WornEquipment>>,
    parents: Query<&ChildOf>,
    appearances: Query<&PlutonianAppearance>,
    mut tints: SceneTints,
) {
    if worn.contains(ready.entity)
        && let Some(appearance) = parents
            .iter_ancestors(ready.entity)
            .find_map(|ancestor| appearances.get(ancestor).ok())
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
        for child in self.hierarchy.iter_descendants(scene) {
            let Ok((name, mut material)) = self.parts.get_mut(child) else {
                continue;
            };
            let Some(role) = SurfaceRole::from_material_name(&name.0) else {
                continue;
            };
            let resolved =
                self.cache
                    .resolve(&mut self.materials, &material.0, appearance.tint(role));
            if let Some(resolved) = resolved
                && material.0 != resolved
            {
                material.0 = resolved;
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
                waiting: false,
            });
        }
    }
    commands.run_system_cached(sync_pieces);
}

/// Reconcile each mounted piece with its profile and its actor's kit,
/// when the mount is new, either of those changes, or its piece is still
/// waiting on its model.
/// A change only triggers it: the result comes from current state, so late
/// readiness and restored kit land on the same single child.
fn sync_pieces(
    mut commands: Commands,
    models: Res<AppearanceModels>,
    gltfs: Res<Assets<Gltf>>,
    visuals: Query<(Ref<PlutonianAppearance>, &ChildOf)>,
    actors: Query<Ref<Equipment>>,
    mut mounts: Query<(Entity, &mut PieceMount)>,
    pieces: Query<(&MountedPiece, &Visibility)>,
    mut fits: MarkingFits,
) {
    for (bone, mut mount) in &mut mounts {
        let Ok((appearance, actor)) = visuals.get(mount.visual) else {
            continue;
        };
        let equipment = actors.get(actor.parent()).ok();
        let kit_changed = equipment.as_ref().is_some_and(|kit| kit.is_changed());
        if !mount.is_added() && !mount.waiting && !appearance.is_changed() && !kit_changed {
            continue;
        }
        let desired = (mount.choose)(&appearance).map(|piece| MountedPiece {
            visual: mount.visual,
            piece,
        });
        let helmet = equipment
            .as_ref()
            .and_then(|kit| kit.get(EquipmentSlot::Helmet));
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
                fits.show(entity, equipment.as_deref());
                continue;
            }
            commands.entity(entity).despawn();
        }
        let scene = desired.map(|mounted| {
            gltfs
                .get(models.get(mounted.piece))
                .and_then(|model| model.scenes.first().cloned())
        });
        let waiting = matches!(scene, Some(None));
        if mount.waiting != waiting {
            mount.waiting = waiting;
        }
        let spawned = desired.zip(scene.flatten()).map(|(mounted, scene)| {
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
                .observe(bind_piece)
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

impl AppearanceTintCache {
    /// The material a surface should wear in place of `current`: its source
    /// when untinted, otherwise the one shared clone for that source and
    /// tint. `current` may itself be a clone. Resolving from its source is
    /// what lets a tint be removed, and keeps repeated tints from compounding.
    ///
    /// `None` means the source has unloaded, which leaves nothing to clone.
    fn resolve(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        current: &Handle<StandardMaterial>,
        tint: Option<[f32; 3]>,
    ) -> Option<Handle<StandardMaterial>> {
        let source = self
            .variants
            .iter()
            .find(|entry| entry.variant == *current)
            .map_or(current, |entry| &entry.source)
            .clone();
        let Some(tint) = tint else {
            return Some(source);
        };
        let key = tint.map(f32::to_bits);
        if let Some(entry) = self
            .variants
            .iter()
            .find(|entry| entry.source == source && entry.tint == key)
        {
            return Some(entry.variant.clone());
        }
        let mut material = materials.get(&source)?.clone();
        material.base_color = Color::srgb(tint[0], tint[1], tint[2]);
        material.emissive = tinted_glow(material.emissive, material.base_color.into());
        let variant = materials.add(material);
        self.variants.push(AppearanceVariant {
            source,
            tint: key,
            variant: variant.clone(),
        });
        Some(variant)
    }
}

/// `glow` in the hue of `tint`, with its brightest channel as strong as
/// before, so a dark tint does not dim it. A surface without a glow gains
/// none, and black has no hue to glow in.
fn tinted_glow(glow: LinearRgba, tint: LinearRgba) -> LinearRgba {
    let peak = tint.red.max(tint.green).max(tint.blue);
    if peak <= 0.0 {
        return LinearRgba::BLACK.with_alpha(glow.alpha);
    }
    let strength = glow.red.max(glow.green).max(glow.blue) / peak;
    LinearRgba::new(
        tint.red * strength,
        tint.green * strength,
        tint.blue * strength,
        glow.alpha,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::AppearanceChoices;

    const TINT: [f32; 3] = [0.42, 0.27, 0.18];
    const OTHER_TINT: [f32; 3] = [0.22, 0.37, 0.37];

    fn authored() -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.07, 0.065, 0.095),
            perceptual_roughness: 0.37,
            metallic: 0.55,
            ..default()
        }
    }

    #[test]
    fn a_piece_whose_model_is_still_loading_mounts_once_it_loads() {
        let mut world = World::new();
        let gltfs = Assets::<Gltf>::default();
        let model = gltfs.reserve_handle();
        world.insert_resource(AppearanceModels(
            AppearancePiece::all()
                .map(|piece| (piece, model.clone()))
                .collect(),
        ));
        world.insert_resource(gltfs);
        let growth = GrowthStyle::ALL[0];
        let choices = AppearanceChoices {
            growth: Some(growth),
            ..default()
        };
        let appearance = PlutonianAppearance::new(choices, 1.0..=1.0).expect("a valid profile");
        let actor = world.spawn_empty().id();
        let visual = world.spawn((appearance, ChildOf(actor))).id();
        let bone = world
            .spawn(PieceMount {
                visual,
                choose: PlutonianAppearance::growth,
                mounted: None,
                waiting: false,
            })
            .id();
        let sync = |world: &mut World| {
            world
                .run_system_cached(sync_pieces)
                .expect("the piece sync runs");
            world
                .query::<(&MountedPiece, &ChildOf)>()
                .iter(world)
                .map(|(mounted, parent)| (mounted.piece, parent.parent()))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            sync(&mut world),
            [],
            "nothing mounts before the model loads"
        );
        world
            .resource_mut::<Assets<Gltf>>()
            .insert(model.id(), crate::loading::test_gltf())
            .expect("the reserved handle takes the model");
        let worn = [(AppearancePiece::Growth(growth), bone)];
        assert_eq!(
            sync(&mut world),
            worn,
            "the waiting mount retries unprompted"
        );
        assert_eq!(sync(&mut world), worn, "and then mounts it only once");
    }

    #[test]
    fn tints_clone_the_source_once_and_removing_one_returns_it() {
        let mut materials = Assets::<StandardMaterial>::default();
        let mut cache = AppearanceTintCache::default();
        let source = materials.add(authored());
        let mut wear = |current: &Handle<StandardMaterial>, tint| {
            cache
                .resolve(&mut materials, current, tint)
                .expect("the source is loaded")
        };

        assert_eq!(wear(&source, None), source);
        let first = wear(&source, Some(TINT));
        let second = wear(&source, Some(OTHER_TINT));
        assert!(first != source && second != source && first != second);
        // From any state, the same request lands on the same material.
        for current in [&source, &first, &second] {
            assert_eq!(wear(current, Some(TINT)), first);
            assert_eq!(wear(current, Some(OTHER_TINT)), second);
            assert_eq!(wear(current, None), source);
        }

        assert_eq!(materials.len(), 3, "one source and one clone per tint");
        let original = materials.get(&source).expect("the source survives");
        assert_eq!(original.base_color, authored().base_color);
        for (variant, [red, green, blue]) in [(&first, TINT), (&second, OTHER_TINT)] {
            let material = materials.get(variant).expect("the clone survives");
            assert_eq!(material.base_color, Color::srgb(red, green, blue));
            assert_eq!(
                material.perceptual_roughness,
                authored().perceptual_roughness
            );
            assert_eq!(material.metallic, authored().metallic);
            assert_eq!(material.emissive, authored().emissive);
        }
    }

    #[test]
    fn a_tint_recolours_an_existing_glow_and_keeps_its_strength() {
        let glow = LinearRgba::new(0.5, 2.5, 2.0, 1.0);
        let hue = Color::srgb(TINT[0], TINT[1], TINT[2]).to_linear();
        // The tint's strongest channel is red; the glow's is green.
        let tinted = tinted_glow(glow, hue);
        assert!((tinted.red - glow.green).abs() < 1e-5, "{tinted:?}");
        assert!((tinted.green / tinted.red - hue.green / hue.red).abs() < 1e-5);
        assert!((tinted.blue / tinted.red - hue.blue / hue.red).abs() < 1e-5);
        assert_eq!(tinted_glow(LinearRgba::BLACK, hue), LinearRgba::BLACK);
        assert_eq!(tinted_glow(glow, LinearRgba::BLACK), LinearRgba::BLACK);
    }
}
