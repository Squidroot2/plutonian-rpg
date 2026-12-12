use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::Dead,
    controls::{Control, Keybinds},
    dialogue::{
        Choice, Dialogue, DialogueCatalog, DialogueClick, DialogueContextRef, DialogueRegistry,
        Page, Screen,
    },
    interaction::InteractionSystems,
    inventory::Inventory,
    nemi::react_to_player_hit,
    player::PlayerRead,
    quest::QuestJournal,
    trading::{Merchant, ShopUnlocks},
    ui::{
        menu_ui::{
            BUTTON, DISABLED, SELECTED, binding_labels, button, modal_overlay, scroll_hovered,
            scrollable_pane,
        },
        text_style,
    },
};
use bevy::{
    input::mouse::AccumulatedMouseScroll, picking::hover::PickingInteraction, prelude::*,
    ui::RelativeCursorPosition,
};

pub(crate) struct DialogueUiPlugin;

#[derive(Component)]
struct Panel;

#[derive(Component)]
/// Marks the dialogue content area so mouse-wheel input scrolls it only while hovered.
struct ScrollPane;

#[derive(Component)]
pub(crate) struct ButtonChoice {
    revision: u64,
    choice: Choice,
}

impl Plugin for DialogueUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShopUnlocks>()
            .init_resource::<Hover>()
            .add_systems(
                Update,
                select_hovered.after(InteractionSystems).before(render),
            )
            .add_systems(
                Update,
                render.after(InteractionSystems).after(react_to_player_hit),
            )
            .add_systems(Update, style_buttons.after(render))
            .add_systems(Update, scroll);
    }
}

fn render(
    mut commands: Commands,
    state: Res<State<GameState>>,
    dialogue: Res<Dialogue>,
    catalog: Res<DialogueCatalog>,
    handlers: Res<DialogueRegistry>,
    journal: Res<QuestJournal>,
    inventory: PlayerRead<Inventory>,
    ranks: PlayerRead<AttributeRanks>,
    shop_unlocks: Res<ShopUnlocks>,
    merchants: Query<&Merchant, Without<Dead>>,
    bindings: Res<Keybinds>,
    panels: Query<Entity, With<Panel>>,
    mut seen_journal: Local<Option<u64>>,
) {
    let journal_changed = *seen_journal != Some(journal.revision());
    if !(state.is_changed()
        || dialogue.is_changed()
        || journal_changed
        || inventory.is_changed()
        || ranks.is_changed()
        || shop_unlocks.is_changed()
        || bindings.is_changed())
    {
        return;
    }
    for panel in &panels {
        commands.entity(panel).despawn();
    }
    // The panel is cleared; record the revision this refresh accounts for.
    *seen_journal = Some(journal.revision());
    if *state.get() != GameState::Playing {
        return;
    }
    let Some(screen) = dialogue.screen() else {
        return;
    };
    commands
        .spawn((Panel, modal_overlay()))
        .with_children(|overlay| {
            overlay
                .spawn((
                    Node {
                        width: percent(90),
                        max_width: px(680),
                        max_height: percent(80),
                        padding: UiRect::all(px(16)),
                        ..crate::ui::menu_ui::column()
                    },
                    BackgroundColor(crate::ui::menu_ui::PANEL),
                ))
                .with_children(|panel| {
                    if let Screen::Conversation { profile, .. } = screen
                        && let Some(profile) = catalog.profile(profile)
                    {
                        panel.spawn((Text::new(&profile.name), text_style(25.0)));
                    }
                    panel
                        .spawn((ScrollPane, scrollable_pane(percent(100))))
                        .with_children(|pane| {
                            if let Some(text) = dialogue.text() {
                                pane.spawn((Text::new(text), text_style(20.0)));
                            } else if let Screen::Conversation {
                                speaker,
                                profile,
                                page: Page::Topics,
                            } = screen
                                && let Some(profile) = catalog.profile(profile)
                            {
                                let can_trade = merchants
                                    .get(*speaker)
                                    .is_ok_and(|merchant| shop_unlocks.is_unlocked(merchant.id()));
                                let context = DialogueContextRef {
                                    journal: &journal,
                                    inventory: &inventory,
                                    can_trade,
                                };
                                let charm = ranks.rank(AttributeId::Charm);
                                for topic in profile.available_topics(&handlers, &context) {
                                    let eligible = topic.charm_requirement_met(charm);
                                    spawn_button(
                                        pane,
                                        &topic.display_label(),
                                        Choice::Topic(topic.id.clone()),
                                        dialogue.revision(),
                                        eligible
                                            && dialogue.selected_topic() == Some(topic.id.as_str()),
                                        eligible,
                                    );
                                }
                                spawn_button(
                                    pane,
                                    "Goodbye",
                                    Choice::Goodbye,
                                    dialogue.revision(),
                                    dialogue.selected_topic().is_none(),
                                    true,
                                );
                            }
                        });
                    if dialogue.text().is_some() {
                        let key = binding_labels(&bindings, Control::MenuAction);
                        spawn_button(
                            panel,
                            &format!("Continue [{key}]"),
                            Choice::Continue,
                            dialogue.revision(),
                            false,
                            true,
                        );
                    } else {
                        let up = bindings
                            .get(Control::MenuUp)
                            .map_or_else(|| "None".into(), |binding| binding.label());
                        let down = bindings
                            .get(Control::MenuDown)
                            .map_or_else(|| "None".into(), |binding| binding.label());
                        let action = binding_labels(&bindings, Control::MenuAction);
                        panel.spawn((
                            Text::new(format!(
                                "[{up} / {down}] Move   [{action}] Select   [Esc] Leave"
                            )),
                            text_style(15.0),
                        ));
                    }
                });
        });
}

fn spawn_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    choice: Choice,
    revision: u64,
    selected: bool,
    enabled: bool,
) {
    let mut entity = parent.spawn(button());
    if !enabled {
        entity.insert(BackgroundColor(DISABLED));
    } else if selected {
        entity.insert(BackgroundColor(SELECTED));
    }
    entity.with_child((Text::new(label), text_style(19.0), Pickable::IGNORE));
    if enabled {
        entity
            .insert(ButtonChoice { revision, choice })
            .observe(choose);
    }
}

fn choose(
    event: On<PointerClick>,
    choices: Query<&ButtonChoice>,
    mut click: ResMut<DialogueClick>,
    state: Res<State<GameState>>,
) {
    if *state.get() == GameState::Playing
        && event.button == PointerButton::Primary
        && click.0.is_none()
        && let Ok(button) = choices.get(event.entity)
    {
        click.0 = Some((button.revision, button.choice.clone()));
    }
}

/// Track hover changes so a stationary pointer does not override keyboard selection.
#[derive(Resource, Default)]
struct Hover(Option<Choice>);

fn select_hovered(
    mut hover: ResMut<Hover>,
    mut dialogue: ResMut<Dialogue>,
    state: Res<State<GameState>>,
    buttons: Query<(&ButtonChoice, Option<&PickingInteraction>)>,
) {
    if *state.get() != GameState::Playing {
        if hover.0.is_some() {
            hover.0 = None;
        }
        return;
    }
    let hovered = buttons.iter().find_map(|(button, interaction)| {
        matches!(
            interaction,
            Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
        )
        .then_some(&button.choice)
    });
    if hovered == hover.0.as_ref() {
        return;
    }
    hover.0 = hovered.cloned();
    let Some(choice) = hovered else {
        return;
    };
    if !matches!(
        dialogue.screen(),
        Some(Screen::Conversation {
            page: Page::Topics,
            ..
        })
    ) {
        return;
    }
    // Bypass change detection: a hover-only selection change restyles
    // the existing buttons (`style_buttons`) instead of respawning the
    // panel, which would drop a click pressed on the row just entered
    // and reset the scroll pane.
    let dialogue = dialogue.bypass_change_detection();
    match choice {
        Choice::Topic(id) => dialogue.select_topic(Some(id.clone())),
        Choice::Goodbye => dialogue.select_topic(None),
        Choice::Continue => {}
    }
}

fn style_buttons(
    dialogue: Res<Dialogue>,
    mut buttons: Query<(&ButtonChoice, &mut BackgroundColor)>,
) {
    let selected = dialogue.selected_topic();
    for (button, mut background) in &mut buttons {
        let fill = match &button.choice {
            Choice::Topic(id) if selected == Some(id.as_str()) => SELECTED,
            Choice::Goodbye if selected.is_none() => SELECTED,
            _ => BUTTON,
        };
        background.set_if_neq(BackgroundColor(fill));
    }
}

fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut panes: Query<(&RelativeCursorPosition, &mut ScrollPosition), With<ScrollPane>>,
) {
    if wheel.delta.y != 0.0 {
        for (cursor, mut position) in &mut panes {
            scroll_hovered(wheel.delta.y, cursor, &mut position);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dialogue::test_catalog, player::Player, quest::QuestJournal};
    use bevy::{
        asset::AssetPlugin,
        camera::NormalizedRenderTarget,
        input::InputPlugin,
        picking::{
            hover::PickingInteraction,
            pointer::{Location, PointerAction, PointerId, PointerInput},
        },
        state::app::StatesPlugin,
        ui::{UiGlobalTransform, UiPlugin},
        window::{Window, WindowRef, WindowResolution},
    };

    fn dialogue_app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            AssetPlugin::default(),
            bevy::image::ImagePlugin::default(),
            InputPlugin,
            bevy::picking::DefaultPickingPlugins,
            UiPlugin,
            bevy::text::TextPlugin,
            bevy::camera::visibility::VisibilityPlugin,
            bevy::transform::TransformPlugin,
            bevy::mesh::MeshPlugin,
            DialogueUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_asset::<Font>()
        .init_asset::<bevy::image::Image>()
        .init_asset::<bevy::image::TextureAtlasLayout>()
        .init_resource::<DialogueRegistry>()
        .init_resource::<DialogueClick>()
        .init_resource::<Keybinds>()
        .insert_resource(QuestJournal::default())
        .insert_resource(test_catalog())
        .add_message::<bevy::window::WindowEvent>();
        let world = app.world_mut();
        world.spawn((
            Player::default(),
            Inventory::<crate::inventory::ItemKind>::default(),
            AttributeRanks::default(),
        ));
        let mut dialogue = Dialogue::default();
        dialogue.show_notice_text("a notice");
        world.insert_resource(dialogue);
        world.spawn((
            Window {
                resolution: WindowResolution::new(1280, 800),
                focused: true,
                ..default()
            },
            bevy::window::PrimaryWindow,
        ));
        world.spawn((
            Camera3d::default(),
            Camera {
                viewport: Some(bevy::camera::Viewport {
                    physical_position: UVec2::ZERO,
                    physical_size: UVec2::new(1280, 800),
                    ..default()
                }),
                ..default()
            },
        ));
        app
    }

    fn laid_out_button(app: &mut App) -> (Entity, Vec2) {
        for _ in 0..30 {
            app.update();
            let world = app.world_mut();
            let found = {
                let mut query =
                    world.query::<(Entity, &ButtonChoice, &ComputedNode, &UiGlobalTransform)>();
                query
                    .iter(world)
                    .find(|(_, choice, layout, _)| {
                        matches!(choice.choice, Choice::Continue)
                            && layout.size().min_element() > 0.0
                    })
                    .map(|(entity, _, _, transform)| (entity, transform.translation))
            };
            if let Some((entity, translation)) = found {
                let scale = world
                    .query_filtered::<&Window, With<bevy::window::PrimaryWindow>>()
                    .single(world)
                    .expect("primary window for pointer location")
                    .scale_factor();
                return (entity, translation / scale);
            }
        }
        panic!("dialogue Continue button never laid out");
    }

    fn send_pointer(app: &mut App, action: PointerAction, position: Vec2) {
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(world)
            .expect("primary window for pointer input");
        let location = Location {
            target: NormalizedRenderTarget::Window(
                WindowRef::Primary
                    .normalize(Some(window))
                    .expect("primary window must normalize"),
            ),
            position,
        };
        world.write_message(PointerInput::new(PointerId::Mouse, location, action));
    }

    #[test]
    fn window_coordinate_click_on_continue_sets_dialogue_click() {
        let mut app = dialogue_app();
        let (button, position) = laid_out_button(&mut app);
        let revision = app.world().resource::<Dialogue>().revision();

        send_pointer(
            &mut app,
            PointerAction::Move { delta: Vec2::ZERO },
            position,
        );
        app.update();
        app.update();
        assert_eq!(
            app.world().get::<PickingInteraction>(button),
            Some(&PickingInteraction::Hovered),
            "moving over the Continue button must hover it"
        );

        send_pointer(
            &mut app,
            PointerAction::Press(PointerButton::Primary),
            position,
        );
        app.update();
        send_pointer(
            &mut app,
            PointerAction::Release(PointerButton::Primary),
            position,
        );
        app.update();
        app.update();

        let click = app.world().resource::<DialogueClick>().0.clone();
        assert!(
            matches!(click, Some((rev, Choice::Continue)) if rev == revision),
            "window-coordinate click must choose Continue at the shown revision"
        );
    }

    #[test]
    fn hover_selects_topic_without_overriding_later_keyboard_selection() {
        use crate::{dialogue::Speaker, world::Area};
        use bevy::ecs::system::RunSystemOnce;

        let catalog = test_catalog();
        let profile = catalog
            .profile("nemi")
            .expect("the shipped catalogue must carry the Nemi profile");
        let journal = QuestJournal::default();
        let inventory = Inventory::<crate::inventory::ItemKind>::default();
        let registry = DialogueRegistry::default();
        let context = crate::dialogue::DialogueContextRef {
            journal: &journal,
            inventory: &inventory,
            can_trade: false,
        };
        let topics: Vec<String> = profile
            .available_topics(&registry, &context)
            .map(|topic| topic.id.clone())
            .collect();
        assert!(
            topics.len() >= 2,
            "hover test needs two topics to move between"
        );

        let mut world = World::new();
        world.insert_resource(State::new(GameState::Playing));
        let speaker = Speaker::new("nemi", Area::Surface, 0.0);
        let mut dialogue = Dialogue::default();
        dialogue.start(Entity::PLACEHOLDER, &speaker, profile, None);
        world.insert_resource(dialogue);
        world.init_resource::<Hover>();
        let first = world
            .spawn((
                ButtonChoice {
                    revision: 0,
                    choice: Choice::Topic(topics[0].clone()),
                },
                BackgroundColor(BUTTON),
                PickingInteraction::Hovered,
            ))
            .id();
        let second = world
            .spawn((
                ButtonChoice {
                    revision: 0,
                    choice: Choice::Topic(topics[1].clone()),
                },
                BackgroundColor(BUTTON),
            ))
            .id();

        world
            .run_system_once(select_hovered)
            .expect("hover selects the hovered topic");
        assert_eq!(
            world.resource::<Dialogue>().selected_topic(),
            Some(topics[0].as_str())
        );
        world
            .run_system_once(style_buttons)
            .expect("style the hovered selection");
        assert_eq!(
            world.get::<BackgroundColor>(first).map(|color| color.0),
            Some(SELECTED)
        );
        assert_eq!(
            world.get::<BackgroundColor>(second).map(|color| color.0),
            Some(BUTTON)
        );

        // Keyboard selection takes over while the pointer stays parked.
        world
            .resource_mut::<Dialogue>()
            .select_topic(Some(topics[1].clone()));
        world
            .run_system_once(select_hovered)
            .expect("stationary hover");
        assert_eq!(
            world.resource::<Dialogue>().selected_topic(),
            Some(topics[1].as_str()),
            "a stationary pointer must not override keyboard selection"
        );

        // Keyboard moves back, then moving the pointer to the other
        // row selects it again (starting from a different selection
        // is what makes this phase able to fail).
        world
            .resource_mut::<Dialogue>()
            .select_topic(Some(topics[0].clone()));
        world.entity_mut(first).remove::<PickingInteraction>();
        world.entity_mut(second).insert(PickingInteraction::Hovered);
        world
            .run_system_once(select_hovered)
            .expect("hover the other topic");
        assert_eq!(
            world.resource::<Dialogue>().selected_topic(),
            Some(topics[1].as_str())
        );

        // Hovering Goodbye clears the topic selection.
        let goodbye = world
            .spawn((
                ButtonChoice {
                    revision: 0,
                    choice: Choice::Goodbye,
                },
                BackgroundColor(BUTTON),
                PickingInteraction::Hovered,
            ))
            .id();
        world.entity_mut(second).remove::<PickingInteraction>();
        world
            .run_system_once(select_hovered)
            .expect("hover Goodbye");
        assert_eq!(world.resource::<Dialogue>().selected_topic(), None);
        world
            .run_system_once(style_buttons)
            .expect("style Goodbye selected");
        assert_eq!(
            world.get::<BackgroundColor>(goodbye).map(|color| color.0),
            Some(SELECTED)
        );
        assert_eq!(
            world.get::<BackgroundColor>(second).map(|color| color.0),
            Some(BUTTON)
        );
    }

    #[test]
    fn idle_experience_frames_keep_the_panel_stable_until_the_journal_records() {
        use crate::{
            combat::{ActorDefeated, ConfirmedHit},
            dialogue::Speaker,
            experience::ExperiencePlugin,
            quest::{QuestAction, test_journal},
            world::Area,
        };

        fn panel_state(app: &mut App) -> (Entity, Vec<(Entity, Choice)>) {
            let world = app.world_mut();
            let panel = {
                let mut panels = world.query_filtered::<Entity, With<Panel>>();
                panels.single(world).expect("the dialogue panel is showing")
            };
            let mut buttons = world.query::<(Entity, &ButtonChoice)>();
            let buttons = buttons
                .iter(world)
                .map(|(entity, choice)| (entity, choice.choice.clone()))
                .collect();
            (panel, buttons)
        }

        fn is_topic(choice: &Choice, id: &str) -> bool {
            matches!(choice, Choice::Topic(topic) if topic == id)
        }

        let mut app = dialogue_app();
        app.add_message::<ConfirmedHit>()
            .add_message::<ActorDefeated>()
            .add_plugins(ExperiencePlugin)
            .insert_resource(test_journal())
            .insert_resource(crate::content::Locations {
                locations: Vec::new(),
                landmarks: Vec::new(),
                regions: Vec::new(),
            });
        {
            let mut registry = app.world_mut().resource_mut::<DialogueRegistry>();
            crate::nemi::dialogue::register_topics(&mut registry);
        }
        let catalog = test_catalog();
        let profile = catalog
            .profile("nemi")
            .expect("the shipped catalogue must carry the Nemi profile");
        let speaker = Speaker::new("nemi", Area::Surface, 0.0);
        let mut dialogue = Dialogue::default();
        dialogue.start(Entity::PLACEHOLDER, &speaker, profile, None);
        app.world_mut().insert_resource(dialogue);
        let player = {
            let world = app.world_mut();
            let mut players = world.query_filtered::<Entity, With<Player>>();
            players
                .single(world)
                .expect("the dialogue app spawns a player")
        };
        app.world_mut()
            .entity_mut(player)
            .insert(Transform::default());

        for _ in 0..3 {
            app.update();
        }
        let (panel, buttons) = panel_state(&mut app);
        assert!(
            !buttons
                .iter()
                .any(|(_, choice)| is_topic(choice, "footsteps_ahead")),
            "the overlook topic starts unavailable"
        );

        // Idle award frames run the discovery syncs with nothing new
        // to record, so the panel and its buttons must not churn.
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            panel_state(&mut app),
            (panel, buttons.clone()),
            "idle frames must leave the dialogue panel stable"
        );

        // Record through the bypass so only the revision bump can
        // refresh the panel; a change tick would not fire here.
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record(QuestAction::DiscoveredOverlook);
        app.update();
        let (new_panel, new_buttons) = panel_state(&mut app);
        assert_ne!(new_panel, panel, "a journal record must respawn the panel");
        assert!(
            new_buttons
                .iter()
                .any(|(_, choice)| is_topic(choice, "footsteps_ahead")),
            "the overlooked topic must appear after the record"
        );

        app.update();
        assert_eq!(
            panel_state(&mut app),
            (new_panel, new_buttons),
            "the refreshed panel is stable on idle frames again"
        );
    }
}
