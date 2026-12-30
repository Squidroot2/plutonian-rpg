use super::{ground, recipe, scene};

use bevy::{
    asset::io::AssetSourceBuilder,
    prelude::*,
    render::{
        RenderPlugin,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use plutonian_rpg::runtime::{
    add_desktop_rendering,
    camera::world_camera,
    content::{Areas, read_catalog},
    loading::PendingScene,
    world::{
        configure_scene_lighting, filter_relief_maps, spawn_outpost_preview_lights,
        spawn_sky_lights,
    },
};
use scene::{LoadQueue, spawn_loaded_scenes};
use std::{
    ffi::OsString,
    fmt::Display,
    path::{Path, PathBuf},
};

const CAPTURE_TIMEOUT_SECS: f32 = 90.0;
// Let the sampled poses and mounted meshes go through animation, propagation, and rendering.
const SETTLE_FRAMES: u8 = 3;
// Dim cool fill for a standalone interior, in place of the surface
// directional lights: imported fixture point lights carry the scene,
// and this ambient only keeps unlit corners from going pure black.
const INTERIOR_AMBIENT_COLOR: Color = Color::srgb(0.32, 0.40, 0.58);
const INTERIOR_AMBIENT_BRIGHTNESS: f32 = 450.0;

#[derive(Resource)]
struct Output(PathBuf);

/// Render and save one art preview using the desktop renderer without starting a game session.
pub fn run(args: impl IntoIterator<Item = OsString>) -> Result<AppExit, String> {
    let mut args = args.into_iter().peekable();
    if args
        .peek()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!("{}", recipe::USAGE);
        return Ok(AppExit::Success);
    }
    let (model, shot, output) = recipe::select(args)?;
    let interior = matches!(shot.mount, recipe::Mount::Interior);
    let preview_areas = (!interior)
        .then(|| load_preview_areas(Path::new("data")))
        .transpose()?;

    let mut app = App::new();
    app.register_asset_source(
        recipe::LOCAL_FILES,
        AssetSourceBuilder::platform_default("/", None),
    );
    add_desktop_rendering(
        &mut app,
        Window {
            title: "The Plutonian — Art preview".into(),
            resolution: (1280, 736).into(),
            resizable: false,
            resize_constraints: WindowResizeConstraints {
                min_width: 1280.0,
                min_height: 736.0,
                max_width: 1280.0,
                max_height: 736.0,
            },
            ..default()
        },
        RenderPlugin {
            // The first captured frame must contain materials that were just seen by the renderer.
            synchronous_pipeline_compilation: true,
            ..default()
        },
    );
    let ground_anchor = ground::stage(&mut app, &shot.mount);
    let (camera_transform, projection, camera_parent) = shot.camera(ground_anchor);
    let queue = LoadQueue::new(
        app.world().resource::<AssetServer>(),
        &model,
        shot,
        ground_anchor,
    )?;
    if interior {
        app.insert_resource(GlobalAmbientLight {
            color: INTERIOR_AMBIENT_COLOR,
            brightness: INTERIOR_AMBIENT_BRIGHTNESS,
            ..default()
        });
    }
    app.insert_resource(queue)
        .insert_resource(Output(output))
        .add_systems(Startup, move |mut commands: Commands| {
            let mut camera = commands.spawn((world_camera(), camera_transform, projection.clone()));
            if let Some(parent) = camera_parent {
                camera.insert(ChildOf(parent));
            }
            // An interior shot keeps only its imported fixture lights
            // (bound by `configure_scene_lighting` below) over the dim
            // underground ambient; the Outpost and surface lights stay off.
            if let Some(areas) = preview_areas.as_ref() {
                spawn_sky_lights(&mut commands);
                spawn_outpost_preview_lights(&mut commands, areas);
            }
        })
        .add_systems(
            Update,
            (spawn_loaded_scenes, capture_when_ready, capture_timeout).chain(),
        )
        .add_systems(Update, (configure_scene_lighting, filter_relief_maps));
    Ok(app.run())
}

fn capture_when_ready(
    queue: Res<LoadQueue>,
    pending: Query<(), With<PendingScene>>,
    pending_ground: Query<(), With<ground::PendingGround>>,
    mut settled: Local<u8>,
    mut commands: Commands,
) {
    if !queue.is_empty()
        || !pending.is_empty()
        || !pending_ground.is_empty()
        || *settled >= SETTLE_FRAMES
    {
        return;
    }
    *settled += 1;
    if *settled == SETTLE_FRAMES {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_capture);
    }
}

fn save_capture(
    capture: On<ScreenshotCaptured>,
    output: Res<Output>,
    mut exit: MessageWriter<AppExit>,
) {
    let path = &output.0;
    let result = capture
        .image
        .clone()
        .try_into_dynamic()
        .map_err(|error| error.to_string())
        .and_then(|image| {
            image
                .into_rgb8()
                .save(path)
                .map_err(|error| error.to_string())
        });
    match result {
        Ok(()) => {
            info!("Screenshot saved to {}", path.display());
            exit.write(AppExit::Success);
        }
        Err(error) => fail(
            &mut exit,
            format_args!("Could not save {}: {error}", path.display()),
        ),
    }
}

fn capture_timeout(time: Res<Time<Real>>, mut exit: MessageWriter<AppExit>) {
    if time.elapsed_secs() >= CAPTURE_TIMEOUT_SECS {
        fail(
            &mut exit,
            "Art preview timed out waiting for the screenshot",
        );
    }
}

pub(super) fn fail(exit: &mut MessageWriter<AppExit>, error: impl Display) {
    error!("{error}");
    exit.write(AppExit::error());
}

fn load_preview_areas(data_root: &Path) -> Result<Areas, String> {
    let areas: Areas = read_catalog(data_root).map_err(|diagnostic| diagnostic.to_string())?;
    areas.validate()?;
    Ok(areas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_rpg::runtime::content::AreaId;

    #[test]
    fn exterior_preview_selects_only_marked_nivalis_lights_plus_sky_pair() {
        let data_root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"));
        let areas = load_preview_areas(data_root).expect("repository Area catalog loads");
        let expected_preview_sites = areas
            .get(AreaId::NivalisBasin)
            .expect("Nivalis Basin")
            .point_lights
            .iter()
            .filter(|site| site.outpost_preview)
            .count();

        let mut app = App::new();
        app.add_systems(Startup, move |mut commands: Commands| {
            spawn_sky_lights(&mut commands);
            spawn_outpost_preview_lights(&mut commands, &areas);
        });
        app.update();

        let directional = app
            .world_mut()
            .query::<&DirectionalLight>()
            .iter(app.world())
            .count();
        let points = app
            .world_mut()
            .query::<&PointLight>()
            .iter(app.world())
            .count();
        assert_eq!(directional, 2);
        assert_eq!(points, expected_preview_sites);
    }
}
