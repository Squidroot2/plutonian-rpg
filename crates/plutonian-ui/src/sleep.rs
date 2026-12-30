use super::{
    menu_ui,
    sleep_allocation::{self, SleepAllocation, SleepChoice},
    text_style,
    tutorial::{TipId, TipObjective, TipPriority, TipRequest, TutorialSystems, TutorialTips},
};
use bevy::prelude::*;
use plutonian_game::{
    GameState,
    attributes::{
        AllocationOutcome, AttributeAllocationDraft, AttributeRanks, ValidatedAllocation,
    },
    combat::CombatSystems,
    content::{Areas, ContentId, Locations, RegionCache, Skills},
    controls::{Control, Keybinds},
    dialogue::DialogueCatalog,
    experience::{Experience, ExperienceUpdates},
    interaction::InteractionSystems,
    player::{CharacterProgress, Player},
    quest::{QuestJournal, REST_BEFORE_THE_RELAY, REST_BEFORE_THE_RELAY_OBJECTIVE},
    save::{
        ActiveBed, Bed, BedSaveSet, CheckpointBed, RestMode, SaveAtBed, SleepCommitted,
        SleepFadeSet, SleepWithoutSaving, check_bed_eligibility, preview_rest,
    },
    skills::SkillRanks,
    world::{AreaInstance, AreaMember},
};
use std::time::Duration;

const FADE_OUT_SECONDS: f32 = 0.8;
const HOLD_SECONDS: f32 = 0.4;
const FADE_IN_SECONDS: f32 = 1.8;
const FADE_TOTAL_SECONDS: f32 = FADE_OUT_SECONDS + HOLD_SECONDS + FADE_IN_SECONDS;
/// How long the world takes to fade out before the allocation screen opens.
const ALLOCATION_FADE_SECONDS: f32 = 0.5;
const NIVALIS_REGION: ContentId = ContentId::new("nivalis");

/// Identity of the contextual rest tip for *Rest Before the Relay*.
pub const REST_TIP_ID: TipId = TipId::new(
    REST_BEFORE_THE_RELAY.id(),
    ContentId::new(REST_BEFORE_THE_RELAY_OBJECTIVE),
);

const REST_TIP: TipRequest = TipRequest {
    id: REST_TIP_ID,
    priority: TipPriority::Normal,
    controls: &[Control::Interact],
    objective: Some(TipObjective::new(
        REST_BEFORE_THE_RELAY,
        REST_BEFORE_THE_RELAY_OBJECTIVE,
    )),
};

/// Intra-module stages inside `GameState::SleepMenu` so allocation input,
/// bed-choice input, and UI synchronization execute in one deterministic order.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum SleepMenuStage {
    AllocationInput,
    /// After allocation input, so a Cancel drops the black backdrop on the
    /// frame the bed choices return.
    Blackout,
    ChoiceInput,
    SyncUi,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SleepAction {
    Sleep,
    #[default]
    SleepAndSave,
    Cancel,
}

impl SleepAction {
    fn options(can_sleep: bool, can_save: bool) -> &'static [Self] {
        const BOTH: &[SleepAction] = &[
            SleepAction::Sleep,
            SleepAction::SleepAndSave,
            SleepAction::Cancel,
        ];
        const SLEEP_ONLY: &[SleepAction] = &[SleepAction::Sleep, SleepAction::Cancel];
        const CANCEL_ONLY: &[SleepAction] = &[SleepAction::Cancel];
        match (can_sleep, can_save) {
            (true, true) => BOTH,
            (true, false) => SLEEP_ONLY,
            (false, _) => CANCEL_ONLY,
        }
    }

    fn preferred(options: &[Self]) -> Self {
        if options.contains(&Self::SleepAndSave) {
            Self::SleepAndSave
        } else if options.contains(&Self::Sleep) {
            Self::Sleep
        } else {
            Self::Cancel
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Sleep => "Sleep",
            Self::SleepAndSave => "Sleep and Save",
            Self::Cancel => "Cancel",
        }
    }

    fn to_choice(self) -> Option<SleepChoice> {
        match self {
            Self::Sleep => Some(SleepChoice::Sleep),
            Self::SleepAndSave => Some(SleepChoice::SleepAndSave),
            Self::Cancel => None,
        }
    }
}

#[derive(Resource, Default)]
struct Selection(SleepAction);

#[derive(Component)]
pub(super) struct SleepChoiceModal;

#[derive(Component)]
struct SleepButton(SleepAction);

#[derive(Component)]
pub struct Fade(Timer, bool);

/// The sleep allocation waiting for the screen to reach black.
/// Bed choices take no input while one is pending.
#[derive(Resource, Default)]
struct PendingAllocation(Option<(SleepChoice, AttributeAllocationDraft, Timer)>);

/// Black backdrop that fades in before the allocation screen and stays
/// behind it until the screen closes.
#[derive(Component)]
struct Blackout;

#[derive(Resource, Default)]
pub(super) struct ChosenAction(SleepAction);

impl ChosenAction {
    pub(super) fn set_choice(&mut self, choice: SleepChoice) {
        self.0 = match choice {
            SleepChoice::Sleep => SleepAction::Sleep,
            SleepChoice::SleepAndSave => SleepAction::SleepAndSave,
        };
    }

    #[cfg(test)]
    pub(super) fn choice(&self) -> Option<SleepChoice> {
        match self.0 {
            SleepAction::Sleep => Some(SleepChoice::Sleep),
            SleepAction::SleepAndSave => Some(SleepChoice::SleepAndSave),
            SleepAction::Cancel => None,
        }
    }
}

pub(crate) struct SleepPlugin;

impl Plugin for SleepPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selection>()
            .init_resource::<ChosenAction>()
            .init_resource::<PendingAllocation>()
            .configure_sets(
                Update,
                (
                    SleepMenuStage::AllocationInput,
                    SleepMenuStage::Blackout,
                    SleepMenuStage::ChoiceInput,
                    SleepMenuStage::SyncUi,
                )
                    .chain()
                    .run_if(in_state(GameState::SleepMenu)),
            )
            .add_systems(OnEnter(GameState::SleepMenu), (reset_selection, open))
            .add_systems(
                Update,
                navigate
                    .in_set(SleepMenuStage::ChoiceInput)
                    .run_if(in_state(GameState::SleepMenu)),
            )
            .add_systems(
                Update,
                (
                    sync_choice_modal_visibility,
                    select_hovered_button,
                    style_buttons,
                )
                    .chain()
                    .in_set(SleepMenuStage::SyncUi)
                    .run_if(in_state(GameState::SleepMenu)),
            )
            .add_systems(Update, advance_blackout.in_set(SleepMenuStage::Blackout))
            .add_systems(OnExit(GameState::SleepMenu), clear_pending_allocation)
            .add_systems(OnEnter(GameState::Playing), clear_bed)
            .add_systems(OnEnter(GameState::Sleeping), begin_fade)
            .add_observer(announce_morning)
            .add_systems(
                Update,
                sync_rest_tip
                    .before(TutorialSystems)
                    .after(InteractionSystems)
                    .after(CombatSystems::Resolve)
                    .after(ExperienceUpdates)
                    .after(BedSaveSet),
            )
            .add_systems(
                Update,
                advance_fade
                    .in_set(SleepFadeSet)
                    .run_if(in_state(GameState::Sleeping)),
            );
        sleep_allocation::register(app);
    }
}

fn reset_selection(
    bed: Res<ActiveBed>,
    beds: Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: Query<&AreaInstance>,
    players: Query<&Player, Without<plutonian_game::combat::Dead>>,
    journal: Res<QuestJournal>,
    areas: Res<Areas>,
    dialogue: Option<Res<DialogueCatalog>>,
    mut selection: ResMut<Selection>,
) {
    let options = eligible_sleep_actions(
        bed.0,
        players.single().ok().map(|player| player.area),
        &journal,
        &areas,
        &beds,
        &instances,
        dialogue.as_deref(),
    );
    selection.0 = SleepAction::preferred(options);
}

fn open(
    mut commands: Commands,
    bed: Res<ActiveBed>,
    beds: Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: Query<&AreaInstance>,
    players: Query<&Player, Without<plutonian_game::combat::Dead>>,
    journal: Res<QuestJournal>,
    areas: Res<Areas>,
    dialogue: Option<Res<DialogueCatalog>>,
) {
    let options = eligible_sleep_actions(
        bed.0,
        players.single().ok().map(|player| player.area),
        &journal,
        &areas,
        &beds,
        &instances,
        dialogue.as_deref(),
    );
    commands
        .spawn((
            SleepChoiceModal,
            menu_ui::interaction_modal(GameState::SleepMenu),
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: px(18),
                        padding: UiRect::all(px(30)),
                        ..default()
                    },
                    BackgroundColor(menu_ui::PANEL),
                ))
                .with_children(|panel| {
                    panel.spawn((Text::new("Rest for the night?"), text_style(26.0)));
                    for &action in options {
                        panel
                            .spawn((
                                SleepButton(action),
                                Node {
                                    width: px(260),
                                    height: px(48),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(px(1)),
                                    ..default()
                                },
                                BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                                BackgroundColor(menu_ui::BUTTON),
                            ))
                            .observe(click)
                            .with_child((
                                Text::new(action.label()),
                                text_style(20.0),
                                Pickable::IGNORE,
                            ));
                    }
                });
        });
}

fn advance_blackout(
    mut commands: Commands,
    time: Res<Time>,
    next: Res<NextState<GameState>>,
    mut pending: ResMut<PendingAllocation>,
    mut allocation: ResMut<SleepAllocation>,
    mut blackouts: Query<(Entity, &mut BackgroundColor), With<Blackout>>,
) {
    let alpha = match pending.0.as_mut() {
        Some((_, _, timer)) => timer.tick(time.delta()).fraction(),
        None if allocation.is_open() => 1.0,
        None => {
            // Confirm and Spend Later hand the black screen to the sleep
            // fade; only a return to the bed choices reveals the world.
            if !matches!(*next, NextState::Pending(GameState::Sleeping)) {
                for (entity, _) in &blackouts {
                    commands.entity(entity).despawn();
                }
            }
            return;
        }
    };
    let color = BackgroundColor(Color::BLACK.with_alpha(alpha));
    if blackouts.is_empty() {
        commands.spawn((
            Blackout,
            DespawnOnExit(GameState::SleepMenu),
            // Just under the sleep modals.
            GlobalZIndex(49),
            color,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
        ));
    }
    for (_, mut background) in &mut blackouts {
        background.set_if_neq(color);
    }
    if pending
        .0
        .as_ref()
        .is_some_and(|(_, _, timer)| timer.is_finished())
        && let Some((choice, draft, _)) = pending.0.take()
    {
        allocation.open_with_skills(choice, draft);
    }
}

fn clear_pending_allocation(mut pending: ResMut<PendingAllocation>) {
    pending.0 = None;
}

fn sync_choice_modal_visibility(
    pending: Res<PendingAllocation>,
    allocation: Res<SleepAllocation>,
    next: Res<NextState<GameState>>,
    mut modals: Query<&mut Node, With<SleepChoiceModal>>,
) {
    // Keep the bed choices hidden once Confirm or Spend Later has queued
    // `Sleeping` so the choice modal does not flash for one frame before
    // `StateTransition` exits `SleepMenu`.
    let show_choices = pending.0.is_none()
        && !allocation.is_open()
        && !matches!(*next, NextState::Pending(GameState::Sleeping));
    for mut node in &mut modals {
        menu_ui::set_display(&mut node, show_choices);
    }
}

fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    bed: Res<ActiveBed>,
    beds: Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: Query<&AreaInstance>,
    players: Query<
        (
            &Player,
            &AttributeRanks,
            &CharacterProgress,
            &Experience,
            &SkillRanks,
        ),
        Without<plutonian_game::combat::Dead>,
    >,
    (journal, areas): (Res<QuestJournal>, Res<Areas>),
    skills: Option<Res<Skills>>,
    catalog: Option<Res<DialogueCatalog>>,
    allocation: Res<SleepAllocation>,
    mut pending: ResMut<PendingAllocation>,
    mut selection: ResMut<Selection>,
    mut chosen: ResMut<ChosenAction>,
) {
    if *state.get() != GameState::SleepMenu
        || !matches!(*next, NextState::Unchanged)
        || allocation.blocks_bed_menu()
        || pending.0.is_some()
    {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        next.set(GameState::Playing);
        return;
    }
    let options = eligible_sleep_actions(
        bed.0,
        players.single().ok().map(|(player, ..)| player.area),
        &journal,
        &areas,
        &beds,
        &instances,
        catalog.as_deref(),
    );
    if !options.contains(&selection.0) {
        selection.0 = SleepAction::preferred(options);
    }
    let direction = menu_ui::menu_direction(&bindings, &keys);
    if direction != 0 {
        selection.0 = adjacent(options, selection.0, direction);
    }
    if bindings.just_pressed(Control::MenuAction, &keys) {
        if !options.contains(&selection.0) {
            return;
        }
        let draft = allocation_draft(
            selection.0,
            bed.0,
            &players,
            &journal,
            &areas,
            &beds,
            &instances,
            skills.as_deref(),
            catalog.as_deref(),
        );
        activate(selection.0, &mut chosen, &mut next, &mut pending, draft);
    }
}

fn adjacent(options: &[SleepAction], current: SleepAction, direction: isize) -> SleepAction {
    let index = options
        .iter()
        .position(|&action| action == current)
        .unwrap_or(0);
    let index = isize::try_from(index).expect("sleep action count fits in isize");
    let len = isize::try_from(options.len()).expect("sleep action count fits in isize");
    let index = (index + direction).rem_euclid(len);
    options[usize::try_from(index).expect("remainder is non-negative")]
}

fn click(
    event: On<PointerClick>,
    buttons: Query<&SleepButton>,
    state: Res<State<GameState>>,
    bed: Res<ActiveBed>,
    beds: Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: Query<&AreaInstance>,
    players: Query<
        (
            &Player,
            &AttributeRanks,
            &CharacterProgress,
            &Experience,
            &SkillRanks,
        ),
        Without<plutonian_game::combat::Dead>,
    >,
    journal: Res<QuestJournal>,
    areas: Res<Areas>,
    skills: Option<Res<Skills>>,
    catalog: Option<Res<DialogueCatalog>>,
    allocation: Res<SleepAllocation>,
    mut pending: ResMut<PendingAllocation>,
    mut chosen: ResMut<ChosenAction>,
    mut next: ResMut<NextState<GameState>>,
) {
    if *state.get() != GameState::SleepMenu
        || event.button != PointerButton::Primary
        || !matches!(*next, NextState::Unchanged)
        || allocation.blocks_bed_menu()
        || pending.0.is_some()
    {
        return;
    }
    if let Ok(button) = buttons.get(event.entity) {
        let options = eligible_sleep_actions(
            bed.0,
            players.single().ok().map(|(player, ..)| player.area),
            &journal,
            &areas,
            &beds,
            &instances,
            catalog.as_deref(),
        );
        if !options.contains(&button.0) {
            return;
        }
        let draft = allocation_draft(
            button.0,
            bed.0,
            &players,
            &journal,
            &areas,
            &beds,
            &instances,
            skills.as_deref(),
            catalog.as_deref(),
        );
        activate(button.0, &mut chosen, &mut next, &mut pending, draft);
    }
}

fn eligible_sleep_actions(
    bed: Option<Entity>,
    player_area: Option<plutonian_game::world::AreaId>,
    journal: &QuestJournal,
    areas: &Areas,
    beds: &Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: &Query<&AreaInstance>,
    dialogue: Option<&DialogueCatalog>,
) -> &'static [SleepAction] {
    let (Some(bed), Some(player_area)) = (bed, player_area) else {
        return SleepAction::options(false, false);
    };
    let can_sleep = check_bed_eligibility(
        bed,
        RestMode::Sleep,
        player_area,
        journal,
        areas,
        beds,
        instances,
        dialogue,
    )
    .is_some();
    let can_save = check_bed_eligibility(
        bed,
        RestMode::SleepAndSave,
        player_area,
        journal,
        areas,
        beds,
        instances,
        dialogue,
    )
    .is_some();
    SleepAction::options(can_sleep, can_save)
}

/// The joint allocation draft to offer for this sleep action, if any.
///
/// Validates the selected bed for the action and projects this rest on
/// copies of the live journal and progression, without changing them.
/// Returns a draft only when either projected balance — attribute points
/// or skill points, including points earned by this rest — is positive;
/// a refused or mismatched bed and both balances empty fall through to
/// the direct sleep flow, where the commit systems revalidate and refuse
/// as before.
fn allocation_draft(
    action: SleepAction,
    bed: Option<Entity>,
    players: &Query<
        (
            &Player,
            &AttributeRanks,
            &CharacterProgress,
            &Experience,
            &SkillRanks,
        ),
        Without<plutonian_game::combat::Dead>,
    >,
    journal: &QuestJournal,
    areas: &Areas,
    beds: &Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: &Query<&AreaInstance>,
    catalog: Option<&Skills>,
    dialogue: Option<&DialogueCatalog>,
) -> Option<AttributeAllocationDraft> {
    let (player, ranks, progress, experience, starting_skills) = players.single().ok()?;
    let catalog = catalog?;
    let bed = bed?;
    let choice = action.to_choice()?;
    let mode = match choice {
        SleepChoice::Sleep => RestMode::Sleep,
        SleepChoice::SleepAndSave => RestMode::SleepAndSave,
    };
    let projected = preview_rest(
        bed,
        mode,
        player.area,
        journal,
        experience,
        progress,
        areas,
        beds,
        instances,
        dialogue,
    )?;
    // The projected pool already includes any skill points this rest earn.
    let projected_skill_balance = projected.progress.skill_unspent;
    if projected.progress.unspent == 0 && projected_skill_balance == 0 {
        return None;
    }
    AttributeAllocationDraft::new_with_skills(
        ranks.clone(),
        projected.progress.unspent,
        starting_skills.clone(),
        projected.progress.level,
        projected_skill_balance,
        projected.progress.granted_skill_points,
        catalog,
    )
    .ok()
}

fn activate(
    action: SleepAction,
    chosen: &mut ChosenAction,
    next: &mut NextState<GameState>,
    pending: &mut PendingAllocation,
    draft: Option<AttributeAllocationDraft>,
) {
    if action == SleepAction::Cancel {
        next.set(GameState::Playing);
        return;
    }
    chosen.0 = action;
    match draft {
        // Offer the joint allocation once for this action, preserving the
        // selected bed and action; resolving it continues into Sleeping.
        Some(draft) => {
            let choice = action
                .to_choice()
                .expect("a non-cancel sleep action maps to a sleep choice");
            let fade = Timer::from_seconds(ALLOCATION_FADE_SECONDS, TimerMode::Once);
            pending.0 = Some((choice, draft, fade));
        }
        None => next.set(GameState::Sleeping),
    }
}

fn style_buttons(selection: Res<Selection>, mut buttons: Query<(&SleepButton, &mut BorderColor)>) {
    for (button, mut border) in &mut buttons {
        border.set_if_neq(BorderColor::all(if button.0 == selection.0 {
            menu_ui::MENU_SELECTED_BORDER
        } else {
            menu_ui::MENU_IDLE_BORDER
        }));
    }
}

fn select_hovered_button(
    mut pointer: crate::menu_ui::MenuPointer,
    allocation: Res<SleepAllocation>,
    mut selection: ResMut<Selection>,
    buttons: Query<&SleepButton>,
) {
    let target = pointer.target(|entity| buttons.get(entity).ok());
    if !allocation.is_open()
        && let Some(button) = target
    {
        selection.0 = button.0;
    }
}

/// The validated allocation resolved for the chosen sleep action, if the
/// allocation screen was offered and resolved this night. The decision
/// stays readable through `Sleeping` until play resumes.
fn confirmed_allocation(
    action: SleepAction,
    allocation: &SleepAllocation,
) -> Option<ValidatedAllocation> {
    let expected = action.to_choice()?;
    allocation
        .last_decision()
        .filter(|decision| decision.action == expected)
        .and_then(|decision| decision.allocation.clone())
}

#[derive(Component)]
pub struct WakeDate;

fn announce_morning(
    morning: On<SleepCommitted>,
    fades: Query<Entity, With<Fade>>,
    mut commands: Commands,
) {
    let Ok(fade) = fades.single() else {
        return;
    };
    commands.entity(fade).with_child((
        WakeDate,
        Text::new(morning.event().0.to_string()),
        text_style(30.0),
        Node {
            padding: UiRect::axes(px(20), px(10)),
            ..default()
        },
        BackgroundColor(menu_ui::PANEL),
        Pickable::IGNORE,
    ));
}

fn begin_fade(mut commands: Commands, allocation: Res<SleepAllocation>) {
    let mut timer = Timer::from_seconds(FADE_TOTAL_SECONDS, TimerMode::Once);
    // The allocation screen already faded to black; start there rather than
    // flashing the bed again.
    let from_black = allocation
        .last_decision()
        .is_some_and(|decision| decision.outcome != AllocationOutcome::Cancel);
    if from_black {
        timer.set_elapsed(Duration::from_secs_f32(FADE_OUT_SECONDS));
    }
    commands.spawn((
        Fade(timer, false),
        DespawnOnExit(GameState::Sleeping),
        GlobalZIndex(110),
        BackgroundColor(Color::BLACK.with_alpha(if from_black { 1.0 } else { 0.0 })),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn advance_fade(
    time: Res<Time>,
    fade: Single<(&mut Fade, &mut BackgroundColor)>,
    choice: Res<ChosenAction>,
    allocation: Res<SleepAllocation>,
    bed: Res<ActiveBed>,
    beds: Query<(), With<Bed>>,
    mut saving: MessageWriter<SaveAtBed>,
    mut sleeping: MessageWriter<SleepWithoutSaving>,
    mut next: ResMut<NextState<GameState>>,
) {
    let (mut fade, mut background) = fade.into_inner();
    let elapsed_before = fade.0.elapsed_secs();
    fade.0.tick(time.delta());
    let elapsed = fade.0.elapsed_secs();
    let alpha = if elapsed <= FADE_OUT_SECONDS {
        elapsed / FADE_OUT_SECONDS
    } else if elapsed < FADE_OUT_SECONDS + HOLD_SECONDS {
        1.0
    } else {
        1.0 - (elapsed - FADE_OUT_SECONDS - HOLD_SECONDS) / FADE_IN_SECONDS
    };
    background.0 = Color::BLACK.with_alpha(alpha.clamp(0.0, 1.0));

    let effects_at = FADE_OUT_SECONDS + HOLD_SECONDS * 0.5;
    if !fade.1 && elapsed_before < effects_at && elapsed >= effects_at {
        if let Some(bed) = bed.0.filter(|&entity| beds.contains(entity)) {
            let confirmed = confirmed_allocation(choice.0, &allocation);
            match choice.0 {
                SleepAction::Sleep => {
                    sleeping.write(SleepWithoutSaving {
                        bed,
                        allocation: confirmed,
                    });
                }
                SleepAction::SleepAndSave => {
                    saving.write(SaveAtBed {
                        bed,
                        allocation: confirmed,
                    });
                }
                SleepAction::Cancel => {}
            }
        }
        fade.1 = true;
    }
    if fade.0.is_finished() {
        next.set(GameState::Playing);
    }
}

fn clear_bed(mut bed: ResMut<ActiveBed>) {
    bed.0 = None;
}

/// Request, withdraw, and retire the contextual rest tip from live quest
/// state and outpost presence. Never mutates `TutorialTips` on idle frames
/// and leaves the Relay, sleep menu, and allocation screen completely ungated.
fn sync_rest_tip(
    state: Res<State<GameState>>,
    journal: Option<Res<QuestJournal>>,
    locations: Option<Res<Locations>>,
    player: Query<(&Player, &Transform), Without<plutonian_game::combat::Dead>>,
    tips: Option<ResMut<TutorialTips>>,
    mut region_cache: Local<RegionCache>,
) {
    let Some(mut tips) = tips else {
        return;
    };
    let objective_active = journal.as_deref().is_some_and(|journal| {
        journal.current_objective(REST_BEFORE_THE_RELAY) == Some(REST_BEFORE_THE_RELAY_OBJECTIVE)
    });
    if !objective_active {
        if tips.can_retire(REST_TIP_ID) {
            tips.retire(REST_TIP_ID);
        }
        return;
    }
    if *state.get() != GameState::Playing {
        return;
    }
    let (Some(locations), Ok((player, transform))) = (locations.as_deref(), player.single()) else {
        return;
    };
    let in_nivalis = region_cache
        .region_at(locations, player.area, transform.translation)
        .is_some_and(|region| region.id == NIVALIS_REGION);
    if in_nivalis {
        if tips.is_enabled()
            && (!tips.has_entry(REST_TIP_ID) || tips.is_pending_withdraw(REST_TIP_ID))
        {
            tips.request(REST_TIP);
        }
    } else if tips.can_withdraw(REST_TIP_ID) {
        tips.withdraw(REST_TIP_ID);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use plutonian_game::controls::{Binding, Control, Keybinds};
    use plutonian_game::save::STARTING_TENT_BED;

    fn menu_world() -> World {
        let mut world = World::new();
        world.insert_resource(State::new(GameState::SleepMenu));
        world.init_resource::<NextState<GameState>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Keybinds>();
        let bed = world.spawn(CheckpointBed(STARTING_TENT_BED)).id();
        world.insert_resource(ActiveBed(Some(bed)));
        world.init_resource::<Selection>();
        world.init_resource::<ChosenAction>();
        world.init_resource::<SleepAllocation>();
        world.init_resource::<PendingAllocation>();
        world.init_resource::<QuestJournal>();
        world.insert_resource(plutonian_game::content::test_areas());
        world
    }

    #[test]
    fn selection_wraps_and_starts_on_sleep_and_save() {
        assert_eq!(Selection::default().0, SleepAction::SleepAndSave);
        assert_eq!(
            adjacent(SleepAction::options(true, true), SleepAction::Sleep, -1),
            SleepAction::Cancel
        );
        assert_eq!(
            adjacent(SleepAction::options(true, true), SleepAction::Cancel, 1),
            SleepAction::Sleep
        );

        // Escape cancels the sleep menu.
        let mut world = menu_world();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        world
            .run_system_once(navigate)
            .expect("cancel sleep menu with Escape");
        assert!(matches!(
            *world.resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Playing)
        ));
    }

    #[test]
    fn menu_uses_rebound_direction() {
        let mut world = menu_world();
        world.resource_mut::<Keybinds>().apply_config(
            Control::MenuDown,
            Some(Binding::Key(KeyCode::KeyK)),
            None,
        );
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyK);
        world
            .run_system_once(navigate)
            .expect("navigate rebound menu");
        assert_eq!(world.resource::<Selection>().0, SleepAction::Cancel);
    }

    #[test]
    fn hover_selects_button() {
        let mut world = menu_world();
        let button = world.spawn(SleepButton(SleepAction::Sleep)).id();
        world.init_resource::<Messages<PointerMove>>();
        world.write_message(menu_ui::pointer_move(button));
        world.run_system_once(select_hovered_button).expect("hover");
        assert_eq!(world.resource::<Selection>().0, SleepAction::Sleep);
    }
}
