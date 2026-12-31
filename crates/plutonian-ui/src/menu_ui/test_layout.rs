//! Real UI layout for headless tests of scroll panes.

use bevy::{prelude::*, ui::UiGlobalTransform};

pub(crate) fn add_ui_layout(app: &mut App) {
    app.add_plugins((
        bevy::picking::DefaultPickingPlugins,
        bevy::ui::UiPlugin,
        bevy::text::TextPlugin,
        bevy::camera::visibility::VisibilityPlugin,
    ))
    // Keep TextPlugin's default font: calling init_asset::<Font>() after it
    // replaces Assets<Font> with an empty store, making every Text measure 0x0.
    .init_asset::<bevy::image::Image>()
    .init_asset::<bevy::image::TextureAtlasLayout>()
    .init_resource::<bevy::input::touch::Touches>()
    .add_message::<bevy::input::touch::TouchInput>()
    .add_message::<bevy::window::WindowEvent>();
    app.world_mut().spawn((
        Window {
            resolution: bevy::window::WindowResolution::new(1280, 800),
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    app.world_mut().spawn((
        Camera3d::default(),
        Camera {
            viewport: Some(bevy::camera::Viewport {
                physical_size: UVec2::new(1280, 800),
                ..default()
            }),
            ..default()
        },
    ));
}

/// Assert that the laid-out row lies within its scroll pane.
/// Run one update after the offset was written, so layout has drawn it.
pub(crate) fn assert_in_view(app: &App, pane: Entity, row: Entity) {
    let edges = |entity| {
        let node = app.world().get::<ComputedNode>(entity).expect("laid out");
        let center = app
            .world()
            .get::<UiGlobalTransform>(entity)
            .expect("placed")
            .translation
            .y;
        (center - node.size().y * 0.5, center + node.size().y * 0.5)
    };
    let ((pane_top, pane_bottom), (top, bottom)) = (edges(pane), edges(row));
    assert!(
        top >= pane_top - 1.0 && bottom <= pane_bottom + 1.0,
        "row {top}..{bottom} outside pane {pane_top}..{pane_bottom}"
    );
}
