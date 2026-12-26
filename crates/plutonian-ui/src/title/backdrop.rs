use bevy::{
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
    ui_render::prelude::{MaterialNode, UiMaterial, UiMaterialPlugin},
};

/// Seconds per ambient loop. Every temporal harmonic in
/// `shaders/title_ambience.wesl` is an integer multiple of `TAU * phase`,
/// so frame `phase == 0` and `phase == 1` meet without a visible jump.
const CYCLE_SECONDS: f32 = 32.0;

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub(super) struct TitleAmbienceMaterial {
    /// Normalized loop position in `[0, 1)` advanced on the title and loading screens.
    #[uniform(0)]
    phase: f32,
}

impl UiMaterial for TitleAmbienceMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/title_ambience.wesl".into()
    }
}

/// Overlay layer for drifting mist and distant light above the still title art.
#[derive(Component)]
pub(super) struct TitleAmbience;

pub(super) struct TitleBackdropAmbiencePlugin;

impl Plugin for TitleBackdropAmbiencePlugin {
    fn build(&self, app: &mut App) {
        // Minimal test apps without `RenderPlugin` lack `Shader` storage, which
        // `UiMaterialPlugin` needs to load its embedded vertex shader library.
        // Desktop already initializes it via `RenderPlugin::build`.
        if !app
            .world()
            .contains_resource::<Assets<bevy::shader::Shader>>()
        {
            app.init_asset::<bevy::shader::Shader>();
        }
        app.add_plugins(UiMaterialPlugin::<TitleAmbienceMaterial>::default())
            .add_systems(
                Update,
                animate_ambience.run_if(any_with_component::<TitleAmbience>),
            );
    }
}

/// Shared placement with `TitleBackdrop` so shader UVs track the stretched art
/// at every window aspect ratio.
pub(super) fn backdrop_layout() -> Node {
    Node {
        position_type: PositionType::Absolute,
        right: px(0),
        top: px(0),
        min_width: percent(100),
        min_height: percent(100),
        width: vh(1600.0 / 9.0),
        height: vw(56.25),
        ..default()
    }
}

/// Spawn the animated layer directly above the still backdrop and below the
/// legibility gradient and menu controls.
pub(super) fn spawn_ambience(
    screen: &mut ChildSpawnerCommands,
    materials: &mut Assets<TitleAmbienceMaterial>,
) {
    screen.spawn((
        TitleAmbience,
        MaterialNode(materials.add(TitleAmbienceMaterial { phase: 0.0 })),
        backdrop_layout(),
        Pickable::IGNORE,
    ));
}

fn advance_phase(phase: f32, delta_secs: f32) -> f32 {
    (phase + delta_secs / CYCLE_SECONDS).rem_euclid(1.0)
}

/// Keep the backdrop moving independently of audio playback.
fn animate_ambience(
    time: Res<Time>,
    mut materials: ResMut<Assets<TitleAmbienceMaterial>>,
    overlays: Query<&MaterialNode<TitleAmbienceMaterial>, With<TitleAmbience>>,
) {
    let delta_secs = time.delta_secs();
    if delta_secs <= 0.0 {
        return;
    }
    for handle in &overlays {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            let next = advance_phase(material.phase, delta_secs);
            if next != material.phase {
                material.phase = next;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::creation::CharacterCreation,
        super::title::{MenuAction, MenuSelection, TitleBackdrop, title_test_app},
        *,
    };
    use bevy::input::{ButtonState, keyboard::Key, keyboard::KeyboardInput};
    use plutonian_game::{GameState, interaction::pointer_click};
    use std::time::Duration;

    const STEP_SECS: f32 = 0.02;
    const INTERMEDIATE_STEPS: u16 = 25;

    fn ambience_layers(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut query = world.query_filtered::<Entity, With<TitleAmbience>>();
        query.iter(world).collect()
    }

    fn backdrop_images(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut query = world.query_filtered::<Entity, With<TitleBackdrop>>();
        query.iter(world).collect()
    }

    fn phase(app: &mut App, entity: Entity) -> f32 {
        let handle = app
            .world()
            .get::<MaterialNode<TitleAmbienceMaterial>>(entity)
            .expect("ambience overlay has a material node")
            .0
            .clone();
        app.world()
            .resource::<Assets<TitleAmbienceMaterial>>()
            .get(&handle)
            .expect("ambience material asset exists")
            .phase
    }

    fn root_child_under(world: &World, entity: Entity, root: Entity) -> Entity {
        let mut cursor = entity;
        loop {
            let &ChildOf(parent) = world
                .get::<ChildOf>(cursor)
                .expect("entity descends from the title root");
            if parent == root {
                return cursor;
            }
            cursor = parent;
        }
    }

    fn assert_layer_order_and_picking(app: &mut App, overlay: Entity) {
        let backdrop = backdrop_images(app);
        let world = app.world_mut();
        assert_eq!(
            world.get::<Pickable>(overlay),
            Some(&Pickable::IGNORE),
            "ambience overlay never intercepts pointer picking"
        );
        let parent = world
            .get::<ChildOf>(overlay)
            .expect("ambience overlay is a child of the title screen")
            .parent();
        let siblings: Vec<Entity> = world
            .get::<Children>(parent)
            .expect("title screen root lists children")
            .iter()
            .collect();
        let overlay_index = siblings
            .iter()
            .position(|&child| child == overlay)
            .expect("overlay is among root children");
        let backdrop_index = backdrop
            .into_iter()
            .find_map(|image| siblings.iter().position(|&child| child == image))
            .expect("still backdrop shares the screen root");
        assert!(
            backdrop_index < overlay_index,
            "overlay draws above still art"
        );

        let mut menu_buttons = world.query_filtered::<Entity, With<MenuAction>>();
        let buttons: Vec<Entity> = menu_buttons.iter(world).collect();
        assert!(!buttons.is_empty(), "title menu buttons exist");
        for button in buttons {
            let button_branch = root_child_under(world, button, parent);
            let branch_index = siblings
                .iter()
                .position(|&candidate| candidate == button_branch)
                .expect("button branch is a root child");
            assert!(
                overlay_index < branch_index,
                "ambience overlay draws below menu controls"
            );
        }
    }

    fn send_key(app: &mut App, key_code: KeyCode, logical_key: Key, state: ButtonState) {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }

    fn assert_phase_delta(app: &mut App, overlay: Entity, from: f32) {
        let expected_step = STEP_SECS / CYCLE_SECONDS;
        let actual = phase(app, overlay);
        assert!(
            (actual - from - f32::from(INTERMEDIATE_STEPS) * expected_step).abs() < 1.0e-4,
            "phase advances on the title clock: {from} -> {actual}"
        );
    }

    fn run_intermediate_and_input_phase(app: &mut App, overlay: Entity) {
        let start = phase(app, overlay);
        for _ in 0..INTERMEDIATE_STEPS {
            app.update();
        }
        assert_phase_delta(app, overlay, start);

        // Keyboard and button-click handlers run while the ambience advances.
        send_key(
            app,
            KeyCode::ArrowDown,
            Key::ArrowDown,
            ButtonState::Pressed,
        );
        assert_ne!(
            app.world().resource::<MenuSelection>().0,
            MenuAction::Start,
            "keyboard selection moves while the backdrop animates"
        );
        send_key(
            app,
            KeyCode::ArrowDown,
            Key::ArrowDown,
            ButtonState::Released,
        );
        let phase_before_click = phase(app, overlay);
        let start_button = {
            let world = app.world_mut();
            let mut query = world.query_filtered::<Entity, With<MenuAction>>();
            query
                .iter(world)
                .find(|&entity| world.get::<MenuAction>(entity).copied() == Some(MenuAction::Start))
                .expect("Start menu button exists")
        };
        app.world_mut().trigger(pointer_click(start_button));
        app.update();
        assert!(
            app.world().resource::<CharacterCreation>().is_open(),
            "clicking Start while the backdrop animates opens character creation"
        );
        assert_ne!(phase(app, overlay), phase_before_click);
        send_key(app, KeyCode::Escape, Key::Escape, ButtonState::Pressed);
        send_key(app, KeyCode::Escape, Key::Escape, ButtonState::Released);
        app.update();
        assert!(!app.world().resource::<CharacterCreation>().is_open());
    }

    fn assert_full_cycle_wrap_phase(app: &mut App, overlay: Entity) {
        let expected_step = STEP_SECS / CYCLE_SECONDS;
        let mut previous = phase(app, overlay);
        let mut wrapped = false;
        let mut watched_secs = 0.0;
        while watched_secs <= CYCLE_SECONDS + STEP_SECS * 4.0 {
            app.update();
            watched_secs += STEP_SECS;
            let current = phase(app, overlay);
            assert!((0.0..1.0).contains(&current), "phase stays normalized");
            if current < previous {
                let step_across_wrap = (current - previous).rem_euclid(1.0);
                assert!(
                    (step_across_wrap - expected_step).abs() < 1.0e-4,
                    "phase crosses the repeat without a jump: {previous} -> {current}"
                );
                wrapped = true;
                break;
            }
            previous = current;
        }
        assert!(wrapped, "ambience completes a full cycle and wraps");
    }

    fn assert_leave_and_return_phase(app: &mut App, overlay: Entity) {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        app.update();
        assert_eq!(backdrop_images(app).len(), 1);
        let layers = ambience_layers(app);
        assert_eq!(layers.len(), 1);
        let start = phase(app, layers[0]);
        for _ in 0..INTERMEDIATE_STEPS {
            app.update();
        }
        assert_phase_delta(app, layers[0], start);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
        assert!(ambience_layers(app).is_empty());
        assert!(backdrop_images(app).is_empty());
        for _ in 0..INTERMEDIATE_STEPS {
            app.update();
        }
        assert!(
            ambience_layers(app).is_empty(),
            "no layers spawn during gameplay"
        );

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
        let returned_layers = ambience_layers(app);
        assert_eq!(returned_layers.len(), 1, "return spawns one ambience layer");
        assert_ne!(returned_layers[0], overlay, "old overlay was not reused");
        assert_eq!(
            backdrop_images(app).len(),
            1,
            "return spawns one still backdrop"
        );
        let resumed_start = phase(app, returned_layers[0]);
        for _ in 0..INTERMEDIATE_STEPS {
            app.update();
        }
        assert_phase_delta(app, returned_layers[0], resumed_start);
    }

    #[test]
    fn ambience_loops_and_stops_on_leave_and_resumes_on_return_without_duplicates() {
        // No audio plugin or audio resource is present: motion runs muted.
        let mut app = title_test_app(Duration::from_secs_f32(STEP_SECS));
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
        let layers = ambience_layers(&mut app);
        assert_eq!(layers.len(), 1, "title entry spawns one ambience layer");
        assert_eq!(
            backdrop_images(&mut app).len(),
            1,
            "one still backdrop on entry"
        );
        let overlay = layers[0];
        assert_layer_order_and_picking(&mut app, overlay);
        run_intermediate_and_input_phase(&mut app, overlay);
        assert_full_cycle_wrap_phase(&mut app, overlay);
        assert_leave_and_return_phase(&mut app, overlay);
    }
}
