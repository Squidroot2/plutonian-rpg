use super::{Area, AreaInstance, AreaTerrain, WorldLayout};
use crate::{camera::FollowCamera, player::Player};
use avian3d::prelude::*;
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{
        Extent3d, TextureDataOrder, TextureDimension, TextureFormat, TextureViewDescriptor,
        TextureViewDimension,
    },
};

const SKY_INTENSITY: f32 = 1400.0;
const OUTDOOR_FILL_FRACTION: f32 = 0.90;

#[derive(Resource)]
struct PolarSky(EnvironmentMapLight);

pub(super) fn install(app: &mut App) {
    app.init_resource::<GlobalAmbientLight>()
        .add_systems(Startup, prepare_maps)
        .add_systems(PostUpdate, sync_sky.after(crate::camera::follow));
}

fn prepare_maps(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let diffuse = include_bytes!("../../assets/lighting/polar-diffuse.rgba8");
    let specular = include_bytes!("../../assets/lighting/polar-specular.rgba8");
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

/// Derive both overrides from the resident scene and player, including while
/// a transfer is revealing or rolling back. The follow camera outlives a run.
fn sync_sky(
    mut commands: Commands,
    camera: Single<(Entity, Option<&EnvironmentMapLight>), With<FollowCamera>>,
    player: Query<(&Player, &Transform)>,
    areas: Query<&AreaInstance>,
    terrain: Query<(), With<AreaTerrain>>,
    colliders: Query<&ColliderOf>,
    spatial: SpatialQuery,
    layout: Res<WorldLayout>,
    sky: Res<PolarSky>,
    ambient: Res<GlobalAmbientLight>,
) {
    let (view, current) = *camera;
    let surface = areas.iter().find(|area| area.area == Area::Surface);
    let location = player
        .single()
        .ok()
        .filter(|(actor, _)| *layout == WorldLayout::Campaign && actor.area == Area::Surface);
    let (Some(surface), Some((_, pose))) = (surface, location) else {
        if current.is_some() {
            commands
                .entity(view)
                .remove::<(EnvironmentMapLight, AmbientLight)>();
        }
        return;
    };
    // Only authored terrain can shelter the player. Ignore moving actors,
    // pickups and projectiles that happen to cross the upward ray.
    let exposed = surface.ready()
        && spatial
            .cast_ray_predicate(
                pose.translation,
                Dir3::Y,
                f32::MAX,
                false,
                &SpatialQueryFilter::default(),
                &|entity| {
                    terrain.contains(colliders.get(entity).map_or(entity, |owner| owner.body))
                },
            )
            .is_none();

    // Keep the same material pipelines across doorways. Compiling the sky
    // variant on the first step out of the tent can leave meshes invisible.
    let intensity = if exposed { SKY_INTENSITY } else { 0.0 };
    if current.is_some_and(|light| light.intensity == intensity) {
        return;
    }
    commands.entity(view).insert(EnvironmentMapLight {
        intensity,
        ..sky.0.clone()
    });
    if exposed {
        commands.entity(view).insert(AmbientLight {
            color: ambient.color,
            brightness: ambient.brightness * OUTDOOR_FILL_FRACTION,
            affects_lightmapped_meshes: ambient.affects_lightmapped_meshes,
        });
    } else {
        commands.entity(view).remove::<AmbientLight>();
    }
}
