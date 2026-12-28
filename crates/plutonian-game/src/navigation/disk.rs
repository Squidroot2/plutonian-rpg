//! Persistent on-disk cache and input fingerprinting for generated navigation meshes.

use super::size::AgentSize;
use crate::world::{AreaId, WorldLayout};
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
};

const CACHE_SUBDIR: &str = "navmesh";
const MAGIC: &[u8; 8] = b"PLUTNAV\0";
const FORMAT_VERSION: u32 = 1;
const HASH_LEN: usize = 32;
/// Byte offset of the fingerprint field inside a `.nav` header.
pub const FINGERPRINT_OFFSET: usize = MAGIC.len() + size_of::<u32>();
const HEADER_LEN: usize = FINGERPRINT_OFFSET + HASH_LEN + HASH_LEN;
const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;
const GENERATOR_VERSIONS: &str = env!("PLUTONIAN_NAVMESH_GENERATOR_VERSIONS");
const DOMAIN_SEPARATOR: &[u8] = b"plutonian-rpg:navmesh-cache:v1";

const CHUNK_ENTRIES: usize = 256;
const CHUNK_BYTES: usize = CHUNK_ENTRIES * 12;

/// Which on-disk store is being read for a navigation mesh lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StoreKind {
    Shipped,
    PlayerCache,
}

impl StoreKind {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Shipped => "shipped navigation mesh",
            Self::PlayerCache => "navigation cache",
        }
    }
}

/// Content-addressed key covering every input that shapes one saved mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fingerprint([u8; HASH_LEN]);

/// Directory where packaged builds ship prebuilt navigation meshes under `assets/`.
pub fn shipped_dir() -> PathBuf {
    crate::paths::assets_dir().join(CACHE_SUBDIR)
}

/// Directory where a player desktop run stores cached navigation meshes.
///
/// Uses the OS cache location rather than saves because every file can be regenerated.
pub fn player_cache_dir() -> Option<PathBuf> {
    crate::paths::user_directory("XDG_CACHE_HOME", ".cache").map(|dir| dir.join(CACHE_SUBDIR))
}

/// Canonical `.nav` filename for one layout, Area, and agent size class.
pub fn file_name(layout: WorldLayout, area: AreaId, size: AgentSize) -> String {
    format!(
        "{}-{}-{}.nav",
        layout_slug(layout),
        area_slug(area),
        size.cache_slug()
    )
}

pub fn file_path(dir: &Path, layout: WorldLayout, area: AreaId, size: AgentSize) -> PathBuf {
    dir.join(file_name(layout, area, size))
}

/// Read the input fingerprint stored in a `.nav` header, returning `None` if the
/// file is too short, has bad magic, or uses a different format version.
pub fn header_fingerprint(path: &Path) -> io::Result<Option<[u8; HASH_LEN]>> {
    let mut file = File::open(path)?;
    let mut header = [0_u8; HEADER_LEN];
    match file.read_exact(&mut header) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    if &header[..MAGIC.len()] != MAGIC {
        return Ok(None);
    }
    let version_start = MAGIC.len();
    let version_end = version_start + size_of::<u32>();
    let version = u32::from_le_bytes(
        header[version_start..version_end]
            .try_into()
            .expect("fixed 4-byte format version slice"),
    );
    if version != FORMAT_VERSION {
        return Ok(None);
    }
    let fp_end = version_end + HASH_LEN;
    let fingerprint = header[version_end..fp_end]
        .try_into()
        .expect("fixed 32-byte fingerprint slice");
    Ok(Some(fingerprint))
}

fn layout_slug(layout: WorldLayout) -> &'static str {
    match layout {
        WorldLayout::Campaign => "campaign",
        WorldLayout::SmokeArena => "smoke-arena",
    }
}

fn area_slug(area: AreaId) -> String {
    area.key().replace('_', "-")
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
    area: AreaId,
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
    area: AreaId,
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
        // `avian_rerecast` currently ignores rounding; hashing `border_radius` keeps cache
        // keys conservative if a future backend honors rounded shapes.
        TypedShape::RoundCuboid(round) => {
            hasher.update(&[2]);
            hash_vec3(hasher, round.inner_shape.half_extents.f32());
            hash_f32(hasher, round.border_radius.f32());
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
            hash_f32(hasher, round.border_radius.f32());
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
            hash_f32(hasher, round.border_radius.f32());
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
            hash_f32(hasher, round.border_radius.f32());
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
            hash_f32(hasher, round.border_radius.f32());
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

/// Read and verify a stored navigation mesh, returning `None` on any miss or corruption.
pub(super) fn load(
    dir: &Path,
    store: StoreKind,
    layout: WorldLayout,
    area: AreaId,
    size: AgentSize,
    expected: Fingerprint,
    settings: &NavmeshSettings,
) -> Option<Navmesh> {
    let path = file_path(dir, layout, area, size);
    let label = store.label();
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            debug!("{label} missing for {}", path.display());
            return None;
        }
        Err(error) => {
            warn!("Could not read {label} {}: {error}", path.display());
            return None;
        }
    };
    let max_bytes = u64::try_from(MAX_CACHE_BYTES).expect("cache byte limit fits in u64");
    let mut data = Vec::new();
    if let Err(error) = file.take(max_bytes + 1).read_to_end(&mut data) {
        warn!("Could not read {label} {}: {error}", path.display());
        return None;
    }
    if data.len() > MAX_CACHE_BYTES || data.len() < HEADER_LEN {
        warn!(
            "Ignoring {label} {} with invalid size {}",
            path.display(),
            data.len()
        );
        return None;
    }
    let payload = verify_header(&path, store, &data, expected)?;
    let config = bincode::config::standard().with_limit::<MAX_CACHE_BYTES>();
    let (polygon, detail): (PolygonNavmesh, DetailNavmesh) =
        match bincode::serde::decode_from_slice(payload, config) {
            Ok((decoded, bytes_read)) if bytes_read == payload.len() => decoded,
            Ok((_, bytes_read)) => {
                warn!(
                    "Ignoring {label} {}: trailing bytes ({bytes_read} != {})",
                    path.display(),
                    payload.len()
                );
                return None;
            }
            Err(error) => {
                warn!("Ignoring corrupt {label} {}: {error}", path.display());
                return None;
            }
        };
    if !is_structurally_sound(&polygon, &detail) {
        warn!("Ignoring structurally invalid {label} {}", path.display());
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

fn verify_header<'a>(
    path: &Path,
    store: StoreKind,
    data: &'a [u8],
    expected: Fingerprint,
) -> Option<&'a [u8]> {
    let label = store.label();
    let (header, payload) = data.split_at(HEADER_LEN);
    if &header[..MAGIC.len()] != MAGIC {
        warn!("Ignoring {label} {} with bad magic", path.display());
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
        match store {
            StoreKind::Shipped => {
                warn!(
                    "Ignoring stale {label} {} with format version {version}",
                    path.display()
                );
            }
            StoreKind::PlayerCache => {
                debug!(
                    "Ignoring stale {label} {} with format version {version}",
                    path.display()
                );
            }
        }
        return None;
    }
    let fp_end = version_end + HASH_LEN;
    if header[version_end..fp_end] != expected.0 {
        match store {
            StoreKind::Shipped => {
                warn!(
                    "Ignoring stale {label} {} after input change",
                    path.display()
                );
            }
            StoreKind::PlayerCache => {
                debug!(
                    "Ignoring stale {label} {} after input change",
                    path.display()
                );
            }
        }
        return None;
    }
    let checksum = blake3::hash(payload);
    if header[fp_end..HEADER_LEN] != checksum.as_bytes()[..] {
        warn!(
            "Ignoring corrupt {label} {} with checksum mismatch",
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
    area: AreaId,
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
    let temp = path.with_extension(format!("{}.tmp", crate::paths::unique_suffix()));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::TempDir;
    use bevy::math::U16Vec3;
    use bevy_rerecast::rerecast::{Aabb3d, AreaType, RegionId, SubMesh};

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
        area: AreaId,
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
        let box_a = Collider::cuboid(2.0, 1.0, 2.0);
        let box_b = Collider::cuboid(1.0, 3.0, 1.0);
        let tri_verts = vec![Vec3::ZERO, Vec3::X, Vec3::Z];
        let trimesh = Collider::trimesh(tri_verts.clone(), vec![[0, 1, 2]]);
        let rot = Rotation::from(Quat::from_rotation_y(0.5));
        let origin = Position::default();
        let identity = Rotation::IDENTITY;
        let box_b_pos = Position::from_xyz(4.0, 0.0, 1.0);
        let base_terrain = terrain_fingerprint([
            (&box_a, origin, rot),
            (&box_b, box_b_pos, identity),
            (&trimesh, origin, identity),
        ]);

        assert_terrain_invariance_cases(base_terrain, &box_a, &box_b, &trimesh, box_b_pos, rot);
        assert_terrain_sensitivity_cases(
            base_terrain,
            &box_a,
            &box_b,
            &trimesh,
            tri_verts,
            box_b_pos,
            rot,
        );
        assert_mesh_fingerprint_cases(&base_terrain);
    }

    fn assert_terrain_invariance_cases(
        base_terrain: Fingerprint,
        box_a: &Collider,
        box_b: &Collider,
        trimesh: &Collider,
        box_b_pos: Position,
        rot: Rotation,
    ) {
        let origin = Position::default();
        let identity = Rotation::IDENTITY;
        let neg_rot = Rotation::from(-rot.0);
        let neg_zero_a = Position::from_xyz(-0.0, 0.0, -0.0);
        let neg_zero_b = Position::from_xyz(4.0, -0.0, 1.0);
        let segment = Collider::segment(Vec3::ZERO, Vec3::X);
        let half_space = Collider::half_space(Vec3::Y);
        let same_cases = [
            (
                "reordered colliders",
                terrain_fingerprint([
                    (trimesh, origin, identity),
                    (box_b, box_b_pos, identity),
                    (box_a, origin, rot),
                ]),
            ),
            (
                "negated quaternion and negative zero",
                terrain_fingerprint([
                    (box_a, neg_zero_a, neg_rot),
                    (box_b, neg_zero_b, identity),
                    (trimesh, origin, identity),
                ]),
            ),
            (
                "unsupported shapes ignored",
                terrain_fingerprint([
                    (box_a, origin, rot),
                    (box_b, box_b_pos, identity),
                    (trimesh, origin, identity),
                    (&segment, origin, identity),
                    (&half_space, origin, identity),
                ]),
            ),
        ];
        for (name, fp) in same_cases {
            assert_eq!(fp, base_terrain, "{name}");
        }
    }

    fn assert_terrain_sensitivity_cases(
        base_terrain: Fingerprint,
        box_a: &Collider,
        box_b: &Collider,
        trimesh: &Collider,
        tri_verts: Vec<Vec3>,
        box_b_pos: Position,
        rot: Rotation,
    ) {
        let origin = Position::default();
        let identity = Rotation::IDENTITY;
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
                    (box_a, Position::from_xyz(0.1, 0.0, 0.0), rot),
                    (box_b, box_b_pos, identity),
                    (trimesh, origin, identity),
                ]),
            ),
            (
                "rotation",
                terrain_fingerprint([
                    (box_a, origin, identity),
                    (box_b, box_b_pos, identity),
                    (trimesh, origin, identity),
                ]),
            ),
            (
                "scale",
                terrain_fingerprint([
                    (&scaled_box, origin, rot),
                    (box_b, box_b_pos, identity),
                    (trimesh, origin, identity),
                ]),
            ),
            (
                "cuboid dimensions",
                terrain_fingerprint([
                    (&box_resized, origin, rot),
                    (box_b, box_b_pos, identity),
                    (trimesh, origin, identity),
                ]),
            ),
            (
                "trimesh vertex position",
                terrain_fingerprint([
                    (box_a, origin, rot),
                    (box_b, box_b_pos, identity),
                    (&trimesh_moved, origin, identity),
                ]),
            ),
            (
                "trimesh index order",
                terrain_fingerprint([
                    (box_a, origin, rot),
                    (box_b, box_b_pos, identity),
                    (&trimesh_flipped, origin, identity),
                ]),
            ),
            (
                "duplicated collider",
                terrain_fingerprint([
                    (box_a, origin, rot),
                    (box_a, origin, rot),
                    (box_b, box_b_pos, identity),
                    (trimesh, origin, identity),
                ]),
            ),
            (
                "removed collider",
                terrain_fingerprint([(box_a, origin, rot), (trimesh, origin, identity)]),
            ),
        ];
        for (name, fp) in changed_terrain_cases {
            assert_ne!(fp, base_terrain, "{name}");
        }
        let round_small = Collider::round_cuboid(2.0, 1.0, 2.0, 0.1);
        let round_large = Collider::round_cuboid(2.0, 1.0, 2.0, 0.25);
        assert_ne!(
            terrain_fingerprint([(&round_small, origin, identity)]),
            terrain_fingerprint([(&round_large, origin, identity)]),
            "round cuboid border radius"
        );
    }

    fn assert_mesh_fingerprint_cases(base_terrain: &Fingerprint) {
        let base_settings = NavmeshSettings::from_agent_3d(0.32, 1.8);
        let fp_for = |layout, area, size, cell_m, settings: &NavmeshSettings, versions| {
            mesh_fingerprint_with_versions(
                layout,
                area,
                size,
                cell_m,
                settings,
                base_terrain,
                versions,
            )
        };
        let base_mesh = fp_for(
            WorldLayout::Campaign,
            AreaId::NivalisBasin,
            AgentSize::Humanoid,
            0.25,
            &base_settings,
            "rerecast=0.5.1",
        );
        let with_settings = |mutate: fn(&mut NavmeshSettings)| {
            let mut settings = base_settings.clone();
            mutate(&mut settings);
            fp_for(
                WorldLayout::Campaign,
                AreaId::NivalisBasin,
                AgentSize::Humanoid,
                0.25,
                &settings,
                "rerecast=0.5.1",
            )
        };
        let changed_mesh_cases = [
            (
                "layout",
                fp_for(
                    WorldLayout::SmokeArena,
                    AreaId::NivalisBasin,
                    AgentSize::Humanoid,
                    0.25,
                    &base_settings,
                    "rerecast=0.5.1",
                ),
            ),
            (
                "area",
                fp_for(
                    WorldLayout::Campaign,
                    AreaId::OldRelay,
                    AgentSize::Humanoid,
                    0.25,
                    &base_settings,
                    "rerecast=0.5.1",
                ),
            ),
            (
                "size",
                fp_for(
                    WorldLayout::Campaign,
                    AreaId::NivalisBasin,
                    AgentSize::Large,
                    0.25,
                    &base_settings,
                    "rerecast=0.5.1",
                ),
            ),
            (
                "cell_size_m",
                fp_for(
                    WorldLayout::Campaign,
                    AreaId::NivalisBasin,
                    AgentSize::Humanoid,
                    0.125,
                    &base_settings,
                    "rerecast=0.5.1",
                ),
            ),
            ("walkable_climb", with_settings(|s| s.walkable_climb += 0.1)),
            (
                "walkable_slope_angle",
                with_settings(|s| s.walkable_slope_angle += 0.1),
            ),
            (
                "cell_size_fraction",
                with_settings(|s| s.cell_size_fraction += 0.5),
            ),
            ("agent_radius", with_settings(|s| s.agent_radius += 0.1)),
            ("agent_height", with_settings(|s| s.agent_height += 0.1)),
            ("min_region_size", with_settings(|s| s.min_region_size += 1)),
            (
                "generator versions",
                fp_for(
                    WorldLayout::Campaign,
                    AreaId::NivalisBasin,
                    AgentSize::Humanoid,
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
        let dir = TempDir::new("plutonian-nav-disk-test");
        let layout = WorldLayout::SmokeArena;
        let area = AreaId::NivalisBasin;
        let size = AgentSize::Humanoid;
        let original = sample_navmesh();
        let terrain = terrain_fingerprint([]);
        let fp = mesh_fingerprint(layout, area, size, 0.25, &original.settings, &terrain);
        let path = file_path(dir.path(), layout, area, size);

        save(dir.path(), layout, area, size, fp, &original).expect("save valid navmesh");
        assert_eq!(
            header_fingerprint(&path).expect("read header fingerprint"),
            Some(fp.0)
        );
        let loaded = load(
            dir.path(),
            StoreKind::PlayerCache,
            layout,
            area,
            size,
            fp,
            &original.settings,
        )
        .expect("load valid navmesh");
        assert_eq!(loaded.polygon, original.polygon);
        assert_eq!(loaded.detail, original.detail);

        let valid_bytes = fs::read(&path).expect("read saved cache");
        let mut bad_magic = valid_bytes.clone();
        bad_magic[0] ^= 0xff;
        let mut bad_version = valid_bytes.clone();
        bad_version[MAGIC.len()] ^= 1;
        let mut bad_fp = valid_bytes.clone();
        bad_fp[FINGERPRINT_OFFSET] ^= 1;
        let mut flipped_payload = valid_bytes.clone();
        let last = flipped_payload.len() - 1;
        flipped_payload[last] ^= 1;
        let mut trailing = valid_bytes.clone();
        trailing.push(0xaa);

        for (name, bytes, header_valid) in [
            ("empty file", Vec::new(), false),
            (
                "truncated header",
                valid_bytes[..HEADER_LEN - 1].to_vec(),
                false,
            ),
            ("corrupted magic", bad_magic, false),
            ("wrong format version", bad_version, false),
            ("mismatched fingerprint", bad_fp, true),
            ("payload bit flip", flipped_payload, true),
            (
                "truncated payload",
                valid_bytes[..valid_bytes.len() - 1].to_vec(),
                true,
            ),
            ("trailing byte", trailing, true),
        ] {
            fs::write(&path, bytes).expect("write corrupt cache");
            assert_eq!(
                header_fingerprint(&path)
                    .expect("header fingerprint reads")
                    .is_some(),
                header_valid,
                "header_fingerprint: {name}"
            );
            assert!(
                load(
                    dir.path(),
                    StoreKind::PlayerCache,
                    layout,
                    area,
                    size,
                    fp,
                    &original.settings,
                )
                .is_none(),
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
            write_raw_cache(dir.path(), layout, area, size, FORMAT_VERSION, fp, &payload);
            assert!(
                load(
                    dir.path(),
                    StoreKind::PlayerCache,
                    layout,
                    area,
                    size,
                    fp,
                    &original.settings,
                )
                .is_none(),
                "{name}"
            );
        }

        fs::remove_file(&path).expect("remove cache file");
        fs::create_dir(&path).expect("replace cache file with directory");
        assert!(
            load(
                dir.path(),
                StoreKind::PlayerCache,
                layout,
                area,
                size,
                fp,
                &original.settings,
            )
            .is_none()
        );
    }
}
