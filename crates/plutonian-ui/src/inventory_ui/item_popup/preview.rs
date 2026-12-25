use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    ecs::system::SystemParam,
    gltf::Gltf,
    prelude::*,
    render::render_resource::TextureFormat,
    world_serialization::WorldInstanceReady,
};

use plutonian_game::{content::Items, inventory::ItemKind, loading::GameAssets};

pub(super) const DISPLAY_SIZE_PX: f32 = 122.0;
const TEXTURE_SIZE_PX: u32 = 256;
const PREVIEW_LAYER: usize = 1;
pub(super) const ROTATION_RAD_PER_S: f32 = 0.65;
const CAMERA_DISTANCE: f32 = 1.65;
const KEY_LIGHT_LUX: f32 = 5_000.0;
const AMBIENT_LIGHT: f32 = 350.0;

#[derive(Component)]
pub(super) struct Turntable;

#[derive(SystemParam)]
pub(super) struct PreviewAssets<'w> {
    assets: Option<Res<'w, GameAssets>>,
    models: Option<Res<'w, Assets<Gltf>>>,
    images: Option<ResMut<'w, Assets<Image>>>,
}

impl PreviewAssets<'_> {
    pub(super) fn spawn(
        &mut self,
        commands: &mut Commands,
        items: &Items,
        item: ItemKind,
    ) -> (Option<Handle<Image>>, Option<Entity>) {
        let (Some(assets), Some(models), Some(images)) =
            (&self.assets, &self.models, &mut self.images)
        else {
            return (None, None);
        };
        let handle = if item == ItemKind::BeaconCore {
            &assets.core
        } else {
            &assets.pickups[&item]
        };
        let model = models
            .get(handle)
            .expect("preloaded pickup GLB is available to the item preview");
        let image = images.add(Image::new_target_texture(
            TEXTURE_SIZE_PX,
            TEXTURE_SIZE_PX,
            TextureFormat::Rgba8Unorm,
            Some(TextureFormat::Rgba8UnormSrgb),
        ));
        let root = spawn_scene(commands, model, items[item].pickup_size(), &image);
        (Some(image), Some(root))
    }
}

fn spawn_scene(commands: &mut Commands, model: &Gltf, size: Vec3, image: &Handle<Image>) -> Entity {
    let layer = RenderLayers::layer(PREVIEW_LAYER);
    let center = Vec3::Y * size.y * 0.5;
    let scale = size.length().recip();
    commands
        .spawn((
            Name::new("Inventory preview"),
            Transform::IDENTITY,
            Visibility::Inherited,
        ))
        .with_children(|preview| {
            preview.spawn((
                Name::new("Inventory preview camera"),
                Camera3d::default(),
                Camera {
                    order: -1,
                    clear_color: ClearColorConfig::Custom(Color::srgb(0.19, 0.20, 0.21)),
                    ..default()
                },
                RenderTarget::Image(image.clone().into()),
                AmbientLight {
                    brightness: AMBIENT_LIGHT,
                    ..default()
                },
                Transform::from_translation(Vec3::new(0.6, 0.4, 1.0).normalize() * CAMERA_DISTANCE)
                    .looking_at(Vec3::ZERO, Vec3::Y),
                layer.clone(),
            ));
            preview.spawn((
                DirectionalLight {
                    illuminance: KEY_LIGHT_LUX,
                    ..default()
                },
                Transform::from_xyz(-2.0, 3.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
                layer,
            ));
            preview
                .spawn((Turntable, Transform::IDENTITY, Visibility::Inherited))
                .with_children(|turntable| {
                    turntable
                        .spawn((
                            WorldAssetRoot(model.scenes[0].clone()),
                            Transform::from_translation(-center * scale)
                                .with_scale(Vec3::splat(scale)),
                            Visibility::Hidden,
                        ))
                        .observe(isolate_model);
                });
        })
        .id()
}

fn isolate_model(
    event: On<WorldInstanceReady>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    // Render layers are per entity, so assign them to the imported nodes
    // before revealing the model to either camera.
    for entity in children.iter_descendants(event.entity) {
        commands
            .entity(entity)
            .insert(RenderLayers::layer(PREVIEW_LAYER));
    }
    commands.entity(event.entity).insert(Visibility::Inherited);
}

pub(super) fn rotate(time: Res<Time>, mut models: Query<&mut Transform, With<Turntable>>) {
    for mut transform in &mut models {
        transform.rotate_y(time.delta_secs() * ROTATION_RAD_PER_S);
    }
}
