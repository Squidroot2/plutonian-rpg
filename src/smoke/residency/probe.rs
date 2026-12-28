//! What the benchmark observes: process and GPU memory, live assets,
//! scene entities and the placement of Nivalis Basin content.

use crate::{
    navigation::NavigationMeshes,
    world::{AreaId, AreaInstance, AreaMember},
};
use avian3d::prelude::{Collider, ColliderAabb};
use bevy::{
    camera::primitives::Aabb, ecs::system::SystemParam, gltf::Gltf, prelude::*,
    world_serialization::WorldAsset,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt::Write, fs};

/// The value of a `Key:   123 kB` line.
fn field_kb(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Resident, peak and swapped memory of this process, in KiB. Linux only.
fn process_memory() -> Value {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    json!({
        "rss_kb": field_kb(&status, "VmRSS"),
        "peak_rss_kb": field_kb(&status, "VmHWM"),
        "swap_kb": field_kb(&status, "VmSwap"),
    })
}

/// GPU memory the kernel charges to this process, in KiB.
/// `null` where the driver does not publish DRM fdinfo (it is Linux only).
fn gpu_memory() -> Value {
    // Several descriptors can share one client, which must count once.
    let mut clients = BTreeMap::new();
    for entry in fs::read_dir("/proc/self/fdinfo").into_iter().flatten() {
        let Ok(text) = entry.and_then(|entry| fs::read_to_string(entry.path())) else {
            continue;
        };
        let id = text
            .lines()
            .find_map(|line| line.strip_prefix("drm-client-id:"));
        if let Some(id) = id {
            clients.insert(
                id.trim().to_owned(),
                (
                    field_kb(&text, "drm-memory-vram"),
                    field_kb(&text, "drm-memory-gtt"),
                ),
            );
        }
    }
    let total = |pick: fn(&(Option<u64>, Option<u64>)) -> Option<u64>| {
        clients
            .values()
            .filter_map(pick)
            .reduce(|sum, value| sum + value)
    };
    json!({ "vram_kb": total(|client| client.0), "gtt_kb": total(|client| client.1) })
}

#[derive(SystemParam)]
pub(super) struct WorldProbe<'w, 's> {
    entities: Query<'w, 's, ()>,
    members: Query<'w, 's, Has<Mesh3d>, With<AreaMember>>,
    colliders: Query<'w, 's, (), With<Collider>>,
    meshes: Res<'w, Assets<Mesh>>,
    images: Res<'w, Assets<Image>>,
    materials: Res<'w, Assets<StandardMaterial>>,
    models: Res<'w, Assets<Gltf>>,
    scenes: Res<'w, Assets<WorldAsset>>,
    navigation: Res<'w, NavigationMeshes>,
}

impl WorldProbe<'_, '_> {
    pub(super) fn sample(&self) -> Value {
        let navigation = self.navigation.cached();
        json!({
            "process": process_memory(),
            "gpu": gpu_memory(),
            "entities": self.entities.iter().count(),
            "area_members": self.members.iter().count(),
            "mesh_entities": self.members.iter().filter(|&mesh| mesh).count(),
            "colliders": self.colliders.iter().count(),
            "mesh_assets": self.meshes.len(),
            "image_assets": self.images.len(),
            "material_assets": self.materials.len(),
            "gltf_assets": self.models.len(),
            "scene_assets": self.scenes.len(),
            "navigation": {
                "areas": navigation.areas,
                "meshes": navigation.meshes,
                "vertices": navigation.vertices,
                "polygons": navigation.polygons,
                "shipped_loads": self.navigation.shipped_loads(),
                "disk_loads": self.navigation.disk_loads(),
                "generations": self.navigation.generations(),
            },
        })
    }
}

/// The footprint and triangle count of every mesh and collider in the Nivalis Basin.
#[derive(SystemParam)]
pub(super) struct SurfaceContent<'w, 's> {
    instances: Query<'w, 's, (Entity, &'static AreaInstance)>,
    drawn: Query<
        'w,
        's,
        (
            &'static AreaMember,
            &'static Mesh3d,
            &'static Aabb,
            &'static GlobalTransform,
        ),
    >,
    solid: Query<
        'w,
        's,
        (
            &'static AreaMember,
            &'static Collider,
            &'static ColliderAabb,
        ),
    >,
    meshes: Res<'w, Assets<Mesh>>,
}

impl SurfaceContent<'_, '_> {
    pub(super) fn csv(&self) -> String {
        let mut csv = String::from("kind,min_x,min_z,max_x,max_z,triangles\n");
        let Some(surface) = self.instances.iter().find_map(|(entity, instance)| {
            (instance.area == AreaId::NivalisBasin).then_some(entity)
        }) else {
            return csv;
        };
        let mut row = |kind: &str, min: Vec2, max: Vec2, triangles: usize| {
            writeln!(
                csv,
                "{kind},{},{},{},{},{triangles}",
                min.x, min.y, max.x, max.y
            )
            .expect("writing to a string");
        };
        for (owner, mesh, bounds, transform) in &self.drawn {
            if owner.0 != surface {
                continue;
            }
            let matrix = transform.affine();
            let center = matrix.transform_point3a(bounds.center).xz();
            let half = (matrix.matrix3.abs() * bounds.half_extents).xz();
            let triangles = self.meshes.get(&mesh.0).map_or(0, |mesh| {
                mesh.indices()
                    .map_or_else(|| mesh.count_vertices(), |indices| indices.len())
                    / 3
            });
            row("mesh", center - half, center + half, triangles);
        }
        for (owner, collider, bounds) in &self.solid {
            if owner.0 != surface {
                continue;
            }
            let triangles = collider
                .shape_scaled()
                .as_trimesh()
                .map_or(0, |trimesh| trimesh.indices().len());
            row("collider", bounds.min.xz(), bounds.max.xz(), triangles);
        }
        csv
    }
}
