use super::{
    recipe::{ACTOR_ORIGIN, CameraSpec, Mount},
    scene::ShotEntity,
};
use bevy::{
    light::CascadeShadowConfig, post_process::bloom::Bloom, prelude::*, render::view::ColorGrading,
};
use plutonian_rpg::runtime::{
    DEFAULT_AMBIENT_BRIGHTNESS, DEFAULT_AMBIENT_COLOR, DEFAULT_CLEAR_COLOR,
    camera::{GAMEPLAY_BLOOM, world_camera},
    content::Areas,
    lantern::{LANTERN_LIGHT_COLOR, LANTERN_LIGHT_INTENSITY, LANTERN_LIGHT_RANGE_M},
    world::{
        LightingProfileId, LocationLighting, lighting_preset, spawn_outpost_preview_lights,
        spawn_sky_lights,
    },
};
use serde::Deserialize;

// Dim cool fill for a standalone interior, in place of the surface
// directional lights: imported fixture point lights carry the scene,
// and this ambient only keeps unlit corners from going pure black.
const INTERIOR_AMBIENT_COLOR: Color = Color::srgb(0.32, 0.40, 0.58);
const INTERIOR_AMBIENT_BRIGHTNESS: f32 = 450.0;

// Neutral three-point studio rig for inspecting raw albedo, silhouette, and proportions.
const STUDIO_CLEAR_COLOR: Color = Color::srgb(0.14, 0.16, 0.19);
const STUDIO_AMBIENT_BRIGHTNESS: f32 = 420.0;
const STUDIO_KEY_ILLUMINANCE: f32 = 2400.0;
const STUDIO_FILL_ILLUMINANCE: f32 = 900.0;
const STUDIO_RIM_ILLUMINANCE: f32 = 1100.0;
const STUDIO_FOG_START_M: f32 = 1000.0;
const STUDIO_FOG_END_M: f32 = 2000.0;

// Subtle lantern-like explorer light for non-interior cavern previews.
const CAVERN_LANTERN_DISTANCE_M: f32 = 2.4;
const CAVERN_LANTERN_SIDE_M: f32 = 0.8;
const CAVERN_LANTERN_HEIGHT_M: f32 = 0.9;

const BACKDROP_FLOOR_RADIUS_M: f32 = 140.0;

pub(super) const LIGHTING_NAMES: &str = "outpost, surface_trail, high_ice, fractured_ice, cavern, hushcap_caverns, worm_nest, neutral_studio";

/// Lighting preset controlling ambient, fog, bloom, color grading, and directional/point lights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub(super) enum PreviewLighting {
    /// Real Nivalis Outpost courtyard lighting (or dim interior fill for `Mount::Interior`).
    #[default]
    Outpost,
    /// Open polar sky without outpost streetlamps (Surface Trail / Basin exposure).
    SurfaceTrail,
    /// Clara Abbey high-ice polar exposure without outpost streetlamps.
    HighIce,
    /// Trapper's Ridge fractured-ice exposure without outpost streetlamps.
    FracturedIce,
    /// Surface cavern underground exposure with a nearby explorer lantern fill.
    Cavern,
    /// Hushcap Caverns violet underground exposure with a nearby explorer lantern fill.
    HushcapCaverns,
    /// Worm Nest deep underground exposure with a nearby explorer lantern fill.
    WormNest,
    /// Neutral bright three-point studio rig for raw geometry and albedo inspection.
    NeutralStudio,
}

impl PreviewLighting {
    /// Parse a CLI `--lighting` preset name (case-insensitive, `_` or `-` accepted).
    pub(super) fn parse_cli(value: &str) -> Result<Self, String> {
        let normalized: String = value
            .chars()
            .filter(|ch| *ch != '_' && *ch != '-')
            .flat_map(char::to_lowercase)
            .collect();
        match normalized.as_str() {
            "outpost" => Ok(Self::Outpost),
            "surfacetrail" | "trail" => Ok(Self::SurfaceTrail),
            "highice" => Ok(Self::HighIce),
            "fracturedice" | "ridge" => Ok(Self::FracturedIce),
            "cavern" | "surfacecavern" => Ok(Self::Cavern),
            "hushcapcaverns" | "hushcap" => Ok(Self::HushcapCaverns),
            "wormnest" => Ok(Self::WormNest),
            "neutralstudio" | "studio" => Ok(Self::NeutralStudio),
            _ => Err(format!(
                "Unknown lighting preset {value:?}. Available presets: {LIGHTING_NAMES}"
            )),
        }
    }

    /// Whether the Outpost visual mesh should remain visible under this preset and mount.
    pub(super) fn shows_outpost_visuals(self, mount: &Mount) -> bool {
        match mount {
            Mount::Interior => false,
            Mount::Rack => true,
            _ => matches!(self, Self::Outpost),
        }
    }

    fn game_profile(self) -> Option<LightingProfileId> {
        match self {
            Self::Outpost | Self::NeutralStudio => None,
            Self::SurfaceTrail => Some(LightingProfileId::SurfaceTrail),
            Self::HighIce => Some(LightingProfileId::HighIce),
            Self::FracturedIce => Some(LightingProfileId::FracturedIce),
            Self::Cavern => Some(LightingProfileId::SurfaceCavern),
            Self::HushcapCaverns => Some(LightingProfileId::HushcapCaverns),
            Self::WormNest => Some(LightingProfileId::WormNest),
        }
    }

    fn backdrop_floor_color(self) -> Option<Color> {
        match self {
            Self::Outpost => None,
            Self::SurfaceTrail | Self::HighIce => Some(Color::srgb(0.62, 0.70, 0.80)),
            Self::FracturedIce => Some(Color::srgb(0.46, 0.56, 0.58)),
            Self::Cavern | Self::HushcapCaverns | Self::WormNest => {
                Some(Color::srgb(0.18, 0.21, 0.28))
            }
            Self::NeutralStudio => Some(Color::srgb(0.28, 0.30, 0.34)),
        }
    }
}

/// Apply the shot's lighting preset to the clear color, ambient, camera bloom/fog/grading,
/// preview light entities, and optional matte backdrop floor.
pub(super) fn apply(
    lighting: PreviewLighting,
    mount: &Mount,
    camera: CameraSpec,
    ground_anchor: Option<Entity>,
    areas: Option<&Areas>,
    clear_color: &mut ClearColor,
    ambient: &mut GlobalAmbientLight,
    bloom: &mut Bloom,
    fog: &mut DistanceFog,
    grading: &mut ColorGrading,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
) {
    let interior = matches!(mount, Mount::Interior);
    match lighting {
        PreviewLighting::Outpost => {
            let (_, default_bloom, default_fog, _) = world_camera();
            clear_color.0 = DEFAULT_CLEAR_COLOR;
            *bloom = default_bloom;
            *fog = default_fog;
            *grading = ColorGrading::default();
            if interior {
                ambient.color = INTERIOR_AMBIENT_COLOR;
                ambient.brightness = INTERIOR_AMBIENT_BRIGHTNESS;
            } else {
                ambient.color = DEFAULT_AMBIENT_COLOR;
                ambient.brightness = DEFAULT_AMBIENT_BRIGHTNESS;
                spawn_sky_lights(commands);
                if let Some(areas) = areas {
                    spawn_outpost_preview_lights(commands, areas);
                }
            }
        }
        PreviewLighting::NeutralStudio => {
            clear_color.0 = STUDIO_CLEAR_COLOR;
            ambient.color = Color::WHITE;
            ambient.brightness = STUDIO_AMBIENT_BRIGHTNESS;
            *bloom = GAMEPLAY_BLOOM;
            *fog = DistanceFog {
                color: STUDIO_CLEAR_COLOR,
                falloff: FogFalloff::Linear {
                    start: STUDIO_FOG_START_M,
                    end: STUDIO_FOG_END_M,
                },
                ..default()
            };
            *grading = ColorGrading::default();
            spawn_studio_lights(commands);
        }
        preset => {
            let profile = preset
                .game_profile()
                .expect("every non-Outpost, non-Studio preset maps to a game lighting profile");
            let loc = lighting_preset(profile);
            apply_location_lighting(loc, clear_color, ambient, bloom, fog, grading);
            if profile.is_dark() {
                if !interior {
                    spawn_cavern_lantern(commands, camera);
                }
            } else {
                spawn_sky_lights(commands);
            }
        }
    }

    if !lighting.shows_outpost_visuals(mount)
        && !interior
        && let Some(floor_color) = lighting.backdrop_floor_color()
    {
        spawn_backdrop_floor(
            commands,
            meshes,
            materials,
            mount,
            ground_anchor,
            floor_color,
        );
    }
}

fn apply_location_lighting(
    loc: LocationLighting,
    clear_color: &mut ClearColor,
    ambient: &mut GlobalAmbientLight,
    bloom: &mut Bloom,
    fog: &mut DistanceFog,
    grading: &mut ColorGrading,
) {
    clear_color.0 = Color::LinearRgba(loc.fog_color);
    ambient.color = Color::LinearRgba(loc.ambient_color);
    ambient.brightness = loc.ambient_brightness;
    *bloom = Bloom {
        intensity: GAMEPLAY_BLOOM.intensity * loc.bloom_scale,
        ..GAMEPLAY_BLOOM
    };
    *fog = DistanceFog {
        color: Color::LinearRgba(loc.fog_color),
        falloff: FogFalloff::Linear {
            start: loc.fog_start_m,
            end: loc.fog_end_m,
        },
        ..default()
    };
    *grading = loc.color_grading.to_bevy();
}

fn spawn_studio_lights(commands: &mut Commands) {
    // Key light: front-top-left, crisp soft shadow casting.
    commands.spawn((
        ShotEntity,
        DirectionalLight {
            illuminance: STUDIO_KEY_ILLUMINANCE,
            color: Color::srgb(1.0, 0.99, 0.97),
            shadow_maps_enabled: true,
            contact_shadows_enabled: true,
            ..default()
        },
        CascadeShadowConfig::default(),
        Transform::from_xyz(-4.0, 6.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // Cool fill light from the opposite front quadrant.
    commands.spawn((
        ShotEntity,
        DirectionalLight {
            illuminance: STUDIO_FILL_ILLUMINANCE,
            color: Color::srgb(0.90, 0.94, 1.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(5.0, 3.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // Rim light from behind and above to separate faceted silhouettes.
    commands.spawn((
        ShotEntity,
        DirectionalLight {
            illuminance: STUDIO_RIM_ILLUMINANCE,
            color: Color::srgb(0.95, 0.97, 1.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(1.5, 4.5, -6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Marker on the cavern explorer lantern so turnaround rotation can keep it aimed from the camera side.
#[derive(Component)]
pub(super) struct CavernLantern;

pub(super) fn cavern_lantern_position(camera: CameraSpec) -> Vec3 {
    let to_eye = (camera.eye - camera.target).normalize_or(Vec3::Z);
    let side = Vec3::Y.cross(to_eye).normalize_or(Vec3::X);
    camera.target
        + to_eye * CAVERN_LANTERN_DISTANCE_M
        + side * CAVERN_LANTERN_SIDE_M
        + Vec3::Y * CAVERN_LANTERN_HEIGHT_M
}

fn spawn_cavern_lantern(commands: &mut Commands, camera: CameraSpec) {
    let position = cavern_lantern_position(camera);
    let mut light = commands.spawn((
        ShotEntity,
        CavernLantern,
        PointLight {
            color: LANTERN_LIGHT_COLOR,
            intensity: LANTERN_LIGHT_INTENSITY,
            range: LANTERN_LIGHT_RANGE_M,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(position),
    ));
    if let Some(parent) = camera.parent {
        light.insert(ChildOf(parent));
    }
}

fn spawn_backdrop_floor(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    mount: &Mount,
    ground_anchor: Option<Entity>,
    color: Color,
) {
    let mesh = meshes.add(Circle::new(BACKDROP_FLOOR_RADIUS_M));
    let material = materials.add(StandardMaterial {
        base_color: color,
        perceptual_roughness: 0.92,
        reflectance: 0.15,
        ..default()
    });
    let flat = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    let mut entity = commands.spawn((
        ShotEntity,
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_rotation(flat),
    ));
    match mount {
        Mount::Creature | Mount::Ground => {
            if let Some(anchor) = ground_anchor {
                entity.insert(ChildOf(anchor));
            }
        }
        _ => {
            entity.insert(Transform::from_translation(ACTOR_ORIGIN).with_rotation(flat));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_in_app(
        app: &mut App,
        preset: PreviewLighting,
        mount: &Mount,
        camera: CameraSpec,
        ground_anchor: Option<Entity>,
        bloom: &mut Bloom,
        fog: &mut DistanceFog,
        grading: &mut ColorGrading,
    ) {
        app.world_mut()
            .resource_scope(|world, mut clear: Mut<ClearColor>| {
                world.resource_scope(|world, mut ambient: Mut<GlobalAmbientLight>| {
                    world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                        world.resource_scope(
                            |world, mut materials: Mut<Assets<StandardMaterial>>| {
                                apply(
                                    preset,
                                    mount,
                                    camera,
                                    ground_anchor,
                                    None,
                                    &mut clear,
                                    &mut ambient,
                                    bloom,
                                    fog,
                                    grading,
                                    &mut meshes,
                                    &mut materials,
                                    &mut world.commands(),
                                );
                            },
                        );
                    });
                });
            });
        app.world_mut().flush();
    }

    #[test]
    fn cli_lighting_parser_accepts_snake_kebab_and_pascal_names_and_rejects_unknown() {
        for (input, expected) in [
            ("outpost", PreviewLighting::Outpost),
            ("Outpost", PreviewLighting::Outpost),
            ("surface_trail", PreviewLighting::SurfaceTrail),
            ("surface-trail", PreviewLighting::SurfaceTrail),
            ("high_ice", PreviewLighting::HighIce),
            ("HighIce", PreviewLighting::HighIce),
            ("fractured_ice", PreviewLighting::FracturedIce),
            ("cavern", PreviewLighting::Cavern),
            ("hushcap_caverns", PreviewLighting::HushcapCaverns),
            ("worm_nest", PreviewLighting::WormNest),
            ("neutral_studio", PreviewLighting::NeutralStudio),
            ("studio", PreviewLighting::NeutralStudio),
        ] {
            assert_eq!(
                PreviewLighting::parse_cli(input).expect("valid lighting preset"),
                expected,
                "{input}"
            );
        }
        let error = PreviewLighting::parse_cli("sunlight").expect_err("unknown preset");
        assert!(error.contains("Available presets"), "{error}");
    }

    #[test]
    fn presets_apply_bloom_scaling_studio_rig_and_horizontal_ground_backdrop() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(ClearColor::default())
            .insert_resource(GlobalAmbientLight::default());

        let anchor = app.world_mut().spawn(Transform::IDENTITY).id();
        // Ground mount with an unparented view (e.g. Detail) must still parent the backdrop floor
        // to the session's ground anchor and lay the disc flat horizontally.
        let camera = CameraSpec {
            eye: Vec3::new(0.0, 1.0, 3.0),
            target: Vec3::new(0.0, 0.5, 0.0),
            fov_degrees: 35.0,
            parent: None,
        };
        let (_, mut bloom, mut fog, _) = world_camera();
        let mut grading = ColorGrading::default();

        apply_in_app(
            &mut app,
            PreviewLighting::HushcapCaverns,
            &Mount::Ground,
            camera,
            Some(anchor),
            &mut bloom,
            &mut fog,
            &mut grading,
        );
        let expected_hushcap = GAMEPLAY_BLOOM.intensity
            * lighting_preset(LightingProfileId::HushcapCaverns).bloom_scale;
        assert!(
            (bloom.intensity - expected_hushcap).abs() < 1e-5,
            "area preset applies the profile's bloom_scale"
        );
        let mut floors = app
            .world_mut()
            .query_filtered::<(&Transform, Option<&ChildOf>), With<Mesh3d>>();
        let (floor_transform, floor_parent) = floors
            .single(app.world())
            .expect("non-Outpost preset spawns a backdrop floor");
        assert_eq!(
            floor_parent.map(ChildOf::parent),
            Some(anchor),
            "Ground mount parents its backdrop floor to the ground anchor even when the camera is unparented"
        );
        assert!(
            (floor_transform.rotation * Vec3::Z).abs_diff_eq(Vec3::Y, 1e-5),
            "backdrop disc normal points straight up (+Y)"
        );

        // Switching to NeutralStudio resets bloom to default gameplay intensity and spawns the 3-point rig.
        apply_in_app(
            &mut app,
            PreviewLighting::NeutralStudio,
            &Mount::Actor,
            camera,
            None,
            &mut bloom,
            &mut fog,
            &mut grading,
        );
        assert_eq!(bloom.intensity, GAMEPLAY_BLOOM.intensity);
        let directional_count = app
            .world_mut()
            .query::<&DirectionalLight>()
            .iter(app.world())
            .count();
        assert_eq!(directional_count, 3, "studio rig spawns key, fill, and rim");

        // Switching to Outpost also resets bloom and fog to world_camera defaults.
        apply_in_app(
            &mut app,
            PreviewLighting::Outpost,
            &Mount::Actor,
            camera,
            None,
            &mut bloom,
            &mut fog,
            &mut grading,
        );
        assert_eq!(bloom.intensity, GAMEPLAY_BLOOM.intensity);
    }
}
