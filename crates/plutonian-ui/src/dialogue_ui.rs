use crate::{
    menu_ui::{
        BUTTON, DISABLED, MENU_SELECTED_BORDER, SCROLL_STEP_PX, SELECTED, button, menu_direction,
        modal_overlay, scroll_hovered, scroll_row_into_view, scrollable_pane,
        spawn_vertical_scrollbar, sync_scrollbars,
    },
    styled_text, text_style,
};
use bevy::{
    input::mouse::AccumulatedMouseScroll,
    picking::hover::PickingInteraction,
    prelude::*,
    ui::{RelativeCursorPosition, UiSystems},
};
use plutonian_game::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::{CombatSystems, Dead},
    content::{BackgroundId, Items},
    controls::{Control, Keybinds, binding_labels},
    dialogue::{
        Choice, Dialogue, DialogueCatalog, DialogueClick, DialogueContextRef, Page, Screen,
    },
    guard::OUTPOST_GROUP,
    hostility::Hostility,
    interaction::InteractionSystems,
    inventory::Inventory,
    order::OrderRank,
    player::{Player, PlayerRead},
    powers::KnownPowers,
    quest::QuestJournal,
    skills::SkillRanks,
    trading::{Merchant, ShopUnlocks},
};

const SPEAKER_NAME_COLOR: Color = Color::srgb(0.55, 0.86, 0.94);
const BUTTON_BORDER_PX: f32 = 2.0;
/// Conversations sit low and undimmed so the speaker and setting stay visible.
const CONVERSATION_MAX_WIDTH_PX: f32 = 760.0;
const CONVERSATION_MAX_HEIGHT_PERCENT: f32 = 55.0;
const CONVERSATION_BOTTOM_PX: f32 = 18.0;

pub(crate) struct DialogueUiPlugin;

#[derive(Component)]
pub(crate) struct Panel;

#[derive(Component)]
struct PanelBody;

#[derive(Component)]
/// Marks the dialogue content area so mouse-wheel input scrolls it only while hovered.
pub struct ScrollPane;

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
pub struct ButtonChoice {
    revision: u64,
    pub choice: Choice,
}

impl Plugin for DialogueUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShopUnlocks>()
            .add_systems(
                Update,
                select_hovered.after(InteractionSystems).before(render),
            )
            .add_systems(
                Update,
                render
                    .after(InteractionSystems)
                    .after(CombatSystems::React)
                    // Topic conditions read the item catalog, which boot loads.
                    .run_if(resource_exists::<Items>),
            )
            .add_systems(Update, style_buttons.after(render))
            .add_systems(Update, scroll)
            .add_systems(
                PostUpdate,
                (follow_keyboard, sync_scrollbars)
                    .chain()
                    .after(UiSystems::PostLayout),
            );
    }
}

#[derive(Clone, PartialEq)]
struct TopicButtonData {
    opening: String,
    label: String,
    choice: Choice,
    eligible: bool,
}

/// What rebuilds the topics list: the dialogue revision, the ordered
/// available topic ids with their charm-enabled state,
/// trade availability, and the current charm rank. Skill-gated topics
/// enter or leave the id list as confirmed ranks change.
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
    conversation: bool,
}

/// Per-system cache: the journal revision last accounted for
/// and what the persistent panel currently shows.
#[derive(Default)]
struct RenderCache {
    seen_journal: Option<u64>,
    shown: Shown,
}

struct Desired {
    /// A conversation takes the lower-screen panel; a notice stays centred.
    conversation: bool,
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
            conversation: self.conversation,
        }
    }
}

fn desired_panel(
    dialogue: &Dialogue,
    catalog: &DialogueCatalog,
    items: &Items,
    journal: &QuestJournal,
    inventory: &Inventory,
    ranks: &AttributeRanks,
    skills: &SkillRanks,
    (known_powers, order_rank, background): (&KnownPowers, OrderRank, Option<BackgroundId>),
    shop_unlocks: &ShopUnlocks,
    merchants: &Query<&Merchant, Without<Dead>>,
    bindings: &Keybinds,
    guards_hostile: bool,
) -> Desired {
    let name = match dialogue.screen() {
        Some(Screen::Conversation { profile, .. }) => catalog
            .profile(*profile)
            .map(|profile| profile.name.clone()),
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
        && let Some(profile) = catalog.profile(*profile)
    {
        let can_trade = merchants
            .get(*speaker)
            .is_ok_and(|merchant| shop_unlocks.is_unlocked(merchant.id()));
        let context = DialogueContextRef {
            journal,
            inventory,
            items,
            skills,
            known_powers,
            order_rank,
            background,
            can_trade,
            guards_hostile,
        };
        let charm = ranks.rank(AttributeId::Charm);
        let mut buttons = Vec::new();
        let mut topics = Vec::new();
        for topic in profile.available_topics(&context) {
            let eligible = topic.charm_requirement_met(charm);
            topics.push((topic.id.clone(), eligible));
            buttons.push(TopicButtonData {
                opening: topic.opening.clone(),
                label: topic.display_label(),
                choice: Choice::Topic(topic.id.clone()),
                eligible,
            });
        }
        buttons.push(TopicButtonData {
            opening: String::new(),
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
    Desired {
        conversation: matches!(dialogue.screen(), Some(Screen::Conversation { .. })),
        name,
        pane,
        footer,
    }
}

/// Entities a persistent panel already has, snapshot from queries
/// so the sync helpers need no query parameters of their own.
struct PanelEntities {
    body: Option<Entity>,
    pane: Option<Entity>,
    pane_children: Vec<Entity>,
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
    items: Res<Items>,
    journal: Res<QuestJournal>,
    (inventory, ranks, skills, known_powers, order_rank, background): (
        PlayerRead<Inventory>,
        PlayerRead<AttributeRanks>,
        PlayerRead<SkillRanks>,
        PlayerRead<KnownPowers>,
        PlayerRead<OrderRank>,
        Single<Option<&BackgroundId>, With<Player>>,
    ),
    shop_unlocks: Res<ShopUnlocks>,
    merchants: Query<&Merchant, Without<Dead>>,
    bindings: Res<Keybinds>,
    panels: Query<(Entity, Option<&Panel>, Option<&PanelBody>)>,
    mut texts: Query<(Entity, &mut Text, &TextKind)>,
    mut panes: Query<(Entity, &mut ScrollPosition, Option<&Children>), With<ScrollPane>>,
    mut continue_buttons: Query<(Entity, &mut ButtonChoice), With<ContinueButton>>,
    hostility: Option<Res<Hostility>>,
    mut cache: Local<RenderCache>,
) {
    let journal_changed = cache.seen_journal != Some(journal.revision());
    // The guard alarm can close a topic before the journal mirror has
    // settled, so it joins the journal revision in the refresh gate.
    let guards_hostile = journal.guard_hostile()
        || hostility
            .as_deref()
            .is_some_and(|hostility| hostility.is_hostile(OUTPOST_GROUP));
    if !(state.is_changed()
        || dialogue.is_changed()
        || journal_changed
        || inventory.is_changed()
        || ranks.is_changed()
        || skills.is_changed()
        || known_powers.is_changed()
        || order_rank.is_changed()
        || shop_unlocks.is_changed()
        || bindings.is_changed()
        || hostility
            .as_ref()
            .is_some_and(|hostility| hostility.is_changed()))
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
        &items,
        &journal,
        &inventory,
        &ranks,
        &skills,
        (&known_powers, **order_rank, background.copied()),
        &shop_unlocks,
        &merchants,
        &bindings,
        guards_hostile,
    );
    let has_panel = panels.iter().any(|(_, panel, _)| panel.is_some());
    // A notice following a conversation (or the reverse) needs the other layout.
    let relayout = has_panel && cache.shown.conversation != desired.conversation;
    if relayout {
        for (entity, panel, _) in &panels {
            if panel.is_some() {
                commands.entity(entity).despawn();
            }
        }
    }
    if !has_panel || relayout {
        spawn_panel(&mut commands, &desired, dialogue.revision());
    } else {
        let mut entities = PanelEntities {
            body: None,
            pane: None,
            pane_children: Vec::new(),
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
                TextKind::Body => entities.body_text = Some(entity),
                TextKind::SpeakerName | TextKind::ContinueLabel => {}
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
    let reset_scroll = sync_pane(commands, desired, dialogue_revision, entities, shown);
    sync_footer(commands, desired, dialogue_revision, entities);
    if reset_scroll && let Some(scroll) = scroll {
        scroll.0 = Vec2::ZERO;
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

fn spawn_panel(commands: &mut Commands, desired: &Desired, revision: u64) {
    let mut root = commands.spawn((Panel, modal_overlay()));
    let (max_width, max_height) = if desired.conversation {
        root.insert((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::End,
                padding: UiRect::bottom(px(CONVERSATION_BOTTOM_PX)),
                ..default()
            },
            BackgroundColor(Color::NONE),
        ));
        (
            px(CONVERSATION_MAX_WIDTH_PX),
            percent(CONVERSATION_MAX_HEIGHT_PERCENT),
        )
    } else {
        (px(680), percent(80))
    };
    root.with_children(|overlay| {
        overlay
            .spawn((
                PanelBody,
                Node {
                    width: percent(90),
                    max_width,
                    max_height,
                    padding: UiRect::all(px(16)),
                    ..crate::menu_ui::column()
                },
                BackgroundColor(crate::menu_ui::PANEL),
            ))
            .with_children(|body| {
                if let Some(name) = &desired.name {
                    spawn_speaker_name(body, name);
                }
                // Only the pane row gives up height, so the name
                // and controls are never clipped.
                body.spawn(Node {
                    min_height: px(0),
                    flex_shrink: 1.0,
                    column_gap: px(8),
                    ..default()
                })
                .with_children(|row| {
                    let pane = row
                        .spawn((ScrollPane, scrollable_pane(percent(100))))
                        .with_children(|pane| fill_pane(pane, &desired.pane, revision))
                        .id();
                    spawn_vertical_scrollbar(row, pane);
                });
                fill_footer(body, &desired.footer, revision);
            });
    });
}

fn spawn_speaker_name(parent: &mut ChildSpawnerCommands, name: &str) {
    parent.spawn((
        TextKind::SpeakerName,
        Text::new(name),
        styled_text(25.0, SPEAKER_NAME_COLOR),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn spawn_text(parent: &mut ChildSpawnerCommands, kind: TextKind, value: &str, size: f32) {
    parent.spawn((
        kind,
        Text::new(value),
        text_style(size),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn fill_pane(pane: &mut ChildSpawnerCommands, desired: &DesiredPane, revision: u64) {
    match desired {
        DesiredPane::Empty => {}
        DesiredPane::Text(text) => {
            spawn_text(pane, TextKind::Body, text, 20.0);
        }
        DesiredPane::Topics { buttons, .. } => {
            for button in buttons {
                if !button.opening.is_empty() {
                    pane.spawn((
                        Text::new(&button.opening),
                        text_style(20.0),
                        Pickable::IGNORE,
                    ));
                }
                spawn_topic_button(pane, button, revision);
            }
        }
    }
}

fn spawn_topic_button(pane: &mut ChildSpawnerCommands, data: &TopicButtonData, revision: u64) {
    let mut entity = pane.spawn(button());
    add_selection_border(&mut entity);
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

/// Outline the row Menu Action would choose, beyond the fill colour.
fn add_selection_border(entity: &mut EntityCommands) {
    entity
        .insert(BorderColor::all(Color::NONE))
        .entry::<Node>()
        .and_modify(|mut node| node.border = UiRect::all(px(BUTTON_BORDER_PX)));
}

fn fill_footer(parent: &mut ChildSpawnerCommands, footer: &ShownFooter, revision: u64) {
    match footer {
        ShownFooter::Hint(text) => {
            spawn_text(parent, TextKind::Hint, text, 15.0);
        }
        ShownFooter::Continue(label) => {
            let mut entity = parent.spawn((
                button(),
                ContinueButton,
                ButtonChoice {
                    revision,
                    choice: Choice::Continue,
                },
            ));
            add_selection_border(&mut entity);
            entity.observe(choose).with_child((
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

fn select_hovered(
    mut pointer: crate::menu_ui::MenuPointer,
    mut dialogue: ResMut<Dialogue>,
    state: Res<State<GameState>>,
    buttons: Query<&ButtonChoice>,
) {
    let target = pointer.target(|entity| buttons.get(entity).ok());
    if *state.get() != GameState::Playing {
        return;
    }
    let Some(button) = target else {
        return;
    };
    let choice = &button.choice;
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
            Option<&mut BorderColor>,
        ),
        Or<(With<ButtonChoice>, With<DisabledButton>)>,
    >,
) {
    let selected = dialogue.selected_topic();
    for (choice, disabled, hover, mut background, border) in &mut buttons {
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
        // Continue is always what Menu Action chooses on its page.
        let chosen = choice.is_some_and(|button| {
            button.choice == Choice::Continue || is_selected(&button.choice, selected)
        });
        if let Some(mut border) = border {
            border.set_if_neq(BorderColor::all(if chosen {
                MENU_SELECTED_BORDER
            } else {
                Color::NONE
            }));
        }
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
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    dialogue: Res<Dialogue>,
    mut panes: Query<
        (&ComputedNode, &RelativeCursorPosition, &mut ScrollPosition),
        With<ScrollPane>,
    >,
) {
    if wheel.delta.y != 0.0 {
        for (node, cursor, mut position) in &mut panes {
            scroll_hovered(wheel.delta.y, cursor, node, &mut position);
        }
    }
    // A reply has no rows to move between, so Menu Up and Down read through it.
    let direction = menu_direction(&bindings, &keys);
    if direction != 0 && dialogue.text().is_some() {
        for (_, _, mut position) in &mut panes {
            // `sync_scrollbars` clamps the far end once layout is known.
            let step = if direction < 0 {
                -SCROLL_STEP_PX
            } else {
                SCROLL_STEP_PX
            };
            position.0.y = (position.0.y + step).max(0.0);
        }
    }
}

/// Keep the selected topic in view after keyboard movement or a fresh page.
/// Hover also selects, but must not move the list under the pointer.
fn follow_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    dialogue: Res<Dialogue>,
    buttons: Query<(&ButtonChoice, &ComputedNode, &UiGlobalTransform)>,
    mut panes: Query<(&ComputedNode, &UiGlobalTransform, &mut ScrollPosition), With<ScrollPane>>,
    mut pending: Local<bool>,
    mut revision: Local<Option<u64>>,
) {
    if *revision != Some(dialogue.revision()) {
        *revision = Some(dialogue.revision());
        // No selected topic means Goodbye, which a fresh page need not jump to.
        *pending = dialogue.selected_topic().is_some();
    }
    *pending |= menu_direction(&bindings, &keys) != 0;
    if !*pending || dialogue.text().is_some() {
        return;
    }
    let Ok((pane, pane_transform, mut position)) = panes.single_mut() else {
        return;
    };
    let selected = dialogue.selected_topic();
    let Some((_, row, row_transform)) = buttons
        .iter()
        .find(|(button, row, _)| is_selected(&button.choice, selected) && row.size() != Vec2::ZERO)
    else {
        return;
    };
    *pending = false;
    scroll_row_into_view(pane, pane_transform, &mut position, row, row_transform);
}

#[cfg(test)]
mod tests {
    use super::*;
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
        window::{PrimaryWindow, Window, WindowRef, WindowResolution},
    };
    use plutonian_game::{
        content::NpcId, dialogue::test_catalog, player::Player, quest::QuestJournal,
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
        .insert_resource(plutonian_game::content::test_items().clone())
        .init_resource::<DialogueClick>()
        .init_resource::<Keybinds>()
        .insert_resource(QuestJournal::default())
        .insert_resource(test_catalog())
        .add_message::<bevy::window::WindowEvent>();
        let world = app.world_mut();
        world.spawn((
            Player::default(),
            Inventory::<plutonian_game::inventory::ItemKind>::default(),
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

    /// The shipped locations, parsed the same way the experience tests
    /// parse them, so the discovery syncs run against the real catalog.
    fn shipped_locations() -> plutonian_game::content::Locations {
        ron::from_str(include_str!("../../../data/locations/catalog.location.ron"))
            .expect("the shipped locations must parse")
    }

    /// A point farther than every catalogued location's discovery radius
    /// from the origin, so no location can be discovered from there.
    fn far_from_all_locations(locations: &plutonian_game::content::Locations) -> Vec3 {
        const MARGIN_M: f32 = 100.0;
        let reach = locations
            .locations
            .iter()
            .map(|location| {
                let position = Vec3::from_array(location.position);
                position.x.abs().max(position.z.abs()) + location.radius_m
            })
            .fold(0.0, f32::max);
        Vec3::new(reach + MARGIN_M, 0.0, reach + MARGIN_M)
    }

    /// The picking composition plus `ExperiencePlugin`: a topics dialogue
    /// with Nemi, the shipped locations, and the player (with a speaker
    /// standing beside them) far from every location, so each idle frame
    /// runs `award_experience`'s discovery syncs with nothing to record.
    fn topics_app() -> (App, Entity) {
        use plutonian_game::{dialogue::Speaker, experience::ExperiencePlugin, world::AreaId};

        let locations = shipped_locations();
        let far = far_from_all_locations(&locations);
        let mut app = dialogue_app();
        app.add_message::<plutonian_game::combat::ConfirmedHit>()
            .add_message::<plutonian_game::combat::ActorDefeated>()
            .add_plugins(ExperiencePlugin)
            .insert_resource(plutonian_game::quest::test_journal())
            .insert_resource(locations);
        let world = app.world_mut();
        let player = {
            let mut players = world.query_filtered::<Entity, With<Player>>();
            players
                .single(world)
                .expect("the dialogue app spawns a player")
        };
        world
            .entity_mut(player)
            .insert(Transform::from_translation(far));
        let speaker = Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.0);
        let speaker_entity = world
            .spawn((
                Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.0),
                Transform::from_translation(far + Vec3::new(0.0, 0.0, -2.0)),
            ))
            .id();
        let catalog = test_catalog();
        let profile = catalog
            .profile(NpcId::Nemi)
            .expect("the shipped catalogue must carry the Nemi profile");
        let mut dialogue = Dialogue::default();
        dialogue.start(speaker_entity, &speaker, profile, None);
        world.insert_resource(dialogue);
        (app, speaker_entity)
    }

    /// Bounded updates until `done` holds, for frame-lagged state changes.
    fn updates_until(app: &mut App, done: impl Fn(&App) -> bool) {
        for _ in 0..30 {
            if done(app) {
                return;
            }
            app.update();
        }
        assert!(done(app), "the expected dialogue state never arrived");
    }

    /// Window-coordinate Move then Press on separate updates, mirroring
    /// the smoke driver's staging: the release is sent only afterwards.
    fn window_hover_and_press(app: &mut App, button: Entity, position: Vec2) {
        send_pointer(app, PointerAction::Move { delta: Vec2::ZERO }, position);
        app.update();
        app.update();
        assert_eq!(
            app.world().get::<PickingInteraction>(button),
            Some(&PickingInteraction::Hovered),
            "moving over the button must hover it"
        );
        send_pointer(app, PointerAction::Press(PointerButton::Primary), position);
        app.update();
    }

    fn window_release(app: &mut App, position: Vec2) {
        send_pointer(
            app,
            PointerAction::Release(PointerButton::Primary),
            position,
        );
        app.update();
        app.update();
    }

    fn tap_key(app: &mut App, key_code: KeyCode) {
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .expect("primary window");
        app.world_mut()
            .write_message(bevy::input::keyboard::KeyboardInput {
                key_code,
                logical_key: bevy::input::keyboard::Key::ArrowDown,
                state: bevy::input::ButtonState::Pressed,
                text: None,
                repeat: false,
                window,
            });
        app.update();
        app.world_mut()
            .write_message(bevy::input::keyboard::KeyboardInput {
                key_code,
                logical_key: bevy::input::keyboard::Key::ArrowDown,
                state: bevy::input::ButtonState::Released,
                text: None,
                repeat: false,
                window,
            });
        app.update();
    }

    fn send_pointer(app: &mut App, action: PointerAction, position: Vec2) {
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, (With<PrimaryWindow>, With<Window>)>()
            .single(world)
            .expect("primary window with Window component for pointer input");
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
    fn hover_selects_topic_without_overriding_later_keyboard_selection() {
        use bevy::ecs::system::RunSystemOnce;
        use plutonian_game::{dialogue::Speaker, world::AreaId};

        let catalog = test_catalog();
        let profile = catalog
            .profile(NpcId::Nemi)
            .expect("the shipped catalogue must carry the Nemi profile");
        let journal = QuestJournal::default();
        let inventory = Inventory::<plutonian_game::inventory::ItemKind>::default();
        let skills = plutonian_game::skills::SkillRanks::default();
        let context = plutonian_game::dialogue::DialogueContextRef {
            journal: &journal,
            inventory: &inventory,
            items: plutonian_game::content::test_items(),
            skills: &skills,
            known_powers: &Default::default(),
            order_rank: Default::default(),
            background: None,
            can_trade: false,
            guards_hostile: false,
        };
        let topics: Vec<String> = profile
            .available_topics(&context)
            .map(|topic| topic.id.clone())
            .collect();
        assert!(
            topics.len() >= 2,
            "hover test needs two topics to move between"
        );

        let mut world = World::new();
        world.insert_resource(State::new(GameState::Playing));
        let speaker = Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.0);
        let mut dialogue = Dialogue::default();
        dialogue.start(Entity::PLACEHOLDER, &speaker, profile, None);
        world.insert_resource(dialogue);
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

        world.init_resource::<Messages<PointerMove>>();
        world.write_message(crate::menu_ui::pointer_move(first));
        world
            .run_system_once(select_hovered)
            .expect("hover selects the hovered topic");
        assert_eq!(
            world.resource::<Dialogue>().selected_topic(),
            Some(topics[0].as_str())
        );

        world.resource_mut::<Messages<PointerMove>>().clear();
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
        world.write_message(crate::menu_ui::pointer_move(second));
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
        world.resource_mut::<Messages<PointerMove>>().clear();
        world.write_message(crate::menu_ui::pointer_move(goodbye));
        world
            .run_system_once(select_hovered)
            .expect("hover Goodbye");
        assert_eq!(world.resource::<Dialogue>().selected_topic(), None);
    }

    #[test]
    fn journal_record_rebuilds_topics_on_the_same_panel() {
        fn is_topic(choice: &Choice, id: &str) -> bool {
            matches!(choice, Choice::Topic(topic) if topic == id)
        }

        let (mut app, _speaker) = topics_app();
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

        // Record through the bypass so only the revision bump can
        // refresh the panel; a change tick would not fire here.
        // The panel and scroll pane persist; only the topics rebuild.
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .sync_discovered_locations([ContentId::new("overlook")]);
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
    }

    #[test]
    fn window_coordinate_topic_click_shows_its_reply_and_continue_returns_to_topics() {
        use plutonian_game::dialogue::{Page, Screen};

        let (mut app, _speaker) = topics_app();
        // `handle_input` needs the physics spatial query for its
        // line-of-sight check; an empty world cannot obstruct anyone.
        // Manual time keeps the fixed-step physics schedule
        // deterministic under load, as in the interaction test app.
        app.add_plugins(avian3d::prelude::PhysicsPlugins::default())
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f32(1.0 / 60.0),
            ))
            .insert_resource(plutonian_game::content::test_items().clone())
            .init_resource::<plutonian_game::trading::ActiveMerchant>()
            .add_systems(
                Update,
                plutonian_game::dialogue::handle_input.in_set(InteractionSystems),
            )
            .add_systems(Last, plutonian_game::dialogue::finish_close);
        app.finish();
        app.cleanup();
        for _ in 0..3 {
            app.update();
        }

        let (panel, pane, buttons) = panel_state(&mut app);
        // A repeatable topic: one-shot quest choices (such as Nemi's
        // out-of-practice offer) legitimately disappear once taken.
        let topic_id = buttons
            .iter()
            .find_map(|(_, choice)| match choice {
                Choice::Topic(id) if id == "about_nemi" => Some(id.clone()),
                _ => None,
            })
            .expect("the topics page must offer the repeatable topic button");
        let want = Choice::Topic(topic_id.clone());
        let (button, position) = laid_out_choice(&mut app, &want);

        // Press on one update: nothing is chosen yet, and the idle
        // experience frames in between must not churn the panel, or
        // the release would land on a different entity than the press.
        window_hover_and_press(&mut app, button, position);
        assert!(
            app.world().resource::<DialogueClick>().0.is_none(),
            "a press without a release must not choose the topic"
        );
        assert!(
            app.world().resource::<Dialogue>().text().is_none(),
            "a press without a release must not show a reply"
        );
        assert_eq!(
            panel_state(&mut app),
            (panel, pane, buttons.clone()),
            "idle frames during the press must leave the panel stable"
        );

        // Release on a later update: the click registers as the topic
        // at the shown revision, and `handle_input` shows its reply
        // on the same panel and scroll pane.
        window_release(&mut app, position);
        updates_until(&mut app, |app| {
            app.world().resource::<Dialogue>().text().is_some()
        });
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some(topic_id.as_str()),
            "the clicked topic must become the reply's topic"
        );
        assert!(
            matches!(
                app.world().resource::<Dialogue>().screen(),
                Some(Screen::Conversation {
                    page: Page::Reply(_),
                    ..
                })
            ),
            "the topic click must land on the reply page, not just the click resource"
        );
        let (reply_panel, reply_pane, reply_buttons) = panel_state(&mut app);
        assert_eq!((reply_panel, reply_pane), (panel, pane));
        assert!(
            reply_buttons
                .iter()
                .any(|(_, choice)| *choice == Choice::Continue),
            "the reply must offer Continue"
        );

        // Continue, again through real picking on separate updates,
        // returns to the topics page on the same panel.
        let (continue_button, continue_position) = laid_out_button(&mut app);
        window_hover_and_press(&mut app, continue_button, continue_position);
        window_release(&mut app, continue_position);
        updates_until(&mut app, |app| {
            matches!(
                app.world().resource::<Dialogue>().screen(),
                Some(Screen::Conversation {
                    page: Page::Topics,
                    ..
                })
            )
        });
        let (topics_panel, topics_pane, topic_buttons) = panel_state(&mut app);
        assert_eq!((topics_panel, topics_pane), (panel, pane));
        assert!(
            topic_buttons.iter().any(|(_, choice)| *choice == want),
            "returning to topics must offer the clicked topic again"
        );
        assert!(
            topic_buttons
                .iter()
                .any(|(_, choice)| *choice == Choice::Goodbye),
            "returning to topics must offer Goodbye again"
        );
    }

    #[test]
    fn fresh_topics_pages_reset_the_scroll_offset() {
        use plutonian_game::{dialogue::Speaker, world::AreaId};

        let topics = (0..30)
            .map(|index| {
                format!(
                    "(id: \"topic_{index}\", label: \"Topic {index}\", reply: Text(\"Reply {index}\"))"
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let catalog: DialogueCatalog = ron::from_str(&format!(
            "(profiles: [(id: \"nemi\", name: \"Traveller\", topics: [{topics}])])"
        ))
        .expect("the traveller profile must parse");
        let mut app = dialogue_app();
        app.insert_resource(catalog);
        let catalog = app.world().resource::<DialogueCatalog>();
        let profile = catalog
            .profile(NpcId::Nemi)
            .expect("the traveller profile must exist")
            .clone();
        let speaker = Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.0);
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

        // Keyboard movement to a row below the panel brings it into view.
        app.world_mut()
            .resource_mut::<Dialogue>()
            .select_topic(Some("topic_29".into()));
        tap_key(&mut app, KeyCode::ArrowDown);
        app.update();
        assert!(
            scroll_offset(&app, pane).y > 0.0,
            "the selected topic must scroll into view"
        );

        // Menu Down reads through text too long for the panel, and stops at its end.
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("a long reply");
        app.update();
        // This app loads no font, so stand in for the height of long text.
        let body = app
            .world_mut()
            .query::<(Entity, &TextKind)>()
            .iter(app.world())
            .find_map(|(entity, kind)| (*kind == TextKind::Body).then_some(entity))
            .expect("the reply text");
        app.world_mut()
            .get_mut::<Node>(body)
            .expect("the reply text is laid out")
            .height = px(1500);
        app.update();
        let pane = app
            .world_mut()
            .query_filtered::<Entity, With<ScrollPane>>()
            .single(app.world())
            .expect("one scroll pane");
        tap_key(&mut app, KeyCode::ArrowDown);
        app.update();
        assert!(scroll_offset(&app, pane).y > 0.0, "a long reply scrolls");
        for _ in 0..100 {
            tap_key(&mut app, KeyCode::ArrowDown);
        }
        let end = scroll_offset(&app, pane);
        tap_key(&mut app, KeyCode::ArrowDown);
        assert_eq!(scroll_offset(&app, pane), end, "scrolling stops at the end");

        app.world_mut().resource_mut::<Dialogue>().start(
            Entity::PLACEHOLDER,
            &speaker,
            &profile,
            None,
        );
        app.update();
        let panel = app
            .world_mut()
            .query_filtered::<Entity, With<Panel>>()
            .single(app.world())
            .expect("one conversation panel");

        // A notice replacing the conversation takes its own centred panel.
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("a notice");
        app.update();
        let notice = app
            .world_mut()
            .query_filtered::<Entity, With<Panel>>()
            .single(app.world())
            .expect("one panel after the change of layout");
        assert_ne!(notice, panel, "the conversation layout is not reused");
    }

    use avian3d::prelude::*;
    use plutonian_game::attributes::{AttributeId, AttributeRanks};
    use plutonian_game::content::ContentId;
    use plutonian_game::controls::{Binding, KeybindSlot};
    use plutonian_game::dialogue::{DialogueCatalog, DialogueClick, NoticeId, Speaker};
    use plutonian_game::interaction::{
        ActiveChest, INTERACT_RANGE, InteractionTarget, Nearby, SkillInspect, run_interact_once,
        test_support::settle,
    };
    use plutonian_game::inventory::ItemKind;
    use plutonian_game::nemi;
    use plutonian_game::player::PlayerWorldExt as _;
    use plutonian_game::quest::{FactId, QuestAction, TOVANS_MYCELIUM};
    use plutonian_game::storage::ChestId;
    use plutonian_game::trading::{Scrip, item_prices};
    use plutonian_game::world::AreaId;

    #[test]
    fn charm_gated_topic_cannot_be_chosen_below_requirement_and_succeeds_at_or_above() {
        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(DialogueUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        let catalog: DialogueCatalog = ron::from_str(
        r#"(profiles: [
        (id: "nemi", name: "Traveller", topics: [
            (id: "persuade", label: "Tell me the truth", min_charm: Some(10), reply: Text("Fine, here is the truth.")),
            (id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps.")),
        ]),
    ])"#,
    )
    .expect("the traveller profile with min_charm must parse");
        let world = app.world_mut();
        world.insert_resource(catalog);
        *world.actor_data_mut::<AttributeRanks>() =
            AttributeRanks::default().with_rank(AttributeId::Charm, 5);
        world.spawn((
            Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.35),
            Transform::from_xyz(0.0, 0.0, -2.0),
        ));

        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("route")
        );

        let world = app.world_mut();
        let gated_button = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| {
                (text.0 == "[Charm 10] Tell me the truth").then_some(parent.parent())
            })
            .expect("the gated topic must render with its Charm requirement");
        world.trigger(plutonian_game::interaction::pointer_click(gated_button));
        app.update();
        assert!(app.world().resource::<Dialogue>().is_open());
        assert_eq!(app.world().resource::<Dialogue>().text(), None);

        let revision = app.world().resource::<Dialogue>().revision();
        app.world_mut().resource_mut::<DialogueClick>().0 = Some((
            revision,
            plutonian_game::dialogue::Choice::Topic("persuade".into()),
        ));
        app.update();
        assert_eq!(app.world().resource::<Dialogue>().text(), None);

        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::ArrowUp);
        assert_eq!(app.world().resource::<Dialogue>().selected_topic(), None);

        *app.world_mut().actor_data_mut::<AttributeRanks>() =
            AttributeRanks::default().with_rank(AttributeId::Charm, 10);
        app.update();
        let world = app.world_mut();
        let gated_button = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| {
                (text.0 == "[Charm 10] Tell me the truth").then_some(parent.parent())
            })
            .expect("the gated topic must still render at Charm 10");
        world.trigger(plutonian_game::interaction::pointer_click(gated_button));
        app.update();
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some("Fine, here is the truth.")
        );
    }

    fn label_is_shown(app: &mut App, label: &str) -> bool {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        texts.iter(world).any(|text| text.0 == label)
    }

    fn labelled_topic_button(app: &mut App, label: &str) -> Option<Entity> {
        let world = app.world_mut();
        world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| (text.0 == label).then_some(parent.parent()))
    }

    const ALPHA: &str = "alpha";
    const QUEST_LABEL: &str = "I can settle this your way";
    const SECRET_LABEL: &str = "Ask about the side trail";
    const SECRET_TEXT: &str = "The side trail keeps to the lee of the ridge.";
    const SOLUTION_TEXT: &str = "Then we settle it that way. Done.";

    /// The skill-gate fixture: a traveller whose quest topic is an alternative
    /// solution to *Mycelium for the Workshop*, gated with the text topic on
    /// rank two of the synthetic `alpha` perk.
    fn skill_gate_app() -> (App, ContentId) {
        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(DialogueUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        let catalog: DialogueCatalog = ron::from_str(
        r#"(profiles: [
        (id: "nemi", name: "Traveller", topics: [
            (id: "offer_solution", label: "I can settle this your way", requires_skill: Some((id: "alpha", minimum_rank: 2)),
                when: [ExpectsFact("showed_tovan_mycelium"), HasItem(item: "mycelium", count: 1)],
                reply: Outcomes([(
                    id: "solution_accepted",
                    effects: [SellItem(item: "mycelium", count: 1), RecordFact("showed_tovan_mycelium")],
                    text: "Then we settle it that way. Done.",
                )])),
            (id: "secret", label: "Ask about the side trail", requires_skill: Some((id: "alpha", minimum_rank: 2)), reply: Text("The side trail keeps to the lee of the ridge.")),
            (id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps.")),
        ]),
    ])"#,
    )
    .expect("the traveller profile with skill-gated topics must parse");
        let world = app.world_mut();
        world.insert_resource(catalog);
        // Two samples, so a repeated solution could sell again.
        assert!(world.actor_data_mut::<Inventory>().add(
            ItemKind::Mycelium,
            2,
            plutonian_game::content::test_items()
        ));
        // Complete *The Last Light* so the beacon-gated mycelium objective
        // can start, then accept it: the fixture reply records the same
        // fact the samples topic records.
        let mut journal = world.resource_mut::<QuestJournal>();
        journal
            .record_declared_fact(
                &plutonian_game::quest::test_facts(),
                plutonian_game::quest::TALKED_TO_NEMI,
            )
            .expect("shipped fact");
        journal.record(QuestAction::RecoveredCore);
        journal
            .record_declared_fact(
                &plutonian_game::quest::test_facts(),
                FactId::new("returned_beacon_core"),
            )
            .expect("shipped fact");
        journal
            .record_declared_fact(
                &plutonian_game::quest::test_facts(),
                FactId::new("accepted_tovan_mycelium"),
            )
            .expect("shipped fact");
        assert!(journal.expects_fact(FactId::new("showed_tovan_mycelium")));
        world.spawn((
            Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.35),
            Transform::from_xyz(0.0, 0.0, -2.0),
        ));
        (app, ContentId::new(ALPHA))
    }

    /// A rest draft proposing the second `alpha` rank over a confirmed first
    /// rank, against a two-rank synthetic catalog so shipped tuning cannot
    /// break the fixture in either direction. Returns the draft itself with
    /// its proposed ranks, so a test can stage the draft in the world state
    /// an interaction path could read before committing it.
    fn proposed_second_alpha_rank(
        alpha: ContentId,
    ) -> (
        plutonian_game::attributes::AttributeAllocationDraft,
        plutonian_game::skills::SkillRanks,
    ) {
        use plutonian_game::{
            attributes::AttributeAllocationDraft,
            content::{
                ModifierPolicy, SkillBuilder, SkillModifierTarget, SkillsBuilder, test_modifier,
                test_requirement,
            },
            level::Level,
            skills::SkillRanks,
        };

        let rank = || {
            (
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![test_modifier(
                    SkillModifierTarget::MovementSpeed,
                    "movement_speed",
                    5,
                )],
            )
        };
        let skill_catalog = SkillsBuilder::new()
            .centre_link(ALPHA)
            .modifier_group(
                "movement_speed",
                SkillModifierTarget::MovementSpeed,
                ModifierPolicy::Additive,
            )
            .skill(
                SkillBuilder::new(ALPHA)
                    .rank(rank().0, rank().1)
                    .rank(rank().0, rank().1),
            )
            .build_validated();
        let mut draft = AttributeAllocationDraft::new_with_skills(
            AttributeRanks::default().with_rank(AttributeId::Strength, 5),
            0,
            SkillRanks::default().with_rank(alpha, 1),
            Level::new(4).expect("level four exists"),
            1,
            0,
            &skill_catalog,
        )
        .expect("the draft starts from a legal build");
        draft
            .buy_skill(&skill_catalog, alpha)
            .expect("the second rank is affordable in the draft");
        assert_eq!(draft.proposed_skill_rank(alpha), 2);
        let proposed = draft.proposed_skills();
        (draft, proposed)
    }

    /// Stage `draft` as the opened sleep-allocation draft in the world, so a
    /// draft-proposal assertion exercises state an interaction path could
    /// read instead of a value nothing was handed.
    fn stage_open_draft(
        app: &mut App,
        draft: plutonian_game::attributes::AttributeAllocationDraft,
    ) {
        use crate::sleep_allocation::{SleepAllocation, SleepChoice};

        let mut allocation = SleepAllocation::default();
        allocation.open(SleepChoice::SleepAndSave, draft);
        app.world_mut().insert_resource(allocation);
    }

    /// Stage an opened draft proposing the qualifying `alpha` rank, confirm
    /// the staged draft really proposes it, and check the offered target is
    /// still `expected`. Returns the draft's proposed ranks for committing.
    fn stage_draft_and_assert_still_hidden(
        app: &mut App,
        alpha: ContentId,
        expected: Option<(Entity, InteractionTarget)>,
    ) -> plutonian_game::skills::SkillRanks {
        use crate::sleep_allocation::SleepAllocation;

        let (draft, proposed) = proposed_second_alpha_rank(alpha);
        stage_open_draft(app, draft);
        app.update();
        assert_eq!(
            app.world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("the staged draft is open")
                .proposed_skill_rank(alpha),
            2,
            "the staged draft proposes the qualifying rank"
        );
        assert_eq!(
            app.world().resource::<Nearby>().0,
            expected,
            "a draft proposal unlocks nothing"
        );
        proposed
    }

    fn set_confirmed_skills(app: &mut App, ranks: plutonian_game::skills::SkillRanks) {
        *app.world_mut()
            .actor_data_mut::<plutonian_game::skills::SkillRanks>() = ranks;
        app.update();
    }

    fn assert_skill_gated_topics_hidden(app: &mut App) {
        assert!(
            !label_is_shown(app, QUEST_LABEL) && !label_is_shown(app, SECRET_LABEL),
            "gated topics stay hidden below the confirmed minimum rank"
        );
    }

    /// Inject a pointer choice for the quest topic at the shown revision,
    /// as a click landing after its row has disappeared would.
    fn stale_quest_choice(app: &mut App) {
        let revision = app.world().resource::<Dialogue>().revision();
        app.world_mut().resource_mut::<DialogueClick>().0 = Some((
            revision,
            plutonian_game::dialogue::Choice::Topic("offer_solution".into()),
        ));
        app.update();
    }

    #[test]
    fn skill_gated_topics_hide_below_the_confirmed_rank_and_reveal_on_commit() {
        use plutonian_game::skills::SkillRanks;

        let (mut app, alpha) = skill_gate_app();

        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("route"),
            "hidden gated topics are never the opening selection"
        );
        assert_skill_gated_topics_hidden(&mut app);

        // A stale pointer choice for the hidden quest topic, and a forced
        // keyboard selection of the hidden text topic, invoke nothing.
        stale_quest_choice(&mut app);
        assert!(app.world().resource::<Dialogue>().text().is_none());
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .is_complete(TOVANS_MYCELIUM)
        );
        assert_eq!(app.world().actor_data::<Scrip>().get(), 0);

        app.world_mut()
            .resource_mut::<Dialogue>()
            .select_topic(Some("secret".to_owned()));
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<Dialogue>().text().is_none());
        assert!(app.world().resource::<Dialogue>().is_open());

        // Keyboard navigation cycles only between the visible topic and Goodbye.
        app.world_mut()
            .resource_mut::<Dialogue>()
            .select_topic(Some("route".to_owned()));
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::ArrowDown);
        assert_eq!(app.world().resource::<Dialogue>().selected_topic(), None);
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("route")
        );

        // A committed lower rank still hides both gated topics.
        set_confirmed_skills(&mut app, SkillRanks::default().with_rank(alpha, 1));
        assert_skill_gated_topics_hidden(&mut app);

        // Proposing the second rank in a rest draft changes nothing: only a
        // commit writes confirmed ranks for dialogue to read.
        let (draft, proposed) = proposed_second_alpha_rank(alpha);
        stage_open_draft(&mut app, draft);
        app.update();
        assert_skill_gated_topics_hidden(&mut app);

        // Committing the proposed ranks reveals both topics mid-conversation.
        set_confirmed_skills(&mut app, proposed);
        assert!(
            label_is_shown(&mut app, SECRET_LABEL) && label_is_shown(&mut app, QUEST_LABEL),
            "the confirmed minimum rank reveals gated topics"
        );

        // Keyboard selection reaches the text topic and reads its reply.
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::ArrowUp);
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("secret")
        );
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<Dialogue>().text(), Some(SECRET_TEXT));
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<Dialogue>().text().is_none());

        // Pointer selection accepts the quest solution exactly once.
        let button =
            labelled_topic_button(&mut app, QUEST_LABEL).expect("the revealed quest topic renders");
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(button));
        app.update();
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some(SOLUTION_TEXT)
        );
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(TOVANS_MYCELIUM)
        );
        let sale = item_prices(
            plutonian_game::content::test_items(),
            ItemKind::Mycelium,
            *app.world()
                .actor_data::<plutonian_game::attributes::PriceMultiplier>(),
        )
        .expect("Mycelium is tradable")
        .sell;
        assert_eq!(app.world().actor_data::<Scrip>().get(), sale);
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<Dialogue>().text().is_none());
        assert!(
            !label_is_shown(&mut app, QUEST_LABEL),
            "the completed solution topic disappears"
        );

        stale_quest_choice(&mut app);
        assert!(app.world().resource::<Dialogue>().text().is_none());
        assert_eq!(
            app.world().actor_data::<Scrip>().get(),
            sale,
            "a stale repeat must not invoke the reply again"
        );

        // Loading an earlier build hides the text topic again.
        set_confirmed_skills(&mut app, SkillRanks::default().with_rank(alpha, 1));
        assert_skill_gated_topics_hidden(&mut app);

        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<Dialogue>().is_open());
    }

    #[test]
    fn skill_inspect_hides_below_the_confirmed_rank_and_yields_to_the_default_action() {
        use plutonian_game::skills::{HasSkill, SkillRanks};

        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(DialogueUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        let alpha = ContentId::new(ALPHA);
        let site = SkillInspect {
            area: AreaId::NivalisBasin,
            height: 0.0,
            label: "Inspect the crate",
            requires: HasSkill {
                id: alpha,
                minimum_rank: 2,
            },
            notice: NoticeId::BeaconSocketEmpty,
        };
        let chest = app
            .world_mut()
            .spawn((ChestId::Lamp, site, Transform::from_xyz(0.0, 0.0, -2.0)))
            .id();
        let nearby = |app: &App| app.world().resource::<Nearby>().0;
        let default = Some((chest, InteractionTarget::Chest(ChestId::Lamp)));
        let inspect = Some((chest, InteractionTarget::Inspect));
        // A stale prompt cannot survive an ordinary update, because
        // `find_target` recomputes `Nearby` first, so drive `interact`
        // directly with the forced prompt: the execution recheck it shares
        // with the offering side must still refuse it.
        let force_stale_inspect = |app: &mut App| {
            app.world_mut().resource_mut::<Nearby>().0 = inspect;
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyE);
            run_interact_once(app.world_mut());
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            assert!(
                app.world().resource::<Dialogue>().text().is_none(),
                "a stale inspect request must show no clue"
            );
            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Playing,
                "a stale inspect request must not reach the default action"
            );
            assert_eq!(app.world().resource::<ActiveChest>().0, None);
        };

        // Without the rank the default action is offered, and a stale inspect
        // request cannot be forced through execution.
        settle(&mut app);
        assert_eq!(nearby(&app), default);
        force_stale_inspect(&mut app);

        // A committed lower rank and a draft proposing the qualifying rank
        // change nothing: only confirmed ranks are read.
        set_confirmed_skills(&mut app, SkillRanks::default().with_rank(alpha, 1));
        assert_eq!(nearby(&app), default);
        let proposed = stage_draft_and_assert_still_hidden(&mut app, alpha, default);

        // Committing the qualifying rank offers the inspection instead.
        set_confirmed_skills(&mut app, proposed.clone());
        assert_eq!(nearby(&app), inspect);
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert!(
            app.world().resource::<Dialogue>().text().is_none(),
            "Menu Action alone must not execute a world inspection"
        );
        assert_eq!(nearby(&app), inspect);

        // Ordinary reach rules apply: out of range and behind a wall the
        // inspection is not offered, and returning restores it.
        app.world_mut()
            .get_mut::<Transform>(chest)
            .expect("chest position")
            .translation
            .z = -(INTERACT_RANGE + 2.0);
        settle(&mut app);
        assert_eq!(nearby(&app), None);
        app.world_mut()
            .get_mut::<Transform>(chest)
            .expect("chest position")
            .translation
            .z = -2.0;
        settle(&mut app);
        assert_eq!(nearby(&app), inspect);
        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(3.0, 3.0, 0.2),
                Transform::from_xyz(0.0, 0.0, -1.0),
            ))
            .id();
        settle(&mut app);
        assert_eq!(nearby(&app), None, "a wall hides the inspection");
        app.world_mut().despawn(wall);
        settle(&mut app);
        assert_eq!(nearby(&app), inspect);

        // Ordinary Area rules apply: a site authored for another Area hides
        // the inspection while the default remains.
        app.world_mut()
            .get_mut::<SkillInspect>(chest)
            .expect("the inspection site")
            .area = AreaId::OldRelay;
        settle(&mut app);
        assert_eq!(nearby(&app), default);
        app.world_mut()
            .get_mut::<SkillInspect>(chest)
            .expect("the inspection site")
            .area = AreaId::NivalisBasin;
        settle(&mut app);
        assert_eq!(nearby(&app), inspect);

        // Losing eligibility, as on loading an earlier checkpoint, hides the
        // inspection and a stale request still cannot force it.
        set_confirmed_skills(&mut app, SkillRanks::default().with_rank(alpha, 1));
        assert_eq!(nearby(&app), default);
        force_stale_inspect(&mut app);
        set_confirmed_skills(&mut app, proposed);
        assert_eq!(nearby(&app), inspect);

        // Pointer input through a mouse Interact binding executes the same
        // inspection as the keyboard, records no quest progress, and is
        // consumed so the default action resumes.
        app.world_mut()
            .resource_mut::<Keybinds>()
            .assign(
                Control::Interact,
                KeybindSlot::Secondary,
                Binding::Mouse(MouseButton::Middle),
            )
            .expect("the pointer binding assigns");
        let journal_revision = app.world().resource::<QuestJournal>().revision();
        let batteries = app
            .world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery);
        plutonian_game::interaction::test_support::press_pointer(&mut app);
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some(
                app.world()
                    .resource::<DialogueCatalog>()
                    .notice_text(NoticeId::BeaconSocketEmpty)
            )
        );
        assert_eq!(
            app.world().resource::<QuestJournal>().revision(),
            journal_revision,
            "inspecting records no quest progress"
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            batteries,
            "inspecting grants no items"
        );
        assert!(app.world().get::<SkillInspect>(chest).is_none());
        plutonian_game::interaction::test_support::press_interact(&mut app);
        settle(&mut app);
        assert_eq!(nearby(&app), default);

        // Repeating the inspection cannot be forced, and the default action
        // then opens the chest through the keyboard as before.
        force_stale_inspect(&mut app);
        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(app.world().resource::<ActiveChest>().0, Some(chest));
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Storage
        );
    }

    #[test]
    fn a_catalogue_only_speaker_repeats_replies_through_mouse_and_keyboard() {
        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(DialogueUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        let catalog: DialogueCatalog = ron::from_str(
            r#"(profiles: [
        (id: "nemi", name: "Traveller", topics: [
            (id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps.")),
        ]),
    ])"#,
        )
        .expect("the traveller profile must parse");
        let world = app.world_mut();
        world.insert_resource(catalog);
        world.spawn((
            Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.35),
            Transform::from_xyz(0.0, 0.0, -2.0),
        ));

        plutonian_game::interaction::test_support::press_interact(&mut app);
        let world = app.world_mut();
        let button = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| (text.0 == "Ask about the route").then_some(parent.parent()))
            .expect("the authored topic must render as a button");
        app.update();
        let world = app.world_mut();
        assert!(
            world.get_entity(button).is_ok(),
            "an idle topic list must preserve its buttons between mouse press and release"
        );
        world.trigger(plutonian_game::interaction::pointer_click(button));
        app.update();
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some("Follow the blue lamps.")
        );
        plutonian_game::interaction::test_support::press_interact(&mut app);
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some("Follow the blue lamps.")
        );
        plutonian_game::interaction::test_support::press_interact(&mut app);
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::KeyS);
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects_fact(plutonian_game::quest::TALKED_TO_NEMI)
        );
    }

    #[test]
    fn dialogue_panel_persists_through_hover_click_reply_continue_and_goodbye() {
        use bevy::picking::hover::PickingInteraction;

        fn panel_state(
            app: &mut App,
        ) -> (
            Entity,
            Entity,
            Vec<(Entity, plutonian_game::dialogue::Choice)>,
        ) {
            let world = app.world_mut();
            let panel = {
                let mut panels = world.query_filtered::<Entity, With<crate::dialogue_ui::Panel>>();
                panels.single(world).expect("the dialogue panel is showing")
            };
            let pane = {
                let mut panes =
                    world.query_filtered::<Entity, With<crate::dialogue_ui::ScrollPane>>();
                panes.single(world).expect("the scroll pane is showing")
            };
            let mut buttons = world.query::<(Entity, &crate::dialogue_ui::ButtonChoice)>();
            let mut buttons: Vec<(Entity, plutonian_game::dialogue::Choice)> = buttons
                .iter(world)
                .map(|(entity, choice)| (entity, choice.choice.clone()))
                .collect();
            buttons.sort_by_key(|(entity, _)| entity.to_bits());
            (panel, pane, buttons)
        }

        fn choice_names(buttons: &[(Entity, plutonian_game::dialogue::Choice)]) -> Vec<String> {
            let mut names: Vec<String> = buttons
                .iter()
                .map(|(_, choice)| format!("{choice:?}"))
                .collect();
            names.sort();
            names
        }

        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(DialogueUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert!(
            app.world().resource::<Dialogue>().is_open(),
            "interacting must open the conversation"
        );
        assert!(app.world().resource::<Dialogue>().text().is_none());
        let (panel, pane, buttons) = panel_state(&mut app);
        let topic = plutonian_game::dialogue::Choice::Topic("about_nemi".into());
        let (topic_entity, _) = buttons
            .iter()
            .find(|(_, choice)| *choice == topic)
            .map(|(entity, choice)| (*entity, choice.clone()))
            .expect("the about-Nemi topic must be offered");
        let initial_choices = choice_names(&buttons);

        // Hover the topic: the highlight follows, and neither the panel,
        // the scroll pane, nor any button entity changes.
        app.world_mut()
            .entity_mut(topic_entity)
            .insert(PickingInteraction::Hovered);
        crate::menu_ui::move_pointer(&mut app, topic_entity);
        app.update();
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("about_nemi")
        );
        assert_eq!(
            app.world()
                .get::<BackgroundColor>(topic_entity)
                .map(|c| c.0),
            Some(crate::menu_ui::SELECTED),
            "the hovered topic must be highlighted"
        );
        assert_eq!(panel_state(&mut app), (panel, pane, buttons.clone()));

        // Press in one update: nothing is chosen yet.
        *app.world_mut()
            .get_mut::<PickingInteraction>(topic_entity)
            .expect("the topic interaction") = PickingInteraction::Pressed;
        app.update();
        assert!(
            app.world().resource::<Dialogue>().text().is_none(),
            "a press without a release must not choose the topic yet"
        );
        assert_eq!(panel_state(&mut app), (panel, pane, buttons.clone()));

        // Release in the next update: the click lands on the same entity,
        // the reply appears, and the panel and scroll pane persist onto it.
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(topic_entity));
        app.update();
        app.update();
        assert!(
            app.world().resource::<Dialogue>().text().is_some(),
            "the release must choose the hovered topic and show its reply"
        );
        let (reply_panel, reply_pane, reply_buttons) = panel_state(&mut app);
        assert_eq!((reply_panel, reply_pane), (panel, pane));
        let (continue_entity, _) = reply_buttons
            .iter()
            .find(|(_, choice)| *choice == plutonian_game::dialogue::Choice::Continue)
            .map(|(entity, choice)| (*entity, choice.clone()))
            .expect("the reply must offer Continue");

        // Continue returns to a fresh topics page on the same panel.
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(continue_entity));
        app.update();
        app.update();
        assert!(app.world().resource::<Dialogue>().text().is_none());
        let (topics_panel, topics_pane, topic_buttons) = panel_state(&mut app);
        assert_eq!((topics_panel, topics_pane), (panel, pane));
        assert_eq!(choice_names(&topic_buttons), initial_choices);

        // Goodbye closes the dialogue and despawns the panel.
        let (goodbye_entity, _) = topic_buttons
            .iter()
            .find(|(_, choice)| *choice == plutonian_game::dialogue::Choice::Goodbye)
            .map(|(entity, choice)| (*entity, choice.clone()))
            .expect("the topics must offer Goodbye");
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(goodbye_entity));
        app.update();
        app.update();
        assert!(!app.world().resource::<Dialogue>().is_open());
        let mut panels = app
            .world_mut()
            .query_filtered::<Entity, With<crate::dialogue_ui::Panel>>();
        assert!(
            panels.single(app.world()).is_err(),
            "closing the dialogue must despawn the panel"
        );
    }
}
