use super::{
    compose, ground,
    lighting::{self, CavernLantern, PreviewLighting},
    recipe::{self, CameraSpec, CaptureJob, CaptureMode, Mount, OutputMode, PreviewPlan},
    scene::{self, FilmstripPlayback, LoadQueue, OutpostVisual, ShotEntity, spawn_loaded_scenes},
};
use bevy::{
    asset::io::AssetSourceBuilder,
    post_process::bloom::Bloom,
    prelude::*,
    render::{
        RenderPlugin,
        view::{
            ColorGrading,
            screenshot::{Screenshot, ScreenshotCaptured},
        },
    },
};
use image::RgbImage;
use plutonian_rpg::runtime::{
    add_desktop_rendering,
    camera::world_camera,
    content::{Areas, read_catalog},
    loading::PendingScene,
    world::{configure_scene_lighting, filter_relief_maps},
};
use std::{
    collections::VecDeque,
    ffi::OsString,
    fmt::Display,
    fs,
    path::{Path, PathBuf},
};

const BASE_TIMEOUT_SECS: f32 = 90.0;
const EXTRA_CAPTURE_TIMEOUT_SECS: f32 = 12.0;
// Let the sampled poses and mounted meshes go through animation, propagation, and rendering.
const SETTLE_FRAMES: u8 = 3;

#[derive(Component)]
struct PreviewCamera;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SessionPhase {
    NeedStage,
    WaitingForScene,
    Settling(u8),
    AwaitingScreenshot,
    Finished,
}

struct ActiveJob {
    mount: Mount,
    mode: CaptureMode,
    lighting: PreviewLighting,
    output: Option<PathBuf>,
}

#[derive(Resource)]
struct PreviewSession {
    pending_jobs: VecDeque<(CaptureJob, Option<PathBuf>)>,
    active: Option<ActiveJob>,
    sheet_output: Option<(PathBuf, Option<u32>)>,
    reference: Option<RgbImage>,
    areas: Option<Areas>,
    ground_anchor: Option<Entity>,
    step_index: usize,
    turnaround_cameras: Vec<CameraSpec>,
    job_frames: Vec<RgbImage>,
    sheet_frames: Vec<RgbImage>,
    phase: SessionPhase,
    timeout_secs: f32,
}

impl PreviewSession {
    fn new(
        plan: PreviewPlan,
        reference: Option<RgbImage>,
        areas: Option<Areas>,
        ground_anchor: Option<Entity>,
    ) -> Self {
        let total_captures = plan.total_captures();
        let extra = total_captures.saturating_sub(1);
        let extra_f32 = f32::from(u16::try_from(extra).unwrap_or(u16::MAX));
        let timeout_secs = BASE_TIMEOUT_SECS + extra_f32 * EXTRA_CAPTURE_TIMEOUT_SECS;

        let (pending_jobs, sheet_output) = match plan.output_mode {
            OutputMode::PerJob(paths) => (
                plan.jobs
                    .into_iter()
                    .zip(paths.into_iter().map(Some))
                    .collect(),
                None,
            ),
            OutputMode::ContactSheet { output, columns } => (
                plan.jobs.into_iter().map(|job| (job, None)).collect(),
                Some((output, columns)),
            ),
        };
        Self {
            pending_jobs,
            active: None,
            sheet_output,
            reference,
            areas,
            ground_anchor,
            step_index: 0,
            turnaround_cameras: Vec::new(),
            job_frames: Vec::new(),
            sheet_frames: Vec::new(),
            phase: SessionPhase::NeedStage,
            timeout_secs,
        }
    }
}

/// Render and save one or more art previews in a single desktop renderer boot.
pub fn run(args: impl IntoIterator<Item = OsString>) -> Result<AppExit, String> {
    let args: Vec<OsString> = args.into_iter().collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", recipe::USAGE);
        return Ok(AppExit::Success);
    }
    let plan = recipe::plan(args)?;
    let reference = plan
        .reference
        .as_deref()
        .map(compose::load_reference_png)
        .transpose()?;
    ensure_output_directories(&plan.output_mode)?;
    let preview_areas = plan
        .needs_preview_areas()
        .then(|| load_preview_areas(Path::new("data")))
        .transpose()?;
    let needs_outpost = plan.needs_outpost();
    let needs_floor = plan.needs_floor();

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
    let ground_anchor = ground::stage(&mut app, needs_floor);
    let queue = LoadQueue::new_environment(
        app.world().resource::<AssetServer>(),
        needs_outpost,
        needs_floor,
    );
    let session = PreviewSession::new(plan, reference, preview_areas, ground_anchor);

    app.insert_resource(queue)
        .insert_resource(session)
        .init_resource::<FilmstripPlayback>()
        .add_systems(Startup, spawn_preview_camera)
        .add_systems(
            Update,
            (spawn_loaded_scenes, drive_session, capture_timeout).chain(),
        )
        .add_systems(Update, (configure_scene_lighting, filter_relief_maps));
    Ok(app.run())
}

fn ensure_output_directories(output_mode: &OutputMode) -> Result<(), String> {
    let paths: &[PathBuf] = match output_mode {
        OutputMode::PerJob(paths) => paths,
        OutputMode::ContactSheet { output, .. } => std::slice::from_ref(output),
    };
    for path in paths {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "Could not create output directory {}: {error}",
                    parent.display()
                )
            })?;
        }
    }
    Ok(())
}

fn spawn_preview_camera(mut commands: Commands) {
    commands.spawn((
        PreviewCamera,
        world_camera(),
        ColorGrading::default(),
        Transform::IDENTITY,
        Projection::default(),
    ));
}

fn drive_session(
    mut session: ResMut<PreviewSession>,
    mut queue: ResMut<LoadQueue>,
    mut playback: ResMut<FilmstripPlayback>,
    server: Res<AssetServer>,
    pending: Query<(), With<PendingScene>>,
    pending_ground: Query<(), With<ground::PendingGround>>,
    shot_entities: Query<Entity, With<ShotEntity>>,
    root_lights: Query<
        Entity,
        (
            Or<(With<DirectionalLight>, With<PointLight>)>,
            Without<ChildOf>,
        ),
    >,
    mut outpost_visuals: Query<&mut Visibility, With<OutpostVisual>>,
    mut camera: Query<
        (
            Entity,
            &mut Transform,
            &mut Projection,
            &mut Bloom,
            &mut DistanceFog,
            &mut ColorGrading,
        ),
        With<PreviewCamera>,
    >,
    mut clear_color: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    match session.phase {
        SessionPhase::Finished | SessionPhase::AwaitingScreenshot => (),
        SessionPhase::NeedStage => {
            if let Err(error) = stage_next_job(
                &mut session,
                &mut queue,
                &mut playback,
                &server,
                &shot_entities,
                &root_lights,
                &mut outpost_visuals,
                &mut camera,
                &mut clear_color,
                &mut ambient,
                &mut meshes,
                &mut materials,
                &mut commands,
            ) {
                session.phase = SessionPhase::Finished;
                fail(&mut exit, error);
            }
        }
        SessionPhase::WaitingForScene => {
            if let Some(active) = &session.active {
                sync_outpost_visibility(active, &mut outpost_visuals);
            }
            if queue.is_empty() && pending.is_empty() && pending_ground.is_empty() {
                session.phase = SessionPhase::Settling(0);
            }
        }
        SessionPhase::Settling(settled) => {
            let next = settled + 1;
            if next >= SETTLE_FRAMES {
                session.phase = SessionPhase::AwaitingScreenshot;
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(on_screenshot_captured);
            } else {
                session.phase = SessionPhase::Settling(next);
            }
        }
    }
}

fn stage_next_job(
    session: &mut PreviewSession,
    queue: &mut LoadQueue,
    playback: &mut FilmstripPlayback,
    server: &AssetServer,
    shot_entities: &Query<Entity, With<ShotEntity>>,
    root_lights: &Query<
        Entity,
        (
            Or<(With<DirectionalLight>, With<PointLight>)>,
            Without<ChildOf>,
        ),
    >,
    outpost_visuals: &mut Query<&mut Visibility, With<OutpostVisual>>,
    camera: &mut Query<
        (
            Entity,
            &mut Transform,
            &mut Projection,
            &mut Bloom,
            &mut DistanceFog,
            &mut ColorGrading,
        ),
        With<PreviewCamera>,
    >,
    clear_color: &mut ClearColor,
    ambient: &mut GlobalAmbientLight,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
) -> Result<(), String> {
    for entity in shot_entities {
        commands.entity(entity).despawn();
    }
    for entity in root_lights {
        if !shot_entities.contains(entity) {
            commands.entity(entity).despawn();
        }
    }
    playback.clear();
    session.step_index = 0;
    session.job_frames.clear();
    session.turnaround_cameras.clear();

    let Some((job, output)) = session.pending_jobs.pop_front() else {
        session.phase = SessionPhase::Finished;
        return Ok(());
    };
    let initial_camera = match job.mode {
        CaptureMode::Turnaround => {
            let cameras = job.shot.turnaround_cameras(session.ground_anchor)?;
            let first = cameras[0];
            session.turnaround_cameras = cameras;
            first
        }
        CaptureMode::Single | CaptureMode::Filmstrip(_) => {
            job.shot.camera_spec(session.ground_anchor)
        }
    };

    let Ok((
        cam_entity,
        mut cam_transform,
        mut cam_projection,
        mut cam_bloom,
        mut cam_fog,
        mut cam_grading,
    )) = camera.single_mut()
    else {
        return Err("Preview camera is missing".into());
    };
    apply_camera(
        cam_entity,
        initial_camera,
        &mut cam_transform,
        &mut cam_projection,
        commands,
    );
    lighting::apply(
        job.lighting,
        &job.shot.mount,
        initial_camera,
        session.ground_anchor,
        session.areas.as_ref(),
        clear_color,
        ambient,
        &mut cam_bloom,
        &mut cam_fog,
        &mut cam_grading,
        meshes,
        materials,
        commands,
    );

    let filmstrip = match job.mode {
        CaptureMode::Filmstrip(strip) => Some(strip),
        CaptureMode::Single | CaptureMode::Turnaround => None,
    };
    let mount = clone_mount(&job.shot.mount);
    queue.enqueue_shot(
        server,
        &job.model,
        job.shot,
        filmstrip,
        session.ground_anchor,
    )?;

    let active = ActiveJob {
        mount,
        mode: job.mode,
        lighting: job.lighting,
        output,
    };
    sync_outpost_visibility(&active, outpost_visuals);
    session.active = Some(active);
    session.phase = SessionPhase::WaitingForScene;
    Ok(())
}

fn clone_mount(mount: &Mount) -> Mount {
    match mount {
        Mount::Actor => Mount::Actor,
        Mount::Socket(socket) => Mount::Socket(socket.clone()),
        Mount::Rack => Mount::Rack,
        Mount::Ground => Mount::Ground,
        Mount::Creature => Mount::Creature,
        Mount::Interior => Mount::Interior,
    }
}

fn apply_camera(
    entity: Entity,
    spec: CameraSpec,
    transform: &mut Transform,
    projection: &mut Projection,
    commands: &mut Commands,
) {
    let (next_transform, next_projection, parent) = spec.to_components();
    *transform = next_transform;
    *projection = next_projection;
    match parent {
        Some(parent) => {
            commands.entity(entity).insert(ChildOf(parent));
        }
        None => {
            commands.entity(entity).remove::<ChildOf>();
        }
    }
}

fn sync_outpost_visibility(
    active: &ActiveJob,
    outpost_visuals: &mut Query<&mut Visibility, With<OutpostVisual>>,
) {
    let desired = if active.lighting.shows_outpost_visuals(&active.mount) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in outpost_visuals.iter_mut() {
        if *visibility != desired {
            *visibility = desired;
        }
    }
}

fn on_screenshot_captured(
    capture: On<ScreenshotCaptured>,
    mut session: ResMut<PreviewSession>,
    playback: Res<FilmstripPlayback>,
    mut players: Query<&mut AnimationPlayer>,
    mut camera: Query<(Entity, &mut Transform, &mut Projection), With<PreviewCamera>>,
    mut lanterns: Query<&mut Transform, (With<CavernLantern>, Without<PreviewCamera>)>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    if session.phase != SessionPhase::AwaitingScreenshot {
        return;
    }
    let frame = match capture.image.clone().try_into_dynamic() {
        Ok(image) => image.into_rgb8(),
        Err(error) => {
            session.phase = SessionPhase::Finished;
            fail(
                &mut exit,
                format_args!("Could not convert capture: {error}"),
            );
            return;
        }
    };
    session.job_frames.push(frame);

    let mode = session
        .active
        .as_ref()
        .expect("an active job exists when screenshot completes")
        .mode;
    match mode {
        CaptureMode::Turnaround if session.step_index + 1 < session.turnaround_cameras.len() => {
            session.step_index += 1;
            let next_camera = session.turnaround_cameras[session.step_index];
            if let Ok((cam_entity, mut cam_transform, mut cam_projection)) = camera.single_mut() {
                apply_camera(
                    cam_entity,
                    next_camera,
                    &mut cam_transform,
                    &mut cam_projection,
                    &mut commands,
                );
            }
            let lantern_pos = lighting::cavern_lantern_position(next_camera);
            for mut transform in &mut lanterns {
                transform.translation = lantern_pos;
            }
            session.phase = SessionPhase::Settling(0);
            return;
        }
        CaptureMode::Filmstrip(_) if session.step_index + 1 < playback.times.len() => {
            session.step_index += 1;
            scene::seek_filmstrip(&playback, session.step_index, &mut players);
            session.phase = SessionPhase::Settling(0);
            return;
        }
        _ => {}
    }

    if let Err(error) = finish_active_job(&mut session) {
        session.phase = SessionPhase::Finished;
        fail(&mut exit, error);
        return;
    }
    if session.pending_jobs.is_empty() {
        if let Err(error) = finalize_sheet(&mut session) {
            session.phase = SessionPhase::Finished;
            fail(&mut exit, error);
            return;
        }
        session.phase = SessionPhase::Finished;
        exit.write(AppExit::Success);
    } else {
        session.phase = SessionPhase::NeedStage;
    }
}

fn finish_active_job(session: &mut PreviewSession) -> Result<(), String> {
    let active = session
        .active
        .take()
        .expect("active job exists when finishing");
    let frames = std::mem::take(&mut session.job_frames);
    let rendered = match active.mode {
        CaptureMode::Single => frames
            .into_iter()
            .next()
            .ok_or_else(|| "Missing captured frame for single shot".to_owned())?,
        CaptureMode::Turnaround => compose::compose_grid(&frames, Some(2))?,
        CaptureMode::Filmstrip(_) => compose::compose_filmstrip(&frames)?,
    };
    if let Some(output) = active.output {
        let final_image = maybe_with_reference(rendered, session.reference.as_ref())?;
        save_image(&final_image, &output)?;
    } else {
        session.sheet_frames.push(rendered);
    }
    Ok(())
}

fn finalize_sheet(session: &mut PreviewSession) -> Result<(), String> {
    let Some((output, columns)) = session.sheet_output.take() else {
        return Ok(());
    };
    let sheet = compose::compose_grid(&session.sheet_frames, columns)?;
    let final_image = maybe_with_reference(sheet, session.reference.as_ref())?;
    save_image(&final_image, &output)
}

fn maybe_with_reference(
    rendered: RgbImage,
    reference: Option<&RgbImage>,
) -> Result<RgbImage, String> {
    match reference {
        Some(concept) => compose::compose_with_reference(&rendered, concept),
        None => Ok(rendered),
    }
}

fn save_image(image: &RgbImage, path: &Path) -> Result<(), String> {
    image
        .save(path)
        .map_err(|error| format!("Could not save {}: {error}", path.display()))?;
    info!("Screenshot saved to {}", path.display());
    Ok(())
}

fn capture_timeout(
    time: Res<Time<Real>>,
    session: Res<PreviewSession>,
    mut exit: MessageWriter<AppExit>,
) {
    if session.phase != SessionPhase::Finished && time.elapsed_secs() >= session.timeout_secs {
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
    use plutonian_rpg::runtime::{
        content::AreaId,
        world::{spawn_outpost_preview_lights, spawn_sky_lights},
    };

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
