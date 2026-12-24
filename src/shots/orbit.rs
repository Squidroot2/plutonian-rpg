//! Desktop verification and visual capture for the native Bevy Orbit graph (#796).
//!
//! Exercises keyboard traversal from the free centre around the hybrid ring,
//! real window-coordinate pointer picking across input-method switches,
//! read-only and draft presentations with all node states visible, UI scaling
//! (`1.25x` and `1.5x`), and the compact `640x704` stacked layout.

use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to};
use crate::{
    GameState,
    attributes::{AttributeAllocationDraft, AttributeId, AttributeRanks},
    content::{ContentId, Skills},
    controls::Keybinds,
    level::Level,
    skills::SkillRanks,
    smoke::{
        ClickPhase,
        compact_capture::{CompactCapture, CompactSize},
        ui_pointer_location,
    },
    ui::{
        menu_ui::PANEL,
        orbit_ui::{
            OrbitBody, OrbitBranchLabel, OrbitDetailField, OrbitDetailPane, OrbitDrawbackLine,
            OrbitGraphCanvas, OrbitNodeButton, OrbitNodeState, OrbitNodeVisualState, OrbitRankPip,
            OrbitTarget, OrbitView, OrbitViewData, spawn_orbit_view,
        },
    },
};
use bevy::{
    app::AppExit,
    ecs::system::SystemParam,
    picking::pointer::{PointerId, PointerInput},
    prelude::*,
    render::view::screenshot::Screenshot,
    ui::UiGlobalTransform,
    window::PrimaryWindow,
};

const COMPACT_SIZE: CompactSize = CompactSize::new(640.0, Some(704.0));
const LAYOUT_TOLERANCE_PX: f32 = 1.5;

/// Staged modal container for the standalone `--orbit` desktop harness.
#[derive(Component)]
pub(super) struct OrbitPreviewScreen;

/// Marker on the preview's own [`OrbitView`] so queries ignore embedded
/// views mounted by the Character tab or sleep allocation screen.
#[derive(Component)]
struct PreviewOrbitView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyStep {
    Up,
    Right,
    Down,
    Left,
}

impl KeyStep {
    fn key(self) -> KeyCode {
        match self {
            Self::Up => KeyCode::ArrowUp,
            Self::Right => KeyCode::ArrowRight,
            Self::Down => KeyCode::ArrowDown,
            Self::Left => KeyCode::ArrowLeft,
        }
    }
}

const READONLY_RING_KEYS: [(KeyStep, &str); 15] = [
    (KeyStep::Up, "footwork"),
    (KeyStep::Right, "close_quarters"),
    (KeyStep::Right, "skirmisher"),
    (KeyStep::Down, "split_shot"),
    (KeyStep::Down, "take_aim"),
    (KeyStep::Down, "on_the_move"),
    (KeyStep::Down, "hunter"),
    (KeyStep::Left, "batch_work"),
    (KeyStep::Left, "gatherer"),
    (KeyStep::Left, "surveyor"),
    (KeyStep::Left, "alchemist"),
    (KeyStep::Up, "composure"),
    (KeyStep::Up, "concentration"),
    (KeyStep::Up, "still_focus"),
    (KeyStep::Up, "battlemage"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Step {
    MountReadOnly,
    SettleMount(u8),
    RingPress(usize),
    RingAssert(usize),
    ClickSteadyAim(ClickPhase),
    AssertSteadyAim,
    ClickSkirmisher(ClickPhase),
    AssertSkirmisher,
    SwitchBackKey,
    AssertBackToFootwork,
    CaptureReadOnly,
    WaitReadOnly(Entity),

    MountDraft,
    SettleDraft(u8),
    ClickWideSweep(ClickPhase),
    AssertDraftProposed,
    CaptureDraft,
    WaitDraft(Entity),

    ApplyScale125,
    SettleScale125(u8),
    ClickHunter125(ClickPhase),
    AssertHunter125,
    CaptureScale125,
    WaitScale125(Entity),

    ApplyScale150,
    SettleScale150(u8),
    ClickAlchemist150(ClickPhase),
    AssertAlchemist150,
    CaptureScale150,
    WaitScale150(Entity),

    ApplyCompact,
    SettleCompact(CompactCapture),
    ClickBattlemageCompact(ClickPhase),
    AssertBattlemageCompact,
    CaptureCompact,
    WaitCompact(Entity),
}

#[derive(SystemParam)]
pub(super) struct Drive<'w, 's> {
    state: Res<'w, State<GameState>>,
    step: ResMut<'w, ShotStep>,
    out: Res<'w, OutputDir>,
    catalog: Option<Res<'w, Skills>>,
    bindings: Res<'w, Keybinds>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    ui_scale: ResMut<'w, UiScale>,
    pointer: MessageWriter<'w, PointerInput>,
    window: Single<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    screens:
        Query<'w, 's, (Entity, &'static mut Node, &'static ComputedNode), With<OrbitPreviewScreen>>,
    views: Query<'w, 's, (Entity, &'static OrbitView), With<PreviewOrbitView>>,
    parents: Query<'w, 's, &'static ChildOf>,
    bodies: Query<'w, 's, (&'static OrbitBody, &'static Node), Without<OrbitPreviewScreen>>,
    canvases: Query<
        'w,
        's,
        (
            &'static OrbitGraphCanvas,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    details: Query<'w, 's, (&'static OrbitDetailPane, &'static ComputedNode)>,
    buttons: Query<
        'w,
        's,
        (
            &'static OrbitNodeButton,
            Option<&'static OrbitNodeVisualState>,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    pips: Query<
        'w,
        's,
        (Entity, &'static ComputedNode, &'static UiGlobalTransform),
        With<OrbitRankPip>,
    >,
    fields: Query<'w, 's, (Entity, &'static OrbitDetailField, &'static Text)>,
    branch_labels: Query<
        'w,
        's,
        (
            Entity,
            &'static OrbitBranchLabel,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    drawbacks: Query<'w, 's, Entity, With<OrbitDrawbackLine>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

pub(super) fn drive(mut drive: Drive) {
    let phase = match *drive.step {
        ShotStep::WaitPlaying if *drive.state.get() == GameState::Playing => Step::MountReadOnly,
        ShotStep::Orbit(phase) => phase,
        _ => return,
    };
    drive.keys.reset_all();
    let Some(next_step) = advance(&mut drive, phase) else {
        return;
    };
    *drive.step = ShotStep::Orbit(next_step);
}

fn advance(drive: &mut Drive, phase: Step) -> Option<Step> {
    match phase {
        Step::MountReadOnly
        | Step::SettleMount(_)
        | Step::RingPress(_)
        | Step::RingAssert(_)
        | Step::ClickSteadyAim(_)
        | Step::AssertSteadyAim
        | Step::ClickSkirmisher(_)
        | Step::AssertSkirmisher
        | Step::SwitchBackKey
        | Step::AssertBackToFootwork
        | Step::CaptureReadOnly
        | Step::WaitReadOnly(_) => Some(advance_readonly(drive, phase)),
        Step::MountDraft
        | Step::SettleDraft(_)
        | Step::ClickWideSweep(_)
        | Step::AssertDraftProposed
        | Step::CaptureDraft
        | Step::WaitDraft(_) => Some(advance_draft(drive, phase)),
        _ => advance_layout_checks(drive, phase),
    }
}

fn advance_readonly(drive: &mut Drive, phase: Step) -> Step {
    match phase {
        Step::MountReadOnly => {
            let data = staged_readonly_data(drive.catalog.as_deref().expect("skills loaded"));
            mount_preview(drive, data);
            Step::SettleMount(SETTLE_FRAMES + 2)
        }
        Step::SettleMount(n) if n > 0 => Step::SettleMount(n - 1),
        Step::SettleMount(_) => {
            assert_graph_bounds_and_detail(drive, "readonly 1280x800");
            assert_selected(drive, OrbitTarget::Centre, "Free Centre");
            Step::RingPress(0)
        }
        Step::RingPress(index) => {
            drive.keys.press(READONLY_RING_KEYS[index].0.key());
            Step::RingAssert(index)
        }
        Step::RingAssert(index) => {
            let id = READONLY_RING_KEYS[index].1;
            let name = skill_name(drive, id);
            assert_selected(drive, OrbitTarget::Skill(ContentId::new(id)), &name);
            if id == "battlemage" {
                let blockers = field_text(drive, OrbitDetailField::Blockers)
                    .expect("locked battlemage must display blockers");
                let catalog = drive.catalog.as_deref().expect("skills loaded");
                for neighbour in catalog.neighbours(ContentId::new("battlemage")) {
                    let name = &catalog
                        .get(neighbour)
                        .expect("connecting neighbour exists in catalog")
                        .name;
                    assert!(
                        blockers.contains(name),
                        "battlemage blockers must name connecting neighbour {name}: {blockers}"
                    );
                }
            }
            if index + 1 < READONLY_RING_KEYS.len() {
                Step::RingPress(index + 1)
            } else {
                Step::ClickSteadyAim(ClickPhase::Move)
            }
        }
        Step::ClickSteadyAim(click) => {
            send_node_click(
                drive,
                OrbitTarget::Skill(ContentId::new("steady_aim")),
                click,
            );
            click
                .next()
                .map_or(Step::AssertSteadyAim, Step::ClickSteadyAim)
        }
        Step::AssertSteadyAim => {
            let name = skill_name(drive, "steady_aim");
            assert_selected(
                drive,
                OrbitTarget::Skill(ContentId::new("steady_aim")),
                &name,
            );
            let (view_entity, _) = preview_view(drive);
            assert!(
                drive.drawbacks.iter().any(|entity| is_descendant_of(
                    &drive.parents,
                    entity,
                    view_entity
                )),
                "steady_aim detail must render its drawback line"
            );
            Step::ClickSkirmisher(ClickPhase::Move)
        }
        Step::ClickSkirmisher(click) => {
            send_node_click(
                drive,
                OrbitTarget::Skill(ContentId::new("skirmisher")),
                click,
            );
            click
                .next()
                .map_or(Step::AssertSkirmisher, Step::ClickSkirmisher)
        }
        Step::AssertSkirmisher => {
            let name = skill_name(drive, "skirmisher");
            assert_selected(
                drive,
                OrbitTarget::Skill(ContentId::new("skirmisher")),
                &name,
            );
            Step::SwitchBackKey
        }
        Step::SwitchBackKey => {
            drive.keys.press(KeyStep::Left.key());
            Step::AssertBackToFootwork
        }
        Step::AssertBackToFootwork => {
            let name = skill_name(drive, "close_quarters");
            assert_selected(
                drive,
                OrbitTarget::Skill(ContentId::new("close_quarters")),
                &name,
            );
            let (_, view) = drive.views.single().expect("one orbit view");
            assert_eq!(
                view.data().remaining_skill_points(),
                1,
                "navigation and clicking must never spend skill points"
            );
            Step::CaptureReadOnly
        }
        Step::CaptureReadOnly => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out.0,
                "orbit-readonly-desktop.png",
            );
            Step::WaitReadOnly(entity)
        }
        Step::WaitReadOnly(entity) if drive.captures.get(entity).is_err() => Step::MountDraft,
        _ => phase,
    }
}

fn advance_draft(drive: &mut Drive, phase: Step) -> Step {
    match phase {
        Step::MountDraft => {
            let data = staged_draft_data(drive.catalog.as_deref().expect("skills loaded"));
            mount_preview(drive, data);
            Step::SettleDraft(SETTLE_FRAMES + 2)
        }
        Step::SettleDraft(n) if n > 0 => Step::SettleDraft(n - 1),
        Step::SettleDraft(_) => {
            assert_graph_bounds_and_detail(drive, "draft 1280x800");
            assert_all_four_node_states_present(drive);
            Step::ClickWideSweep(ClickPhase::Move)
        }
        Step::ClickWideSweep(click) => {
            send_node_click(
                drive,
                OrbitTarget::Skill(ContentId::new("wide_sweep")),
                click,
            );
            click
                .next()
                .map_or(Step::AssertDraftProposed, Step::ClickWideSweep)
        }
        Step::AssertDraftProposed => {
            let name = skill_name(drive, "wide_sweep");
            assert_selected(
                drive,
                OrbitTarget::Skill(ContentId::new("wide_sweep")),
                &name,
            );
            let (_, view) = drive.views.single().expect("one orbit view");
            assert_eq!(
                view.data().added_draft_ranks(ContentId::new("wide_sweep")),
                1,
                "selected proposed perk must carry one added draft rank"
            );
            assert_eq!(
                view.data().remaining_skill_points(),
                1,
                "clicking a proposed perk must never spend skill points"
            );
            Step::CaptureDraft
        }
        Step::CaptureDraft => {
            let entity = capture_to(&mut drive.commands, &drive.out.0, "orbit-draft-desktop.png");
            Step::WaitDraft(entity)
        }
        Step::WaitDraft(entity) if drive.captures.get(entity).is_err() => Step::ApplyScale125,
        _ => phase,
    }
}

fn advance_layout_checks(drive: &mut Drive, phase: Step) -> Option<Step> {
    match phase {
        Step::ApplyScale125 => {
            drive.ui_scale.0 = 1.25;
            Some(Step::SettleScale125(SETTLE_FRAMES + 3))
        }
        Step::SettleScale125(n) if n > 0 => Some(Step::SettleScale125(n - 1)),
        Step::SettleScale125(_) => {
            assert_graph_bounds_and_detail(drive, "scale 1.25");
            Some(Step::ClickHunter125(ClickPhase::Move))
        }
        Step::ClickHunter125(click) => {
            send_node_click(drive, OrbitTarget::Skill(ContentId::new("hunter")), click);
            Some(
                click
                    .next()
                    .map_or(Step::AssertHunter125, Step::ClickHunter125),
            )
        }
        Step::AssertHunter125 => {
            let name = skill_name(drive, "hunter");
            assert_selected(drive, OrbitTarget::Skill(ContentId::new("hunter")), &name);
            Some(Step::CaptureScale125)
        }
        Step::CaptureScale125 => {
            let entity = capture_to(&mut drive.commands, &drive.out.0, "orbit-scaled-125.png");
            Some(Step::WaitScale125(entity))
        }
        Step::WaitScale125(entity) if drive.captures.get(entity).is_err() => {
            Some(Step::ApplyScale150)
        }
        Step::ApplyScale150 => {
            drive.ui_scale.0 = 1.5;
            Some(Step::SettleScale150(SETTLE_FRAMES + 3))
        }
        Step::SettleScale150(n) if n > 0 => Some(Step::SettleScale150(n - 1)),
        Step::SettleScale150(_) => {
            assert_graph_bounds_and_detail(drive, "scale 1.5");
            Some(Step::ClickAlchemist150(ClickPhase::Move))
        }
        Step::ClickAlchemist150(click) => {
            send_node_click(
                drive,
                OrbitTarget::Skill(ContentId::new("alchemist")),
                click,
            );
            Some(
                click
                    .next()
                    .map_or(Step::AssertAlchemist150, Step::ClickAlchemist150),
            )
        }
        Step::AssertAlchemist150 => {
            let name = skill_name(drive, "alchemist");
            assert_selected(
                drive,
                OrbitTarget::Skill(ContentId::new("alchemist")),
                &name,
            );
            Some(Step::CaptureScale150)
        }
        Step::CaptureScale150 => {
            let entity = capture_to(&mut drive.commands, &drive.out.0, "orbit-scaled-150.png");
            Some(Step::WaitScale150(entity))
        }
        Step::WaitScale150(entity) if drive.captures.get(entity).is_err() => {
            Some(Step::ApplyCompact)
        }
        Step::ApplyCompact => {
            drive.ui_scale.0 = 1.0;
            let capture = CompactCapture::new(COMPACT_SIZE, SETTLE_FRAMES + 3);
            if let Ok((_, mut node, _)) = drive.screens.single_mut() {
                capture.resize_node(&mut node);
            }
            Some(Step::SettleCompact(capture))
        }
        Step::SettleCompact(mut capture) => {
            if capture.tick_settle() {
                let (_, _, computed) = drive.screens.single().expect("orbit screen");
                capture.assert_layout(computed, "compact orbit preview screen");
                let (view_entity, _) = preview_view(drive);
                let (_, body) = drive
                    .bodies
                    .iter()
                    .find(|(body, _)| body.view == view_entity)
                    .expect("preview orbit body");
                assert_eq!(
                    body.flex_direction,
                    FlexDirection::Column,
                    "compact 640x704 layout must stack graph above details"
                );
                assert_graph_bounds_and_detail(drive, "compact 640x704");
                Some(Step::ClickBattlemageCompact(ClickPhase::Move))
            } else {
                Some(Step::SettleCompact(capture))
            }
        }
        Step::ClickBattlemageCompact(click) => {
            send_node_click(
                drive,
                OrbitTarget::Skill(ContentId::new("battlemage")),
                click,
            );
            Some(
                click
                    .next()
                    .map_or(Step::AssertBattlemageCompact, Step::ClickBattlemageCompact),
            )
        }
        Step::AssertBattlemageCompact => {
            let name = skill_name(drive, "battlemage");
            assert_selected(
                drive,
                OrbitTarget::Skill(ContentId::new("battlemage")),
                &name,
            );
            Some(Step::CaptureCompact)
        }
        Step::CaptureCompact => {
            let entity = capture_to(&mut drive.commands, &drive.out.0, "orbit-compact.png");
            Some(Step::WaitCompact(entity))
        }
        Step::WaitCompact(entity) if drive.captures.get(entity).is_err() => {
            println!("ORBIT CAPTURE PASS");
            drive.exit.write(AppExit::Success);
            None
        }
        _ => Some(phase),
    }
}

fn mount_preview(drive: &mut Drive, data: OrbitViewData) {
    for (entity, _, _) in &drive.screens {
        drive.commands.entity(entity).despawn();
    }
    let bindings = *drive.bindings;
    drive
        .commands
        .spawn((
            OrbitPreviewScreen,
            GlobalZIndex(60),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(14)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|screen| {
            let view = spawn_orbit_view(screen, OrbitView::new(data), &bindings);
            screen.commands().entity(view).insert(PreviewOrbitView);
        });
}

fn staged_attributes(catalog: &Skills) -> AttributeRanks {
    let mut attrs = AttributeRanks::default();
    for id in [
        "footwork",
        "wide_sweep",
        "close_quarters",
        "take_aim",
        "split_shot",
        "on_the_move",
        "steady_aim",
        "skirmisher",
        "hunter",
        "gatherer",
        "batch_work",
        "surveyor",
        "concentration",
        "composure",
        "still_focus",
    ] {
        let def = catalog
            .get(ContentId::new(id))
            .expect("shipped perk exists");
        for req in &def.ranks[0].requirements {
            if attrs.rank(req.attribute) < req.minimum {
                attrs = attrs.with_rank(req.attribute, req.minimum);
            }
        }
    }
    let battlemage = catalog
        .get(ContentId::new("battlemage"))
        .expect("battlemage exists");
    for req in &battlemage.ranks[0].requirements {
        let below = req.minimum.saturating_sub(1).max(1);
        attrs = attrs.with_rank(req.attribute, below);
    }
    attrs
}

fn staged_readonly_data(catalog: &Skills) -> OrbitViewData {
    let confirmed = SkillRanks::default()
        .with_rank(ContentId::new("footwork"), 1)
        .with_rank(ContentId::new("take_aim"), 1);
    let level = Level::new(6).expect("level 6 is valid");
    OrbitViewData::read_only(confirmed, staged_attributes(catalog), level, 1)
}

fn staged_draft_data(catalog: &Skills) -> OrbitViewData {
    let confirmed = SkillRanks::default().with_rank(ContentId::new("footwork"), 1);
    let level = Level::new(6).expect("level 6 is valid");
    let mut draft = AttributeAllocationDraft::new_with_skills(
        staged_attributes(catalog),
        3,
        confirmed,
        level,
        2,
        0,
        catalog,
    )
    .expect("staged draft is valid");
    draft
        .increase(AttributeId::Strength)
        .expect("propose Strength");
    draft
        .buy_skill(catalog, ContentId::new("wide_sweep"))
        .expect("propose wide_sweep");
    OrbitViewData::from_draft(&draft)
}

fn skill_name(drive: &Drive, id: &str) -> String {
    drive
        .catalog
        .as_deref()
        .expect("skills loaded")
        .get(ContentId::new(id))
        .expect("catalog skill exists")
        .name
        .clone()
}

fn preview_view<'a>(drive: &'a Drive) -> (Entity, &'a OrbitView) {
    drive.views.single().expect("one preview orbit view")
}

fn is_descendant_of(parents: &Query<&ChildOf>, mut entity: Entity, root: Entity) -> bool {
    loop {
        if entity == root {
            return true;
        }
        let Ok(parent) = parents.get(entity) else {
            return false;
        };
        entity = parent.parent();
    }
}

fn field_text(drive: &Drive, wanted: OrbitDetailField) -> Option<String> {
    let (view_entity, _) = preview_view(drive);
    drive
        .fields
        .iter()
        .find(|(entity, field, _)| {
            **field == wanted && is_descendant_of(&drive.parents, *entity, view_entity)
        })
        .map(|(_, _, text)| text.0.clone())
}

fn assert_selected(drive: &Drive, expected_target: OrbitTarget, expected_title: &str) {
    let (_, view) = preview_view(drive);
    assert_eq!(
        view.selected(),
        expected_target,
        "selected target mismatch for {expected_title}"
    );
    assert_eq!(
        field_text(drive, OrbitDetailField::Title).as_deref(),
        Some(expected_title),
        "detail title must agree with selected node"
    );
}

fn send_node_click(drive: &mut Drive, target: OrbitTarget, phase: ClickPhase) {
    let (view_entity, _) = preview_view(drive);
    let (_, _, layout, transform) = drive
        .buttons
        .iter()
        .find(|(button, _, _, _)| button.view == view_entity && button.target == target)
        .expect("clicked orbit node must exist");
    let location = ui_pointer_location(*drive.window, layout, transform);
    drive.pointer.write(PointerInput::new(
        PointerId::Mouse,
        location,
        phase.action(),
    ));
}

fn assert_all_four_node_states_present(drive: &Drive) {
    let (view_entity, _) = preview_view(drive);
    let states: Vec<OrbitNodeState> = drive
        .buttons
        .iter()
        .filter(|(button, _, _, _)| button.view == view_entity)
        .filter_map(|(_, state, _, _)| state.map(|s| s.0))
        .collect();
    for required in [
        OrbitNodeState::Locked,
        OrbitNodeState::Available,
        OrbitNodeState::Learned,
        OrbitNodeState::Proposed,
    ] {
        assert!(
            states.contains(&required),
            "draft preview must display {required:?}, saw {states:?}"
        );
    }
}

fn assert_graph_bounds_and_detail(drive: &Drive, label: &str) {
    let (view_entity, _) = preview_view(drive);
    let (_, canvas_node, canvas_transform) = drive
        .canvases
        .iter()
        .find(|(canvas, _, _)| canvas.view == view_entity)
        .expect("one preview orbit canvas");
    let canvas_half = canvas_node.size() * 0.5;
    let canvas_min = canvas_transform.translation - canvas_half - Vec2::splat(LAYOUT_TOLERANCE_PX);
    let canvas_max = canvas_transform.translation + canvas_half + Vec2::splat(LAYOUT_TOLERANCE_PX);

    let (_, detail_node) = drive
        .details
        .iter()
        .find(|(detail, _)| detail.view == view_entity)
        .expect("one preview orbit detail pane");
    assert!(
        detail_node.size().x > 100.0 && detail_node.size().y > 80.0,
        "{label}: detail pane must remain readable, got {:?}",
        detail_node.size()
    );

    let mut placed = Vec::new();
    for (button, _, computed, transform) in drive
        .buttons
        .iter()
        .filter(|(button, _, _, _)| button.view == view_entity)
    {
        let size = computed.size();
        assert!(
            size.min_element() > 0.0,
            "{label}: node {:?} has non-positive size {size}",
            button.target
        );
        let half = size * 0.5;
        let min = transform.translation - half;
        let max = transform.translation + half;
        assert!(
            min.x >= canvas_min.x
                && min.y >= canvas_min.y
                && max.x <= canvas_max.x
                && max.y <= canvas_max.y,
            "{label}: node {:?} ({min}..{max}) escaped canvas ({canvas_min}..{canvas_max})",
            button.target
        );
        placed.push((button.target, transform.translation, size.x));
    }
    assert!(placed.len() > 1, "{label}: orbit graph must spawn nodes");
    let branch_labels: Vec<_> = drive
        .branch_labels
        .iter()
        .filter(|(entity, _, _, _)| is_descendant_of(&drive.parents, *entity, view_entity))
        .collect();
    for &(_, branch_label, label_computed, label_transform) in &branch_labels {
        let label_half = label_computed.size() * 0.5;
        let label_min = label_transform.translation - label_half;
        let label_max = label_transform.translation + label_half;
        for &(target, pos, diameter) in &placed {
            let half = Vec2::splat(diameter * 0.5);
            let node_min = pos - half;
            let node_max = pos + half;
            let overlaps = node_min.x < label_max.x
                && node_max.x > label_min.x
                && node_min.y < label_max.y
                && node_max.y > label_min.y;
            assert!(
                !overlaps,
                "{label}: {target:?} ({node_min}..{node_max}) overlaps {:?} ({label_min}..{label_max})",
                branch_label.0
            );
        }
    }
    for (index, &(left_target, left_pos, left_d)) in placed.iter().enumerate() {
        for &(right_target, right_pos, right_d) in &placed[index + 1..] {
            let min_dist = (left_d + right_d) * 0.5 - LAYOUT_TOLERANCE_PX;
            let dist = left_pos.distance(right_pos);
            assert!(
                dist >= min_dist,
                "{label}: {left_target:?} overlaps {right_target:?} (dist {dist:.1} < {min_dist:.1})"
            );
        }
    }
    // Rank pips sit outside their own node box, so the node-extent checks
    // above cannot see them collide with neighbours, labels, or the canvas.
    for (_, pip_computed, pip_transform) in drive
        .pips
        .iter()
        .filter(|(entity, _, _)| is_descendant_of(&drive.parents, *entity, view_entity))
    {
        let pip_half = pip_computed.size() * 0.5;
        let pip_min = pip_transform.translation - pip_half;
        let pip_max = pip_transform.translation + pip_half;
        assert!(
            pip_min.x >= canvas_min.x
                && pip_min.y >= canvas_min.y
                && pip_max.x <= canvas_max.x
                && pip_max.y <= canvas_max.y,
            "{label}: rank pip ({pip_min}..{pip_max}) escaped canvas ({canvas_min}..{canvas_max})"
        );
        for &(target, pos, diameter) in &placed {
            let closest = Vec2::new(
                pos.x.clamp(pip_min.x, pip_max.x),
                pos.y.clamp(pip_min.y, pip_max.y),
            );
            let clearance = closest.distance(pos) - diameter * 0.5;
            assert!(
                clearance >= -LAYOUT_TOLERANCE_PX,
                "{label}: rank pip ({pip_min}..{pip_max}) overlaps node {target:?} at {pos}"
            );
        }
        for &(_, branch_label, label_computed, label_transform) in &branch_labels {
            let label_half = label_computed.size() * 0.5;
            let label_min = label_transform.translation - label_half;
            let label_max = label_transform.translation + label_half;
            let overlaps = pip_min.x < label_max.x
                && pip_max.x > label_min.x
                && pip_min.y < label_max.y
                && pip_max.y > label_min.y;
            assert!(
                !overlaps,
                "{label}: rank pip ({pip_min}..{pip_max}) overlaps {:?} ({label_min}..{label_max})",
                branch_label.0
            );
        }
    }
}
