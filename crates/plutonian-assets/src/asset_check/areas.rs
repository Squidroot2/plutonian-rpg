use super::{Failures, Model, Node, expectations::*, geometry::world_bounds};
use bevy::math::Vec3;
use plutonian_asset_contracts::models::{OUTPOST_COLLISION_MODEL, OUTPOST_MODEL};
use plutonian_game::runtime::content::{AreaId, Areas};
use plutonian_game::runtime::{
    crossing::{
        DEAD_GLASS_PREFIX, FLATS_MODEL, GATE_ENTITY_NAME, GATE_MODEL, GATE_SIZE,
        REPAIRABLE_WAYSTONES, SPENT_CELL_PREFIX, VELLIK_LEGS, VELLIK_MODEL, WAGON_MODEL,
        WAGON_WHEEL_PREFIX,
    },
    world::SKY_NODE_NAMES,
};
use std::collections::{BTreeMap, BTreeSet};

type Models = BTreeMap<String, Model>;
type NamedNodes<'a> = BTreeMap<&'a str, &'a Node>;

pub(super) fn check(
    paths: &BTreeSet<String>,
    models: &Models,
    areas: Option<&Areas>,
    failures: &mut Failures,
) {
    for path in paths {
        let Some(stem) = path.strip_suffix("_collision.glb") else {
            continue;
        };
        let visual = format!("{stem}.glb");
        if !paths.contains(&visual) {
            failures.add(
                path,
                format!("collision has no referenced visual {visual:?}"),
            );
        }
        if let (Some(visual_model), Some(collision)) = (models.get(&visual), models.get(path)) {
            check_pair(&visual, visual_model, path, collision, failures);
        }
    }
    for requirements in AREAS {
        let visual = requirements.visual;
        let collision = visual.replace(".glb", "_collision.glb");
        if paths.contains(visual) && !paths.contains(&collision) {
            failures.add(
                visual,
                format!("expected collision companion {collision:?}"),
            );
        }
    }
    check_outpost(models, failures);
    check_repairable_waystones(models, failures);
    check_crossing_models(models, failures);
    if let Some(areas) = areas {
        check_backdrops(areas, models, failures);
        check_landings(areas, models, failures);
    }
}

/// Every Area backdrop model must supply the named sky nodes with non-empty
/// meshes and a material on every primitive.
fn check_backdrops(areas: &Areas, models: &Models, failures: &mut Failures) {
    for definition in &areas.areas {
        let Some(backdrop) = &definition.backdrop else {
            continue;
        };
        let model_path = backdrop.model.as_str();
        let Some(model) = models.get(model_path) else {
            failures.add(
                model_path,
                format!("Area {}: backdrop model was not loaded", definition.id),
            );
            continue;
        };
        for node_name in SKY_NODE_NAMES {
            let Some(node) = model.node_index(node_name).map(|index| &model.nodes[index]) else {
                failures.add(
                    model_path,
                    format!(
                        "Area {}: backdrop node {node_name:?} is missing",
                        definition.id
                    ),
                );
                continue;
            };
            let Some(mesh_index) = node.mesh else {
                failures.add(
                    model_path,
                    format!(
                        "Area {}: backdrop node {node_name:?} has no mesh",
                        definition.id
                    ),
                );
                continue;
            };
            let Some(materials) = model.mesh_primitive_materials.get(mesh_index) else {
                failures.add(
                    model_path,
                    format!(
                        "Area {}: backdrop node {node_name:?} mesh {mesh_index} is missing",
                        definition.id
                    ),
                );
                continue;
            };
            if materials.is_empty() {
                failures.add(
                    model_path,
                    format!(
                        "Area {}: backdrop node {node_name:?} mesh has no primitives",
                        definition.id
                    ),
                );
                continue;
            }
            for (primitive_index, material) in materials.iter().enumerate() {
                if material.is_none_or(|index| index >= model.materials.len()) {
                    failures.add(
                        model_path,
                        format!(
                            "Area {}: backdrop node {node_name:?} primitive {primitive_index} has no material",
                            definition.id
                        ),
                    );
                }
            }
        }
    }
}

/// Every catalog transition landing must have ground beneath it within
/// probe range in the destination Area's collision scenes, and room for
/// the player to stand there. Bounds are per-mesh AABBs offset by the
/// Area's scene origin, matching centers rather than exact shapes.
fn check_landings(areas: &Areas, models: &Models, failures: &mut Failures) {
    // Mirrors the runtime landing probe (transfer): cast down from the
    // catalog probe within this range, keep walkable hits, then require
    // the player capsule to stand clear of the destination collision.
    const PROBE_RANGE_M: f32 = 6.0;
    const MIN_WALKABLE_NORMAL_Y: f32 = 0.65;
    use plutonian_game::runtime::player::{
        PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M,
    };
    for route in areas.resolved_transitions() {
        let Some(definition) = areas.get(route.destination) else {
            continue;
        };
        let origin = Vec3::from_array(definition.origin);
        let landing = Vec3::from_array(route.landing_world);
        // The Crossing terrain loads with Nivalis Basin's fixture set
        // rather than the catalog scenes, but its collision still
        // grounds the basin's landings (the inn storeroom).
        let mut collision_paths: Vec<&str> = definition
            .scenes
            .iter()
            .map(|scene| scene.collision.as_str())
            .collect();
        if route.destination == AreaId::NivalisBasin {
            collision_paths.push("models/listening_flats_collision.glb");
        }
        let mut triangles: Vec<[Vec3; 3]> = Vec::new();
        for collision in collision_paths {
            let Some(model) = models.get(collision) else {
                continue;
            };
            triangles.extend(
                model
                    .world_triangles
                    .iter()
                    .map(|triangle| triangle.map(|v| v + origin)),
            );
        }
        let Some(ground_top) = walkable_support(&triangles, landing, PROBE_RANGE_M) else {
            failures.add(
                route.transition_id,
                format!(
                    "landing in Area {} from {} portal {:?} has no walkable ground beneath {landing} within {PROBE_RANGE_M} m (normal.y > {MIN_WALKABLE_NORMAL_Y})",
                    route.destination, route.source_area, route.source_portal
                ),
            );
            continue;
        };
        let center = Vec3::new(landing.x, ground_top + PLAYER_GROUND_OFFSET, landing.z);
        let half = PLAYER_COLLIDER_LENGTH / 2.0;
        let capsule = [center - Vec3::Y * half, center + Vec3::Y * half];
        let blocked = triangles.iter().any(|triangle| {
            segment_triangle_distance(capsule[0], capsule[1], *triangle)
                < PLUTONIAN_COLLIDER_RADIUS_M - 1e-4
        });
        if blocked {
            failures.add(
                route.transition_id,
                format!(
                    "landing in Area {} from {} portal {:?} at {landing} has no room to stand (player capsule intersects collision)",
                    route.destination, route.source_area, route.source_portal
                ),
            );
        }
    }
}

/// Highest walkable support at or below `landing` within `range`: a
/// downward raycast keeping hits whose face normal is walkable, matching
/// `terrain::walkable_height`. `None` when the ray passes through a hole
/// or only reaches steep or distant geometry.
fn walkable_support(triangles: &[[Vec3; 3]], landing: Vec3, range: f32) -> Option<f32> {
    const MIN_WALKABLE_NORMAL_Y: f32 = 0.65;
    let mut best: Option<f32> = None;
    for triangle in triangles {
        let normal = (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]);
        let length = normal.length();
        if length < 1e-9 || normal.y / length <= MIN_WALKABLE_NORMAL_Y {
            continue;
        }
        if let Some(t) = ray_triangle(landing, Vec3::NEG_Y, *triangle)
            && t <= range
        {
            let y = landing.y - t;
            best = Some(best.map_or(y, |current| current.max(y)));
        }
    }
    best
}

/// Distance from segment `a`-`b` to a triangle: zero when they intersect,
/// otherwise the closest approach between the segment and the triangle's
/// interior or edges.
fn segment_triangle_distance(a: Vec3, b: Vec3, triangle: [Vec3; 3]) -> f32 {
    if ray_triangle(a, b - a, triangle).is_some_and(|t| t <= 1.0) {
        return 0.0;
    }
    let mut distance =
        point_triangle_distance(a, triangle).min(point_triangle_distance(b, triangle));
    for i in 0..3 {
        distance = distance.min(segment_segment_distance(
            a,
            b,
            triangle[i],
            triangle[(i + 1) % 3],
        ));
    }
    distance
}

fn ray_triangle(origin: Vec3, dir: Vec3, triangle: [Vec3; 3]) -> Option<f32> {
    let e1 = triangle[1] - triangle[0];
    let e2 = triangle[2] - triangle[0];
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tv = origin - triangle[0];
    let u = tv.dot(p) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = tv.cross(e1);
    let v = dir.dot(q) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv_det;
    (t >= 0.0).then_some(t)
}

fn point_triangle_distance(point: Vec3, triangle: [Vec3; 3]) -> f32 {
    point.distance(closest_point_on_triangle(point, triangle))
}

fn closest_point_on_triangle(point: Vec3, triangle: [Vec3; 3]) -> Vec3 {
    let [a, b, c] = triangle;
    let ab = b - a;
    let ac = c - a;
    let ap = point - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = point - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }
    let cp = point - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    a + ab * v + ac * w
}

fn segment_segment_distance(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> f32 {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let (s, t) = if a <= 1e-9 && e <= 1e-9 {
        (0.0, 0.0)
    } else if a <= 1e-9 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(r);
        if e <= 1e-9 {
            ((-(c / a)).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s = if denom > 1e-9 {
                ((f * b - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-(c / a)).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };
    (p1 + d1 * s).distance(p2 + d2 * t)
}

fn check_pair(
    visual_path: &str,
    visual: &Model,
    collision_path: &str,
    collision: &Model,
    failures: &mut Failures,
) {
    let visuals = named_nodes(visual_path, visual, failures);
    let solids = named_nodes(collision_path, collision, failures);
    for (name, node) in &solids {
        let Some(visual_node) = visuals.get(name) else {
            failures.add(
                collision_path,
                format!("{name}: no matching visual in {visual_path}"),
            );
            continue;
        };
        failures.require(
            node.transform.matrix() == visual_node.transform.matrix(),
            collision_path,
            format!("{name}: collider misaligned with {visual_path}"),
        );
        let collision_bounds = node.mesh.map(|mesh| &collision.meshes[mesh]);
        let visual_bounds = visual_node.mesh.map(|mesh| &visual.meshes[mesh]);
        failures.require(
            collision_bounds == visual_bounds,
            collision_path,
            format!("{name}: collider bounds differ from {visual_path}"),
        );
    }
    for (name, node) in &visuals {
        if node.mesh.is_some()
            && (name.contains(SOLID_NAME_MARKER)
                || visual_path == OUTPOST_MODEL && is_waystone(name))
        {
            require_body(collision_path, &solids, name, failures);
        }
    }
    if let Some(required) = AREAS.iter().find(|area| area.visual == visual_path) {
        for name in required.bodies {
            require_body(collision_path, &solids, name, failures);
        }
        for home in required.homes {
            check_home(
                visual_path,
                collision_path,
                &visuals,
                &solids,
                home,
                failures,
            );
        }
    }
}

fn named_nodes<'a>(path: &str, model: &'a Model, failures: &mut Failures) -> NamedNodes<'a> {
    let mut nodes = NamedNodes::new();
    for (index, node) in model.nodes.iter().enumerate() {
        match node.name.as_deref() {
            Some(name) if !nodes.contains_key(name) => {
                nodes.insert(name, node);
            }
            Some(name) => failures.add(path, format!("duplicate node {name:?}")),
            None => failures.add(path, format!("node {index} is unnamed")),
        }
    }
    nodes
}

fn require_body(path: &str, bodies: &NamedNodes, name: &str, failures: &mut Failures) {
    failures.require(
        bodies.get(name).is_some_and(|node| node.mesh.is_some()),
        path,
        format!("missing collider {name:?}"),
    );
}

fn check_home(
    visual_path: &str,
    collision_path: &str,
    visuals: &NamedNodes,
    solids: &NamedNodes,
    home: &Home,
    failures: &mut Failures,
) {
    let room = format!("{VILLAGE_PREFIX}{} ", home.name);
    let bed_prefix = format!("{room}bed ");
    let beds: BTreeSet<_> = visuals
        .iter()
        .filter(|(name, node)| {
            node.mesh.is_some() && name.starts_with(&bed_prefix) && name.ends_with(" frame")
        })
        .map(|(&name, _)| name.to_owned())
        .collect();
    let expected: BTreeSet<_> = (1..=home.beds)
        .map(|i| format!("{room}bed {i} frame"))
        .collect();
    failures.require(
        beds == expected,
        visual_path,
        format!(
            "{}: expected {} bed frames (found {beds:?})",
            home.name, home.beds
        ),
    );
    for part in HOME_BODY_SUFFIXES {
        require_body(collision_path, solids, &format!("{room}{part}"), failures);
    }
}

fn is_waystone(name: &str) -> bool {
    name.starts_with(WAYSTONE_PREFIX) && !name.starts_with(WAYSTONE_LAMP_PREFIX)
}

fn check_outpost(models: &Models, failures: &mut Failures) {
    if let Some(model) = models.get(OUTPOST_MODEL) {
        let meshes = model
            .nodes
            .iter()
            .filter(|node| node.mesh.is_some())
            .filter_map(|node| node.name.as_deref());
        failures.require(
            meshes.clone().any(is_waystone),
            OUTPOST_MODEL,
            "expected trail pillar bodies",
        );
        for name in meshes {
            if RETIRED_OUTPOST_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
            {
                failures.add(OUTPOST_MODEL, format!("unexpected retired mesh {name:?}"));
            }
        }
    }
    for path in [OUTPOST_MODEL, OUTPOST_COLLISION_MODEL] {
        if let Some(model) = models.get(path) {
            failures.require(
                model.node_index(GATE_ENTITY_NAME).is_none(),
                path,
                "gate leaf must be exported separately",
            );
        }
    }
}

/// The game finds each dead waystone by node name and records the road as lit
/// once the whole roster is, so the model must hold exactly that roster.
fn check_repairable_waystones(models: &Models, failures: &mut Failures) {
    let Some(flats) = models.get(FLATS_MODEL) else {
        return;
    };
    let expected: BTreeSet<_> = REPAIRABLE_WAYSTONES.iter().map(|id| id.as_str()).collect();
    for prefix in [DEAD_GLASS_PREFIX, SPENT_CELL_PREFIX] {
        let found: BTreeSet<_> = flats
            .nodes
            .iter()
            .filter(|node| node.mesh.is_some())
            .filter_map(|node| node.name.as_deref()?.strip_prefix(prefix))
            .collect();
        failures.require(
            found == expected,
            FLATS_MODEL,
            format!("expected {prefix:?} nodes for {expected:?} (found {found:?})"),
        );
    }
}

fn check_crossing_models(models: &Models, failures: &mut Failures) {
    if let Some(gate) = models.get(GATE_MODEL) {
        let count = gate
            .node_index(GATE_LEAF)
            .map(|node| gate.nodes[node].children.len());
        failures.require(
            count == Some(GATE_CHILDREN),
            GATE_MODEL,
            format!("expected {GATE_LEAF:?} with {GATE_CHILDREN} children (found {count:?})"),
        );
        let high = GATE_SIZE / 2.0;
        let low = (-high).with_z(GATE_BACK_Z_M);
        match world_bounds(gate) {
            Ok(bounds) => {
                let min = Vec3::from_array(bounds.min);
                let max = Vec3::from_array(bounds.max);
                failures.require(
                    (min - low).abs().max_element() < POSITION_TOLERANCE_M
                        && (max - high).abs().max_element() < POSITION_TOLERANCE_M,
                    GATE_MODEL,
                    format!("expected gate bounds {low:?} to {high:?} (found {min:?} to {max:?})"),
                );
            }
            Err(error) => failures.add(GATE_MODEL, error),
        }
    }
    if let Some(vellik) = models.get(VELLIK_MODEL) {
        let legs: Vec<_> = vellik
            .nodes
            .iter()
            .filter(|node| {
                node.name
                    .as_deref()
                    .is_some_and(|name| name.starts_with(VELLIK_LEG_PREFIX))
            })
            .collect();
        let expected = VELLIK_LEGS.as_flattened();
        failures.require(
            legs.len() == expected.len(),
            VELLIK_MODEL,
            format!("expected {} leg nodes", expected.len()),
        );
        for &name in expected {
            require_moving_part(
                VELLIK_MODEL,
                name,
                vellik.node_index(name).map(|index| &vellik.nodes[index]),
                failures,
            );
        }
    }
    if let Some(wagon) = models.get(WAGON_MODEL) {
        let wheels: Vec<_> = wagon
            .nodes
            .iter()
            .filter_map(|node| {
                let name = node.name.as_deref()?;
                name.starts_with(WAGON_WHEEL_PREFIX).then_some((name, node))
            })
            .collect();
        failures.require(
            wheels.len() == WAGON_WHEELS,
            WAGON_MODEL,
            format!("expected {WAGON_WHEELS} wheel nodes"),
        );
        for (name, node) in wheels {
            require_moving_part(WAGON_MODEL, name, Some(node), failures);
        }
    }
}

fn require_moving_part(path: &str, name: &str, node: Option<&Node>, failures: &mut Failures) {
    failures.require(
        node.is_some_and(|node| !node.children.is_empty()),
        path,
        format!("expected {name:?} with children"),
    );
}

#[cfg(test)]
mod landing_tests {
    use super::*;
    use bevy::math::Vec2;

    fn quad(y: f32, half: f32) -> Vec<[Vec3; 3]> {
        let a = Vec3::new(-half, y, -half);
        let b = Vec3::new(-half, y, half);
        let c = Vec3::new(half, y, half);
        let d = Vec3::new(half, y, -half);
        vec![[a, b, c], [a, c, d]]
    }

    fn floor_with_hole() -> Vec<[Vec3; 3]> {
        // Four strips around a 1.2 m square hole at the origin, plus a
        // lower floor far below the probe range.
        let mut triangles = quad(-10.0, 4.0);
        for (min, max) in [
            (Vec2::new(-4.0, -4.0), Vec2::new(4.0, -0.6)),
            (Vec2::new(-4.0, 0.6), Vec2::new(4.0, 4.0)),
            (Vec2::new(-4.0, -0.6), Vec2::new(-0.6, 0.6)),
            (Vec2::new(0.6, -0.6), Vec2::new(4.0, 0.6)),
        ] {
            let a = Vec3::new(min.x, 0.0, min.y);
            let b = Vec3::new(min.x, 0.0, max.y);
            let c = Vec3::new(max.x, 0.0, max.y);
            let d = Vec3::new(max.x, 0.0, min.y);
            triangles.extend([[a, b, c], [a, c, d]]);
        }
        triangles
    }

    #[test]
    fn support_finds_floor_and_misses_holes() {
        let landing = Vec3::new(0.0, 3.0, 0.0);
        let solid = quad(0.0, 4.0);
        let support = walkable_support(&solid, landing, 6.0).expect("solid floor supports");
        assert!(
            support.abs() < 1e-4,
            "support at floor height, got {support}"
        );

        let holed = floor_with_hole();
        assert_eq!(
            walkable_support(&holed, landing, 6.0),
            None,
            "a hole in the floor mesh leaves no walkable support within probe range"
        );
        let beside = walkable_support(&holed, Vec3::new(2.0, 3.0, 0.0), 6.0)
            .expect("solid strips beside the hole still support a landing");
        assert!(beside.abs() < 1e-4, "support at floor height, got {beside}");
    }

    #[test]
    fn capsule_clearance_rejects_floor_level_wall_and_low_ceiling() {
        use plutonian_game::runtime::player::{
            PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M,
        };
        let landing = Vec3::new(0.0, 3.0, 0.0);
        let mut with_wall = quad(0.0, 4.0);
        // Wall standing on the floor straight through the landing point.
        let w0 = Vec3::new(-4.0, 0.0, 0.0);
        let w1 = Vec3::new(-4.0, 2.0, 0.0);
        let w2 = Vec3::new(4.0, 2.0, 0.0);
        let w3 = Vec3::new(4.0, 0.0, 0.0);
        with_wall.extend([[w0, w1, w2], [w0, w2, w3]]);
        let center_y = PLAYER_GROUND_OFFSET;
        let half = PLAYER_COLLIDER_LENGTH / 2.0;
        let capsule = [
            Vec3::new(0.0, center_y - half, 0.0),
            Vec3::new(0.0, center_y + half, 0.0),
        ];
        assert!(
            with_wall.iter().any(|triangle| {
                segment_triangle_distance(capsule[0], capsule[1], *triangle)
                    < PLUTONIAN_COLLIDER_RADIUS_M - 1e-4
            }),
            "a floor-level wall through the landing blocks the player capsule"
        );

        // The same wall beside the landing clears it.
        let mut beside = quad(0.0, 4.0);
        let b0 = Vec3::new(1.5, 0.0, -4.0);
        let b1 = Vec3::new(1.5, 2.0, -4.0);
        let b2 = Vec3::new(1.5, 2.0, 4.0);
        let b3 = Vec3::new(1.5, 0.0, 4.0);
        beside.extend([[b0, b1, b2], [b0, b2, b3]]);
        assert!(
            beside.iter().all(|triangle| {
                segment_triangle_distance(capsule[0], capsule[1], *triangle)
                    >= PLUTONIAN_COLLIDER_RADIUS_M - 1e-4
            }),
            "a wall beside the landing does not block the capsule"
        );

        // A ceiling below standing height blocks it too.
        let mut low_ceiling = quad(0.0, 4.0);
        let ceiling = quad(PLAYER_GROUND_OFFSET + half + 0.1, 4.0);
        low_ceiling.extend(ceiling);
        assert!(
            low_ceiling.iter().any(|triangle| {
                segment_triangle_distance(capsule[0], capsule[1], *triangle)
                    < PLUTONIAN_COLLIDER_RADIUS_M - 1e-4
            }),
            "a ceiling under standing height blocks the capsule"
        );
        let _ = landing;
    }

    fn backdrop_model(nodes: Vec<Node>, primitive_materials: Vec<Vec<Option<usize>>>) -> Model {
        Model {
            scenes: vec![],
            meshes: vec![vec![]; primitive_materials.len()],
            mesh_primitive_materials: primitive_materials,
            morph_targets: vec![],
            materials: vec!["sky_mat".to_owned()],
            nodes,
            has_skin: false,
            has_external_images: false,
            has_external_buffers: false,
            animations: vec![],
            world_triangles: vec![],
            decode_failures: vec![],
        }
    }

    fn sky_node(name: &str, mesh: Option<usize>) -> Node {
        Node {
            name: Some(name.to_owned()),
            transform: super::super::Transform::Trs {
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
            },
            mesh,
            children: vec![],
        }
    }

    #[test]
    fn backdrop_checks_report_area_model_and_bad_node() {
        use plutonian_game::runtime::content::Catalog;
        let areas_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data")
            .join(Areas::PATH.trim_start_matches("data://"));
        let mut areas: Areas = plutonian_game::runtime::content::read_ron(areas_path)
            .expect("shipped Area catalog reads");
        areas.areas.retain(|area| area.id == AreaId::ClaraAbbey);
        let model_path = areas.areas[0]
            .backdrop
            .as_ref()
            .expect("clara backdrop")
            .model
            .clone();

        let cases = [
            (
                "missing named node",
                backdrop_model(vec![sky_node("Polar night", Some(0))], vec![vec![Some(0)]]),
                "Charon",
            ),
            (
                "empty mesh",
                backdrop_model(
                    vec![
                        sky_node("Polar night", Some(0)),
                        sky_node("Charon", Some(1)),
                    ],
                    vec![vec![], vec![Some(0)]],
                ),
                "Polar night",
            ),
            (
                "missing material",
                backdrop_model(
                    vec![
                        sky_node("Polar night", Some(0)),
                        sky_node("Charon", Some(1)),
                    ],
                    vec![vec![Some(0)], vec![None]],
                ),
                "Charon",
            ),
        ];

        for (label, model, bad_node) in cases {
            let mut models = Models::new();
            models.insert(model_path.clone(), model);
            let mut failures = Failures::default();
            check_backdrops(&areas, &models, &mut failures);
            assert!(
                failures.0.iter().any(|message| {
                    message.contains("clara_abbey")
                        && message.contains(&model_path)
                        && message.contains(bad_node)
                }),
                "{label}: expected Area, model and node {bad_node:?} in {:?}",
                failures.0
            );
        }
    }
}
