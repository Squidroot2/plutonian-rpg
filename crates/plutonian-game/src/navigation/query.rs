use super::{mesh::NavigationMeshes, size::AgentSize};
use crate::{
    workload::{Counter, count},
    world::{AreaId, WorldLayout},
};
use bevy::{ecs::system::SystemParam, prelude::*};
use bevy_landmass::{
    Archipelago3d, PathStep, PermittedAnimationLinks, PointSampleDistance3d, SampledPoint,
    coords::ThreeD,
};
use std::collections::HashMap;

/// How far, horizontally, an endpoint may sit from the mesh and still snap onto it.
/// The mesh already stops a body radius short of walls.
const SNAP_DISTANCE_M: f32 = 0.5;
/// How far above or below an endpoint the mesh may be.
/// Well under a body height, so a snap never changes floors.
const SNAP_HEIGHT_M: f32 = 0.6;

/// Why there is no path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    /// The start or goal is not near enough to walkable ground.
    OffMesh,
    /// Both ends are on the mesh, but no walkable ground connects them.
    NoRoute,
}

/// Path queries over the meshes of the current world layout.
#[derive(SystemParam)]
pub struct Navigation<'w, 's> {
    layout: Res<'w, WorldLayout>,
    meshes: Res<'w, NavigationMeshes>,
    archipelagos: Query<'w, 's, &'static Archipelago3d>,
}

impl Navigation<'_, '_> {
    pub(crate) fn layout(&self) -> WorldLayout {
        *self.layout
    }

    /// The corners to walk, in order, ending at the goal.
    ///
    /// `start` and `goal` are ground positions: an actor's origin less its ground offset.
    /// An Area without a mesh yet has no ground to be on, so it answers [`PathError::OffMesh`].
    pub fn find_path(
        &self,
        area: AreaId,
        size: AgentSize,
        start: Vec3,
        goal: Vec3,
    ) -> Result<Vec<Vec3>, PathError> {
        count(Counter::RouteAttempts);
        let route = self.search(area, size, start, goal);
        count(match route {
            Ok(_) => Counter::RoutesFound,
            Err(PathError::OffMesh) => Counter::RoutesOffMesh,
            Err(PathError::NoRoute) => Counter::RoutesUnconnected,
        });
        route
    }

    fn search(
        &self,
        area: AreaId,
        size: AgentSize,
        start: Vec3,
        goal: Vec3,
    ) -> Result<Vec<Vec3>, PathError> {
        let archipelago = self
            .meshes
            .archipelago(*self.layout, area, size)
            .and_then(|entity| self.archipelagos.get(entity).ok())
            .ok_or(PathError::OffMesh)?;
        let start = snap(archipelago, start).ok_or(PathError::OffMesh)?;
        let goal = snap(archipelago, goal).ok_or(PathError::OffMesh)?;
        let steps = archipelago
            .find_path(&start, &goal, &HashMap::new(), PermittedAnimationLinks::All)
            .map_err(|_| PathError::NoRoute)?;
        // The first step is the start itself.
        Ok(steps
            .into_iter()
            .skip(1)
            .map(|step| match step {
                PathStep::Waypoint(point) => point,
                PathStep::AnimationLink { end_point, .. } => end_point,
            })
            .collect())
    }
}

fn snap(archipelago: &Archipelago3d, point: Vec3) -> Option<SampledPoint<'_, ThreeD>> {
    archipelago
        .sample_point(
            point,
            &PointSampleDistance3d {
                horizontal_distance: SNAP_DISTANCE_M,
                distance_above: SNAP_HEIGHT_M,
                distance_below: SNAP_HEIGHT_M,
                // Favour the floor underfoot over a nearer edge at another height.
                vertical_preference_ratio: 2.0,
                animation_link_max_vertical_distance: SNAP_HEIGHT_M,
            },
        )
        .ok()
}

pub(super) fn snaps_to_mesh(archipelago: &Archipelago3d, point: Vec3) -> bool {
    snap(archipelago, point).is_some()
}
