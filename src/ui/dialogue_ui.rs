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
pub(crate) struct Panel;

#[derive(Component)]
struct PanelBody;

#[derive(Component)]
/// Marks the dialogue content area so mouse-wheel input scrolls it only while hovered.
pub(crate) struct ScrollPane;

/// Which in-place-synced text role a dialogue `Text` entity plays.
#[derive(Clone, Copy, PartialEq, Eq, Component)]
enum TextKind {
    SpeakerName,
    Body,
    ContinueLabel,
    Hint,
}

#[derive(Component)]
struct ContinueButton;

#[derive(Component)]
struct DisabledButton;

#[derive(Component)]
pub(crate) struct ButtonChoice {
    revision: u64,
    pub(crate) choice: Choice,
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

#[derive(Clone, PartialEq)]
struct TopicButtonData {
    label: String,
    choice: Choice,
    eligible: bool,
}

/// What rebuilds the topics list: the dialogue revision, the ordered
/// available topic ids with their charm-enabled state,
/// trade availability, and the current charm rank.
#[derive(Clone, PartialEq)]
struct TopicsSignature {
    dialogue_revision: u64,
    topics: Vec<(String, bool)>,
    can_trade: bool,
    charm: u8,
}

#[derive(Clone, PartialEq)]
enum DesiredPane {
    Empty,
    Text(String),
    Topics {
        signature: TopicsSignature,
        buttons: Vec<TopicButtonData>,
    },
}

#[derive(Clone, Default, PartialEq)]
enum ShownPane {
    #[default]
    Empty,
    Text(String),
    Topics(TopicsSignature),
}

#[derive(Clone, PartialEq)]
enum ShownFooter {
    Hint(String),
    Continue(String),
}

#[derive(Default, Clone, PartialEq)]
struct Shown {
    pane: ShownPane,
    name: Option<String>,
    footer: Option<ShownFooter>,
}

/// Per-system cache: the journal revision last accounted for
/// and what the persistent panel currently shows.
#[derive(Default)]
struct RenderCache {
    seen_journal: Option<u64>,
    shown: Shown,
}

struct Desired {
    name: Option<String>,
    pane: DesiredPane,
    footer: ShownFooter,
}

impl Desired {
    fn shown(&self) -> Shown {
        Shown {
            pane: match &self.pane {
                DesiredPane::Empty => ShownPane::Empty,
                DesiredPane::Text(text) => ShownPane::Text(text.clone()),
                DesiredPane::Topics { signature, .. } => ShownPane::Topics(signature.clone()),
            },
            name: self.name.clone(),
            footer: Some(self.footer.clone()),
        }
    }
}

fn desired_panel(
    dialogue: &Dialogue,
    catalog: &DialogueCatalog,
    handlers: &DialogueRegistry,
    journal: &QuestJournal,
    inventory: &Inventory,
    ranks: &AttributeRanks,
    shop_unlocks: &ShopUnlocks,
    merchants: &Query<&Merchant, Without<Dead>>,
    bindings: &Keybinds,
) -> Desired {
    let name = match dialogue.screen() {
        Some(Screen::Conversation { profile, .. }) => {
            catalog.profile(profile).map(|profile| profile.name.clone())
        }
        _ => None,
    };
    let pane = if let Some(text) = dialogue.text() {
        DesiredPane::Text(text.to_owned())
    } else if let Screen::Conversation {
        speaker,
        profile,
        page: Page::Topics,
    } = dialogue
        .screen()
        .expect("a textless screen is a conversation")
        && let Some(profile) = catalog.profile(profile)
    {
        let can_trade = merchants
            .get(*speaker)
            .is_ok_and(|merchant| shop_unlocks.is_unlocked(merchant.id()));
        let context = DialogueContextRef {
            journal,
            inventory,
            can_trade,
        };
        let charm = ranks.rank(AttributeId::Charm);
        let mut buttons = Vec::new();
        let mut topics = Vec::new();
        for topic in profile.available_topics(handlers, &context) {
            let eligible = topic.charm_requirement_met(charm);
            topics.push((topic.id.clone(), eligible));
            buttons.push(TopicButtonData {
                label: topic.display_label(),
                choice: Choice::Topic(topic.id.clone()),
                eligible,
            });
        }
        buttons.push(TopicButtonData {
            label: "Goodbye".into(),
            choice: Choice::Goodbye,
            eligible: true,
        });
        DesiredPane::Topics {
            signature: TopicsSignature {
                dialogue_revision: dialogue.revision(),
                topics,
                can_trade,
                charm,
            },
            buttons,
        }
    } else {
        DesiredPane::Empty
    };
    let footer = if dialogue.text().is_some() {
        let key = binding_labels(bindings, Control::MenuAction);
        ShownFooter::Continue(format!("Continue [{key}]"))
    } else {
        let up = bindings
            .get(Control::MenuUp)
            .map_or_else(|| "None".into(), |binding| binding.label());
        let down = bindings
            .get(Control::MenuDown)
            .map_or_else(|| "None".into(), |binding| binding.label());
        let action = binding_labels(bindings, Control::MenuAction);
        ShownFooter::Hint(format!(
            "[{up} / {down}] Move   [{action}] Select   [Esc] Leave"
        ))
    };
    Desired { name, pane, footer }
}

/// Entities a persistent panel already has, snapshot from queries
/// so the sync helpers need no query parameters of their own.
struct PanelEntities {
    body: Option<Entity>,
    pane: Option<Entity>,
    pane_children: Vec<Entity>,
    name: Option<Entity>,
    body_text: Option<Entity>,
    continue_button: Option<Entity>,
    hint: Option<Entity>,
}

#[allow(clippy::too_many_arguments, reason = "one query per synced panel part")]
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
    panels: Query<(Entity, Option<&Panel>, Option<&PanelBody>)>,
    mut texts: Query<(Entity, &mut Text, &TextKind)>,
    mut panes: Query<(Entity, &mut ScrollPosition, Option<&Children>), With<ScrollPane>>,
    mut continue_buttons: Query<(Entity, &mut ButtonChoice), With<ContinueButton>>,
    mut cache: Local<RenderCache>,
) {
    let journal_changed = cache.seen_journal != Some(journal.revision());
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
    let open = *state.get() == GameState::Playing && dialogue.screen().is_some();
    if !open {
        for (entity, panel, _) in &panels {
            if panel.is_some() {
                commands.entity(entity).despawn();
            }
        }
        cache.shown = Shown::default();
        cache.seen_journal = Some(journal.revision());
        return;
    }
    let desired = desired_panel(
        &dialogue,
        &catalog,
        &handlers,
        &journal,
        &inventory,
        &ranks,
        &shop_unlocks,
        &merchants,
        &bindings,
    );
    let has_panel = panels.iter().any(|(_, panel, _)| panel.is_some());
    if !has_panel {
        let overlook = matches!(dialogue.screen(), Some(Screen::Conversation { profile, .. })
            if *profile == crate::content::NpcId::Auditor.key()
                && journal.expects(crate::quest::QuestAction::SpokeToAuditor));
        spawn_panel(&mut commands, &desired, dialogue.revision(), overlook);
    } else {
        let mut entities = PanelEntities {
            body: None,
            pane: None,
            pane_children: Vec::new(),
            name: None,
            body_text: None,
            continue_button: None,
            hint: None,
        };
        for (entity, _, body) in &panels {
            if body.is_some() {
                entities.body = Some(entity);
            }
        }
        for (entity, _, kind) in &texts {
            match kind {
                TextKind::SpeakerName => entities.name = Some(entity),
                TextKind::Body => entities.body_text = Some(entity),
                TextKind::ContinueLabel => {}
                TextKind::Hint => entities.hint = Some(entity),
            }
        }
        for (entity, _, children) in &panes {
            entities.pane = Some(entity);
            entities.pane_children =
                children.map_or_else(Vec::new, |children| children.iter().collect());
        }
        for (entity, _) in &continue_buttons {
            entities.continue_button = Some(entity);
        }
        let mut scroll = panes.single_mut().ok().map(|(_, scroll, _)| scroll);
        sync_panel(
            &mut commands,
            &desired,
            dialogue.revision(),
            &entities,
            &mut texts,
            scroll.as_deref_mut(),
            &mut continue_buttons,
            &mut cache.shown,
        );
    }
    cache.shown = desired.shown();
    cache.seen_journal = Some(journal.revision());
}

fn sync_panel(
    commands: &mut Commands,
    desired: &Desired,
    dialogue_revision: u64,
    entities: &PanelEntities,
    texts: &mut Query<(Entity, &mut Text, &TextKind)>,
    scroll: Option<&mut ScrollPosition>,
    continue_buttons: &mut Query<(Entity, &mut ButtonChoice), With<ContinueButton>>,
    shown: &mut Shown,
) {
    // A persistent Continue button must carry the current dialogue revision,
    // or `handle_input` filters its click out after a page change.
    for (_, mut choice) in &mut *continue_buttons {
        choice.revision = dialogue_revision;
    }
    // In-place text updates for whichever roles currently exist.
    for (_, mut text, kind) in &mut *texts {
        let value = match kind {
            TextKind::SpeakerName => desired.name.as_deref(),
            TextKind::Body => match &desired.pane {
                DesiredPane::Text(text) => Some(text.as_str()),
                _ => None,
            },
            TextKind::ContinueLabel => match &desired.footer {
                ShownFooter::Continue(label) => Some(label.as_str()),
                ShownFooter::Hint(_) => None,
            },
            TextKind::Hint => match &desired.footer {
                ShownFooter::Hint(text) => Some(text.as_str()),
                ShownFooter::Continue(_) => None,
            },
        };
        if let Some(value) = value {
            text.set_if_neq(Text::new(value));
        }
    }
    sync_name(commands, desired, entities);
    let reset_scroll = sync_pane(commands, desired, dialogue_revision, entities, shown);
    sync_footer(commands, desired, dialogue_revision, entities);
    if reset_scroll && let Some(scroll) = scroll {
        scroll.0 = Vec2::ZERO;
    }
}

fn sync_name(commands: &mut Commands, desired: &Desired, entities: &PanelEntities) {
    match (&desired.name, entities.name) {
        (Some(name), None) => {
            if let Some(body) = entities.body {
                commands.entity(body).with_children(|body| {
                    spawn_text(body, TextKind::SpeakerName, name, 25.0);
                });
            }
        }
        (None, Some(name_entity)) => {
            commands.entity(name_entity).despawn();
        }
        _ => {}
    }
}

/// Returns whether the scroll position must reset:
/// always on a fresh page's content, never on a same-page signature change.
fn sync_pane(
    commands: &mut Commands,
    desired: &Desired,
    dialogue_revision: u64,
    entities: &PanelEntities,
    shown: &Shown,
) -> bool {
    let Some(pane) = entities.pane else {
        return false;
    };
    match (&shown.pane, &desired.pane) {
        (ShownPane::Text(_), DesiredPane::Text(_)) if entities.body_text.is_some() => false,
        (ShownPane::Text(_), DesiredPane::Text(_)) => {
            rebuild_pane(commands, pane, entities, &desired.pane, dialogue_revision);
            true
        }
        (ShownPane::Topics(old), DesiredPane::Topics { signature, .. }) => {
            if old == signature {
                return false;
            }
            // Same topics page: rebuild the children;
            // reset only when the dialogue revision moved to a fresh page.
            rebuild_pane(commands, pane, entities, &desired.pane, dialogue_revision);
            old.dialogue_revision != signature.dialogue_revision
        }
        _ => {
            rebuild_pane(commands, pane, entities, &desired.pane, dialogue_revision);
            true
        }
    }
}

fn rebuild_pane(
    commands: &mut Commands,
    pane: Entity,
    entities: &PanelEntities,
    desired: &DesiredPane,
    dialogue_revision: u64,
) {
    for child in &entities.pane_children {
        commands.entity(*child).despawn();
    }
    commands
        .entity(pane)
        .with_children(|pane| fill_pane(pane, desired, dialogue_revision));
}

fn sync_footer(
    commands: &mut Commands,
    desired: &Desired,
    dialogue_revision: u64,
    entities: &PanelEntities,
) {
    let Some(body) = entities.body else {
        return;
    };
    match &desired.footer {
        ShownFooter::Continue(_) => {
            if entities.continue_button.is_none() {
                if let Some(hint) = entities.hint {
                    commands.entity(hint).despawn();
                }
                commands.entity(body).with_children(|body| {
                    fill_footer(body, &desired.footer, dialogue_revision);
                });
            }
        }
        ShownFooter::Hint(_) => {
            if entities.hint.is_none() {
                if let Some(continue_button) = entities.continue_button {
                    commands.entity(continue_button).despawn();
                }
                commands.entity(body).with_children(|body| {
                    fill_footer(body, &desired.footer, dialogue_revision);
                });
            }
        }
    }
}

fn spawn_panel(commands: &mut Commands, desired: &Desired, revision: u64, overlook: bool) {
    let mut root = commands.spawn((Panel, modal_overlay()));
    if overlook {
        // Leave the arriving traveler visible above the opening choices.
        root.insert((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::End,
                padding: UiRect::bottom(px(18)),
                ..default()
            },
            BackgroundColor(Color::NONE),
        ));
    }
    root.with_children(|overlay| {
        overlay
            .spawn((
                PanelBody,
                Node {
                    width: percent(90),
                    max_width: px(680),
                    max_height: percent(80),
                    padding: UiRect::all(px(16)),
                    ..crate::ui::menu_ui::column()
                },
                BackgroundColor(crate::ui::menu_ui::PANEL),
            ))
            .with_children(|body| {
                if let Some(name) = &desired.name {
                    spawn_text(body, TextKind::SpeakerName, name, 25.0);
                }
                body.spawn((ScrollPane, scrollable_pane(percent(100))))
                    .with_children(|pane| fill_pane(pane, &desired.pane, revision));
                fill_footer(body, &desired.footer, revision);
            });
    });
}

fn spawn_text(parent: &mut ChildSpawnerCommands, kind: TextKind, value: &str, size: f32) {
    parent.spawn((kind, Text::new(value), text_style(size), Pickable::IGNORE));
}

fn fill_pane(pane: &mut ChildSpawnerCommands, desired: &DesiredPane, revision: u64) {
    match desired {
        DesiredPane::Empty => {}
        DesiredPane::Text(text) => {
            spawn_text(pane, TextKind::Body, text, 20.0);
        }
        DesiredPane::Topics { buttons, .. } => {
            for button in buttons {
                spawn_topic_button(pane, button, revision);
            }
        }
    }
}

fn spawn_topic_button(pane: &mut ChildSpawnerCommands, data: &TopicButtonData, revision: u64) {
    let mut entity = pane.spawn(button());
    if data.eligible {
        entity
            .insert(ButtonChoice {
                revision,
                choice: data.choice.clone(),
            })
            .observe(choose);
    } else {
        entity.insert(DisabledButton);
    }
    entity.with_child((Text::new(&data.label), text_style(19.0), Pickable::IGNORE));
}

fn fill_footer(parent: &mut ChildSpawnerCommands, footer: &ShownFooter, revision: u64) {
    match footer {
        ShownFooter::Hint(text) => {
            spawn_text(parent, TextKind::Hint, text, 15.0);
        }
        ShownFooter::Continue(label) => {
            parent
                .spawn((
                    button(),
                    ContinueButton,
                    ButtonChoice {
                        revision,
                        choice: Choice::Continue,
                    },
                ))
                .observe(choose)
                .with_child((
                    TextKind::ContinueLabel,
                    Text::new(label),
                    text_style(19.0),
                    Pickable::IGNORE,
                ));
        }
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
    mut buttons: Query<
        (
            Option<&ButtonChoice>,
            Option<&DisabledButton>,
            Option<&PickingInteraction>,
            &mut BackgroundColor,
        ),
        Or<(With<ButtonChoice>, With<DisabledButton>)>,
    >,
) {
    let selected = dialogue.selected_topic();
    for (choice, disabled, hover, mut background) in &mut buttons {
        let hovered = matches!(
            hover,
            Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
        );
        let fill = if disabled.is_some() {
            DISABLED
        } else if choice.is_some_and(|button| is_selected(&button.choice, selected) || hovered) {
            SELECTED
        } else {
            BUTTON
        };
        background.set_if_neq(BackgroundColor(fill));
    }
}

fn is_selected(choice: &Choice, selected: Option<&str>) -> bool {
    match choice {
        Choice::Topic(id) => selected == Some(id.as_str()),
        Choice::Goodbye => selected.is_none(),
        Choice::Continue => false,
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
        laid_out_choice(app, &Choice::Continue)
    }

    fn laid_out_choice(app: &mut App, want: &Choice) -> (Entity, Vec2) {
        for _ in 0..30 {
            app.update();
            let world = app.world_mut();
            let found = {
                let mut query =
                    world.query::<(Entity, &ButtonChoice, &ComputedNode, &UiGlobalTransform)>();
                query
                    .iter(world)
                    .find(|(_, choice, layout, _)| {
                        choice.choice == *want && layout.size().min_element() > 0.0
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
        panic!("dialogue {want:?} button never laid out");
    }

    fn panel_state(app: &mut App) -> (Entity, Entity, Vec<(Entity, Choice)>) {
        let world = app.world_mut();
        let panel = {
            let mut panels = world.query_filtered::<Entity, With<Panel>>();
            panels.single(world).expect("the dialogue panel is showing")
        };
        let pane = {
            let mut panes = world.query_filtered::<Entity, With<ScrollPane>>();
            panes.single(world).expect("the scroll pane is showing")
        };
        let mut buttons = world.query::<(Entity, &ButtonChoice)>();
        let mut buttons: Vec<(Entity, Choice)> = buttons
            .iter(world)
            .map(|(entity, choice)| (entity, choice.choice.clone()))
            .collect();
        // Query iteration order follows archetypes, which hover shuffles.
        buttons.sort_by_key(|(entity, _)| entity.to_bits());
        (panel, pane, buttons)
    }

    fn scroll_offset(app: &App, pane: Entity) -> Vec2 {
        app.world()
            .get::<ScrollPosition>(pane)
            .expect("the scroll pane has a position")
            .0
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
        let (panel, pane, buttons) = panel_state(&mut app);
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
            (panel, pane, buttons.clone()),
            "idle frames must leave the dialogue panel stable"
        );

        // A journal record whose topic signature is unchanged leaves
        // the panel, the scroll pane, and every button untouched.
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record(QuestAction::DiscoveredInn);
        app.update();
        assert_eq!(
            panel_state(&mut app),
            (panel, pane, buttons.clone()),
            "a signature-identical record must not touch the panel"
        );

        // Record through the bypass so only the revision bump can
        // refresh the panel; a change tick would not fire here.
        // The panel and scroll pane persist; only the topics rebuild.
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record(QuestAction::DiscoveredOverlook);
        app.update();
        let (new_panel, new_pane, new_buttons) = panel_state(&mut app);
        assert_eq!(new_panel, panel, "the panel must persist across a record");
        assert_eq!(
            new_pane, pane,
            "the scroll pane must persist across a record"
        );
        assert_ne!(
            new_buttons, buttons,
            "an availability change must rebuild the topic buttons exactly once"
        );
        assert!(
            new_buttons
                .iter()
                .any(|(_, choice)| is_topic(choice, "footsteps_ahead")),
            "the overlooked topic must appear after the record"
        );

        app.update();
        assert_eq!(
            panel_state(&mut app),
            (new_panel, new_pane, new_buttons),
            "the refreshed panel is stable on idle frames again"
        );
    }

    #[test]
    fn signature_identical_records_keep_the_scroll_offset_and_fresh_pages_reset_it() {
        use crate::{dialogue::Speaker, quest::QuestAction, world::Area};

        let topics = (0..30)
            .map(|index| {
                format!(
                    "(id: \"topic_{index}\", label: \"Topic {index}\", reply: Text(\"Reply {index}\"))"
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let catalog: DialogueCatalog = ron::from_str(&format!(
            "(profiles: [(id: \"traveller\", name: \"Traveller\", topics: [{topics}])])"
        ))
        .expect("the traveller profile must parse");
        let mut app = dialogue_app();
        app.insert_resource(catalog);
        let catalog = app.world().resource::<DialogueCatalog>();
        let profile = catalog
            .profile("traveller")
            .expect("the traveller profile must exist")
            .clone();
        let speaker = Speaker::new("traveller", Area::Surface, 0.0);
        let mut dialogue = Dialogue::default();
        dialogue.start(Entity::PLACEHOLDER, &speaker, &profile, None);
        app.world_mut().insert_resource(dialogue);
        for _ in 0..3 {
            app.update();
        }
        let (panel, pane, buttons) = panel_state(&mut app);
        assert_eq!(buttons.len(), 31, "thirty topics plus Goodbye");

        app.world_mut()
            .get_mut::<ScrollPosition>(pane)
            .expect("scroll position")
            .0 = Vec2::new(0.0, 120.0);
        app.update();
        assert_eq!(
            scroll_offset(&app, pane),
            Vec2::new(0.0, 120.0),
            "the long topic list must actually scroll"
        );

        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record(QuestAction::DiscoveredInn);
        app.update();
        assert_eq!(
            panel_state(&mut app),
            (panel, pane, buttons.clone()),
            "a signature-identical record must not touch the topics"
        );
        assert_eq!(
            scroll_offset(&app, pane),
            Vec2::new(0.0, 120.0),
            "a signature-identical record must keep the scroll offset"
        );

        // A fresh topics page (a new conversation start) resets the scroll.
        app.world_mut().resource_mut::<Dialogue>().start(
            Entity::PLACEHOLDER,
            &speaker,
            &profile,
            None,
        );
        app.update();
        let (new_panel, new_pane, new_buttons) = panel_state(&mut app);
        assert_eq!(
            (new_panel, new_pane),
            (panel, pane),
            "the panel and scroll pane persist across a fresh start"
        );
        assert_ne!(new_buttons, buttons, "a fresh page rebuilds the topics");
        assert_eq!(
            scroll_offset(&app, pane),
            Vec2::ZERO,
            "a fresh topics page must reset the scroll offset"
        );
    }
}
