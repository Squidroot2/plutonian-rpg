use super::{AreaTerrain, SessionEntity, SpawnAreaContent, WorldLayout};
use crate::{
    content::{AreaKind, Areas},
    loading::GameAssets,
};
use avian3d::prelude::*;
use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode},
    prelude::*,
    render::render_resource::{
        Extent3d, TextureDataOrder, TextureDimension, TextureFormat, TextureViewDescriptor,
        TextureViewDimension,
    },
};

pub(super) const SKY_INTENSITY: f32 = 1400.0;
pub(super) const OUTDOOR_FILL_FRACTION: f32 = 0.90;

#[derive(Resource)]
pub(super) struct PolarSky(pub(super) EnvironmentMapLight);

/// Node names a backdrop model must supply for [`NightSky`].
pub const SKY_NODE_NAMES: [&str; 2] = ["Polar night", "Charon"];

pub(super) fn install(app: &mut App) {
    app.init_resource::<GlobalAmbientLight>()
        .add_systems(Startup, prepare_maps)
        .add_observer(spawn_outdoor_sky);
}

/// Spawn the directional key/aurora fill pair for every Campaign outdoor Area,
/// and build [`NightSky`] when the Area declares a backdrop record.
pub(super) fn spawn_outdoor_sky(
    event: On<SpawnAreaContent>,
    areas: Res<Areas>,
    layout: Res<WorldLayout>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    sky: NightSky,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let Some(definition) = areas.get(event.area) else {
        return;
    };
    if definition.kind != AreaKind::Outdoor {
        return;
    }
    super::spawn_sky_lights(&mut commands);
    let Some(backdrop) = &definition.backdrop else {
        return;
    };
    let Some(handle) = assets.backdrop(event.area) else {
        return;
    };
    let center = areas
        .local_to_world(event.area, backdrop.center_local)
        .expect("validated backdrop world center");
    sky.spawn(&mut commands, &models, handle, Vec3::from_array(center));
}

fn prepare_maps(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let diffuse = include_bytes!("../../../../assets/lighting/polar-diffuse.rgba8");
    let specular = include_bytes!("../../../../assets/lighting/polar-specular.rgba8");
    commands.insert_resource(PolarSky(EnvironmentMapLight {
        diffuse_map: images.add(cubemap(diffuse, 8, 1)),
        specular_map: images.add(cubemap(specular, 32, 6)),
        ..default()
    }));
}

fn cubemap(bytes: &[u8], size: u32, levels: u32) -> Image {
    let mut image = Image::new_uninit(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.data = Some(bytes.to_vec());
    image.data_order = TextureDataOrder::MipMajor;
    image.texture_descriptor.mip_level_count = levels;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image
}

/// Hangs the outpost's authored panorama and moon over another Area,
/// so a second open sky needs no second copy of their textures.
#[derive(SystemParam)]
pub(crate) struct NightSky<'w> {
    server: Res<'w, AssetServer>,
    nodes: Res<'w, Assets<GltfNode>>,
    meshes: Res<'w, Assets<GltfMesh>>,
}

impl NightSky<'_> {
    /// Charon stands this much farther out than over the outpost, and is as much
    /// larger, so it keeps its place in the sky across a longer walk.
    const MOON_REACH: f32 = 4.0;

    /// Spawn the sky around `center`. The node names are the backdrop's own, so
    /// scene lighting and the aurora bind to them the same way.
    pub(crate) fn spawn(
        &self,
        commands: &mut Commands,
        models: &Assets<Gltf>,
        backdrop: &Handle<Gltf>,
        center: Vec3,
    ) {
        let model_path = backdrop.path();
        for (name, reach) in [
            (SKY_NODE_NAMES[0], 1.0),
            (SKY_NODE_NAMES[1], Self::MOON_REACH),
        ] {
            let node = models
                .get(backdrop)
                .and_then(|model| model.named_nodes.get(name))
                .and_then(|node| self.nodes.get(node))
                .unwrap_or_else(|| {
                    panic!("backdrop model {model_path:?} is missing its {name} node")
                });
            let mesh = node
                .mesh
                .as_ref()
                .and_then(|mesh| self.meshes.get(mesh))
                .unwrap_or_else(|| {
                    panic!("backdrop model {model_path:?} node {name} is missing its mesh")
                });
            commands
                .spawn((
                    SessionEntity,
                    Name::new(name),
                    Transform {
                        translation: center + node.transform.translation * reach,
                        rotation: node.transform.rotation,
                        scale: node.transform.scale * reach,
                    },
                    Visibility::default(),
                ))
                .with_children(|body| {
                    for primitive in &mesh.primitives {
                        let material = primitive
                            .material
                            .as_ref()
                            .and_then(|material| self.surface(material))
                            .unwrap_or_else(|| {
                                panic!("backdrop model {model_path:?} node {name} has no material")
                            });
                        body.spawn((Mesh3d(primitive.mesh.clone()), MeshMaterial3d(material)));
                    }
                });
        }
    }

    /// The renderer's material for an imported one, which the glTF loader keeps
    /// beside it under a `/std` label.
    fn surface(&self, material: &Handle<GltfMaterial>) -> Option<Handle<StandardMaterial>> {
        let path = self.server.get_path(material.id())?;
        let label = format!("{}/std", path.label()?);
        self.server.get_handle(path.clone_owned().with_label(label))
    }
}

/// Only authored terrain can shelter the player. Ignore moving actors,
/// pickups and projectiles that happen to cross the upward ray.
pub(super) fn is_sky_exposed(
    surface_ready: bool,
    position: Vec3,
    spatial: &SpatialQuery,
    terrain: &Query<(), With<AreaTerrain>>,
    colliders: &Query<&ColliderOf>,
) -> bool {
    surface_ready
        && spatial
            .cast_ray_predicate(
                position,
                Dir3::Y,
                f32::MAX,
                false,
                &SpatialQueryFilter::default(),
                &|entity| {
                    terrain.contains(colliders.get(entity).map_or(entity, |owner| owner.body))
                },
            )
            .is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{content::AreaId, world::SurfaceKeyLight};

    fn test_app(areas: Areas, layout: WorldLayout) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_resource::<Assets<Gltf>>()
            .init_resource::<Assets<GltfNode>>()
            .init_resource::<Assets<GltfMesh>>()
            .insert_resource(areas)
            .insert_resource(layout)
            .insert_resource(GameAssets::test_stub(
                crate::content::test_items(),
                Handle::default(),
            ))
            .add_observer(spawn_outdoor_sky);
        app
    }

    fn sky_counts(world: &mut World) -> (usize, usize, usize, usize) {
        let key = world
            .query_filtered::<Entity, With<SurfaceKeyLight>>()
            .iter(world)
            .count();
        let mut names = world.query::<&Name>();
        let mut fill = 0;
        let mut polar = 0;
        let mut charon = 0;
        for name in names.iter(world) {
            match name.as_str() {
                "Aurora fill" => fill += 1,
                "Polar night" => polar += 1,
                "Charon" => charon += 1,
                _ => {}
            }
        }
        (key, fill, polar, charon)
    }

    #[test]
    fn outdoor_sky_lights_follow_area_kind_and_backdrop_presence() {
        let mut areas = crate::content::test_areas();
        let mut no_backdrop = areas.expect(AreaId::ClaraAbbey).clone();
        no_backdrop.id = AreaId::new("plain_outdoor");
        no_backdrop.backdrop = None;
        areas.areas.push(no_backdrop);

        // Outdoor Area with no backdrop gets directional pair only, no sky roots.
        let mut app = test_app(areas.clone(), WorldLayout::Campaign);
        app.world_mut().trigger(SpawnAreaContent {
            area: AreaId::new("plain_outdoor"),
            seed_pickups: true,
        });
        app.world_mut().flush();
        assert_eq!(sky_counts(app.world_mut()), (1, 1, 0, 0));

        // Nivalis Basin gets directional pair only (its terrain supplies the sky).
        let mut nivalis = test_app(areas.clone(), WorldLayout::Campaign);
        nivalis.world_mut().trigger(SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: true,
        });
        nivalis.world_mut().flush();
        assert_eq!(sky_counts(nivalis.world_mut()), (1, 1, 0, 0));

        // Interior Area gets neither directional pair nor sky roots.
        let mut interior = test_app(areas.clone(), WorldLayout::Campaign);
        interior.world_mut().trigger(SpawnAreaContent {
            area: AreaId::OldRelay,
            seed_pickups: true,
        });
        interior.world_mut().flush();
        assert_eq!(sky_counts(interior.world_mut()), (0, 0, 0, 0));

        // SmokeArena leaves directional spawning to spawn_lights.
        let mut smoke = test_app(areas, WorldLayout::SmokeArena);
        smoke.world_mut().trigger(SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: true,
        });
        smoke.world_mut().flush();
        assert_eq!(sky_counts(smoke.world_mut()), (0, 0, 0, 0));
    }
}
