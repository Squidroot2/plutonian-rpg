use super::AreaTerrain;
use avian3d::prelude::*;
use bevy::{
    asset::RenderAssetUsages,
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
