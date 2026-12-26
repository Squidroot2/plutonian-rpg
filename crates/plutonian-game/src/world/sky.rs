use super::{AreaTerrain, SessionEntity};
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

pub(super) fn install(app: &mut App) {
    app.init_resource::<GlobalAmbientLight>()
        .add_systems(Startup, prepare_maps);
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

    /// Spawn the sky around `center`. The node names are the outpost's own, so
    /// scene lighting and the aurora bind to them the same way.
    pub(crate) fn spawn(
        &self,
        commands: &mut Commands,
        models: &Assets<Gltf>,
        outpost: &Handle<Gltf>,
        center: Vec3,
    ) {
        for (name, reach) in [("Polar night", 1.0), ("Charon", Self::MOON_REACH)] {
            let node = models
                .get(outpost)
                .and_then(|model| model.named_nodes.get(name))
                .and_then(|node| self.nodes.get(node))
                .unwrap_or_else(|| panic!("the outpost model is missing its {name} node"));
            let mesh = node
                .mesh
                .as_ref()
                .and_then(|mesh| self.meshes.get(mesh))
                .unwrap_or_else(|| panic!("the outpost's {name} node is missing its mesh"));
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
                            .unwrap_or_else(|| panic!("the outpost's {name} has no material"));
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
