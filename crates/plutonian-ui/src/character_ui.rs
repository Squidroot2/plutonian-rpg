//! The Character tab: the read-only Attributes and Skills subtabs and the skill tree.
use crate::{
    menu_ui::{
        BUTTON, PANEL, SELECTED, button, column, menu_direction, modal_overlay, scroll_pane,
        set_display,
    },
    mono_text_style,
    orbit_ui::{OrbitView, OrbitViewData, navigate_orbit_views, spawn_orbit_view},
    text_style,
};
use bevy::prelude::*;
use plutonian_game::{
    attributes::{AttributeId, AttributeRanks, AttributeUpdates, MAX_RANK, all_attributes_capped},
    combat::Dead,
    content::Skills,
    controls::{Control, Keybinds, binding_labels},
    experience::{Experience, ExperienceUpdates},
    level::Level,
    order::OrderRank,
    player::{CharacterProgress, Player},
    player_menu::{MenuTab, PlayerMenu},
    save::SessionReset,
    skills::SkillRanks,
};
use strum::VariantArray;

pub struct CharacterUiPlugin;

impl Plugin for CharacterUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CharacterSubtab>()
            .init_resource::<SkillTreeOpen>()
            .add_observer(reset_on_session_reset)
            .add_systems(
                Update,
                (
                    navigate_character
                        .after(navigate_orbit_views)
                        .run_if(|menu: Res<PlayerMenu>| menu.accepts(MenuTab::Character)),
                    refresh_character
                        .after(AttributeUpdates)
                        .after(ExperienceUpdates),
                    sync_character_details.after(refresh_character),
                    reset_character_subtab.before(navigate_character),
                    // After graph navigation, so the key that opens the
                    // Skills subtab never also moves the graph selection.
                    (
                        sync_character_subtab,
                        sync_learned_skills,
                        sync_character_orbit,
                    )
                        .after(navigate_character)
                        .after(navigate_orbit_views),
                ),
            );
    }
}

const ATTRIBUTE_NAME_WIDTH_PX: f32 = 128.0;
const ATTRIBUTE_RANK_WIDTH_PX: f32 = 40.0;
/// Largest size of the skill tree overlay, which otherwise fills the window.
const SKILL_TREE_MAX_WIDTH_PX: f32 = 1920.0;
const SKILL_TREE_MAX_HEIGHT_PX: f32 = 1200.0;
/// Distance one Menu Up or Menu Down press scrolls a Character subtab.
const CHARACTER_SCROLL_STEP_PX: f32 = 48.0;

const TABLE_BORDER_COLOR: Color = Color::srgba(0.50, 0.65, 0.78, 0.20);

#[derive(Component)]
enum CharacterText {
    Name,
    Progress,
    AttributeBalance,
    SkillBalance,
    Background,
    /// Laid out only once the player has joined The Order.
    OrderStanding,
    AttributeName(AttributeId),
    AttributeRank(AttributeId),
}

#[derive(Component)]
struct AttributeDetails(AttributeId);

/// The Order standing row, hidden for non-members.
#[derive(Component)]
struct OrderStandingRow;

/// Which half of the Character tab is showing.
/// The tab always opens on [`CharacterSubtab::Attributes`].
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub enum CharacterSubtab {
    #[default]
    Attributes,
    Skills,
}

impl CharacterSubtab {
    fn label(self) -> &'static str {
        match self {
            Self::Attributes => "Attributes",
            Self::Skills => "Skills",
        }
    }
}

/// Marks a subtab's button in the Character tab's subtab bar.
#[derive(Component)]
struct CharacterSubtabButton(CharacterSubtab);

/// Marks a subtab's body; only the current [`CharacterSubtab`]'s is laid out.
#[derive(Component)]
pub struct CharacterPane(pub CharacterSubtab);

/// Whether the full-screen skill tree is open over the Skills subtab.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub struct SkillTreeOpen(pub bool);

/// Root of the full-screen skill tree overlay.
#[derive(Component)]
struct SkillTreeScreen;

/// Holds one row per learned skill on the Skills subtab.
#[derive(Component)]
struct LearnedSkillList;

/// Opens (`true`) or closes (`false`) the skill tree when clicked.
#[derive(Component)]
struct SkillTreeButton(bool);

/// Marks the skill tree's graph view, so the sync
/// below updates only that view and never a second embed's draft data.
#[derive(Component)]
pub struct CharacterOrbit;

/// The banked attribute-point balance as a label, with singular grammar.
pub(crate) fn unspent_points_label(unspent: u32) -> String {
    if unspent == 1 {
        "1 unspent point".to_string()
    } else {
        format!("{unspent} unspent points")
    }
}

/// The banked skill-point balance as a label, with singular grammar. The
/// balance is the stored pool in `CharacterProgress`.
pub fn unspent_skill_points_label(unspent: u32) -> String {
    if unspent == 1 {
        "1 unspent skill point".to_string()
    } else {
        format!("{unspent} unspent skill points")
    }
}

/// A subtab's banked balance, shown even at zero. While points are banked it
/// adds where to spend them, or why they cannot be spent when `capped`.
/// Ordinary gameplay feedback, never tutorial-gated.
fn balance_line(label: String, unspent: u32, capped: bool) -> String {
    if unspent == 0 {
        label
    } else if capped {
        format!("{label} banked — all attributes are at maximum rank ({MAX_RANK})")
    } else {
        format!("{label} banked — rest at a bed to spend them")
    }
}

/// Read-only text for one attribute: what it governs, its confirmed
/// effects, and the effects of its next rank. A capped attribute explains
/// the cap instead of a preview. Computing the preview never mutates the
/// ranks it reads.
fn describe_attribute(ranks: &AttributeRanks, id: AttributeId) -> String {
    let rank = ranks.rank(id);
    let next = if rank >= MAX_RANK {
        format!("Maximum rank ({MAX_RANK}) — cannot increase further")
    } else {
        let next = ranks.clone().with_rank(id, rank + 1);
        format!("Next rank: {}", next.effects().describe(id))
    };
    format!(
        "{}\n{}\n{}",
        id.purpose(),
        ranks.effects().describe(id),
        next
    )
}

/// The Character tab's keyboard controls. Menu Up / Menu Down scroll the
/// current subtab, Menu Left / Menu Right switch subtabs, and Menu Action on
/// Skills opens the skill tree. In the tree every direction belongs to the
/// graph, and Menu Action closes it.
fn navigate_character(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    mut subtab: ResMut<CharacterSubtab>,
    mut tree: ResMut<SkillTreeOpen>,
    mut panes: Query<(&CharacterPane, &ComputedNode, &mut ScrollPosition)>,
) {
    let action = bindings.just_pressed(Control::MenuAction, &keys);
    if tree.0 {
        if action {
            tree.0 = false;
        }
        return;
    }
    if bindings.just_pressed(Control::MenuLeft, &keys)
        || bindings.just_pressed(Control::MenuRight, &keys)
    {
        *subtab = match *subtab {
            CharacterSubtab::Attributes => CharacterSubtab::Skills,
            CharacterSubtab::Skills => CharacterSubtab::Attributes,
        };
        return;
    }
    if action && *subtab == CharacterSubtab::Skills {
        tree.0 = true;
        return;
    }
    let step = match menu_direction(&bindings, &keys) {
        -1 => -CHARACTER_SCROLL_STEP_PX,
        1 => CHARACTER_SCROLL_STEP_PX,
        _ => return,
    };
    for (pane, computed, mut scroll) in &mut panes {
        if pane.0 == *subtab {
            // Step from the laid-out offset, which is clamped to the content,
            // so presses past the end do not pile up.
            let current = computed.scroll_position.y * computed.inverse_scale_factor();
            scroll.0.y = (current + step).max(0.0);
        }
    }
}

/// A replaced session starts on the Attributes subtab.
fn reset_on_session_reset(_reset: On<SessionReset>, mut subtab: ResMut<CharacterSubtab>) {
    subtab.set_if_neq(CharacterSubtab::default());
}

/// The Character tab always opens on the Attributes subtab, and leaving it
/// closes the skill tree.
fn reset_character_subtab(
    menu: Option<Res<PlayerMenu>>,
    subtab: Option<ResMut<CharacterSubtab>>,
    tree: Option<ResMut<SkillTreeOpen>>,
) {
    let Some(menu) = menu.filter(|menu| menu.is_changed()) else {
        return;
    };
    if let Some(mut tree) = tree
        && !menu.accepts(MenuTab::Character)
    {
        tree.set_if_neq(SkillTreeOpen(false));
    }
    if let Some(mut subtab) = subtab
        && menu.is_on(MenuTab::Character)
    {
        subtab.set_if_neq(CharacterSubtab::Attributes);
    }
}

/// Lay out only the current subtab's pane and highlight its button.
fn sync_character_subtab(
    subtab: Option<Res<CharacterSubtab>>,
    mut panes: Query<(&CharacterPane, &mut Node)>,
    mut buttons: Query<(&CharacterSubtabButton, &mut BackgroundColor)>,
    tree: Option<Res<SkillTreeOpen>>,
    mut screens: Query<&mut Node, (With<SkillTreeScreen>, Without<CharacterPane>)>,
) {
    let open = tree.is_some_and(|tree| tree.0);
    for mut node in &mut screens {
        set_display(&mut node, open);
    }
    let current = subtab.as_deref().copied().unwrap_or_default();
    for (pane, mut node) in &mut panes {
        set_display(&mut node, pane.0 == current);
    }
    for (button, mut background) in &mut buttons {
        background.set_if_neq(BackgroundColor(if button.0 == current {
            SELECTED
        } else {
            BUTTON
        }));
    }
}

/// List the learned skills, rebuilt when the menu or the ranks change.
fn sync_learned_skills(
    mut commands: Commands,
    menu: Res<PlayerMenu>,
    catalog: Option<Res<Skills>>,
    players: Query<Ref<SkillRanks>, With<Player>>,
    lists: Query<Entity, With<LearnedSkillList>>,
) {
    let (Ok(skills), Some(catalog)) = (players.single(), catalog) else {
        return;
    };
    if !menu.is_on(MenuTab::Character) || !(menu.is_changed() || skills.is_changed()) {
        return;
    }
    let learned: Vec<String> = catalog
        .ids()
        .filter_map(|id| {
            let skill = catalog.get(id)?;
            let rank = skills.rank(id);
            let current = skill.ranks.get(usize::from(rank).checked_sub(1)?)?;
            Some(format!(
                "{}  ·  Rank {rank} / {}\n{}",
                skill.name,
                skill.max_rank(),
                current.description
            ))
        })
        .collect();
    for list in &lists {
        commands
            .entity(list)
            .despawn_related::<Children>()
            .with_children(|list| {
                if learned.is_empty() {
                    list.spawn((Text::new("No skills learned yet."), text_style(15.0)));
                }
                for row in &learned {
                    list.spawn((Text::new(row.clone()), text_style(15.0)));
                }
            });
    }
}

fn click_skill_tree_button(
    click: On<PointerClick>,
    buttons: Query<&SkillTreeButton>,
    menu: Option<Res<PlayerMenu>>,
    tree: Option<ResMut<SkillTreeOpen>>,
) {
    if click.button == PointerButton::Primary
        && menu.is_none_or(|menu| menu.accepts(MenuTab::Character))
        && let (Ok(button), Some(mut tree)) = (buttons.get(click.entity), tree)
    {
        tree.set_if_neq(SkillTreeOpen(button.0));
    }
}

fn select_character_subtab(
    click: On<PointerClick>,
    buttons: Query<&CharacterSubtabButton>,
    menu: Option<Res<PlayerMenu>>,
    subtab: Option<ResMut<CharacterSubtab>>,
) {
    if click.button == PointerButton::Primary
        && menu.is_none_or(|menu| menu.accepts(MenuTab::Character))
        && let (Ok(button), Some(mut subtab)) = (buttons.get(click.entity), subtab)
    {
        subtab.set_if_neq(button.0);
    }
}

pub(super) fn spawn_character(page: &mut ChildSpawnerCommands, bindings: &Keybinds) {
    page.spawn(Node {
        width: percent(100),
        ..column()
    })
    .with_children(|page| {
        page.spawn(Node {
            column_gap: px(8),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|bar| {
            for &subtab in CharacterSubtab::VARIANTS {
                bar.spawn((CharacterSubtabButton(subtab), button()))
                    .observe(select_character_subtab)
                    .with_child((
                        Text::new(subtab.label()),
                        text_style(17.0),
                        Pickable::IGNORE,
                    ));
            }
        });
        page.spawn(Node {
            flex_grow: 1.0,
            min_height: px(0),
            ..default()
        })
        .with_children(|body| {
            spawn_attributes_pane(body);
            spawn_skills_pane(body, bindings);
        });
    });
    spawn_skill_tree(&mut page.commands(), bindings);
}

fn spawn_attributes_pane(body: &mut ChildSpawnerCommands) {
    body.spawn((
        scroll_pane(MenuTab::Character, percent(100)),
        CharacterPane(CharacterSubtab::Attributes),
    ))
    .with_children(|pane| {
        pane.spawn((CharacterText::Name, Text::default(), text_style(18.0)));
        pane.spawn((CharacterText::Progress, Text::default(), text_style(18.0)));
        pane.spawn((
            CharacterText::AttributeBalance,
            Text::default(),
            text_style(16.0),
        ));
        pane.spawn((CharacterText::Background, Text::default(), text_style(18.0)));
        pane.spawn((
            CharacterText::OrderStanding,
            OrderStandingRow,
            Text::default(),
            text_style(18.0),
            Node {
                display: Display::None,
                ..default()
            },
        ));
        pane.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                width: percent(100),
                flex_shrink: 0.0,
                margin: UiRect::top(px(8)),
                border: UiRect::all(px(1)),
                ..default()
            },
            BorderColor::all(TABLE_BORDER_COLOR),
        ))
        .with_children(|table| {
            for (index, id) in AttributeId::VARIANTS.iter().enumerate() {
                let bottom_border = if index + 1 < AttributeId::VARIANTS.len() {
                    UiRect::bottom(px(1))
                } else {
                    UiRect::ZERO
                };
                table
                    .spawn((
                        Node {
                            width: percent(100),
                            align_items: AlignItems::Center,
                            column_gap: px(16),
                            padding: UiRect::axes(px(10), px(6)),
                            border: bottom_border,
                            ..default()
                        },
                        BorderColor::all(TABLE_BORDER_COLOR),
                    ))
                    .with_children(|row| {
                        row.spawn((
                            CharacterText::AttributeName(*id),
                            Text::new(id.name()),
                            text_style(15.0),
                            Node {
                                width: px(ATTRIBUTE_NAME_WIDTH_PX),
                                flex_shrink: 0.0,
                                ..default()
                            },
                        ));
                        row.spawn((
                            CharacterText::AttributeRank(*id),
                            Text::default(),
                            mono_text_style(15.0),
                            TextLayout::justify(Justify::Right),
                            Node {
                                width: px(ATTRIBUTE_RANK_WIDTH_PX),
                                flex_shrink: 0.0,
                                ..default()
                            },
                        ));
                        row.spawn((
                            AttributeDetails(*id),
                            Text::new(""),
                            text_style(13.0),
                            Node {
                                flex_grow: 1.0,
                                min_width: px(0),
                                ..default()
                            },
                        ));
                    });
            }
        });
    });
}

fn spawn_skills_pane(body: &mut ChildSpawnerCommands, bindings: &Keybinds) {
    body.spawn((
        scroll_pane(MenuTab::Character, percent(100)),
        CharacterPane(CharacterSubtab::Skills),
    ))
    .with_children(|pane| {
        let action = binding_labels(bindings, Control::MenuAction);
        pane.spawn((
            CharacterText::SkillBalance,
            Text::default(),
            text_style(18.0),
        ));
        pane.spawn(Node {
            justify_content: JustifyContent::FlexStart,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            row.spawn((SkillTreeButton(true), button()))
                .observe(click_skill_tree_button)
                .with_child((
                    Text::new(format!("Open Skill Tree  [{action}]")),
                    text_style(17.0),
                    Pickable::IGNORE,
                ));
        });
        pane.spawn((
            LearnedSkillList,
            Node {
                width: percent(100),
                flex_shrink: 0.0,
                ..column()
            },
        ));
    });
}

/// The full-screen, read-only skill tree, hidden until opened. Its graph is
/// fed from confirmed ranks by `sync_character_orbit`; the placeholder
/// snapshot only covers frames before the first sync. Selecting nodes spends
/// nothing.
fn spawn_skill_tree(commands: &mut Commands, bindings: &Keybinds) {
    let action = binding_labels(bindings, Control::MenuAction);
    commands
        .spawn((SkillTreeScreen, modal_overlay()))
        // Hidden from its first frame; `sync_character_subtab` may not see
        // the entity until the next one.
        .queue_silenced(|mut screen: EntityWorldMut| {
            if let Some(mut node) = screen.get_mut::<Node>() {
                node.display = Display::None;
            }
        })
        .with_children(|overlay| {
            overlay
                .spawn((
                    Node {
                        width: percent(96),
                        max_width: px(SKILL_TREE_MAX_WIDTH_PX),
                        height: percent(94),
                        max_height: px(SKILL_TREE_MAX_HEIGHT_PX),
                        padding: UiRect::all(px(14)),
                        ..column()
                    },
                    BackgroundColor(PANEL),
                ))
                .with_children(|panel| {
                    panel
                        .spawn(Node {
                            justify_content: JustifyContent::FlexEnd,
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|row| {
                            row.spawn((SkillTreeButton(false), button()))
                                .observe(click_skill_tree_button)
                                .with_child((
                                    Text::new(format!("Close  [{action} / Esc]")),
                                    text_style(16.0),
                                    Pickable::IGNORE,
                                ));
                        });
                    panel
                        .spawn(Node {
                            width: percent(100),
                            flex_grow: 1.0,
                            min_height: px(0),
                            ..default()
                        })
                        .with_children(|container| {
                            let root = spawn_orbit_view(
                                container,
                                OrbitView::new(OrbitViewData::read_only(
                                    SkillRanks::default(),
                                    AttributeRanks::default(),
                                    Level::FIRST,
                                    0,
                                )),
                                bindings,
                            );
                            container.commands().entity(root).insert(CharacterOrbit);
                        });
                });
        });
}

/// Write every attribute's details. Runs only while the Character tab is
/// open and only when the ranks or the menu changed, so idle frames format
/// nothing.
fn sync_character_details(
    menu: Option<Res<PlayerMenu>>,
    players: Query<Ref<AttributeRanks>, With<Player>>,
    mut details: Query<(&AttributeDetails, &mut Text)>,
) {
    let Ok(ranks) = players.single() else {
        return;
    };
    if menu
        .as_deref()
        .is_some_and(|menu| !menu.is_on(MenuTab::Character))
        || !(ranks.is_changed() || menu.as_ref().is_some_and(|menu| menu.is_changed()))
    {
        return;
    }
    for (detail, mut text) in &mut details {
        text.set_if_neq(Text::new(describe_attribute(&ranks, detail.0)));
    }
}

fn refresh_character(
    menu: Res<PlayerMenu>,
    players: Query<
        (
            Ref<AttributeRanks>,
            Ref<CharacterProgress>,
            Ref<SkillRanks>,
            Ref<Experience>,
            &plutonian_game::player::PlayerName,
            Option<&plutonian_game::content::BackgroundId>,
            Ref<OrderRank>,
        ),
        (With<Player>, Without<Dead>),
    >,
    backgrounds: Option<Res<plutonian_game::content::Backgrounds>>,
    mut texts: Query<(&CharacterText, &mut Text)>,
    mut order_row: Query<&mut Node, With<OrderStandingRow>>,
) {
    let Ok((ranks, progress, skills, xp, name, background, order_rank)) = players.single() else {
        return;
    };
    if !menu.is_on(MenuTab::Character)
        || !(menu.is_changed()
            || ranks.is_changed()
            || progress.is_changed()
            || skills.is_changed()
            || xp.is_changed()
            || order_rank.is_changed())
    {
        return;
    }
    let skill_unspent = progress.skill_unspent;
    for mut node in &mut order_row {
        set_display(&mut node, order_rank.title().is_some());
    }
    for (label, mut text) in &mut texts {
        let value = match *label {
            CharacterText::Name => name.0.clone(),
            CharacterText::Progress => {
                let experience = Experience::required(progress.level).map_or_else(
                    || "Max level".into(),
                    |required| format!("{} / {required} XP", xp.0),
                );
                format!("Level {} | {experience}", progress.level.get())
            }
            CharacterText::AttributeBalance => balance_line(
                unspent_points_label(progress.unspent),
                progress.unspent,
                all_attributes_capped(&ranks),
            ),
            CharacterText::SkillBalance => balance_line(
                unspent_skill_points_label(skill_unspent),
                skill_unspent,
                false,
            ),
            CharacterText::Background => {
                let profession = background
                    .copied()
                    .map(|id| {
                        backgrounds
                            .as_deref()
                            .map(|catalog| catalog.name(id))
                            .unwrap_or(id.key())
                    })
                    .unwrap_or("—");
                format!("Profession: {profession}")
            }
            CharacterText::OrderStanding => order_rank.title().map_or_else(String::new, |title| {
                format!("The Order of The Creator: {title}")
            }),
            CharacterText::AttributeName(id) => id.name().to_string(),
            CharacterText::AttributeRank(id) => ranks.rank(id).to_string(),
        };
        text.set_if_neq(Text::new(value));
    }
}

/// Feed the skill tree from the player's confirmed level, permanent
/// attributes, and learned ranks. It takes pointer and keyboard input only
/// while open on an accepting Character tab. Writes only current values, so idle frames clone nothing and leave
/// node picking identity untouched. Inspection never spends either balance.
fn sync_character_orbit(
    menu: Res<PlayerMenu>,
    tree: Option<Res<SkillTreeOpen>>,
    players: Query<
        (Ref<AttributeRanks>, Ref<CharacterProgress>, Ref<SkillRanks>),
        (With<Player>, Without<Dead>),
    >,
    mut views: Query<&mut OrbitView, With<CharacterOrbit>>,
) {
    let tree_changed = tree.as_ref().is_some_and(|tree| tree.is_changed());
    let shown = menu.accepts(MenuTab::Character) && tree.is_some_and(|tree| tree.0);
    let input = (shown, shown);
    for mut view in &mut views {
        if view.input() != input {
            view.set_input(input.0, input.1);
        }
    }
    let Ok((ranks, progress, skills)) = players.single() else {
        return;
    };
    if !menu.accepts(MenuTab::Character)
        || !(menu.is_changed()
            || tree_changed
            || ranks.is_changed()
            || progress.is_changed()
            || skills.is_changed())
    {
        return;
    }
    let data = OrbitViewData::read_only(
        (*skills).clone(),
        (*ranks).clone(),
        progress.level,
        progress.skill_unspent,
    );
    for mut view in &mut views {
        if view.data() != &data {
            view.set_data(data.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;
    use plutonian_game::{GameState, attributes::AttributesPlugin, content::BackgroundId};

    /// The Character tab shows the saved profession from the backgrounds catalog.
    #[test]
    fn character_tab_shows_the_chosen_profession() {
        use bevy::ecs::system::RunSystemOnce;
        use plutonian_game::{
            content::test_backgrounds, player::PlayerName, player_menu::PlayerMenu,
        };

        for (background, expected) in [
            (Some(BackgroundId::Guard), "Profession: Guard"),
            (None, "Profession: —"),
        ] {
            let mut app = App::new();
            app.add_plugins((
                MinimalPlugins,
                StatesPlugin,
                AttributesPlugin,
                CharacterUiPlugin,
            ))
            .insert_state(GameState::Playing)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .insert_resource(test_backgrounds())
            .init_resource::<PlayerMenu>();
            let world = app.world_mut();
            world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
            let mut player = world.spawn((
                Player::default(),
                PlayerName("Smoke".into()),
                CharacterProgress::default(),
            ));
            if let Some(id) = background {
                player.insert(id);
            }
            world
                .run_system_once(|mut commands: Commands| {
                    commands
                        .spawn(Node::default())
                        .with_children(|page| spawn_character(page, &Keybinds::default()));
                })
                .expect("spawn the Character tab");
            app.update();
            let mut texts = app.world_mut().query::<&Text>();
            let shown: Vec<String> = texts.iter(app.world()).map(|text| text.0.clone()).collect();
            assert!(
                shown.iter().any(|text| text == expected),
                "the Character tab must show {expected}, got {shown:?}"
            );
        }
    }

    /// The Order row is laid out for members only, and follows a promotion
    /// made while the tab is open.
    #[test]
    fn character_tab_shows_order_standing_only_once_joined() {
        use bevy::ecs::system::RunSystemOnce;
        use plutonian_game::{player::PlayerName, player_menu::PlayerMenu};

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            AttributesPlugin,
            CharacterUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Keybinds>()
        .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((Player::default(), PlayerName("Smoke".into())))
            .id();
        world
            .run_system_once(|mut commands: Commands| {
                commands
                    .spawn(Node::default())
                    .with_children(|page| spawn_character(page, &Keybinds::default()));
            })
            .expect("spawn the Character tab");

        for rank in [OrderRank::None, OrderRank::Novice] {
            app.world_mut().entity_mut(player).insert(rank);
            app.update();
            let mut rows = app.world_mut().query::<(&CharacterText, &Text, &Node)>();
            let (_, text, node) = rows
                .iter(app.world())
                .find(|(label, ..)| matches!(label, CharacterText::OrderStanding))
                .expect("the Order row exists");
            assert_eq!(node.display != Display::None, rank.title().is_some());
            assert_eq!(
                rank.title().is_some_and(|title| text.0.contains(title)),
                rank.title().is_some()
            );
        }
    }

    /// Points are spent only at a bed: the Character tab shows the banked
    /// balance and offers no spend control.
    #[test]
    fn character_tab_shows_banked_points_without_a_spend_control() {
        use bevy::ecs::system::RunSystemOnce;
        use plutonian_game::{player::PlayerName, player_menu::PlayerMenu};

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            AttributesPlugin,
            CharacterUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Keybinds>()
        .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                PlayerName("Smoke".into()),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 3,
                    skill_unspent: 1,
                    granted_skill_points: 0,
                },
            ))
            .id();
        world
            .run_system_once(|mut commands: Commands| {
                commands
                    .spawn(Node::default())
                    .with_children(|page| spawn_character(page, &Keybinds::default()));
            })
            .expect("spawn the Character tab");
        app.update();
        let mut texts = app.world_mut().query::<&Text>();
        let shown: Vec<String> = texts.iter(app.world()).map(|text| text.0.clone()).collect();
        assert!(
            shown.iter().any(|text| text.contains("3 unspent points")),
            "the Character tab must show the banked attribute balance, got {shown:?}"
        );
        assert!(
            shown
                .iter()
                .any(|text| text.starts_with("1 unspent skill point")),
            "the Character tab must show the banked skill balance separately, got {shown:?}"
        );
        let world = app.world();
        assert_eq!(
            world.get::<AttributeRanks>(player),
            Some(&AttributeRanks::default())
        );
        assert_eq!(
            world
                .get::<CharacterProgress>(player)
                .expect("progress")
                .unspent,
            3
        );
    }

    #[test]
    fn session_reset_restores_attributes_subtab() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        plutonian_game::test_app::add_session_reset_resources(&mut app);
        app.add_plugins(CharacterUiPlugin);
        {
            let world = app.world_mut();
            *world.resource_mut::<CharacterSubtab>() = CharacterSubtab::Skills;
            assert_eq!(
                *world.resource::<CharacterSubtab>(),
                CharacterSubtab::Skills
            );
        }
        // No app update intervenes: the reset completes when it returns.
        plutonian_game::save::reset_session(app.world_mut());
        assert_eq!(
            *app.world().resource::<CharacterSubtab>(),
            CharacterSubtab::Attributes,
            "Character subtab carried over"
        );
    }

    fn character_ui_test_app(
        unspent: u32,
        ranks: AttributeRanks,
        skills: SkillRanks,
    ) -> (App, Entity) {
        use bevy::ecs::system::RunSystemOnce;
        use plutonian_game::{content::test_backgrounds, player::PlayerName};

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            AttributesPlugin,
            CharacterUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Keybinds>()
        .insert_resource(test_backgrounds())
        .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        // Level 2 earned one skill point; the pool banks what the fixture's
        // ranks did not spend.
        let skill_unspent = 1u32.saturating_sub(skills.spent_points());
        let player = world
            .spawn((
                Player::default(),
                PlayerName("Smoke".into()),
                ranks,
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent,
                    skill_unspent,
                    granted_skill_points: 0,
                },
            ))
            .id();
        world.entity_mut(player).insert(skills);
        world
            .run_system_once(|mut commands: Commands| {
                commands
                    .spawn(Node::default())
                    .with_children(|page| spawn_character(page, &Keybinds::default()));
            })
            .expect("spawn the Character tab");
        app.update();
        (app, player)
    }

    #[test]
    fn character_tab_renders_attribute_names_and_ranks_in_separate_columns() {
        let ranks = AttributeRanks::default().with_rank(AttributeId::Vitality, 14);
        let (mut app, _) = character_ui_test_app(1, ranks.clone(), SkillRanks::default());

        let mut names = app
            .world_mut()
            .query::<(&CharacterText, &Text, &TextLayout)>();
        for id in AttributeId::VARIANTS {
            let name_found = names.iter(app.world()).any(|(label, text, _)| {
                matches!(*label, CharacterText::AttributeName(entry) if entry == *id)
                    && text.0 == id.name()
            });
            assert!(name_found, "missing AttributeName cell for {}", id.name());

            let rank_found = names.iter(app.world()).any(|(label, text, layout)| {
                matches!(*label, CharacterText::AttributeRank(entry) if entry == *id)
                    && text.0 == ranks.rank(*id).to_string()
                    && layout.justify == Justify::Right
            });
            assert!(
                rank_found,
                "missing right-aligned AttributeRank cell for {}",
                id.name()
            );
        }
    }

    fn attribute_details(app: &mut App, id: AttributeId) -> String {
        app.world_mut()
            .query::<(&AttributeDetails, &Text)>()
            .iter(app.world())
            .find(|(detail, _)| detail.0 == id)
            .map(|(_, text)| text.0.clone())
            .expect("each attribute has a details node")
    }

    fn balance_text(app: &mut App, subtab: CharacterSubtab) -> String {
        app.world_mut()
            .query::<(&CharacterText, &Text)>()
            .iter(app.world())
            .find(|(label, _)| {
                matches!(
                    (subtab, *label),
                    (CharacterSubtab::Attributes, CharacterText::AttributeBalance)
                        | (CharacterSubtab::Skills, CharacterText::SkillBalance)
                )
            })
            .map(|(_, text)| text.0.clone())
            .expect("each subtab has a balance line")
    }

    /// Each subtab always shows its banked balance, directs to a bed only
    /// while points can still be spent, and explains a capped attribute
    /// balance instead of prompting a useless rest. At the helper's level 2
    /// the skill balance is one minus any rank learned in the row.
    #[test]
    fn character_tab_reminder_tracks_the_banked_balance() {
        use crate::tutorial::TutorialTips;
        use plutonian_game::content::ContentId;

        let footwork = SkillRanks::default().with_rank(ContentId::new("footwork"), 1);
        let capped = AttributeRanks::from_array([MAX_RANK; AttributeId::VARIANTS.len()]);
        for (unspent, ranks, skills, is_capped) in [
            (0, AttributeRanks::default(), footwork.clone(), false),
            (1, AttributeRanks::default(), SkillRanks::default(), false),
            (3, capped, footwork, true),
        ] {
            let skill_unspent = 1 - skills.spent_points();
            let (mut app, _) = character_ui_test_app(unspent, ranks, skills);
            // The reminder is ordinary feedback: disabling tutorial popups
            // must never hide it.
            app.world_mut().insert_resource(TutorialTips::default());
            app.world_mut()
                .resource_mut::<TutorialTips>()
                .set_enabled(false);
            app.update();
            for (subtab, label, points, capped) in [
                (
                    CharacterSubtab::Attributes,
                    unspent_points_label(unspent),
                    unspent,
                    is_capped,
                ),
                (
                    CharacterSubtab::Skills,
                    unspent_skill_points_label(skill_unspent),
                    skill_unspent,
                    false,
                ),
            ] {
                let line = balance_text(&mut app, subtab);
                assert!(line.contains(&label), "must show {label}, got {line:?}");
                assert_eq!(
                    line.contains("bed"),
                    points > 0 && !capped,
                    "unexpected bed direction in {line:?}"
                );
                assert_eq!(
                    line.contains("maximum rank"),
                    points > 0 && capped,
                    "only a banked capped balance explains the cap, got {line:?}"
                );
            }
        }
    }

    /// Every attribute shows its purpose, confirmed effects and next-rank
    /// preview, a capped attribute explains the cap, and showing any of it
    /// leaves live ranks and the balance untouched.
    #[test]
    fn character_details_preview_next_rank_and_explain_capped_ranks() {
        let adjusted = AttributeRanks::default().with_rank(AttributeId::Vitality, 14);
        let (mut app, player) = character_ui_test_app(3, adjusted.clone(), SkillRanks::default());
        for &id in AttributeId::VARIANTS {
            let text = attribute_details(&mut app, id);
            let next = adjusted.clone().with_rank(id, adjusted.rank(id) + 1);
            assert!(
                text.contains(id.purpose())
                    && text.contains(&adjusted.effects().describe(id))
                    && text.contains(&format!("Next rank: {}", next.effects().describe(id))),
                "details must explain, confirm and preview {}, got {text:?}",
                id.name()
            );
        }
        let world = app.world();
        assert_eq!(
            world.get::<AttributeRanks>(player).expect("ranks"),
            &adjusted
        );
        assert_eq!(
            world
                .get::<CharacterProgress>(player)
                .expect("progress")
                .unspent,
            3
        );

        let capped = AttributeRanks::from_array([MAX_RANK; AttributeId::VARIANTS.len()]);
        let (mut app, _) = character_ui_test_app(3, capped, SkillRanks::default());
        let text = attribute_details(&mut app, AttributeId::Vitality);
        assert!(
            text.contains("Maximum rank"),
            "capped details must explain the cap, got {text:?}"
        );
        assert!(
            !text.contains("Next rank:"),
            "capped details must not preview a rank, got {text:?}"
        );
    }

    /// Character-tab app with the embedded Orbit laid out at fixed sizes
    /// so the headless rebuild draws its nodes, opened on Character with
    /// one confirmed-rank checkpoint loaded.
    fn character_orbit_test_app(
        confirmed: SkillRanks,
        level: Level,
        unspent: u32,
    ) -> (App, Entity, Entity) {
        use crate::{
            menu_ui::PlayerMenuPlugin,
            orbit_ui::{OrbitGraphCanvas, OrbitUiPlugin, OrbitView},
        };
        use bevy::{ecs::system::RunSystemOnce, input::mouse::AccumulatedMouseScroll};
        use plutonian_game::{content::test_skills, player::PlayerName, player_menu::PlayerMenu};

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            PlayerMenuPlugin,
            AttributesPlugin,
            CharacterUiPlugin,
            OrbitUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Keybinds>()
        .init_resource::<AccumulatedMouseScroll>()
        .insert_resource(test_skills().clone());
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let skill_unspent = plutonian_game::skills::earned_skill_points(level)
            .saturating_sub(confirmed.spent_points());
        let player = world
            .spawn((
                Player::default(),
                PlayerName("Smoke".into()),
                CharacterProgress {
                    level,
                    unspent,
                    skill_unspent,
                    granted_skill_points: 0,
                },
            ))
            .id();
        world.entity_mut(player).insert(confirmed);
        world
            .run_system_once(|mut commands: Commands| {
                commands
                    .spawn(Node::default())
                    .with_children(|page| spawn_character(page, &Keybinds::default()));
            })
            .expect("spawn the Character tab");
        let view_entity = app
            .world_mut()
            .query::<(Entity, &OrbitView)>()
            .single(app.world())
            .expect("one embedded Orbit view")
            .0;
        let canvas = app
            .world_mut()
            .query::<(Entity, &OrbitGraphCanvas)>()
            .single(app.world())
            .expect("one Orbit canvas")
            .0;
        for (entity, size) in [
            (view_entity, Vec2::new(1000.0, 600.0)),
            (canvas, Vec2::new(560.0, 500.0)),
        ] {
            app.world_mut().entity_mut(entity).insert(ComputedNode {
                size,
                inverse_scale_factor: 1.0,
                ..default()
            });
        }
        app.update();
        app.update();
        (app, player, view_entity)
    }

    /// The embedded Orbit inspects perks by pointer and by keyboard
    /// without spending either balance, and after leaving and reopening
    /// — and after a checkpoint reload swaps the confirmed ranks — its
    /// rank indicators again agree with the confirmed build.
    #[test]
    fn embedded_orbit_inspection_never_spends_and_restores_checkpoint_indicators() {
        use crate::orbit_ui::{
            OrbitNodeButton, OrbitNodeState, OrbitNodeVisualState, OrbitTarget, OrbitView,
            OrbitViewData,
        };
        use plutonian_game::{
            content::ContentId, interaction::pointer_click, player_menu::PlayerMenu,
        };

        fn press(app: &mut App, key: KeyCode) {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
        }
        fn node_entity(app: &mut App, target: OrbitTarget) -> Entity {
            app.world_mut()
                .query::<(Entity, &OrbitNodeButton)>()
                .iter(app.world())
                .find(|(_, button)| button.target == target)
                .map(|(entity, _)| entity)
                .expect("orbit node is rendered")
        }
        fn node_state(app: &mut App, target: OrbitTarget) -> OrbitNodeState {
            app.world_mut()
                .query::<(&OrbitNodeButton, &OrbitNodeVisualState)>()
                .iter(app.world())
                .find(|(button, _)| button.target == target)
                .map(|(_, state)| state.0)
                .expect("orbit node is rendered")
        }

        let footwork = ContentId::new("footwork");
        let take_aim = ContentId::new("take_aim");
        let battlemage = ContentId::new("battlemage");
        let confirmed = SkillRanks::default().with_rank(footwork, 1);
        let level6 = Level::new(6).expect("valid test level");
        let (mut app, player, view_entity) = character_orbit_test_app(confirmed.clone(), level6, 4);
        let skills_button = app
            .world_mut()
            .query::<(Entity, &CharacterSubtabButton)>()
            .iter(app.world())
            .find(|(_, button)| button.0 == CharacterSubtab::Skills)
            .map(|(entity, _)| entity)
            .expect("the Skills subtab has a button");
        app.world_mut().trigger(pointer_click(skills_button));
        app.update();
        let tree_open = |app: &App| app.world().resource::<SkillTreeOpen>().0;
        press(&mut app, KeyCode::Enter);
        assert!(tree_open(&app), "Menu Action on Skills opens the tree");
        let listed: Vec<String> = app
            .world_mut()
            .query_filtered::<&Children, With<LearnedSkillList>>()
            .single(app.world())
            .expect("one learned skill list")
            .iter()
            .filter_map(|row| app.world().get::<Text>(row))
            .map(|text| text.0.clone())
            .collect();
        let name = |id| {
            plutonian_game::content::test_skills()
                .get(id)
                .expect("catalog skill")
                .name
                .clone()
        };
        assert!(
            listed.len() == 1 && listed[0].contains(&name(footwork)),
            "only learned skills are listed, got {listed:?}"
        );
        let orbit = |app: &App| {
            let view = app.world().get::<OrbitView>(view_entity).expect("view");
            (view.selected(), view.data().clone())
        };
        assert_eq!(
            orbit(&app).1,
            OrbitViewData::read_only(confirmed.clone(), AttributeRanks::default(), level6, 2),
            "the embedded Orbit must read the confirmed level and ranks"
        );
        assert_eq!(
            node_state(&mut app, OrbitTarget::Skill(footwork)),
            OrbitNodeState::Learned
        );

        // Pointer inspection selects a locked perk and spends nothing.
        let locked = node_entity(&mut app, OrbitTarget::Skill(battlemage));
        app.world_mut().trigger(pointer_click(locked));
        app.update();
        assert_eq!(orbit(&app).0, OrbitTarget::Skill(battlemage));

        // Keyboard inspection: from the centre, Menu Up inspects the entry
        // perk, and Menu Action closes the tree.
        let centre = node_entity(&mut app, OrbitTarget::Centre);
        app.world_mut().trigger(pointer_click(centre));
        app.update();
        press(&mut app, KeyCode::ArrowUp);
        assert_eq!(orbit(&app).0, OrbitTarget::Skill(footwork));
        press(&mut app, KeyCode::Enter);
        assert!(!tree_open(&app));
        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            orbit(&app).0,
            OrbitTarget::Skill(footwork),
            "the closed tree must ignore the arrows"
        );
        let subtab = |app: &App| *app.world().resource::<CharacterSubtab>();
        press(&mut app, KeyCode::Enter);

        // Leaving and reopening returns to Attributes and keeps checkpoint
        // data and the inspected perk.
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Powers);
        app.update();
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Character);
        app.update();
        app.update();
        assert_eq!(subtab(&app), CharacterSubtab::Attributes);
        assert!(!tree_open(&app), "leaving the tab closes the tree");
        assert_eq!(orbit(&app).0, OrbitTarget::Skill(footwork));
        assert_eq!(orbit(&app).1.confirmed_ranks, confirmed);
        assert_eq!(
            node_state(&mut app, OrbitTarget::Skill(footwork)),
            OrbitNodeState::Learned
        );

        // A checkpoint reload swaps the confirmed ranks; indicators follow.
        let reloaded = confirmed.clone().with_rank(take_aim, 1);
        app.world_mut().entity_mut(player).insert(reloaded.clone());
        app.update();
        app.update();
        assert_eq!(orbit(&app).1.confirmed_ranks, reloaded);
        assert_eq!(
            node_state(&mut app, OrbitTarget::Skill(take_aim)),
            OrbitNodeState::Learned
        );

        let world = app.world();
        assert_eq!(
            world.get::<SkillRanks>(player).expect("skills"),
            &reloaded,
            "inspection must never spend skill points"
        );
        assert_eq!(
            world
                .get::<CharacterProgress>(player)
                .expect("progress")
                .unspent,
            4,
            "inspection must never spend attribute points"
        );
        assert_eq!(
            world.get::<AttributeRanks>(player).expect("ranks"),
            &AttributeRanks::default()
        );
    }
}
