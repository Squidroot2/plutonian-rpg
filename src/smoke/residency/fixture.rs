//! A larger Surface: extra copies of its terrain placed far to the east.
//!
//! Only the static environment is copied — scenes, colliders and therefore
//! navigation — never actors, pickups or lights.

use crate::{
    loading::{GameAssets, spawn_static_scenes},
    world::{Area, SpawnAreaContent},
};
use bevy::{gltf::Gltf, prelude::*};

/// Just wider than the Surface's own x extent, so copies never overlap it.
const COPY_SPACING_M: f32 = 260.0;

/// How many extra copies of the Surface terrain each Surface build spawns.
#[derive(Resource, Clone, Copy)]
pub(super) struct SurfaceCopies(pub(super) u16);

pub(super) fn spawn_copies(
    event: On<SpawnAreaContent>,
    copies: Res<SurfaceCopies>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    mut commands: Commands,
) {
    if event.area != Area::Surface {
        return;
    }
    for copy in 1..=copies.0 {
        let origin = Vec3::X * (COPY_SPACING_M * f32::from(copy));
        for scenes in assets.surface_terrain() {
            spawn_static_scenes(
                &mut commands,
                &models,
                scenes,
                ("Expanded terrain", "Expanded terrain collision"),
                origin,
            );
        }
    }
}
