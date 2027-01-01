use crate::{camera::CursorGrabAllowed, interaction::pointer_click, ui::title::TitleInput};
use bevy::{
    camera::NormalizedRenderTarget,
    input::{
        ButtonState, InputSystems,
        keyboard::{Key, KeyboardFocusLost, KeyboardInput},
        mouse::{MouseButtonInput, MouseMotion, MouseWheel},
    },
    picking::{
        PickingSystems,
        input::PointerInputSettings,
        pointer::{Location, PointerAction, PointerButton, PointerId, PointerInput},
    },
    prelude::*,
    window::{PrimaryWindow, WindowRef},
};

/// One scripted pointer click, sent as move, press, then release on
/// successive frames so real picking observes each phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClickPhase {
    Move,
    Press,
    Release,
}

impl ClickPhase {
    pub(crate) fn action(self) -> PointerAction {
        match self {
            Self::Move => PointerAction::Move { delta: Vec2::ZERO },
            Self::Press => PointerAction::Press(PointerButton::Primary),
            Self::Release => PointerAction::Release(PointerButton::Primary),
        }
    }

    pub(crate) fn next(self) -> Option<Self> {
        match self {
            Self::Move => Some(Self::Press),
            Self::Press => Some(Self::Release),
            Self::Release => None,
        }
    }
}

/// Locate a laid-out UI node's center in the logical pixels used by pointer input.
pub(crate) fn ui_pointer_location(
    (window, settings): (Entity, &Window),
    layout: &ComputedNode,
    transform: &UiGlobalTransform,
) -> Location {
    assert!(
        layout.size().min_element() > 0.0,
        "pointer target needs a clickable layout"
    );
    Location {
        target: NormalizedRenderTarget::Window(
            WindowRef::Primary
                .normalize(Some(window))
                .expect("primary window"),
        ),
        position: transform.translation / settings.scale_factor(),
    }
}

/// Send one click phase to a laid-out UI node at its window-coordinate center.
///
/// Returns `false` without writing when the node has no laid-out size yet,
/// so the caller retries on a later frame.
pub(crate) fn send_click_at(
    window: (Entity, &Window),
    pointer: &mut MessageWriter<PointerInput>,
    layout: &ComputedNode,
    transform: &UiGlobalTransform,
    phase: ClickPhase,
) -> bool {
    if layout.size().min_element() <= 0.0 {
        return false;
    }
    pointer.write(PointerInput::new(
        PointerId::Mouse,
        ui_pointer_location(window, layout, transform),
        phase.action(),
    ));
    true
}

/// Find the first laid-out UI node matching `predicate` and send `phase` to it.
///
/// Copies the matched node's layout and transform before writing pointer input
/// and returns `false` when no matching node is laid out yet.
pub(crate) fn send_ui_click<'a, T>(
    targets: impl IntoIterator<Item = (T, &'a ComputedNode, &'a UiGlobalTransform)>,
    window: (Entity, &Window),
    pointer: &mut MessageWriter<PointerInput>,
    phase: ClickPhase,
    mut predicate: impl FnMut(&T) -> bool,
) -> bool {
    let found = targets
        .into_iter()
        .find(|(target, layout, _)| predicate(target) && layout.size().min_element() > 0.0)
        .map(|(_, layout, transform)| (*layout, *transform));
    let Some((layout, transform)) = found else {
        return false;
    };
    send_click_at(window, pointer, &layout, &transform, phase)
}

/// Trigger the targeted action `action` on its UI entity, for drivers that
/// cannot aim a physical pointer at the node this frame.
pub(crate) fn click<T: Component + PartialEq>(
    commands: &mut Commands,
    action: T,
    actions: &Query<(Entity, &T)>,
) {
    let entity = actions
        .iter()
        .find(|(_, kind)| **kind == action)
        .expect("missing UI action")
        .0;
    commands.trigger(pointer_click(entity));
}

pub(crate) struct DesktopInputPlugin;

impl Plugin for DesktopInputPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(CursorGrabAllowed(false))
            .init_resource::<PointerInputSettings>()
            .add_message::<ScriptedTextInput>()
            .add_systems(First, discard_desktop_input)
            .add_systems(
                PreUpdate,
                measure_scripted_motion
                    .in_set(PickingSystems::ProcessInput)
                    .before(PointerInput::receive),
            )
            .add_systems(
                PreUpdate,
                forward_scripted_text
                    .after(InputSystems)
                    .after(ScriptText)
                    .before(TitleInput)
                    // Scripted keys must reach the developer console too.
                    .before(crate::ui::console::ConsoleToggle)
                    .before(bevy_egui::EguiPreUpdateSet::ProcessInput),
            )
            .world_mut()
            .resource_mut::<PointerInputSettings>()
            .is_mouse_enabled = false;
    }
}

/// Runs the drivers that send text before the title and inventory UI read it.
/// Only smoke scenarios send scripted text, so shots never name this set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub(crate) struct ScriptText;

#[derive(Message)]
pub(crate) struct ScriptedTextInput(KeyboardInput);

impl ScriptedTextInput {
    pub(crate) fn press(
        window: Entity,
        key_code: KeyCode,
        logical_key: Key,
        text: Option<&str>,
    ) -> Self {
        Self(KeyboardInput {
            window,
            key_code,
            logical_key,
            text: text.map(Into::into),
            state: ButtonState::Pressed,
            repeat: false,
        })
    }
}

/// Drivers aim at absolute UI coordinates. Bevy emits PointerMove only for
/// nonzero deltas, so measure each move just as the desktop input backend does.
fn measure_scripted_motion(mut previous: Local<Vec2>, mut input: MessageMutator<PointerInput>) {
    for event in input.read() {
        if event.pointer_id == PointerId::Mouse
            && let PointerAction::Move { delta } = &mut event.action
        {
            *delta = event.location.position - *previous;
            *previous = event.location.position;
        }
    }
}

fn discard_desktop_input(
    mut keyboard: ResMut<Messages<KeyboardInput>>,
    mut focus_lost: ResMut<Messages<KeyboardFocusLost>>,
    mut buttons: ResMut<Messages<MouseButtonInput>>,
    mut motion: ResMut<Messages<MouseMotion>>,
    mut wheel: ResMut<Messages<MouseWheel>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    keyboard.clear();
    focus_lost.clear();
    buttons.clear();
    motion.clear();
    wheel.clear();

    // Legacy UI Interaction reads the position directly, independently of mouse picking.
    if let Ok(mut window) = windows.single_mut()
        && window.physical_cursor_position().is_some()
    {
        window.set_physical_cursor_position(None);
    }
}

fn forward_scripted_text(
    mut scripted: MessageReader<ScriptedTextInput>,
    mut keyboard: MessageWriter<KeyboardInput>,
) {
    // Text widgets read these this frame. First removes them before they can become
    // held gameplay keys in next frame's InputSystems.
    keyboard.write_batch(scripted.read().map(|input| input.0.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        input::{
            InputPlugin,
            mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
            touch::TouchPhase,
        },
        math::DVec2,
        window::{WindowCloseRequested, WindowEvent},
    };

    #[derive(Default, Resource)]
    struct ReceivedText(String);

    #[derive(Default, Resource)]
    struct MeasuredDeltas(Vec<Vec2>);

    fn collect_deltas(mut input: MessageReader<PointerInput>, mut deltas: ResMut<MeasuredDeltas>) {
        for event in input.read() {
            if event.pointer_id == PointerId::Mouse
                && let PointerAction::Move { delta } = &event.action
            {
                deltas.0.push(*delta);
            }
        }
    }

    fn scripted_pointer(position: Vec2, action: PointerAction) -> PointerInput {
        PointerInput::new(
            PointerId::Mouse,
            Location {
                target: NormalizedRenderTarget::None {
                    width: 0,
                    height: 0,
                },
                position,
            },
            action,
        )
    }

    fn read_text(mut keyboard: MessageReader<KeyboardInput>, mut text: ResMut<ReceivedText>) {
        for event in keyboard.read() {
            if let Some(value) = &event.text {
                text.0.push_str(value);
            }
        }
    }

    fn type_name(
        window: Single<Entity, With<PrimaryWindow>>,
        mut keyboard: MessageWriter<ScriptedTextInput>,
    ) {
        keyboard.write(ScriptedTextInput::press(
            *window,
            KeyCode::KeyS,
            Key::Character("Smoke".into()),
            Some("Smoke"),
        ));
    }

    #[test]
    fn smoke_filters_desktop_input_and_delivers_scripted_text_once() {
        let mut app = App::new();
        app.add_plugins((InputPlugin, DesktopInputPlugin))
            .add_message::<WindowEvent>()
            .add_message::<PointerInput>()
            .init_resource::<ReceivedText>()
            .add_systems(
                PreUpdate,
                (
                    type_name
                        .after(InputSystems)
                        .in_set(ScriptText)
                        .run_if(run_once),
                    read_text.in_set(TitleInput),
                ),
            );
        let window = crate::test_app::spawn_primary_window(&mut app);
        let world = app.world_mut();
        world
            .get_mut::<Window>(window)
            .expect("primary window exists")
            .set_physical_cursor_position(Some(DVec2::ONE));
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);

        let mut real_release =
            ScriptedTextInput::press(window, KeyCode::KeyW, Key::Character("w".into()), None).0;
        real_release.state = ButtonState::Released;
        world.write_message(real_release);
        world.write_message(KeyboardFocusLost);
        world.write_message(
            ScriptedTextInput::press(window, KeyCode::KeyA, Key::Character("a".into()), Some("a"))
                .0,
        );
        world.write_message(MouseButtonInput {
            button: MouseButton::Right,
            state: ButtonState::Released,
            window,
        });
        world.write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window,
        });
        world.write_message(MouseMotion { delta: Vec2::ONE });
        world.write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: 1.0,
            window,
            phase: TouchPhase::Moved,
        });
        world.write_message(WindowEvent::WindowCloseRequested(WindowCloseRequested {
            window,
        }));
        app.update();
        let world = app.world();
        assert_eq!(world.resource::<ReceivedText>().0, "Smoke");
        assert!(
            world
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
        assert!(
            !world
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::KeyW)
        );
        assert!(
            !world
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyA)
        );
        let buttons = world.resource::<ButtonInput<MouseButton>>();
        assert!(buttons.pressed(MouseButton::Right));
        assert!(!buttons.pressed(MouseButton::Left));
        assert_eq!(world.resource::<AccumulatedMouseMotion>().delta, Vec2::ZERO);
        assert_eq!(world.resource::<AccumulatedMouseScroll>().delta, Vec2::ZERO);
        assert!(!world.resource::<PointerInputSettings>().is_mouse_enabled);
        let window_state = world.get::<Window>(window).expect("primary window exists");
        assert_eq!(window_state.physical_cursor_position(), None);
        assert!(window_state.focused);
        let events = world.resource::<Messages<WindowEvent>>();
        assert!(events.get_cursor().read(events).any(
            |event| matches!(event, WindowEvent::WindowCloseRequested(request) if request.window == window)
        ));

        app.update();
        let world = app.world();
        assert_eq!(world.resource::<ReceivedText>().0, "Smoke");
        assert!(
            !world
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyS)
        );
    }

    #[test]
    fn scripted_pointer_moves_measure_deltas_from_the_previous_move() {
        let mut app = App::new();
        app.add_plugins((InputPlugin, DesktopInputPlugin))
            .add_message::<WindowEvent>()
            .add_message::<PointerInput>()
            .init_resource::<MeasuredDeltas>()
            .add_systems(
                PreUpdate,
                collect_deltas.after(PickingSystems::ProcessInput),
            );
        let _window = crate::test_app::spawn_primary_window(&mut app);

        app.world_mut().write_message(scripted_pointer(
            Vec2::new(10., 20.),
            PointerAction::Move { delta: Vec2::ZERO },
        ));
        app.update();
        // A press elsewhere must not become the measured origin.
        app.world_mut().write_message(scripted_pointer(
            Vec2::new(100., 100.),
            PointerAction::Press(PointerButton::Primary),
        ));
        app.update();
        app.world_mut().write_message(scripted_pointer(
            Vec2::new(35., 15.),
            PointerAction::Move { delta: Vec2::ZERO },
        ));
        app.update();

        assert_eq!(
            app.world().resource::<MeasuredDeltas>().0,
            [Vec2::new(10., 20.), Vec2::new(25., -5.)]
        );
    }
}
