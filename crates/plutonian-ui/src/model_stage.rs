//! An offscreen stage that renders a model into an image for a UI panel.
//!
//! The item popup's turntable and the character creation preview each own
//! one. A stage is a camera and a key light on their own render layer,
//! drawing into an image the panel shows. Despawning the stage and the panel
//! drops the image's last handles, so the render target goes with them.
use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    prelude::*,
    render::render_resource::TextureFormat,
};

/// How one stage frames and lights its subject.
pub(crate) struct StageView {
    pub name: &'static str,
    pub layer: usize,
    pub camera: Transform,
    pub clear: Color,
    pub ambient_brightness: f32,
    pub key_light_lux: f32,
    pub key_light: Transform,
}

/// A fresh render target for one stage.
pub(crate) fn render_target(images: &mut Assets<Image>, size: UVec2) -> Handle<Image> {
    images.add(Image::new_target_texture(
        size.x,
        size.y,
        TextureFormat::Rgba8Unorm,
        Some(TextureFormat::Rgba8UnormSrgb),
    ))
}

/// Spawn the stage's camera and key light under `stage`, on its layer.
/// The camera renders before the main pass, so the panel shows this frame.
pub(crate) fn spawn_camera_and_light(
    stage: &mut ChildSpawnerCommands,
    view: &StageView,
    image: &Handle<Image>,
) {
    let layer = RenderLayers::layer(view.layer);
    stage.spawn((
        Name::new(format!("{} camera", view.name)),
        Camera3d::default(),
        Camera {
            order: -1,
            clear_color: ClearColorConfig::Custom(view.clear),
            ..default()
        },
        RenderTarget::Image(image.clone().into()),
        AmbientLight {
            brightness: view.ambient_brightness,
            ..default()
        },
        view.camera,
        layer.clone(),
    ));
    stage.spawn((
        Name::new(format!("{} light", view.name)),
        DirectionalLight {
            illuminance: view.key_light_lux,
            ..default()
        },
        view.key_light,
        layer,
    ));
}
