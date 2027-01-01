use super::{AreaId, AreaInstance, AreaTerrain, WorldLayout, sky};
use crate::{
    GameState,
    camera::{FollowCamera, LocationBloomScale},
    content::{ContentId, Locations, RegionCache},
    player::Player,
    world::transfer::Transfer,
};
use avian3d::prelude::*;
use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection},
};

const FLATS_REGION_ID: ContentId = ContentId::new("listening_flats");
/// Includes the roofed approaches and both bends outside the wake chambers.
const SAWJAW_VAULT: Rect = Rect {
    min: Vec2::new(-35.0, 185.0),
    max: Vec2::new(90.0, 216.0),
};
const HUSHCAP_REGION_ID: ContentId = ContentId::new("hushcap_caverns");
const NIVALIS_REGION_ID: ContentId = ContentId::new("nivalis");
const INN_LOCATION_ID: ContentId = ContentId::new("inn");

/// Covers the Crossing Inn east storeroom wing beyond the main `inn` discovery radius
/// while staying hundreds of metres clear of the Bat Cave and other landmarks.
const INN_WING_EXTENSION_M: f32 = 12.0;
const INN_FIXTURE_RADIUS_M: f32 = 12.0;
/// Half-width (m) of the Crossing Inn front doorway opening between its jambs.
/// Measuring signed distance to this opening segment keeps the mix continuous across
/// the threshold while corners against the front wall still receive full interior lighting.
const INN_DOOR_HALF_WIDTH_M: f32 = 1.55;
/// Distance (m) outside the `Inn door lamp` fixture where the Crossing Inn interior blend
/// begins (`0.0`). The lamp sits 0.38 m outside the door threshold, so 3.1 m outside it
/// aligns with the outer edge of the porch canopy (~3.5 m outside the door).
pub const INN_DOORWAY_OUTSIDE_M: f32 = 3.1;
/// Distance (m) inside the `Inn door lamp` fixture where the Crossing Inn interior blend
/// reaches full interior lighting (`1.0`), about 3.0 m inside the door threshold.
pub const INN_DOORWAY_INSIDE_M: f32 = 3.4;

/// Exponential blend rate (1/s) when walking across lighting boundaries.
const BLEND_SPEED_PER_S: f32 = 4.0;
/// Jump distance (m) matching `CAMERA_CUT_DISTANCE_M` above which lighting snaps immediately.
const LIGHTING_SNAP_DISTANCE_M: f32 = 2.5;
const LIGHTING_EPSILON: f32 = 1e-4;

pub use crate::content::LightingProfileId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightingColorGrading {
    pub(crate) exposure: f32,
    pub(crate) temperature: f32,
    pub(crate) tint: f32,
    pub(crate) post_saturation: f32,
}

impl LightingColorGrading {
    pub(crate) const IDENTITY: Self = Self {
        exposure: 0.0,
        temperature: 0.0,
        tint: 0.0,
        post_saturation: 1.0,
    };

    fn lerp(self, target: Self, t: f32) -> Self {
        Self {
            exposure: lerp_f32(self.exposure, target.exposure, t),
            temperature: lerp_f32(self.temperature, target.temperature, t),
            tint: lerp_f32(self.tint, target.tint, t),
            post_saturation: lerp_f32(self.post_saturation, target.post_saturation, t),
        }
    }

    fn approx_eq(self, other: Self, eps: f32) -> bool {
        (self.exposure - other.exposure).abs() <= eps
            && (self.temperature - other.temperature).abs() <= eps
            && (self.tint - other.tint).abs() <= eps
            && (self.post_saturation - other.post_saturation).abs() <= eps
    }

    /// Converts to Bevy's [`ColorGrading`] without sectional `contrast`,
    /// which pivots around linear `0.5` and crushes dark cave values to black.
    pub fn to_bevy(self) -> ColorGrading {
        ColorGrading {
            global: ColorGradingGlobal {
                exposure: self.exposure,
                temperature: self.temperature,
                tint: self.tint,
                post_saturation: self.post_saturation,
                ..default()
            },
            shadows: ColorGradingSection::default(),
            midtones: ColorGradingSection::default(),
            highlights: ColorGradingSection::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocationLighting {
    pub ambient_color: LinearRgba,
    pub ambient_brightness: f32,
    pub fog_color: LinearRgba,
    pub fog_start_m: f32,
    pub fog_end_m: f32,
    pub color_grading: LightingColorGrading,
    pub(crate) bloom_scale: f32,
}

impl LocationLighting {
    pub fn lerp(self, target: Self, t: f32) -> Self {
        Self {
            ambient_color: lerp_linear(self.ambient_color, target.ambient_color, t),
            ambient_brightness: lerp_f32(self.ambient_brightness, target.ambient_brightness, t),
            fog_color: lerp_linear(self.fog_color, target.fog_color, t),
            fog_start_m: lerp_f32(self.fog_start_m, target.fog_start_m, t),
            fog_end_m: lerp_f32(self.fog_end_m, target.fog_end_m, t),
            color_grading: self.color_grading.lerp(target.color_grading, t),
            bloom_scale: lerp_f32(self.bloom_scale, target.bloom_scale, t),
        }
    }

    pub fn approx_eq(self, other: Self, eps: f32) -> bool {
        linear_approx_eq(self.ambient_color, other.ambient_color, eps)
            && (self.ambient_brightness - other.ambient_brightness).abs() <= eps
            && linear_approx_eq(self.fog_color, other.fog_color, eps)
            && (self.fog_start_m - other.fog_start_m).abs() <= eps
            && (self.fog_end_m - other.fog_end_m).abs() <= eps
            && self.color_grading.approx_eq(other.color_grading, eps)
            && (self.bloom_scale - other.bloom_scale).abs() <= eps
    }
}

/// Shared named lighting presets following `docs/design/art-style.md`.
/// Ambient brightness values represent sheltered fill; when the polar sky cubemap
/// is exposed outdoors, [`effective_ambient_brightness`] scales them by
/// [`sky::OUTDOOR_FILL_FRACTION`].
pub fn lighting_preset(id: LightingProfileId) -> LocationLighting {
    match id {
        LightingProfileId::SurfaceTrail
        | LightingProfileId::NivalisCourtyard
        | LightingProfileId::NivalisShelter
        | LightingProfileId::InnThreshold
        | LightingProfileId::InnInterior
        | LightingProfileId::SmokeArena => surface_preset(id),
        LightingProfileId::HighIce | LightingProfileId::AbbeyInterior => abbey_preset(id),
        LightingProfileId::FracturedIce => ridge_preset(),
        LightingProfileId::SurfaceCavern
        | LightingProfileId::SawjawCave
        | LightingProfileId::HushcapCaverns
        | LightingProfileId::OldRelay
        | LightingProfileId::WormNest
        | LightingProfileId::InnCellar => underground_preset(id),
    }
}

fn surface_preset(id: LightingProfileId) -> LocationLighting {
    match id {
        LightingProfileId::SurfaceTrail
        | LightingProfileId::NivalisCourtyard
        | LightingProfileId::NivalisShelter
        | LightingProfileId::InnThreshold => LocationLighting {
            ambient_color: Color::srgb(0.62, 0.72, 0.86).to_linear(),
            ambient_brightness: 92.0,
            fog_color: Color::srgb(0.068, 0.090, 0.135).to_linear(),
            fog_start_m: 18.0,
            fog_end_m: 150.0,
            color_grading: LightingColorGrading {
                temperature: -0.025,
                post_saturation: 1.02,
                ..LightingColorGrading::IDENTITY
            },
            bloom_scale: 1.0,
        },
        LightingProfileId::InnInterior => LocationLighting {
            ambient_color: Color::srgb(0.95, 0.72, 0.50).to_linear(),
            ambient_brightness: 115.0,
            fog_color: Color::srgb(0.088, 0.062, 0.048).to_linear(),
            fog_start_m: 22.0,
            fog_end_m: 105.0,
            color_grading: LightingColorGrading {
                exposure: 0.05,
                temperature: 0.055,
                tint: 0.008,
                post_saturation: 1.04,
            },
            bloom_scale: 1.10,
        },
        _ => LocationLighting {
            ambient_color: Color::srgb(0.70, 0.68, 0.78).to_linear(),
            ambient_brightness: 104.0,
            fog_color: Color::srgb(0.092, 0.078, 0.126).to_linear(),
            fog_start_m: 14.0,
            fog_end_m: 142.0,
            color_grading: LightingColorGrading::IDENTITY,
            bloom_scale: 1.0,
        },
    }
}

/// The high ice is thinner, colder and clearer than the Flats, so the abbey's
/// spire reads from the far end of the ridge. Its rooms are lit low and warm.
fn abbey_preset(id: LightingProfileId) -> LocationLighting {
    match id {
        LightingProfileId::AbbeyInterior => LocationLighting {
            ambient_color: Color::srgb(0.88, 0.74, 0.62).to_linear(),
            ambient_brightness: 135.0,
            fog_color: Color::srgb(0.058, 0.050, 0.056).to_linear(),
            fog_start_m: 24.0,
            fog_end_m: 130.0,
            color_grading: LightingColorGrading {
                exposure: 0.03,
                temperature: 0.030,
                tint: 0.004,
                post_saturation: 0.98,
            },
            bloom_scale: 1.08,
        },
        _ => LocationLighting {
            ambient_color: Color::srgb(0.54, 0.68, 0.92).to_linear(),
            ambient_brightness: 84.0,
            fog_color: Color::srgb(0.050, 0.078, 0.140).to_linear(),
            fog_start_m: 26.0,
            fog_end_m: 270.0,
            color_grading: LightingColorGrading {
                temperature: -0.055,
                tint: -0.006,
                post_saturation: 0.95,
                ..LightingColorGrading::IDENTITY
            },
            bloom_scale: 1.10,
        },
    }
}

/// The Trapper's Ridge is broken, dirtier ice than the abbey's: a green-grey haze closes
/// in behind the splintered walls, so the camp's amber and the Clan's violet carry the way.
fn ridge_preset() -> LocationLighting {
    LocationLighting {
        ambient_color: Color::srgb(0.52, 0.72, 0.78).to_linear(),
        ambient_brightness: 80.0,
        fog_color: Color::srgb(0.050, 0.082, 0.100).to_linear(),
        fog_start_m: 24.0,
        fog_end_m: 215.0,
        color_grading: LightingColorGrading {
            temperature: -0.030,
            tint: -0.014,
            post_saturation: 1.0,
            ..LightingColorGrading::IDENTITY
        },
        bloom_scale: 1.14,
    }
}

fn underground_preset(id: LightingProfileId) -> LocationLighting {
    match id {
        LightingProfileId::SawjawCave => LocationLighting {
            ambient_brightness: 24.0,
            fog_color: Color::srgb(0.018, 0.026, 0.045).to_linear(),
            fog_start_m: 9.0,
            fog_end_m: 48.0,
            ..underground_preset(LightingProfileId::SurfaceCavern)
        },
        LightingProfileId::SurfaceCavern => LocationLighting {
            ambient_color: Color::srgb(0.48, 0.58, 0.74).to_linear(),
            ambient_brightness: 80.0,
            fog_color: Color::srgb(0.044, 0.062, 0.098).to_linear(),
            fog_start_m: 14.0,
            fog_end_m: 96.0,
            color_grading: LightingColorGrading {
                temperature: -0.035,
                post_saturation: 1.03,
                ..LightingColorGrading::IDENTITY
            },
            bloom_scale: 1.06,
        },
        LightingProfileId::HushcapCaverns => LocationLighting {
            ambient_color: Color::srgb(0.56, 0.36, 0.78).to_linear(),
            ambient_brightness: 88.0,
            fog_color: Color::srgb(0.098, 0.056, 0.145).to_linear(),
            fog_start_m: 10.0,
            fog_end_m: 72.0,
            color_grading: LightingColorGrading {
                exposure: 0.02,
                temperature: -0.020,
                tint: 0.035,
                post_saturation: 1.08,
            },
            bloom_scale: 1.18,
        },
        LightingProfileId::OldRelay => LocationLighting {
            ambient_color: Color::srgb(0.46, 0.62, 0.76).to_linear(),
            ambient_brightness: 76.0,
            fog_color: Color::srgb(0.032, 0.068, 0.098).to_linear(),
            fog_start_m: 14.0,
            fog_end_m: 78.0,
            color_grading: LightingColorGrading {
                exposure: 0.04,
                temperature: -0.045,
                tint: -0.015,
                post_saturation: 1.06,
            },
            bloom_scale: 1.15,
        },
        LightingProfileId::WormNest => LocationLighting {
            ambient_color: Color::srgb(0.28, 0.44, 0.72).to_linear(),
            ambient_brightness: 66.0,
            fog_color: Color::srgb(0.026, 0.052, 0.112).to_linear(),
            fog_start_m: 9.0,
            fog_end_m: 62.0,
            color_grading: LightingColorGrading {
                exposure: 0.03,
                temperature: -0.045,
                tint: -0.008,
                post_saturation: 1.08,
            },
            bloom_scale: 1.12,
        },
        _ => LocationLighting {
            ambient_color: Color::srgb(0.42, 0.44, 0.54).to_linear(),
            ambient_brightness: 64.0,
            fog_color: Color::srgb(0.036, 0.044, 0.068).to_linear(),
            fog_start_m: 10.0,
            fog_end_m: 64.0,
            color_grading: LightingColorGrading {
                exposure: 0.02,
                temperature: -0.015,
                post_saturation: 1.05,
                ..LightingColorGrading::IDENTITY
            },
            bloom_scale: 1.08,
        },
    }
}

/// Marks Nivalis Basin Crossing Inn fixtures so lighting tracks authored fixture placement
/// even if buildings shift in Blender.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InnFixtureProximity {
    Exterior,
    Interior,
}

/// Marks the Nivalis Basin Crossing Inn doorway fixture (`Inn door lamp`) so interior
/// lighting mixes by signed distance to the placed doorway opening.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InnDoorway;

#[derive(Resource, Debug, Clone)]
pub struct LightingState {
    pub current: LocationLighting,
    pub current_sky_fraction: f32,
    pub target_profile: LightingProfileId,
    last_area: Option<AreaId>,
    last_position: Option<Vec3>,
    initialized: bool,
}

impl Default for LightingState {
    fn default() -> Self {
        Self {
            current: lighting_preset(LightingProfileId::SmokeArena),
            current_sky_fraction: 0.0,
            target_profile: LightingProfileId::SmokeArena,
            last_area: None,
            last_position: None,
            initialized: false,
        }
    }
}

pub const fn effective_ambient_brightness(base_brightness: f32, sky_fraction: f32) -> f32 {
    base_brightness * (1.0 - (1.0 - sky::OUTDOOR_FILL_FRACTION) * sky_fraction)
}

/// Position-based blend factor (`0.0..=1.0`) from trail lighting to Crossing Inn
/// interior lighting, measured as signed horizontal distance to the front doorway
/// opening so corners touching the front wall still receive full interior lighting.
pub fn inn_doorway_mix(position: Vec3, doorway: Vec3, inward_xz: Vec2) -> f32 {
    let inward = inward_xz.normalize_or(Vec2::Y);
    let right = Vec2::new(-inward.y, inward.x);
    let delta = position.xz() - doorway.xz();
    let depth = delta.dot(inward);
    let lateral = (delta.dot(right).abs() - INN_DOOR_HALF_WIDTH_M).max(0.0);
    let distance = lateral.hypot(depth);
    let signed_distance = if depth >= 0.0 { distance } else { -distance };
    let span = INN_DOORWAY_OUTSIDE_M + INN_DOORWAY_INSIDE_M;
    ((signed_distance + INN_DOORWAY_OUTSIDE_M) / span).clamp(0.0, 1.0)
}

/// Pure lighting selector using the active Area's catalog definition,
/// Nivalis Basin's region and inn rules (unique behavior that stays in
/// Rust), shelter exposure, and Crossing Inn location/fixture proximity.
/// An Area with no special rules uses its catalog default profile, or its
/// sheltered profile under a roof. `position` is world space; the Sawjaw
/// vault rectangle alone is Basin-local and is checked against the local
/// position resolved through `areas`, while region lookup, inn fixture
/// distances and doorway blending keep their existing frames.
pub(crate) fn resolve_lighting_profile(
    areas: &crate::content::Areas,
    definition: &crate::content::AreaDefinition,
    position: Vec3,
    sky_exposed: bool,
    layout: WorldLayout,
    region_id: Option<ContentId>,
    inn_location: Option<(Vec3, f32)>,
    near_inn_fixture: Option<InnFixtureProximity>,
) -> LightingProfileId {
    if layout == WorldLayout::SmokeArena {
        return LightingProfileId::SmokeArena;
    }
    if definition.id == AreaId::NivalisBasin {
        if region_id == Some(HUSHCAP_REGION_ID) {
            return LightingProfileId::HushcapCaverns;
        }
        if region_id == Some(NIVALIS_REGION_ID) {
            return if sky_exposed {
                LightingProfileId::NivalisCourtyard
            } else {
                LightingProfileId::NivalisShelter
            };
        }
        if let Some(profile) =
            resolve_inn_profile(position, sky_exposed, inn_location, near_inn_fixture)
        {
            return profile;
        }
        if !sky_exposed
            && region_id == Some(FLATS_REGION_ID)
            && areas
                .world_to_local(AreaId::NivalisBasin, position.to_array())
                .ok()
                .is_some_and(|local| SAWJAW_VAULT.contains(Vec2::new(local[0], local[2])))
        {
            return LightingProfileId::SawjawCave;
        }
    }
    if sky_exposed {
        definition.lighting
    } else {
        definition.sheltered_lighting.unwrap_or(definition.lighting)
    }
}

fn resolve_inn_profile(
    position: Vec3,
    sky_exposed: bool,
    inn_location: Option<(Vec3, f32)>,
    near_inn_fixture: Option<InnFixtureProximity>,
) -> Option<LightingProfileId> {
    let within_inn = |extension: f32| {
        inn_location.is_some_and(|(center, radius)| {
            let max_dist = radius + extension;
            position.xz().distance_squared(center.xz()) <= max_dist * max_dist
        })
    };
    if !sky_exposed
        && (near_inn_fixture == Some(InnFixtureProximity::Interior)
            || within_inn(INN_WING_EXTENSION_M))
    {
        return Some(LightingProfileId::InnInterior);
    }
    if sky_exposed && (near_inn_fixture == Some(InnFixtureProximity::Exterior) || within_inn(0.0)) {
        return Some(LightingProfileId::InnThreshold);
    }
    None
}

pub(crate) fn should_snap(
    initialized: bool,
    last_area: Option<AreaId>,
    area: AreaId,
    last_position: Option<Vec3>,
    position: Vec3,
    state: GameState,
) -> bool {
    !initialized
        || last_area != Some(area)
        || state != GameState::Playing
        || last_position.is_some_and(|previous| {
            previous.distance_squared(position)
                > LIGHTING_SNAP_DISTANCE_M * LIGHTING_SNAP_DISTANCE_M
        })
}

fn lerp_f32(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn lerp_linear(from: LinearRgba, to: LinearRgba, t: f32) -> LinearRgba {
    LinearRgba::new(
        lerp_f32(from.red, to.red, t),
        lerp_f32(from.green, to.green, t),
        lerp_f32(from.blue, to.blue, t),
        lerp_f32(from.alpha, to.alpha, t),
    )
}

fn linear_approx_eq(left: LinearRgba, right: LinearRgba, eps: f32) -> bool {
    (left.red - right.red).abs() <= eps
        && (left.green - right.green).abs() <= eps
        && (left.blue - right.blue).abs() <= eps
        && (left.alpha - right.alpha).abs() <= eps
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<LightingState>()
        .init_resource::<LocationBloomScale>()
        .add_systems(OnEnter(GameState::Loading), reset_lighting)
        .add_systems(
            PostUpdate,
            sync_lighting
                .after(crate::camera::follow)
                .before(crate::camera::apply_bloom),
        );
}

fn reset_lighting(mut lighting: ResMut<LightingState>) {
    lighting.initialized = false;
}

#[derive(SystemParam)]
struct LightingCamera<'w, 's> {
    query: Single<
        'w,
        's,
        (
            Entity,
            Option<&'static EnvironmentMapLight>,
            Option<&'static AmbientLight>,
            Option<&'static DistanceFog>,
            Option<&'static ColorGrading>,
        ),
        With<FollowCamera>,
    >,
}

#[derive(SystemParam)]
struct LightingWorld<'w, 's> {
    game_state: Res<'w, State<GameState>>,
    time: Res<'w, Time>,
    layout: Res<'w, WorldLayout>,
    sky: Res<'w, sky::PolarSky>,
    global_ambient: Res<'w, GlobalAmbientLight>,
    transfer: Option<Res<'w, Transfer>>,
    catalog: Option<Res<'w, crate::content::Areas>>,
    locations: Option<Res<'w, Locations>>,
    player: Query<'w, 's, (&'static Player, &'static Transform)>,
    areas: Query<'w, 's, &'static AreaInstance>,
    terrain: Query<'w, 's, (), With<AreaTerrain>>,
    colliders: Query<'w, 's, &'static ColliderOf>,
    inn_fixtures: Query<'w, 's, (&'static GlobalTransform, &'static InnFixtureProximity)>,
    inn_doorway: Query<'w, 's, &'static GlobalTransform, With<InnDoorway>>,
    spatial: SpatialQuery<'w, 's>,
}

/// Unified owner for location-keyed ambient fill, distance fog, color grading,
/// polar sky intensity, and bloom multiplier on [`FollowCamera`].
fn sync_lighting(
    mut commands: Commands,
    camera: LightingCamera,
    world: LightingWorld,
    mut state: ResMut<LightingState>,
    mut bloom_scale: ResMut<LocationBloomScale>,
    mut region_cache: Local<RegionCache>,
) {
    // Freeze updates while an Area transfer is fading out or constructing its destination
    // so intermediate teardowns never flash on screen. Once `revealing()` begins, we snap
    // immediately so the destination's lighting is active before the fade opens.
    if world
        .transfer
        .as_deref()
        .is_some_and(|transfer| transfer.busy() && !transfer.revealing())
    {
        return;
    }

    let (view, current_sky, current_ambient, current_fog, current_grading) = *camera.query;
    let Ok((player, pose)) = world.player.single() else {
        if current_sky.is_some() {
            commands.entity(view).remove::<EnvironmentMapLight>();
        }
        return;
    };

    let resident_ready = world
        .areas
        .iter()
        .any(|area| area.area == player.area && area.ready());
    if !resident_ready {
        return;
    }

    let Some(areas) = world.catalog.as_deref() else {
        return;
    };
    let campaign = *world.layout == WorldLayout::Campaign;
    let open_sky = campaign && areas.is_outdoor(player.area);
    let sky_exposed = open_sky
        && sky::is_sky_exposed(
            true,
            pose.translation,
            &world.spatial,
            &world.terrain,
            &world.colliders,
        );

    if world
        .locations
        .as_ref()
        .is_some_and(|locations| locations.is_changed())
    {
        region_cache.invalidate();
    }
    let region_id = world.locations.as_deref().and_then(|locations| {
        region_cache
            .region_at(areas, locations, player.area, pose.translation)
            .map(|region| region.id)
    });
    let inn_location = world.locations.as_deref().and_then(|locations| {
        locations
            .locations
            .iter()
            .find(|location| location.id == INN_LOCATION_ID)
            .and_then(|location| {
                let center = location.position_world(areas).ok()?;
                Some((Vec3::from_array(center), location.radius_m))
            })
    });
    let near_inn_fixture = (campaign && player.area == AreaId::NivalisBasin)
        .then(|| nearest_inn_fixture(pose.translation, &world.inn_fixtures))
        .flatten();

    let target_profile = resolve_lighting_profile(
        areas,
        areas.expect(player.area),
        pose.translation,
        sky_exposed,
        *world.layout,
        region_id,
        inn_location,
        near_inn_fixture,
    );
    let (target, target_sky_fraction) = if target_profile == LightingProfileId::InnInterior {
        let mix = inn_doorway_anchor(&world.inn_doorway, inn_location)
            .map_or(1.0, |(doorway, inward)| {
                inn_doorway_mix(pose.translation, doorway, inward)
            });
        (
            lighting_preset(LightingProfileId::SurfaceTrail)
                .lerp(lighting_preset(LightingProfileId::InnInterior), mix),
            1.0 - mix,
        )
    } else {
        (
            lighting_preset(target_profile),
            if sky_exposed { 1.0 } else { 0.0 },
        )
    };

    let snap = should_snap(
        state.initialized,
        state.last_area,
        player.area,
        state.last_position,
        pose.translation,
        *world.game_state.get(),
    );
    let next_current = if snap {
        target
    } else {
        let factor = 1.0 - (-BLEND_SPEED_PER_S * world.time.delta_secs().max(0.0)).exp();
        let blended = state.current.lerp(target, factor);
        if blended.approx_eq(target, LIGHTING_EPSILON) {
            target
        } else {
            blended
        }
    };
    let next_sky_fraction = if snap {
        target_sky_fraction
    } else {
        let factor = 1.0 - (-BLEND_SPEED_PER_S * world.time.delta_secs().max(0.0)).exp();
        let blended = lerp_f32(state.current_sky_fraction, target_sky_fraction, factor);
        if (blended - target_sky_fraction).abs() <= LIGHTING_EPSILON {
            target_sky_fraction
        } else {
            blended
        }
    };

    if !state.initialized
        || state.target_profile != target_profile
        || !state.current.approx_eq(next_current, 0.0)
        || state.current_sky_fraction != next_sky_fraction
        || state.last_area != Some(player.area)
        || state.last_position != Some(pose.translation)
    {
        state.current = next_current;
        state.current_sky_fraction = next_sky_fraction;
        state.target_profile = target_profile;
        state.last_area = Some(player.area);
        state.last_position = Some(pose.translation);
        state.initialized = true;
    }

    apply_camera_lighting(
        &mut commands,
        view,
        open_sky,
        &world.sky,
        &world.global_ambient,
        next_current,
        next_sky_fraction,
        current_sky,
        current_ambient,
        current_fog,
        current_grading,
        &mut bloom_scale,
    );
}

fn inn_doorway_anchor(
    doorways: &Query<&GlobalTransform, With<InnDoorway>>,
    inn_location: Option<(Vec3, f32)>,
) -> Option<(Vec3, Vec2)> {
    if let Some(transform) = doorways.iter().next() {
        return Some((
            transform.translation(),
            transform.back().xz().normalize_or(Vec2::Y),
        ));
    }
    inn_location.map(|(center, _)| (center, Vec2::Y))
}

fn nearest_inn_fixture(
    position: Vec3,
    fixtures: &Query<(&GlobalTransform, &InnFixtureProximity)>,
) -> Option<InnFixtureProximity> {
    let max_dist_sq = INN_FIXTURE_RADIUS_M * INN_FIXTURE_RADIUS_M;
    let mut best: Option<(f32, InnFixtureProximity)> = None;
    for (transform, &kind) in fixtures {
        let dist_sq = transform.translation().distance_squared(position);
        if dist_sq <= max_dist_sq && best.is_none_or(|(best_sq, _)| dist_sq < best_sq) {
            best = Some((dist_sq, kind));
        }
    }
    best.map(|(_, kind)| kind)
}

fn apply_camera_lighting(
    commands: &mut Commands,
    view: Entity,
    open_sky: bool,
    sky: &sky::PolarSky,
    global_ambient: &GlobalAmbientLight,
    lighting: LocationLighting,
    sky_fraction: f32,
    current_sky: Option<&EnvironmentMapLight>,
    current_ambient: Option<&AmbientLight>,
    current_fog: Option<&DistanceFog>,
    current_grading: Option<&ColorGrading>,
    bloom_scale: &mut ResMut<LocationBloomScale>,
) {
    let mut camera = commands.entity(view);
    if open_sky {
        // Keep the environment map component resident across doorways so Bevy never
        // recompiles material pipelines on the first step out of a shelter (#873).
        let intensity = sky::SKY_INTENSITY * sky_fraction;
        if current_sky.is_none_or(|light| light.intensity != intensity) {
            camera.insert(EnvironmentMapLight {
                intensity,
                ..sky.0.clone()
            });
        }
    } else if current_sky.is_some() {
        camera.remove::<EnvironmentMapLight>();
    }

    let desired_ambient_color = Color::LinearRgba(lighting.ambient_color);
    let desired_ambient_brightness =
        effective_ambient_brightness(lighting.ambient_brightness, sky_fraction);
    let ambient_matches = current_ambient.is_some_and(|ambient| {
        ambient.color == desired_ambient_color
            && ambient.brightness == desired_ambient_brightness
            && ambient.affects_lightmapped_meshes == global_ambient.affects_lightmapped_meshes
    });
    if !ambient_matches {
        camera.insert(AmbientLight {
            color: desired_ambient_color,
            brightness: desired_ambient_brightness,
            affects_lightmapped_meshes: global_ambient.affects_lightmapped_meshes,
        });
    }

    let desired_fog = DistanceFog {
        color: Color::LinearRgba(lighting.fog_color),
        falloff: FogFalloff::Linear {
            start: lighting.fog_start_m,
            end: lighting.fog_end_m,
        },
        ..default()
    };
    let fog_matches = current_fog.is_some_and(|fog| {
        fog.color == desired_fog.color
            && matches!(
                fog.falloff,
                FogFalloff::Linear { start, end }
                    if start == lighting.fog_start_m && end == lighting.fog_end_m
            )
    });
    if !fog_matches {
        camera.insert(desired_fog);
    }

    let desired_grading = lighting.color_grading.to_bevy();
    if current_grading != Some(&desired_grading) {
        camera.insert(desired_grading);
    }

    if bloom_scale.0 != lighting.bloom_scale {
        bloom_scale.0 = lighting.bloom_scale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_lighting_profile_covers_areas_and_regions() {
        let inn = Some((Vec3::new(-109.0, -1.46, 501.0), 16.0));
        let cases = [
            (
                "smoke arena overrides area",
                AreaId::NivalisBasin,
                Vec3::ZERO,
                true,
                WorldLayout::SmokeArena,
                Some(NIVALIS_REGION_ID),
                inn,
                None,
                LightingProfileId::SmokeArena,
            ),
            (
                "old relay area",
                AreaId::OldRelay,
                Vec3::ZERO,
                false,
                WorldLayout::Campaign,
                None,
                inn,
                None,
                LightingProfileId::OldRelay,
            ),
            (
                "worm nest area",
                AreaId::WormNest,
                Vec3::ZERO,
                false,
                WorldLayout::Campaign,
                None,
                inn,
                None,
                LightingProfileId::WormNest,
            ),
            (
                "inn cellar area ignores surface inn proximity",
                AreaId::InnCellar,
                Vec3::new(-109.0, -10.0, 501.0),
                false,
                WorldLayout::Campaign,
                None,
                inn,
                Some(InnFixtureProximity::Interior),
                LightingProfileId::InnCellar,
            ),
            (
                "clara abbey ridge under open sky",
                AreaId::ClaraAbbey,
                Vec3::ZERO,
                true,
                WorldLayout::Campaign,
                None,
                inn,
                None,
                LightingProfileId::HighIce,
            ),
            (
                "clara abbey rooms ignore the inn's shelter",
                AreaId::ClaraAbbey,
                Vec3::new(-109.0, 15.0, 501.0),
                false,
                WorldLayout::Campaign,
                None,
                inn,
                None,
                LightingProfileId::AbbeyInterior,
            ),
            (
                "hushcap caverns wins even with mouth skylight",
                AreaId::NivalisBasin,
                Vec3::new(14.0, -2.0, 90.0),
                true,
                WorldLayout::Campaign,
                Some(HUSHCAP_REGION_ID),
                inn,
                None,
                LightingProfileId::HushcapCaverns,
            ),
            (
                "nivalis outdoors",
                AreaId::NivalisBasin,
                Vec3::new(3.8, 0.0, -4.5),
                true,
                WorldLayout::Campaign,
                Some(NIVALIS_REGION_ID),
                inn,
                None,
                LightingProfileId::NivalisCourtyard,
            ),
            (
                "nivalis shelter",
                AreaId::NivalisBasin,
                Vec3::new(9.5, 0.0, -4.0),
                false,
                WorldLayout::Campaign,
                Some(NIVALIS_REGION_ID),
                inn,
                None,
                LightingProfileId::NivalisShelter,
            ),
        ];

        assert_profile_cases(&cases);
    }

    #[test]
    fn resolve_lighting_profile_covers_inn_and_cavern_shelter() {
        let inn = Some((Vec3::new(-109.0, -1.46, 501.0), 16.0));
        let cases = [
            (
                "inn threshold via location radius",
                AreaId::NivalisBasin,
                Vec3::new(-109.0, -1.46, 492.5),
                true,
                WorldLayout::Campaign,
                Some(ContentId::new("listening_flats")),
                inn,
                None,
                LightingProfileId::InnThreshold,
            ),
            (
                "inn threshold via exterior fixture",
                AreaId::NivalisBasin,
                Vec3::new(-109.0, -1.46, 480.0),
                true,
                WorldLayout::Campaign,
                Some(ContentId::new("listening_flats")),
                inn,
                Some(InnFixtureProximity::Exterior),
                LightingProfileId::InnThreshold,
            ),
            (
                "inn storeroom covered by wing extension",
                AreaId::NivalisBasin,
                Vec3::new(-92.5, -1.46, 512.0),
                false,
                WorldLayout::Campaign,
                Some(ContentId::new("listening_flats")),
                inn,
                None,
                LightingProfileId::InnInterior,
            ),
            (
                "inn interior via fixture anchor",
                AreaId::NivalisBasin,
                Vec3::new(-116.0, -1.46, 512.0),
                false,
                WorldLayout::Campaign,
                None,
                None,
                Some(InnFixtureProximity::Interior),
                LightingProfileId::InnInterior,
            ),
            (
                "open trail default",
                AreaId::NivalisBasin,
                Vec3::new(0.0, 0.0, -50.0),
                true,
                WorldLayout::Campaign,
                None,
                inn,
                None,
                LightingProfileId::SurfaceTrail,
            ),
            (
                "Sawjaw cave",
                AreaId::NivalisBasin,
                Vec3::new(-18.0, -1.46, 200.0),
                false,
                WorldLayout::Campaign,
                Some(ContentId::new("listening_flats")),
                inn,
                None,
                LightingProfileId::SawjawCave,
            ),
        ];

        assert_profile_cases(&cases);
    }

    #[test]
    fn sawjaw_cave_uses_basin_local_position_with_shifted_origin() {
        let delta = Vec3::new(100.0, 20.0, -50.0);
        let mut shifted = crate::content::test_areas();
        crate::content::shift_area_origin(&mut shifted, AreaId::NivalisBasin, delta);
        let cave_local = Vec3::new(-18.0, -1.46, 200.0);
        let cave_world = crate::content::world_point(&shifted, AreaId::NivalisBasin, cave_local);
        let flats = Some(ContentId::new("listening_flats"));
        let resolve = |areas: &crate::content::Areas, world: Vec3, layout| {
            resolve_lighting_profile(
                areas,
                areas.expect(AreaId::NivalisBasin),
                world,
                false,
                layout,
                flats,
                None,
                None,
            )
        };
        assert_eq!(
            resolve(&shifted, cave_world, WorldLayout::Campaign),
            LightingProfileId::SawjawCave,
            "the same sheltered cave point keeps its profile when shifted"
        );
        assert_eq!(
            resolve(&shifted, cave_local, WorldLayout::Campaign),
            LightingProfileId::SurfaceCavern,
            "the unshifted coordinates are outside the vault once shifted"
        );
        assert_eq!(
            resolve(&shifted, cave_world, WorldLayout::SmokeArena),
            LightingProfileId::SmokeArena,
            "the SmokeArena override is unchanged"
        );
    }

    type ProfileCase = (
        &'static str,
        AreaId,
        Vec3,
        bool,
        WorldLayout,
        Option<ContentId>,
        Option<(Vec3, f32)>,
        Option<InnFixtureProximity>,
        LightingProfileId,
    );

    fn assert_profile_cases(cases: &[ProfileCase]) {
        let areas = crate::content::test_areas();
        for &(name, area, pos, sky_exposed, layout, region, inn_loc, fixture, expected) in cases {
            assert_eq!(
                resolve_lighting_profile(
                    &areas,
                    areas.expect(area),
                    pos,
                    sky_exposed,
                    layout,
                    region,
                    inn_loc,
                    fixture
                ),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn blending_converges_symmetrically_and_snap_rules_trigger_on_cuts() {
        let a = lighting_preset(LightingProfileId::InnInterior);
        let b = lighting_preset(LightingProfileId::SurfaceTrail);
        let dt = 0.02;
        let factor = 1.0 - (-BLEND_SPEED_PER_S * dt).exp();

        let step_ab = a.lerp(b, factor);
        let step_ba = b.lerp(a, factor);
        assert!(
            !step_ab.approx_eq(a, 1e-4) && !step_ab.approx_eq(b, 1e-4),
            "forward blend step must match neither endpoint"
        );
        assert!(
            !step_ba.approx_eq(a, 1e-4) && !step_ba.approx_eq(b, 1e-4),
            "reverse blend step must match neither endpoint"
        );
        assert!(
            ((step_ab.ambient_brightness - a.ambient_brightness).abs()
                - (step_ba.ambient_brightness - b.ambient_brightness).abs())
            .abs()
                <= 1e-5,
            "blending must be symmetric in both directions"
        );

        let mut forward = a;
        let mut backward = b;
        for _ in 0..200 {
            forward = forward.lerp(b, factor);
            backward = backward.lerp(a, factor);
        }
        assert!(forward.approx_eq(b, 1e-3));
        assert!(backward.approx_eq(a, 1e-3));

        // Snap rules cover initialization, area transitions, teleports, and non-Playing states.
        assert!(should_snap(
            false,
            Some(AreaId::NivalisBasin),
            AreaId::NivalisBasin,
            Some(Vec3::ZERO),
            Vec3::ZERO,
            GameState::Playing
        ));
        assert!(should_snap(
            true,
            Some(AreaId::NivalisBasin),
            AreaId::WormNest,
            Some(Vec3::ZERO),
            Vec3::ZERO,
            GameState::Playing
        ));
        assert!(should_snap(
            true,
            Some(AreaId::NivalisBasin),
            AreaId::NivalisBasin,
            Some(Vec3::ZERO),
            Vec3::new(LIGHTING_SNAP_DISTANCE_M + 0.1, 0.0, 0.0),
            GameState::Playing
        ));
        assert!(should_snap(
            true,
            Some(AreaId::NivalisBasin),
            AreaId::NivalisBasin,
            Some(Vec3::ZERO),
            Vec3::ZERO,
            GameState::Transferring
        ));
        assert!(!should_snap(
            true,
            Some(AreaId::NivalisBasin),
            AreaId::NivalisBasin,
            Some(Vec3::ZERO),
            Vec3::new(0.2, 0.0, 0.0),
            GameState::Playing
        ));
    }

    #[test]
    fn inn_doorway_mix_transitions_across_opening_and_covers_front_wall_corners() {
        assert_eq!(
            lighting_preset(LightingProfileId::InnThreshold),
            lighting_preset(LightingProfileId::SurfaceTrail),
            "inn approach must share the open trail lighting preset"
        );

        let doorway = Vec3::new(-109.0, 1.49, 499.62);
        let inward = Vec2::Y;
        let expected_at_door =
            INN_DOORWAY_OUTSIDE_M / (INN_DOORWAY_OUTSIDE_M + INN_DOORWAY_INSIDE_M);
        let cases = [
            (
                "road outside canopy",
                doorway + Vec3::new(0.0, 0.0, -(INN_DOORWAY_OUTSIDE_M + 10.0)),
                inward,
                0.0,
            ),
            (
                "outer edge of porch canopy",
                doorway + Vec3::new(0.0, 0.0, -INN_DOORWAY_OUTSIDE_M),
                inward,
                0.0,
            ),
            ("center of doorway", doorway, inward, expected_at_door),
            (
                "doorway near jamb stays continuous",
                doorway + Vec3::new(INN_DOOR_HALF_WIDTH_M - 0.1, 0.0, 0.0),
                inward,
                expected_at_door,
            ),
            (
                "fully inside common room",
                doorway + Vec3::new(0.0, 0.0, INN_DOORWAY_INSIDE_M),
                inward,
                1.0,
            ),
            (
                "common room corner against front wall far from door",
                doorway + Vec3::new(-9.0, 0.0, 0.5),
                inward,
                1.0,
            ),
            (
                "storeroom against front wall far from door",
                doorway + Vec3::new(16.0, 0.0, 1.0),
                inward,
                1.0,
            ),
            (
                "outside front wall far from door",
                doorway + Vec3::new(-9.0, 0.0, -0.5),
                inward,
                0.0,
            ),
            (
                "rotated doorway preserves signed distance",
                doorway + Vec3::new(INN_DOORWAY_INSIDE_M, 0.0, 0.0),
                Vec2::X,
                1.0,
            ),
        ];

        for (name, pos, dir, expected) in cases {
            let actual = inn_doorway_mix(pos, doorway, dir);
            assert!(
                (actual - expected).abs() <= 1e-5,
                "{name}: expected mix {expected}, got {actual}"
            );
        }

        let porch_mid = inn_doorway_mix(
            doorway + Vec3::new(0.0, 0.0, -INN_DOORWAY_OUTSIDE_M * 0.5),
            doorway,
            inward,
        );
        let inside_mid = inn_doorway_mix(
            doorway + Vec3::new(0.0, 0.0, INN_DOORWAY_INSIDE_M * 0.5),
            doorway,
            inward,
        );
        assert!(porch_mid > 0.0 && porch_mid < expected_at_door);
        assert!(inside_mid > expected_at_door && inside_mid < 1.0);
    }
}
