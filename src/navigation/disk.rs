//! Persistent on-disk cache and input fingerprinting for generated navigation meshes.

use super::size::AgentSize;
use crate::world::{Area, WorldLayout};
use avian3d::{
    math::ToF32Precision,
    parry::shape::{Compound, TypedShape},
    prelude::*,
};
use bevy::prelude::*;
use bevy_rerecast::{
    Navmesh, NavmeshSettings,
    rerecast::{DetailNavmesh, PolygonNavmesh},
};
use blake3::Hasher;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const CACHE_SUBDIR: &str = "navmesh";
const MAGIC: &[u8; 8] = b"PLUTNAV\0";
const FORMAT_VERSION: u32 = 1;
const HASH_LEN: usize = 32;
const HEADER_LEN: usize = MAGIC.len() + size_of::<u32>() + HASH_LEN + HASH_LEN;
const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;
const GENERATOR_VERSIONS: &str = env!("PLUTONIAN_NAVMESH_GENERATOR_VERSIONS");
const DOMAIN_SEPARATOR: &[u8] = b"plutonian-rpg:navmesh-cache:v1";

const CHUNK_ENTRIES: usize = 256;
const CHUNK_BYTES: usize = CHUNK_ENTRIES * 12;

/// Content-addressed key covering every input that shapes one saved mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fingerprint([u8; HASH_LEN]);

/// Directory where a player desktop run stores cached navigation meshes.
///
/// Uses the OS cache location rather than saves because every file can be regenerated.
pub(crate) fn player_cache_dir() -> Option<PathBuf> {
    crate::paths::user_directory("XDG_CACHE_HOME", ".cache").map(|dir| dir.join(CACHE_SUBDIR))
}

pub(super) fn file_path(dir: &Path, layout: WorldLayout, area: Area, size: AgentSize) -> PathBuf {
    dir.join(format!(
        "{}-{}-{}.nav",
        layout_slug(layout),
        area_slug(area),
        size.cache_slug()
    ))
}

fn layout_slug(layout: WorldLayout) -> &'static str {
    match layout {
        WorldLayout::Campaign => "campaign",
        WorldLayout::SmokeArena => "smoke-arena",
    }
}

fn area_slug(area: Area) -> &'static str {
    match area {
        Area::Surface => "surface",
        Area::OldRelay => "old-relay",
        Area::WormNest => "worm-nest",
        Area::InnCellar => "inn-cellar",
    }
}

/// Order-independent digest over an Area's static terrain colliders and their poses.
pub(super) fn terrain_fingerprint<'a>(
    colliders: impl IntoIterator<Item = (&'a Collider, Position, Rotation)>,
) -> Fingerprint {
    let mut digests: Vec<[u8; HASH_LEN]> = colliders
        .into_iter()
        .filter_map(|(collider, pos, rot)| hash_collider(collider, pos, rot))
        .collect();
    // Multiset hashing stays independent of ECS query or scene load order while keeping duplicates.
    digests.sort_unstable();
    let mut hasher = Hasher::new();
    let count = u64::try_from(digests.len()).expect("collider count fits in u64");
    hasher.update(&count.to_le_bytes());
    for digest in digests {
        hasher.update(&digest);
    }
    Fingerprint(*hasher.finalize().as_bytes())
}

pub(super) fn mesh_fingerprint(
    layout: WorldLayout,
    area: Area,
    size: AgentSize,
    cell_size_m: f32,
    settings: &NavmeshSettings,
    terrain: &Fingerprint,
) -> Fingerprint {
    mesh_fingerprint_with_versions(
        layout,
        area,
        size,
        cell_size_m,
        settings,
        terrain,
        GENERATOR_VERSIONS,
    )
}

fn mesh_fingerprint_with_versions(
    layout: WorldLayout,
    area: Area,
    size: AgentSize,
    cell_size_m: f32,
    settings: &NavmeshSettings,
    terrain: &Fingerprint,
    generator_versions: &str,
) -> Fingerprint {
    let mut hasher = Hasher::new();
    hasher.update(DOMAIN_SEPARATOR);
    hasher.update(&FORMAT_VERSION.to_le_bytes());
    hash_len_prefixed(&mut hasher, generator_versions.as_bytes());
    hash_len_prefixed(&mut hasher, layout_slug(layout).as_bytes());
    hash_len_prefixed(&mut hasher, area_slug(area).as_bytes());
    hash_len_prefixed(&mut hasher, size.cache_slug().as_bytes());
    hash_f32(&mut hasher, cell_size_m);
    let normalized = NavmeshSettings {
        filter: None,
        ..settings.clone()
    };
    let encoded_settings = bincode::serde::encode_to_vec(&normalized, bincode::config::standard())
        .expect("NavmeshSettings serializes deterministically");
    hash_len_prefixed(&mut hasher, &encoded_settings);
    hasher.update(&terrain.0);
    Fingerprint(*hasher.finalize().as_bytes())
}

fn hash_collider(collider: &Collider, pos: Position, rot: Rotation) -> Option<[u8; HASH_LEN]> {
    let mut hasher = Hasher::new();
    let wrote_shape = hash_typed_shape(&mut hasher, &collider.shape_scaled().as_typed_shape());
    if !wrote_shape {
        return None;
    }
    hash_vec3(&mut hasher, pos.f32());
    hash_quat(&mut hasher, rot.f32());
    Some(*hasher.finalize().as_bytes())
}

fn hash_typed_shape(hasher: &mut Hasher, shape: &TypedShape<'_>) -> bool {
    match shape {
        TypedShape::Cuboid(cuboid) => {
            hasher.update(&[1]);
            hash_vec3(hasher, cuboid.half_extents.f32());
        }
        TypedShape::RoundCuboid(round) => {
            hasher.update(&[2]);
            hash_vec3(hasher, round.inner_shape.half_extents.f32());
        }
        TypedShape::Ball(ball) => {
            hasher.update(&[3]);
            hash_f32(hasher, ball.radius.f32());
        }
        TypedShape::Capsule(capsule) => {
            hasher.update(&[4]);
            hash_vec3(hasher, capsule.segment.a.f32());
            hash_vec3(hasher, capsule.segment.b.f32());
            hash_f32(hasher, capsule.radius.f32());
        }
        TypedShape::Cylinder(cylinder) => {
            hasher.update(&[5]);
            hash_f32(hasher, cylinder.half_height.f32());
            hash_f32(hasher, cylinder.radius.f32());
        }
        TypedShape::RoundCylinder(round) => {
            hasher.update(&[6]);
            hash_f32(hasher, round.inner_shape.half_height.f32());
            hash_f32(hasher, round.inner_shape.radius.f32());
        }
        TypedShape::Cone(cone) => {
            hasher.update(&[7]);
            hash_f32(hasher, cone.half_height.f32());
            hash_f32(hasher, cone.radius.f32());
        }
        TypedShape::RoundCone(round) => {
            hasher.update(&[8]);
            hash_f32(hasher, round.inner_shape.half_height.f32());
            hash_f32(hasher, round.inner_shape.radius.f32());
        }
        TypedShape::Triangle(triangle) => {
            hasher.update(&[9]);
            hash_vec3(hasher, triangle.a.f32());
            hash_vec3(hasher, triangle.b.f32());
            hash_vec3(hasher, triangle.c.f32());
        }
        TypedShape::RoundTriangle(round) => {
            hasher.update(&[10]);
            hash_vec3(hasher, round.inner_shape.a.f32());
            hash_vec3(hasher, round.inner_shape.b.f32());
            hash_vec3(hasher, round.inner_shape.c.f32());
        }
        TypedShape::TriMesh(mesh) => {
            hasher.update(&[11]);
            hash_trimesh(hasher, mesh.vertices(), mesh.indices());
        }
        TypedShape::ConvexPolyhedron(poly) => {
            hasher.update(&[12]);
            let (vertices, indices) = poly.to_trimesh();
            hash_trimesh(hasher, &vertices, &indices);
        }
        TypedShape::RoundConvexPolyhedron(round) => {
            hasher.update(&[13]);
            let (vertices, indices) = round.inner_shape.to_trimesh();
            hash_trimesh(hasher, &vertices, &indices);
        }
        TypedShape::HeightField(field) => {
            hasher.update(&[14]);
            let (vertices, indices) = field.to_trimesh();
            hash_trimesh(hasher, &vertices, &indices);
        }
        TypedShape::Voxels(voxels) => {
            hasher.update(&[15]);
            let (vertices, indices) = voxels.to_trimesh();
            hash_trimesh(hasher, &vertices, &indices);
        }
        TypedShape::Compound(compound) => return hash_compound(hasher, compound),
        // Ignored by `avian_rerecast::collider_backend`.
        TypedShape::Segment(_)
        | TypedShape::Polyline(_)
        | TypedShape::HalfSpace(_)
        | TypedShape::Custom(_) => return false,
    }
    true
}

fn hash_compound(hasher: &mut Hasher, compound: &Compound) -> bool {
    let mut sub_hashes = Vec::new();
    for (sub_pose, sub_shape) in compound.shapes() {
        let mut sub = Hasher::new();
        if hash_typed_shape(&mut sub, &sub_shape.as_typed_shape()) {
            hash_vec3(&mut sub, sub_pose.translation.f32());
            hash_quat(&mut sub, sub_pose.rotation.f32());
            sub_hashes.push(*sub.finalize().as_bytes());
        }
    }
    if sub_hashes.is_empty() {
        return false;
    }
    sub_hashes.sort_unstable();
    hasher.update(&[16]);
    let count = u64::try_from(sub_hashes.len()).expect("compound child count fits in u64");
    hasher.update(&count.to_le_bytes());
    for digest in sub_hashes {
        hasher.update(&digest);
    }
    true
}

fn hash_trimesh(hasher: &mut Hasher, vertices: &[Vec3], indices: &[[u32; 3]]) {
    let vertex_count = u64::try_from(vertices.len()).expect("vertex count fits in u64");
    hasher.update(&vertex_count.to_le_bytes());
    let mut buffer = [0_u8; CHUNK_BYTES];
    for chunk in vertices.chunks(CHUNK_ENTRIES) {
        let mut offset = 0;
        for vertex in chunk {
            buffer[offset..offset + 4].copy_from_slice(&canonical_f32_bytes(vertex.x));
            buffer[offset + 4..offset + 8].copy_from_slice(&canonical_f32_bytes(vertex.y));
            buffer[offset + 8..offset + 12].copy_from_slice(&canonical_f32_bytes(vertex.z));
            offset += 12;
        }
        hasher.update(&buffer[..offset]);
    }
    let index_count = u64::try_from(indices.len()).expect("triangle count fits in u64");
    hasher.update(&index_count.to_le_bytes());
    for chunk in indices.chunks(CHUNK_ENTRIES) {
        let mut offset = 0;
        for tri in chunk {
            buffer[offset..offset + 4].copy_from_slice(&tri[0].to_le_bytes());
            buffer[offset + 4..offset + 8].copy_from_slice(&tri[1].to_le_bytes());
            buffer[offset + 8..offset + 12].copy_from_slice(&tri[2].to_le_bytes());
            offset += 12;
        }
        hasher.update(&buffer[..offset]);
    }
}

fn hash_len_prefixed(hasher: &mut Hasher, bytes: &[u8]) {
    let len = u64::try_from(bytes.len()).expect("slice length fits in u64");
    hasher.update(&len.to_le_bytes());
    hasher.update(bytes);
}

fn canonical_f32_bytes(value: f32) -> [u8; 4] {
    let normalized = if value == 0.0 { 0.0 } else { value };
    normalized.to_le_bytes()
}

fn hash_f32(hasher: &mut Hasher, value: f32) {
    hasher.update(&canonical_f32_bytes(value));
}

fn hash_vec3(hasher: &mut Hasher, value: Vec3) {
    hash_f32(hasher, value.x);
    hash_f32(hasher, value.y);
    hash_f32(hasher, value.z);
}

fn hash_quat(hasher: &mut Hasher, value: Quat) {
    // `q` and `-q` represent the same rotation, so canonicalize sign on the first non-zero term.
    let mut parts = [value.w, value.x, value.y, value.z];
    if let Some(&first) = parts.iter().find(|&&component| component != 0.0)
        && first < 0.0
    {
        for component in &mut parts {
            *component = -*component;
        }
    }
    for component in parts {
        hash_f32(hasher, component);
    }
}

/// Read and verify a cached navigation mesh, returning `None` on any miss or corruption.
pub(super) fn load(
    dir: &Path,
    layout: WorldLayout,
    area: Area,
    size: AgentSize,
    expected: Fingerprint,
    settings: &NavmeshSettings,
) -> Option<Navmesh> {
    let path = file_path(dir, layout, area, size);
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            debug!("Navigation cache miss for {}", path.display());
            return None;
        }
        Err(error) => {
            warn!(
                "Could not read navigation cache {}: {error}",
                path.display()
            );
            return None;
        }
    };
    let max_bytes = u64::try_from(MAX_CACHE_BYTES).expect("cache byte limit fits in u64");
    let mut data = Vec::new();
    if let Err(error) = file.take(max_bytes + 1).read_to_end(&mut data) {
        warn!(
            "Could not read navigation cache {}: {error}",
            path.display()
        );
        return None;
    }
    if data.len() > MAX_CACHE_BYTES || data.len() < HEADER_LEN {
        warn!(
            "Ignoring navigation cache {} with invalid size {}",
            path.display(),
            data.len()
        );
        return None;
    }
    let payload = verify_header(&path, &data, expected)?;
    let config = bincode::config::standard().with_limit::<MAX_CACHE_BYTES>();
    let (polygon, detail): (PolygonNavmesh, DetailNavmesh) =
        match bincode::serde::decode_from_slice(payload, config) {
            Ok((decoded, bytes_read)) if bytes_read == payload.len() => decoded,
            Ok((_, bytes_read)) => {
                warn!(
                    "Ignoring navigation cache {}: trailing bytes ({bytes_read} != {})",
                    path.display(),
                    payload.len()
                );
                return None;
            }
            Err(error) => {
                warn!(
                    "Ignoring corrupt navigation cache {}: {error}",
                    path.display()
                );
                return None;
            }
        };
    if !is_structurally_sound(&polygon, &detail) {
        warn!(
            "Ignoring structurally invalid navigation cache {}",
            path.display()
        );
        return None;
    }
    Some(Navmesh {
        polygon,
        detail,
        settings: NavmeshSettings {
            filter: None,
            ..settings.clone()
        },
    })
}

fn verify_header<'a>(path: &Path, data: &'a [u8], expected: Fingerprint) -> Option<&'a [u8]> {
    let (header, payload) = data.split_at(HEADER_LEN);
    if &header[..MAGIC.len()] != MAGIC {
        warn!(
            "Ignoring navigation cache {} with bad magic",
            path.display()
        );
        return None;
    }
    let version_start = MAGIC.len();
    let version_end = version_start + size_of::<u32>();
    let version = u32::from_le_bytes(
        header[version_start..version_end]
            .try_into()
            .expect("fixed 4-byte format version slice"),
    );
    if version != FORMAT_VERSION {
        debug!(
            "Ignoring stale navigation cache {} with format version {version}",
            path.display()
        );
        return None;
    }
    let fp_end = version_end + HASH_LEN;
    if header[version_end..fp_end] != expected.0 {
        debug!(
            "Ignoring stale navigation cache {} after input change",
            path.display()
        );
        return None;
    }
    let checksum = blake3::hash(payload);
    if header[fp_end..HEADER_LEN] != checksum.as_bytes()[..] {
        warn!(
            "Ignoring corrupt navigation cache {} with checksum mismatch",
            path.display()
        );
        return None;
    }
    Some(payload)
}

fn is_structurally_sound(polygon: &PolygonNavmesh, detail: &DetailNavmesh) -> bool {
    if polygon.max_vertices_per_polygon < 3 {
        return false;
    }
    let nvp = usize::from(polygon.max_vertices_per_polygon);
    if !polygon.polygons.len().is_multiple_of(nvp) {
        return false;
    }
    let polygon_count = polygon.polygon_count();
    if polygon.areas.len() != polygon_count || detail.meshes.len() != polygon_count {
        return false;
    }
    if !polygon.aabb.min.is_finite()
        || !polygon.aabb.max.is_finite()
        || !polygon.cell_size.is_finite()
        || polygon.cell_size <= 0.0
        || !polygon.cell_height.is_finite()
        || polygon.cell_height <= 0.0
    {
        return false;
    }
    if polygon
        .polygons
        .iter()
        .any(|&idx| idx != PolygonNavmesh::NO_INDEX && usize::from(idx) >= polygon.vertices.len())
    {
        return false;
    }
    if detail.vertices.iter().any(|vertex| !vertex.is_finite()) {
        return false;
    }
    for sub in &detail.meshes {
        let Ok(v_start) = usize::try_from(sub.base_vertex_index) else {
            return false;
        };
        let Ok(v_count) = usize::try_from(sub.vertex_count) else {
            return false;
        };
        let Some(v_end) = v_start.checked_add(v_count) else {
            return false;
        };
        if v_end > detail.vertices.len() {
            return false;
        }
        let Ok(t_start) = usize::try_from(sub.base_triangle_index) else {
            return false;
        };
        let Ok(t_count) = usize::try_from(sub.triangle_count) else {
            return false;
        };
        let Some(t_end) = t_start.checked_add(t_count) else {
            return false;
        };
        let Some(triangles) = detail.triangles.get(t_start..t_end) else {
            return false;
        };
        if triangles
            .iter()
            .any(|tri| tri.iter().any(|&idx| u32::from(idx) >= sub.vertex_count))
        {
            return false;
        }
    }
    true
}

/// Atomically persist one generated mesh beside its destination path.
pub(super) fn save(
    dir: &Path,
    layout: WorldLayout,
    area: Area,
    size: AgentSize,
    fingerprint: Fingerprint,
    navmesh: &Navmesh,
) -> io::Result<()> {
    let payload = bincode::serde::encode_to_vec(
        (&navmesh.polygon, &navmesh.detail),
        bincode::config::standard(),
    )
    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
    if HEADER_LEN + payload.len() > MAX_CACHE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Navigation cache file exceeds size limit",
        ));
    }
    let checksum = blake3::hash(&payload);
    fs::create_dir_all(dir)?;
    let path = file_path(dir, layout, area, size);
    let temp = path.with_extension(format!("{}.tmp", unique_suffix()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = file
        .write_all(MAGIC)
        .and_then(|()| file.write_all(&FORMAT_VERSION.to_le_bytes()))
        .and_then(|()| file.write_all(&fingerprint.0))
        .and_then(|()| file.write_all(checksum.as_bytes()))
        .and_then(|()| file.write_all(&payload))
        .and_then(|()| file.flush());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, &path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn unique_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{}", std::process::id(), now.as_nanos(), count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::U16Vec3;
    use bevy_rerecast::rerecast::{Aabb3d, AreaType, RegionId, SubMesh};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("plutonian-nav-disk-test-{}", unique_suffix()));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_navmesh() -> Navmesh {
        Navmesh {
            polygon: PolygonNavmesh {
                vertices: vec![
                    U16Vec3::new(0, 0, 0),
                    U16Vec3::new(4, 0, 0),
                    U16Vec3::new(4, 0, 4),
                ],
                polygons: vec![0, 1, 2],
                polygon_neighbors: vec![
                    PolygonNavmesh::NO_CONNECTION,
                    PolygonNavmesh::NO_CONNECTION,
                    PolygonNavmesh::NO_CONNECTION,
                ],
                flags: vec![0],
                regions: vec![RegionId::default()],
                areas: vec![AreaType::DEFAULT_WALKABLE],
                max_vertices_per_polygon: 3,
                aabb: Aabb3d {
                    min: Vec3::ZERO,
                    max: Vec3::new(4.0, 1.0, 4.0),
                },
                cell_size: 0.25,
                cell_height: 0.25,
                border_size: 0,
                max_edge_error: 1.3,
            },
            detail: DetailNavmesh {
                meshes: vec![SubMesh {
                    base_vertex_index: 0,
                    vertex_count: 3,
                    base_triangle_index: 0,
                    triangle_count: 1,
                }],
                vertices: vec![
                    Vec3::ZERO,
                    Vec3::new(1.0, 0.0, 0.0),
                    Vec3::new(1.0, 0.0, 1.0),
                ],
                triangles: vec![[0, 1, 2]],
                triangle_flags: vec![0],
            },
            settings: NavmeshSettings::from_agent_3d(0.32, 1.8),
        }
    }

    fn write_raw_cache(
        dir: &Path,
        layout: WorldLayout,
        area: Area,
        size: AgentSize,
        version: u32,
        fingerprint: Fingerprint,
        payload: &[u8],
    ) {
        let checksum = blake3::hash(payload);
        let mut bytes = Vec::with_capacity(HEADER_LEN + payload.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&fingerprint.0);
        bytes.extend_from_slice(checksum.as_bytes());
        bytes.extend_from_slice(payload);
        fs::write(file_path(dir, layout, area, size), bytes).expect("write raw cache");
    }

    #[test]
    fn fingerprint_tracks_every_mesh_input_and_ignores_collider_order() {
        let base_terrain = assert_terrain_fingerprint_cases();
        assert_mesh_fingerprint_cases(&base_terrain);
    }

    fn assert_terrain_fingerprint_cases() -> Fingerprint {
        let box_a = Collider::cuboid(2.0, 1.0, 2.0);
        let box_b = Collider::cuboid(1.0, 3.0, 1.0);
        let tri_verts = vec![Vec3::ZERO, Vec3::X, Vec3::Z];
        let tri_idx = vec![[0, 1, 2]];
        let trimesh = Collider::trimesh(tri_verts.clone(), tri_idx);
        let rot = Rotation::from(Quat::from_rotation_y(0.5));
        let neg_rot = Rotation::from(-rot.0);

        let base_terrain = terrain_fingerprint([
            (&box_a, Position::from_xyz(0.0, 0.0, 0.0), rot),
            (
                &box_b,
                Position::from_xyz(4.0, 0.0, 1.0),
                Rotation::IDENTITY,
            ),
            (&trimesh, Position::default(), Rotation::IDENTITY),
        ]);
        let same_cases = [
            (
                "reordered colliders",
                terrain_fingerprint([
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&box_a, Position::from_xyz(0.0, 0.0, 0.0), rot),
                ]),
            ),
            (
                "negated quaternion and negative zero",
                terrain_fingerprint([
                    (&box_a, Position::from_xyz(-0.0, 0.0, -0.0), neg_rot),
                    (
                        &box_b,
                        Position::from_xyz(4.0, -0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                ]),
            ),
            (
                "unsupported shapes ignored",
                terrain_fingerprint([
                    (&box_a, Position::from_xyz(0.0, 0.0, 0.0), rot),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                    (
                        &Collider::segment(Vec3::ZERO, Vec3::X),
                        Position::default(),
                        Rotation::IDENTITY,
                    ),
                    (
                        &Collider::half_space(Vec3::Y),
                        Position::default(),
                        Rotation::IDENTITY,
                    ),
                ]),
            ),
        ];
        for (name, fp) in same_cases {
            assert_eq!(fp, base_terrain, "{name}");
        }

        let mut scaled_box = box_a.clone();
        scaled_box.set_scale(Vec3::new(1.0, 2.0, 1.0), 4);
        let box_resized = Collider::cuboid(2.5, 1.0, 2.0);
        let trimesh_moved =
            Collider::trimesh(vec![Vec3::ZERO, Vec3::X * 1.1, Vec3::Z], vec![[0, 1, 2]]);
        let trimesh_flipped = Collider::trimesh(tri_verts, vec![[0, 2, 1]]);
        let changed_terrain_cases = [
            (
                "position",
                terrain_fingerprint([
                    (&box_a, Position::from_xyz(0.1, 0.0, 0.0), rot),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                ]),
            ),
            (
                "rotation",
                terrain_fingerprint([
                    (
                        &box_a,
                        Position::from_xyz(0.0, 0.0, 0.0),
                        Rotation::IDENTITY,
                    ),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                ]),
            ),
            (
                "scale",
                terrain_fingerprint([
                    (&scaled_box, Position::from_xyz(0.0, 0.0, 0.0), rot),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                ]),
            ),
            (
                "cuboid dimensions",
                terrain_fingerprint([
                    (&box_resized, Position::from_xyz(0.0, 0.0, 0.0), rot),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                ]),
            ),
            (
                "trimesh vertex position",
                terrain_fingerprint([
                    (&box_a, Position::from_xyz(0.0, 0.0, 0.0), rot),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh_moved, Position::default(), Rotation::IDENTITY),
                ]),
            ),
            (
                "trimesh index order",
                terrain_fingerprint([
                    (&box_a, Position::from_xyz(0.0, 0.0, 0.0), rot),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh_flipped, Position::default(), Rotation::IDENTITY),
                ]),
            ),
            (
                "duplicated collider",
                terrain_fingerprint([
                    (&box_a, Position::from_xyz(0.0, 0.0, 0.0), rot),
                    (&box_a, Position::from_xyz(0.0, 0.0, 0.0), rot),
                    (
                        &box_b,
                        Position::from_xyz(4.0, 0.0, 1.0),
                        Rotation::IDENTITY,
                    ),
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                ]),
            ),
            (
                "removed collider",
                terrain_fingerprint([
                    (&box_a, Position::from_xyz(0.0, 0.0, 0.0), rot),
                    (&trimesh, Position::default(), Rotation::IDENTITY),
                ]),
            ),
        ];
        for (name, fp) in changed_terrain_cases {
            assert_ne!(fp, base_terrain, "{name}");
        }
        base_terrain
    }

    fn assert_mesh_fingerprint_cases(base_terrain: &Fingerprint) {
        let base_settings = NavmeshSettings::from_agent_3d(0.32, 1.8);
        let fp_for = |layout, area, cell_m, settings: &NavmeshSettings, versions| {
            mesh_fingerprint_with_versions(
                layout,
                area,
                AgentSize::Humanoid,
                cell_m,
                settings,
                base_terrain,
                versions,
            )
        };
        let base_mesh = fp_for(
            WorldLayout::Campaign,
            Area::Surface,
            0.25,
            &base_settings,
            "rerecast=0.5.1",
        );
        let changed_mesh_cases = [
            (
                "layout",
                fp_for(
                    WorldLayout::SmokeArena,
                    Area::Surface,
                    0.25,
                    &base_settings,
                    "rerecast=0.5.1",
                ),
            ),
            (
                "area",
                fp_for(
                    WorldLayout::Campaign,
                    Area::OldRelay,
                    0.25,
                    &base_settings,
                    "rerecast=0.5.1",
                ),
            ),
            (
                "cell_size_m",
                fp_for(
                    WorldLayout::Campaign,
                    Area::Surface,
                    0.125,
                    &base_settings,
                    "rerecast=0.5.1",
                ),
            ),
            (
                "walkable_climb",
                fp_for(
                    WorldLayout::Campaign,
                    Area::Surface,
                    0.25,
                    &NavmeshSettings {
                        walkable_climb: base_settings.walkable_climb + 0.1,
                        ..base_settings.clone()
                    },
                    "rerecast=0.5.1",
                ),
            ),
            (
                "walkable_slope_angle",
                fp_for(
                    WorldLayout::Campaign,
                    Area::Surface,
                    0.25,
                    &NavmeshSettings {
                        walkable_slope_angle: base_settings.walkable_slope_angle + 0.1,
                        ..base_settings.clone()
                    },
                    "rerecast=0.5.1",
                ),
            ),
            (
                "cell_size_fraction",
                fp_for(
                    WorldLayout::Campaign,
                    Area::Surface,
                    0.25,
                    &NavmeshSettings {
                        cell_size_fraction: base_settings.cell_size_fraction + 0.5,
                        ..base_settings.clone()
                    },
                    "rerecast=0.5.1",
                ),
            ),
            (
                "agent_radius",
                fp_for(
                    WorldLayout::Campaign,
                    Area::Surface,
                    0.25,
                    &NavmeshSettings {
                        agent_radius: base_settings.agent_radius + 0.1,
                        ..base_settings.clone()
                    },
                    "rerecast=0.5.1",
                ),
            ),
            (
                "agent_height",
                fp_for(
                    WorldLayout::Campaign,
                    Area::Surface,
                    0.25,
                    &NavmeshSettings {
                        agent_height: base_settings.agent_height + 0.1,
                        ..base_settings.clone()
                    },
                    "rerecast=0.5.1",
                ),
            ),
            (
                "min_region_size",
                fp_for(
                    WorldLayout::Campaign,
                    Area::Surface,
                    0.25,
                    &NavmeshSettings {
                        min_region_size: base_settings.min_region_size + 1,
                        ..base_settings.clone()
                    },
                    "rerecast=0.5.1",
                ),
            ),
            (
                "generator versions",
                fp_for(
                    WorldLayout::Campaign,
                    Area::Surface,
                    0.25,
                    &base_settings,
                    "rerecast=0.5.2",
                ),
            ),
        ];
        for (name, fp) in changed_mesh_cases {
            assert_ne!(fp, base_mesh, "{name}");
        }
    }

    #[test]
    fn saved_mesh_round_trips_and_corrupt_files_return_none() {
        let dir = TempDir::new();
        let layout = WorldLayout::SmokeArena;
        let area = Area::Surface;
        let size = AgentSize::Humanoid;
        let original = sample_navmesh();
        let terrain = terrain_fingerprint([]);
        let fp = mesh_fingerprint(layout, area, size, 0.25, &original.settings, &terrain);
        let path = file_path(&dir.0, layout, area, size);

        save(&dir.0, layout, area, size, fp, &original).expect("save valid navmesh");
        let loaded =
            load(&dir.0, layout, area, size, fp, &original.settings).expect("load valid navmesh");
        assert_eq!(loaded.polygon, original.polygon);
        assert_eq!(loaded.detail, original.detail);

        let valid_bytes = fs::read(&path).expect("read saved cache");
        let mut bad_magic = valid_bytes.clone();
        bad_magic[0] ^= 0xff;
        let mut bad_version = valid_bytes.clone();
        bad_version[MAGIC.len()] ^= 1;
        let mut bad_fp = valid_bytes.clone();
        bad_fp[MAGIC.len() + size_of::<u32>()] ^= 1;
        let mut flipped_payload = valid_bytes.clone();
        let last = flipped_payload.len() - 1;
        flipped_payload[last] ^= 1;
        let mut trailing = valid_bytes.clone();
        trailing.push(0xaa);

        for (name, bytes) in [
            ("empty file", Vec::new()),
            ("truncated header", valid_bytes[..HEADER_LEN - 1].to_vec()),
            ("corrupted magic", bad_magic),
            ("wrong format version", bad_version),
            ("mismatched fingerprint", bad_fp),
            ("payload bit flip", flipped_payload),
            (
                "truncated payload",
                valid_bytes[..valid_bytes.len() - 1].to_vec(),
            ),
            ("trailing byte", trailing),
        ] {
            fs::write(&path, bytes).expect("write corrupt cache");
            assert!(
                load(&dir.0, layout, area, size, fp, &original.settings).is_none(),
                "{name}"
            );
        }

        let mut zero_nvp = original.clone();
        zero_nvp.polygon.max_vertices_per_polygon = 0;
        let mut oob_index = original.clone();
        oob_index.polygon.polygons[0] = 999;
        for (name, bad_mesh) in [
            ("max_vertices_per_polygon zero", zero_nvp),
            ("out-of-bounds polygon index", oob_index),
        ] {
            let payload = bincode::serde::encode_to_vec(
                (&bad_mesh.polygon, &bad_mesh.detail),
                bincode::config::standard(),
            )
            .expect("encode invalid mesh");
            write_raw_cache(&dir.0, layout, area, size, FORMAT_VERSION, fp, &payload);
            assert!(
                load(&dir.0, layout, area, size, fp, &original.settings).is_none(),
                "{name}"
            );
        }

        fs::remove_file(&path).expect("remove cache file");
        fs::create_dir(&path).expect("replace cache file with directory");
        assert!(load(&dir.0, layout, area, size, fp, &original.settings).is_none());
    }
}
