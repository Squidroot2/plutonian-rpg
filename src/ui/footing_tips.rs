//! Contextual tutorial tips for Orren's *Find Your Footing* drill (#733).
//!
//! Quest crediting lives in `crate::footing_drill`; this module owns the
//! tip IDs and requests, withdraws, and retires them from live journal,
//! area, and stamina state.

use super::tutorial::{TipId, TipObjective, TipPriority, TipRequest, TutorialTips};
use crate::{
    attributes::MovementCosts,
    combat::Dead,
    content::ContentId,
    controls::Control,
    dialogue::Dialogue,
    guard::OutpostSecurity,
    player::{Player, Stamina},
    quest::{FIND_YOUR_FOOTING, QuestJournal},
    world::{
        Area, WorldLayout,
        training_ground::{
            BEACON_PRACTICE_ZONE, DUMMY_PRACTICE_ZONE, NARROW_CROSSING, SurfaceRect, WIDE_CROSSING,
        },
    },
};
use bevy::prelude::*;

/// Objective IDs in `data/quests/catalog.quest.ron` for the steps that
/// teach a movement action. Reaching the training ground and reporting
/// teach nothing new, so neither carries a tip.
const RUN_OBJECTIVE: &str = "run_to_beacon";
const SPRINT_OBJECTIVE: &str = "sprint_to_dummy";
const DODGE_OBJECTIVE: &str = "dodge_beside_dummy";
const NARROW_OBJECTIVE: &str = "jump_narrow_end";
const WIDE_OBJECTIVE: &str = "sprint_jump_wide_end";

const TIP_LESSON: ContentId = ContentId::new(FIND_YOUR_FOOTING);
/// Toggling run for the beacon run.
pub(crate) const RUN_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("toggle_run"));
/// Holding sprint for the dummy sprint.
pub(crate) const SPRINT_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("sprint"));
/// A dodge beside the dummy.
pub(crate) const DODGE_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("dodge"));
/// A plain jump for the narrow crossing.
pub(crate) const JUMP_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("jump"));
/// Sprinting before takeoff for the wide crossing.
pub(crate) const SPRINT_JUMP_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("sprint_jump"));
/// Walking until stamina recovers, offered while the pool cannot fund
/// the current exercise. Bound to the current objective like the
/// movement tip it unblocks, so it retires with that step.
pub(crate) const RECOVERY_TIP_ID: TipId =
    TipId::new(TIP_LESSON, ContentId::new("stamina_recovery"));

#[cfg(test)]
pub(crate) const ALL_TIP_IDS: [TipId; 6] = [
    RUN_TIP_ID,
    SPRINT_TIP_ID,
    DODGE_TIP_ID,
    JUMP_TIP_ID,
    SPRINT_JUMP_TIP_ID,
    RECOVERY_TIP_ID,
];

#[cfg(not(test))]
const ALL_TIP_IDS: [TipId; 6] = [
    RUN_TIP_ID,
    SPRINT_TIP_ID,
    DODGE_TIP_ID,
    JUMP_TIP_ID,
    SPRINT_JUMP_TIP_ID,
    RECOVERY_TIP_ID,
];

/// One exercise's movement tip: its journal objective, the practice or
/// takeoff zone that re-arms the tip on entry after a timeout, and the
/// controls the popup names in use order. Initial display is Surface-wide
/// so the player sees the control hint before reaching the credit zone
/// rather than after.
#[derive(Clone, Copy)]
struct MovementTip {
    id: TipId,
    objective: &'static str,
    rearm_zone: SurfaceRect,
    controls: &'static [Control],
}

const RUN_TIP: MovementTip = MovementTip {
    id: RUN_TIP_ID,
    objective: RUN_OBJECTIVE,
    rearm_zone: BEACON_PRACTICE_ZONE,
    controls: &[Control::ToggleRun],
};
const SPRINT_TIP: MovementTip = MovementTip {
    id: SPRINT_TIP_ID,
    objective: SPRINT_OBJECTIVE,
    rearm_zone: DUMMY_PRACTICE_ZONE,
    controls: &[Control::Sprint],
};
const DODGE_TIP: MovementTip = MovementTip {
    id: DODGE_TIP_ID,
    objective: DODGE_OBJECTIVE,
    rearm_zone: DUMMY_PRACTICE_ZONE,
    controls: &[Control::Dodge],
};
const JUMP_TIP: MovementTip = MovementTip {
    id: JUMP_TIP_ID,
    objective: NARROW_OBJECTIVE,
    rearm_zone: NARROW_CROSSING.takeoff,
    controls: &[Control::Jump],
};
const SPRINT_JUMP_TIP: MovementTip = MovementTip {
    id: SPRINT_JUMP_TIP_ID,
    objective: WIDE_OBJECTIVE,
    rearm_zone: WIDE_CROSSING.takeoff,
    controls: &[Control::Sprint, Control::Jump],
};

fn movement_tip(objective: &str) -> Option<MovementTip> {
    match objective {
        RUN_OBJECTIVE => Some(RUN_TIP),
        SPRINT_OBJECTIVE => Some(SPRINT_TIP),
        DODGE_OBJECTIVE => Some(DODGE_TIP),
        NARROW_OBJECTIVE => Some(JUMP_TIP),
        WIDE_OBJECTIVE => Some(SPRINT_JUMP_TIP),
        _ => None,
    }
}

impl MovementTip {
    fn request(self) -> TipRequest {
        TipRequest {
            id: self.id,
            priority: TipPriority::Normal,
            controls: self.controls,
            objective: Some(TipObjective::new(FIND_YOUR_FOOTING, self.objective)),
        }
    }
}

/// Whether the pool cannot fund the current exercise under the current
/// movement rules: sprinting needs a non-empty pool, a dodge or jump
/// needs its stamina cost. Run toggles cost nothing, so the beacon run
/// never offers recovery help.
fn stamina_blocks(
    objective: &str,
    stamina: Option<&Stamina>,
    costs: Option<&MovementCosts>,
) -> bool {
    let Some(stamina) = stamina else {
        return false;
    };
    match objective {
        SPRINT_OBJECTIVE => stamina.is_empty(),
        DODGE_OBJECTIVE => costs.is_some_and(|costs| !stamina.can_spend(costs.dodge)),
        NARROW_OBJECTIVE => costs.is_some_and(|costs| !stamina.can_spend(costs.jump)),
        WIDE_OBJECTIVE => {
            stamina.is_empty() || costs.is_some_and(|costs| !stamina.can_spend(costs.jump))
        }
        _ => false,
    }
}

/// Whether any drill tip currently has an entry, checked through a
/// shared borrow so idle frames never take mutable access.
fn any_tip_present(tips: &TutorialTips) -> bool {
    ALL_TIP_IDS.iter().any(|id| tips.has_entry(*id))
}

/// Retire every drill tip immediately, for hard interrupts like hostility
/// where combat takes over right away.
fn retire_all_tips_immediately(tips: &mut TutorialTips) {
    for id in ALL_TIP_IDS {
        if tips.has_entry(id) {
            tips.retire_immediately(id);
        }
    }
}

/// Retire every drill tip, movement and recovery alike, allowing the
/// currently visible tip to finish its minimum reading hold.
fn retire_all_tips(tips: &mut TutorialTips) {
    for id in ALL_TIP_IDS {
        if tips.can_retire(id) {
            tips.retire(id);
        }
    }
}

/// Request, withdraw, and retire the current exercise's tip from live
/// journal state, area, and stamina. Tips show anywhere on the campaign
/// Surface (grounded or airborne) so the player sees each instruction
/// before entering the credit zone. Entering `tip.rearm_zone` after a
/// tip times out re-arms it once per entry so travelling slowly or
/// retrying after a miss never loses the hint for good. Requests happen
/// only once per entry and withdrawals only from a live state, so idle
/// frames never mutate `TutorialTips`. While dialogue is open nothing is
/// requested: the tip connects to the exercise only after the
/// conversation closes (the tutorial tick also hides and pauses tips
/// behind dialogue). Hostile drills clear everything immediately;
/// completed drills let the visible tip finish its minimum hold.
pub(super) fn sync_footing_tips(
    journal: Option<Res<QuestJournal>>,
    security: Option<Res<OutpostSecurity>>,
    layout: Option<Res<WorldLayout>>,
    dialogue: Option<Res<Dialogue>>,
    players: Query<
        (
            &Player,
            &Transform,
            Option<&Stamina>,
            Option<&MovementCosts>,
        ),
        Without<Dead>,
    >,
    tips: Option<ResMut<TutorialTips>>,
    mut zone_entry: Local<Option<(TipId, bool)>>,
) {
    let Some(mut tips) = tips else {
        return;
    };
    let Some(journal) = journal.as_deref() else {
        return;
    };
    let hostile = journal.guard_hostile() || security.as_deref().is_some_and(|alarm| alarm.hostile);
    let Some(tip) = journal
        .current_objective(FIND_YOUR_FOOTING)
        .and_then(movement_tip)
    else {
        *zone_entry = None;
        if any_tip_present(&tips) {
            if hostile {
                retire_all_tips_immediately(&mut tips);
            } else if journal.status(FIND_YOUR_FOOTING).is_some() {
                retire_all_tips(&mut tips);
            }
        }
        return;
    };
    if hostile {
        *zone_entry = None;
        if any_tip_present(&tips) {
            retire_all_tips_immediately(&mut tips);
        }
        return;
    }
    if dialogue.as_deref().is_some_and(Dialogue::is_open) {
        return;
    }
    let Ok((player, transform, stamina, costs)) = players.single() else {
        return;
    };
    let in_context =
        layout.as_deref() == Some(&WorldLayout::Campaign) && player.area == Area::Surface;
    if !in_context {
        *zone_entry = None;
        if tips.can_withdraw(tip.id) {
            tips.withdraw(tip.id);
        }
        if tips.can_withdraw(RECOVERY_TIP_ID) {
            tips.withdraw(RECOVERY_TIP_ID);
        }
        return;
    }
    let in_zone = tip.rearm_zone.contains_xz(transform.translation.xz());
    let entered_zone =
        matches!(*zone_entry, Some((prev_id, false)) if prev_id == tip.id) && in_zone;
    *zone_entry = Some((tip.id, in_zone));
    for id in ALL_TIP_IDS {
        if id != tip.id && id != RECOVERY_TIP_ID && tips.can_retire(id) {
            tips.retire(id);
        }
    }
    if tips.is_enabled() && entered_zone && tips.is_exhausted(tip.id) {
        tips.rearm_exhausted(tip.id);
    }
    if tips.is_enabled() && (!tips.has_entry(tip.id) || tips.is_pending_withdraw(tip.id)) {
        tips.request(tip.request());
    }
    if stamina_blocks(tip.objective, stamina, costs) {
        if tips.is_enabled()
            && (!tips.has_entry(RECOVERY_TIP_ID) || tips.is_pending_withdraw(RECOVERY_TIP_ID))
        {
            tips.request(TipRequest {
                id: RECOVERY_TIP_ID,
                priority: TipPriority::Recovery,
                controls: &[Control::Forward],
                objective: Some(TipObjective::new(FIND_YOUR_FOOTING, tip.objective)),
            });
        }
    } else if tips.can_retire(RECOVERY_TIP_ID) {
        tips.retire(RECOVERY_TIP_ID);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        quest::QuestAction,
        test_app::{base_app, finish_app},
        ui::tutorial::{
            TIP_MIN_VISIBLE_SECONDS, TIP_REARM_COOLDOWN_SECONDS, TIP_VISIBLE_SECONDS,
            TutorialPlugin,
        },
        world::training_ground::TRAINING_GROUND_ZONE,
    };
    use std::time::Duration;

    const TIP_TEST_STEP_MS: u64 = 20;

    fn tip_app(actions: &[QuestAction], xz: Vec2, stamina_current: f64) -> (App, Entity) {
        let mut journal = crate::quest::test_journal();
        for &action in actions {
            journal.record(action);
        }
        journal.take_completion_xp();
        let mut app = base_app(Duration::from_millis(TIP_TEST_STEP_MS));
        app.insert_resource(journal)
            .insert_resource(WorldLayout::Campaign)
            .init_resource::<Dialogue>()
            .init_resource::<OutpostSecurity>()
            .add_plugins(TutorialPlugin);
        let mut player = Player::default();
        player.grounded = true;
        let mut stamina = Stamina::new(100.0, 5.0);
        stamina.set_current(stamina_current);
        let entity = app
            .world_mut()
            .spawn((
                player,
                Transform::from_xyz(xz.x, 0.0, xz.y),
                stamina,
                MovementCosts::default(),
            ))
            .id();
        finish_app(&mut app, 0);
        (app, entity)
    }

    fn visible_tip(app: &App) -> Option<TipId> {
        app.world()
            .resource::<TutorialTips>()
            .visible_tip()
            .map(|tip| tip.id)
    }

    #[test]
    fn footing_tips_follow_the_current_exercise_zone_and_stamina() {
        use QuestAction as Action;

        let to_run = [Action::AcceptedFindYourFooting];
        let to_sprint = [Action::AcceptedFindYourFooting, Action::RanToBeacon];
        let to_dodge = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
        ];
        let to_reach = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
            Action::DodgedBesideDummy,
        ];
        let to_narrow = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
            Action::DodgedBesideDummy,
            Action::ReachedTrainingGround,
        ];
        let to_wide = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
            Action::DodgedBesideDummy,
            Action::ReachedTrainingGround,
            Action::JumpedNarrowFissure,
        ];
        let to_report = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
            Action::DodgedBesideDummy,
            Action::ReachedTrainingGround,
            Action::JumpedNarrowFissure,
            Action::SprintJumpedWideFissure,
        ];

        // Each row: label, journal steps granting the objective, player
        // position, stamina pool, and the tip that must be visible.
        let cases: Vec<(&str, &[QuestAction], Vec2, f64, Option<TipId>)> = vec![
            (
                "run tip shows anywhere on the surface, not only at the beacon",
                &to_run,
                Vec2::new(-4.22, -11.23),
                100.0,
                Some(RUN_TIP_ID),
            ),
            (
                "sprint tip shows anywhere on the surface, not only at the dummy",
                &to_sprint,
                BEACON_PRACTICE_ZONE.center(),
                100.0,
                Some(SPRINT_TIP_ID),
            ),
            (
                "empty pool offers recovery instead of sprint",
                &to_sprint,
                DUMMY_PRACTICE_ZONE.center(),
                0.0,
                Some(RECOVERY_TIP_ID),
            ),
            (
                "dodge tip shows away from the dummy",
                &to_dodge,
                Vec2::ZERO,
                100.0,
                Some(DODGE_TIP_ID),
            ),
            (
                "pool below the dodge cost offers recovery",
                &to_dodge,
                DUMMY_PRACTICE_ZONE.center(),
                1.0,
                Some(RECOVERY_TIP_ID),
            ),
            (
                "reaching the training ground teaches nothing new",
                &to_reach,
                TRAINING_GROUND_ZONE.center(),
                100.0,
                None,
            ),
            (
                "jump tip shows before reaching the narrow takeoff slab",
                &to_narrow,
                TRAINING_GROUND_ZONE.center(),
                100.0,
                Some(JUMP_TIP_ID),
            ),
            (
                "pool below the jump cost offers recovery at the narrow end",
                &to_narrow,
                NARROW_CROSSING.takeoff.center(),
                1.0,
                Some(RECOVERY_TIP_ID),
            ),
            (
                "sprint-jump tip shows before reaching the wide takeoff slab",
                &to_wide,
                Vec2::ZERO,
                100.0,
                Some(SPRINT_JUMP_TIP_ID),
            ),
            (
                "empty pool offers recovery instead of the sprint-jump",
                &to_wide,
                WIDE_CROSSING.takeoff.center(),
                0.0,
                Some(RECOVERY_TIP_ID),
            ),
            (
                "the report step carries no tip",
                &to_report,
                BEACON_PRACTICE_ZONE.center(),
                100.0,
                None,
            ),
        ];
        for (label, actions, xz, stamina, expected) in cases {
            let (mut app, _) = tip_app(actions, xz, stamina);
            app.update();
            app.update();
            assert_eq!(visible_tip(&app), expected, "{label}");
            if expected.is_none() {
                let tips = app.world().resource::<TutorialTips>();
                assert!(
                    ALL_TIP_IDS.iter().all(|id| !tips.has_entry(*id)),
                    "{label}: no drill tip may linger"
                );
            }
        }
    }

    #[test]
    fn footing_recovery_preempts_then_retires_and_hostility_clears_every_tip() {
        let to_wide = [
            QuestAction::AcceptedFindYourFooting,
            QuestAction::RanToBeacon,
            QuestAction::SprintedToDummy,
            QuestAction::DodgedBesideDummy,
            QuestAction::ReachedTrainingGround,
            QuestAction::JumpedNarrowFissure,
        ];
        let (mut app, player) = tip_app(&to_wide, WIDE_CROSSING.takeoff.center(), 0.0);
        app.update();
        app.update();
        assert_eq!(visible_tip(&app), Some(RECOVERY_TIP_ID));
        assert!(
            app.world()
                .resource::<TutorialTips>()
                .has_entry(SPRINT_JUMP_TIP_ID),
            "the movement tip waits behind recovery advice"
        );

        // Stamina recovers: recovery finishes its minimum display hold
        // before retiring and revealing the movement tip.
        use az::CheckedAs;
        let ticks_for = |seconds: f32| {
            let ms = ((f64::from(seconds) + 0.5) * 1000.0)
                .ceil()
                .checked_as::<u64>()
                .expect("duration budget fits in u64");
            usize::try_from(ms.div_ceil(TIP_TEST_STEP_MS)).expect("duration budget fits in usize")
        };

        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_current(100.0);
        app.update();
        assert_eq!(
            visible_tip(&app),
            Some(RECOVERY_TIP_ID),
            "recovery stays visible through its minimum hold"
        );
        let mut showed_movement = false;
        for _ in 0..ticks_for(TIP_MIN_VISIBLE_SECONDS) {
            app.update();
            if visible_tip(&app) == Some(SPRINT_JUMP_TIP_ID) {
                showed_movement = true;
                break;
            }
        }
        assert!(
            showed_movement,
            "movement tip appears once recovery finishes its hold"
        );

        // Leaving the surface holds the tip for its minimum window
        // before entering re-arm cooldown; returning immediately inside
        // the cooldown shows nothing, and returning afterward re-offers it.
        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .area = Area::OldRelay;
        let mut withdrew = false;
        for _ in 0..ticks_for(TIP_MIN_VISIBLE_SECONDS) {
            app.update();
            if visible_tip(&app).is_none() {
                withdrew = true;
                break;
            }
        }
        assert!(
            withdrew,
            "leaving the surface withdraws the tip after its hold"
        );
        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .area = Area::Surface;
        app.update();
        assert_eq!(visible_tip(&app), None, "inside the re-arm cooldown");
        // Wait out the re-arm cooldown on condition, with the budget
        // derived from the cooldown itself and this app's fixed step.
        let mut rearmed = false;
        for _ in 0..ticks_for(TIP_REARM_COOLDOWN_SECONDS) {
            app.update();
            if visible_tip(&app) == Some(SPRINT_JUMP_TIP_ID) {
                rearmed = true;
                break;
            }
        }
        assert!(rearmed, "returning after the cooldown re-arms the tip");

        // Let the wide sprint-jump tip time out while away from its takeoff
        // slab: entering the slab afterwards re-arms it once, and staying
        // inside after a timeout does not nag in a loop.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = Vec3::ZERO;
        app.update();
        assert_eq!(visible_tip(&app), Some(SPRINT_JUMP_TIP_ID));
        let mut timed_out = false;
        for _ in 0..ticks_for(TIP_VISIBLE_SECONDS + 1.0) {
            app.update();
            if visible_tip(&app).is_none() {
                timed_out = true;
                break;
            }
        }
        assert!(timed_out, "tip times out while travelling away from zone");
        let slab = WIDE_CROSSING.takeoff.center();
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = Vec3::new(slab.x, 0.0, slab.y);
        app.update();
        assert_eq!(
            visible_tip(&app),
            Some(SPRINT_JUMP_TIP_ID),
            "entering the takeoff slab re-arms a timed-out tip"
        );
        for _ in 0..ticks_for(TIP_VISIBLE_SECONDS + 1.0) {
            app.update();
            if visible_tip(&app).is_none() {
                break;
            }
        }
        app.update();
        assert_eq!(
            visible_tip(&app),
            None,
            "staying inside the slab after timeout does not re-arm in a loop"
        );

        // Hostility fails the drill: the alarm and its journal mirror
        // clear the current tip and every waiting entry with it.
        app.world_mut().resource_mut::<OutpostSecurity>().hostile = true;
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .sync_guard_hostility(true);
        app.update();
        app.update();
        let tips = app.world().resource::<TutorialTips>();
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(FIND_YOUR_FOOTING),
            Some(crate::quest::QuestStatus::Failed)
        );
        assert!(
            ALL_TIP_IDS.iter().all(|id| !tips.has_entry(*id)),
            "hostility clears current and pending tips, recovery included"
        );
        assert_eq!(tips.visible_tip().map(|tip| tip.id), None);
    }

    #[test]
    fn footing_tips_wait_for_dialogue_to_close_and_stay_off_when_disabled() {
        let (mut app, _) = tip_app(
            &[QuestAction::AcceptedFindYourFooting],
            BEACON_PRACTICE_ZONE.center(),
            100.0,
        );
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("A conversation at the beacon.");
        app.update();
        app.update();
        assert!(
            !app.world().resource::<TutorialTips>().has_entry(RUN_TIP_ID),
            "no tip is requested while dialogue is open"
        );

        *app.world_mut().resource_mut::<Dialogue>() = Dialogue::default();
        app.update();
        app.update();
        assert_eq!(visible_tip(&app), Some(RUN_TIP_ID));

        // Disabling tutorials clears live tips and requests none; the
        // journal objective is untouched either way.
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .set_enabled(false);
        app.update();
        app.update();
        assert_eq!(visible_tip(&app), None);
        assert!(!app.world().resource::<TutorialTips>().has_entry(RUN_TIP_ID));
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::RanToBeacon)
        );

        // Re-enabling considers only the exercise in front of the player.
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .set_enabled(true);
        app.update();
        app.update();
        assert_eq!(visible_tip(&app), Some(RUN_TIP_ID));
    }
}
