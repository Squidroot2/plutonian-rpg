//! Desktop smoke scenario exercising the shared temporary status lifecycle (#897)
//! and the playable Battlemage perk trigger (#804).
//!
//! The first discount grant and its refresh are real staff-origin hits on
//! Nemi through combat confirmation; later phases re-arm the same
//! perk-keyed charge with scenario events before sleep, reload and
//! transfer. Real gameplay inputs drive grant and refresh provenance,
//! discounted affordability on the Power HUD, cast start reservation,
//! dodge cancellation release, retry, discounted payment, cooldown,
//! return to ordinary pricing, Nemi slow and recovery via a real melee
//! hit, and clearing stale indicators on plain Sleep, checkpoint reload,
//! and Area transfer.
//!
//! Input, state assertions, and screenshot captures run on separate frames.

use super::{ClickPhase, SmokeCommands, capture, input::send_click_at, world};
use crate::{
    GameState,
    attributes::AttributeRanks,
    camera::Orbit,
    combat::{AttackOrigin, Dead, Hit, Uumma},
    combat_feedback::DeathAnimation,
    content::{
        ContentId, ItemKind, Powers, SkillModifierTarget, Skills, StatusAttackKind, Statuses,
    },
    dialogue::Dialogue,
    dungeon::HATCH,
    equipment::{Handedness, WeaponKind},
    interaction::Nearby,
    level::Level,
    nemi::{FleeState, Nemi},
    player::{CharacterProgress, DODGE_KEY, Dodge, PLAYER_GROUND_OFFSET, Player},
    powers::{CastCycle, KnownPowers},
    quest::{QuestAction, QuestJournal},
    save::{RespawnClock, RunSave, STARTING_TENT_BED},
    skills::{SkillContext, SkillModifiers, SkillRanks},
    statuses::{
        ActorStatuses, ConfirmedEventFacts, ConfirmedStatusEvent, StatusEventId,
        StatusGrantCandidate, StatusSourceKey,
    },
    terrain::walkable_height,
    ui::{
        death_screen::ContinueAfterDeath,
        power_hud::{DisplayedPowerState, PowerHudRead, format_cost_badge},
        sleep_allocation::SleepAllocation,
        status_hud::{StatusHudRead, StatusHudState},
    },
    weapon::{GRIP_SIDE, Hand, WeaponAttack},
    world::{Area, SmokeRun},
};
use avian3d::prelude::*;
use bevy::{
    app::AppExit, ecs::system::SystemParam, picking::pointer::PointerInput, prelude::*,
    render::view::screenshot::Screenshot, window::PrimaryWindow,
};
use std::time::Duration;

const HEAL_POWER: ContentId = ContentId::new("heal");
const DISCOUNT_ID: ContentId = ContentId::new("next_cast_discount");
const SLOW_ID: ContentId = ContentId::new("timed_movement_slow");
const BATTLEMAGE_ID: ContentId = ContentId::new("battlemage");
const SCENARIO_SLOW_GRANT: ContentId = ContentId::new("scenario_slow_hit");
/// Virtual time budget: covers the 6s cooldown, Nemi's 4s slow recovery,
/// two full sleeps, death reload, and an Old Relay transfer with margin.
pub(super) const STATUSES_TIMEOUT: Duration = Duration::from_secs(180);
const CONTINUE_RESPONSE_DEADLINE: Duration = Duration::from_millis(500);
const HATCH_APPROACH_OFFSET_M: f32 = 1.35;
const GROUND_PROBE_HEIGHT_M: f32 = 1.4;
const GROUND_PROBE_RANGE_M: f32 = 6.0;
const COURTYARD_PROBE: Vec3 = Vec3::new(3.8, 4.0, -4.5);
const COURTYARD_LOOK_TARGET: Vec3 = Vec3::new(0.0, 2.5, 5.0);
const COURTYARD_PITCH_RAD: f32 = 0.14;
/// Offset between discounted and base cost used to prove ordinary pricing
/// cannot afford the cast while the discount can.
const AFFORDABILITY_GAP_BUFFER: f64 = 1.0;

#[derive(Resource, Debug, Default)]
pub(super) enum StatusesCheck {
    #[default]
    Setup,
    AssertShortage,
    EmitGrant,
    AssertGranted {
        base_cost: f64,
        discounted_cost: f64,
        uumma_before: f64,
    },
    EmitRefresh {
        base_cost: f64,
        discounted_cost: f64,
        uumma_before: f64,
    },
    AssertRefreshed {
        base_cost: f64,
        discounted_cost: f64,
        uumma_before: f64,
    },
    WaitGrantedCapture {
        capture: Entity,
        base_cost: f64,
        discounted_cost: f64,
    },
    PressCastForCancel {
        base_cost: f64,
        discounted_cost: f64,
    },
    AssertReserved {
        base_cost: f64,
        discounted_cost: f64,
        uumma_before: f64,
    },
    WaitReservedCapture {
        capture: Entity,
        base_cost: f64,
        discounted_cost: f64,
        uumma_before: f64,
    },
    PressDodgeCancel {
        base_cost: f64,
        discounted_cost: f64,
        uumma_before: f64,
    },
    AssertReleased {
        base_cost: f64,
        discounted_cost: f64,
        uumma_before: f64,
        frames_waited: u8,
    },
    WaitDodgeFinish {
        base_cost: f64,
        discounted_cost: f64,
    },
    PressCastRetry {
        base_cost: f64,
        discounted_cost: f64,
    },
    WaitCastComplete {
        base_cost: f64,
        discounted_cost: f64,
        last_uumma: f64,
    },
    AssertCooldown {
        base_cost: f64,
    },
    WaitCooldownCapture {
        capture: Entity,
    },
    WaitCooldownExpire {
        base_cost: f64,
    },

    GoToTentForSleep,
    OpenTentForSleep,
    SelectPlainSleepMoveUp,
    SelectPlainSleepConfirm,
    WaitPlainSleep {
        day_before: u32,
    },
    AssertClearedAfterSleep {
        base_cost: f64,
    },

    OpenTentForSave,
    SleepMenuSave {
        day_before: u32,
    },
    WaitBedSave {
        day_before: u32,
    },
    GrantBeforeReload,
    AssertVisibleBeforeReload,
    CollapseForReload,
    GoToGameOver {
        defeated: Entity,
        click: ClickPhase,
        released_at: Option<Duration>,
    },
    AssertClearedAfterReload {
        base_cost: f64,
    },

    ApproachNemi,
    AttackNemi,
    WaitNemiSlowed {
        started: Duration,
    },
    WaitNemiSlowCapture {
        capture: Entity,
    },
    WaitNemiRecovered {
        started: Duration,
    },

    GoToHatch,
    GrantBeforeTransfer,
    AssertVisibleBeforeTransfer,
    InteractHatch,
    WaitRelayArea,
    AssertClearedAfterTransfer {
        base_cost: f64,
    },
    WaitTransferCapture {
        capture: Entity,
    },
}

#[derive(SystemParam)]
pub(super) struct StatusesContext<'w, 's> {
    phase: ResMut<'w, StatusesCheck>,
    run: Res<'w, SmokeRun>,
    run_save: Res<'w, RunSave>,
    clock: Res<'w, RespawnClock>,
    time: Res<'w, Time<Virtual>>,
    next: Res<'w, NextState<GameState>>,
    powers: Option<Res<'w, Powers>>,
    skills_catalog: Option<Res<'w, Skills>>,
    statuses_catalog: Option<Res<'w, Statuses>>,
    dialogue: Res<'w, Dialogue>,
    nearby: Res<'w, Nearby>,
    journal: ResMut<'w, QuestJournal>,
    orbit: ResMut<'w, Orbit>,
    spatial: SpatialQuery<'w, 's>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
            &'static mut Uumma,
            &'static mut KnownPowers,
            &'static CastCycle,
            &'static ActorStatuses,
            &'static WeaponAttack,
            &'static mut SkillRanks,
            &'static mut SkillModifiers,
            &'static mut CharacterProgress,
            &'static mut AttributeRanks,
        ),
        Without<Nemi>,
    >,
    nemi: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            &'static FleeState,
            &'static ActorStatuses,
        ),
        (With<Nemi>, Without<Player>, Without<Dead>),
    >,
    guards: Query<'w, 's, Entity, With<crate::guard::GuardPost>>,
    status_hud: StatusHudRead<'w, 's>,
    power_hud: PowerHudRead<'w, 's>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    buttons: ResMut<'w, ButtonInput<MouseButton>>,
    events: MessageWriter<'w, ConfirmedStatusEvent>,
    hits: MessageWriter<'w, Hit>,
    exit: MessageWriter<'w, AppExit>,
    commands: SmokeCommands<'w, 's>,
}

/// Re-arm the perk charge for the sleep, reload and transfer lifecycle
/// phases, under the same source identity a confirmed staff hit grants.
fn staff_grant_event(player: Entity, event_id: u64) -> ConfirmedStatusEvent {
    ConfirmedStatusEvent {
        event_id: Some(StatusEventId(event_id)),
        source_actor: player,
        target_actor: Some(player),
        facts: ConfirmedEventFacts::Hit {
            attack_kind: StatusAttackKind::Melee,
            weapon_handedness: Handedness::TwoHanded,
            weapon_kind: WeaponKind::Staff,
        },
        candidates: vec![StatusGrantCandidate {
            effect_id: DISCOUNT_ID,
            grant_id: BATTLEMAGE_ID,
        }],
    }
}

/// One staff swing impact on `target`, carrying the swing origin captured
/// at generation exactly as the player's real staff strike produces it.
fn staff_hit(player: Entity, target: Entity) -> Hit {
    Hit {
        source: player,
        target,
        damage: 1,
        contact: None,
        origin: AttackOrigin::Swing {
            hand: Hand::Main,
            item: ItemKind::HushcapStaff,
            weapon: WeaponKind::Staff,
        },
    }
}

fn player_slow_event(player: Entity, event_id: u64) -> ConfirmedStatusEvent {
    ConfirmedStatusEvent {
        event_id: Some(StatusEventId(event_id)),
        source_actor: player,
        target_actor: Some(player),
        facts: ConfirmedEventFacts::Hit {
            attack_kind: StatusAttackKind::Melee,
            weapon_handedness: Handedness::OneHanded,
            weapon_kind: WeaponKind::Shortsword,
        },
        candidates: vec![StatusGrantCandidate {
            effect_id: SLOW_ID,
            grant_id: SCENARIO_SLOW_GRANT,
        }],
    }
}

fn staff_source_key(player: Entity) -> StatusSourceKey {
    StatusSourceKey {
        effect_id: DISCOUNT_ID,
        grant_id: BATTLEMAGE_ID,
        source_actor: player,
    }
}

/// Effective ordinary price (permanent modifiers included) and the price
/// once the perk discount applies, read from the shipped catalogs so the
/// scenario follows retuning instead of pinning numbers.
fn cost_pair(ctx: &StatusesContext<'_, '_>, powers: &Powers, catalog: &Statuses) -> (f64, f64) {
    // The scenario player stands still at every price assertion, matching
    // the stationary fact the cast quote reads.
    let permanent = ctx.player.10.multiplier(
        SkillModifierTarget::PowerCost,
        &SkillContext {
            stationary: true,
            ..SkillContext::default()
        },
    );
    let base = f64::from(powers.get(HEAL_POWER).expect("shipped Heal power").cost) * permanent;
    let discount = catalog
        .get(DISCOUNT_ID)
        .expect("shipped next_cast_discount");
    let discounted = base * (1.0 - f64::from(discount.strength.amount) / 100.0);
    assert!(
        discounted + AFFORDABILITY_GAP_BUFFER < base,
        "discount must open a gap between discounted ({discounted}) and base ({base}) cost"
    );
    (base, discounted)
}

fn set_uumma_exact(uumma: &mut Uumma, target: f64) {
    let max = uumma.maximum();
    let clamped = target.clamp(0.0, max);
    let current = uumma.current();
    if current > clamped {
        uumma.spend(current - clamped);
    } else if current < clamped {
        uumma.recover(clamped - current);
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<StatusesCheck>().add_systems(
        PreUpdate,
        (
            drive_playing
                .after(bevy::input::InputSystems)
                .before(bevy::picking::PickingSystems::ProcessInput)
                .before(crate::player::input)
                .before(crate::ui::pause)
                .run_if(in_state(GameState::Playing)),
            drive_sleep_menu
                .after(bevy::input::InputSystems)
                .before(bevy::picking::PickingSystems::ProcessInput)
                .run_if(in_state(GameState::SleepMenu)),
            drive_game_over
                .before(bevy::picking::PickingSystems::ProcessInput)
                .run_if(in_state(GameState::GameOver)),
        ),
    );
}

pub(super) fn drive_playing(mut ctx: StatusesContext<'_, '_>) {
    ctx.keys.reset_all();
    ctx.buttons.reset_all();
    if matches!(*ctx.phase, StatusesCheck::Setup) {
        drive_setup(&mut ctx);
    } else if matches!(
        *ctx.phase,
        StatusesCheck::AssertShortage
            | StatusesCheck::EmitGrant
            | StatusesCheck::AssertGranted { .. }
            | StatusesCheck::EmitRefresh { .. }
            | StatusesCheck::AssertRefreshed { .. }
            | StatusesCheck::WaitGrantedCapture { .. }
            | StatusesCheck::PressCastForCancel { .. }
            | StatusesCheck::AssertReserved { .. }
            | StatusesCheck::WaitReservedCapture { .. }
    ) {
        drive_grant_and_reserve(&mut ctx);
    } else if matches!(
        *ctx.phase,
        StatusesCheck::PressDodgeCancel { .. }
            | StatusesCheck::AssertReleased { .. }
            | StatusesCheck::WaitDodgeFinish { .. }
            | StatusesCheck::PressCastRetry { .. }
            | StatusesCheck::WaitCastComplete { .. }
            | StatusesCheck::AssertCooldown { .. }
            | StatusesCheck::WaitCooldownCapture { .. }
            | StatusesCheck::WaitCooldownExpire { .. }
    ) {
        drive_cancel_and_cooldown(&mut ctx);
    } else if matches!(
        *ctx.phase,
        StatusesCheck::GoToTentForSleep
            | StatusesCheck::OpenTentForSleep
            | StatusesCheck::SelectPlainSleepMoveUp
            | StatusesCheck::SelectPlainSleepConfirm
            | StatusesCheck::WaitPlainSleep { .. }
            | StatusesCheck::AssertClearedAfterSleep { .. }
            | StatusesCheck::OpenTentForSave
            | StatusesCheck::SleepMenuSave { .. }
            | StatusesCheck::WaitBedSave { .. }
            | StatusesCheck::GrantBeforeReload
            | StatusesCheck::AssertVisibleBeforeReload
            | StatusesCheck::CollapseForReload
            | StatusesCheck::GoToGameOver { .. }
            | StatusesCheck::AssertClearedAfterReload { .. }
    ) {
        drive_sleep_and_reload(&mut ctx);
    } else {
        drive_nemi_and_transfer(&mut ctx);
    }
}

fn drive_setup(ctx: &mut StatusesContext<'_, '_>) {
    let (Some(powers), Some(catalog), Some(skills)) = (
        ctx.powers.as_deref(),
        ctx.statuses_catalog.as_deref(),
        ctx.skills_catalog.as_deref(),
    ) else {
        return;
    };
    if !ctx.player.1.grounded || ctx.player.1.area != Area::Surface {
        return;
    }
    // Learn the Powers-side route to Battlemage rank one as a confirmed
    // build derives it, so the permanent Power discounts and the
    // staff-hit trigger all come from the shipped catalogs. The build
    // must stay connected and inside its earned budgets for the sleep
    // commits below to validate: advance to the level earning exactly
    // the route's skill points, spend the granted attribute points on
    // the route's catalog minimums (plus any remainder, so both
    // balances read zero at the bed).
    let route = [
        ContentId::new("concentration"),
        ContentId::new("still_focus"),
        BATTLEMAGE_ID,
    ];
    let mut minimums: Vec<(crate::attributes::AttributeId, u8)> = Vec::new();
    for id in route {
        let perk = skills.get(id).expect("shipped route perk");
        for requirement in &perk.ranks[0].requirements {
            match minimums
                .iter_mut()
                .find(|(attribute, _)| *attribute == requirement.attribute)
            {
                Some((_, minimum)) => *minimum = (*minimum).max(requirement.minimum),
                None => minimums.push((requirement.attribute, requirement.minimum)),
            }
        }
    }
    ctx.player.11.advance_to(
        Level::new(u32::try_from(route.len()).expect("route fits in u32") * 2)
            .expect("route level is within the cap"),
    );
    for (attribute, minimum) in &minimums {
        let current = ctx.player.12.rank(*attribute);
        if current < *minimum {
            let raised = ctx.player.12.clone().with_rank(*attribute, *minimum);
            *ctx.player.12 = raised;
            ctx.player.11.unspent = ctx
                .player
                .11
                .unspent
                .saturating_sub(u32::from(minimum - current));
        }
    }
    while ctx.player.11.unspent > 0 {
        let (attribute, _) = minimums[0];
        let raised = ctx
            .player
            .12
            .clone()
            .with_rank(attribute, ctx.player.12.rank(attribute) + 1);
        *ctx.player.12 = raised;
        ctx.player.11.unspent -= 1;
    }
    let ranks = route
        .into_iter()
        .fold(SkillRanks::default(), |ranks, id| ranks.with_rank(id, 1));
    *ctx.player.9 = ranks.clone();
    *ctx.player.10 =
        SkillModifiers::derive(skills, &ranks).expect("shipped battlemage rank derives");
    let (base_cost, discounted_cost) = cost_pair(ctx, powers, catalog);
    let target_uumma = (discounted_cost + base_cost) * 0.5;
    let (_, _, _, _, uumma, known, _, _, _, _, _, _, _) = &mut *ctx.player;
    known.learn(HEAL_POWER);
    known
        .set_active(Some(HEAL_POWER))
        .expect("Heal power is learned");
    // Place Uumma between discounted and ordinary pricing so grant visibly
    // flips affordability without mutating the shipped catalog.
    set_uumma_exact(uumma, target_uumma);
    *ctx.phase = StatusesCheck::AssertShortage;
}

fn drive_grant_and_reserve(ctx: &mut StatusesContext<'_, '_>) {
    let (Some(powers), Some(catalog)) = (ctx.powers.as_deref(), ctx.statuses_catalog.as_deref())
    else {
        return;
    };
    let (base_cost, discounted_cost) = cost_pair(ctx, powers, catalog);
    let player_entity = ctx.player.0;
    let key = staff_source_key(player_entity);
    match *ctx.phase {
        StatusesCheck::AssertShortage => {
            let hud = ctx.power_hud.displayed().expect("active Power HUD visible");
            assert_eq!(hud.power, HEAL_POWER);
            assert_eq!(hud.badge, format_cost_badge(base_cost));
            assert_eq!(hud.state, DisplayedPowerState::InsufficientUumma);
            assert!(ctx.status_hud.displayed().is_empty());
            *ctx.phase = StatusesCheck::EmitGrant;
        }
        StatusesCheck::EmitGrant => {
            let Ok((nemi, _, _, _)) = ctx.nemi.single() else {
                return;
            };
            let uumma_before = ctx.player.4.current();
            ctx.hits.write(staff_hit(player_entity, nemi));
            *ctx.phase = StatusesCheck::AssertGranted {
                base_cost,
                discounted_cost,
                uumma_before,
            };
        }
        StatusesCheck::AssertGranted {
            base_cost,
            discounted_cost,
            uumma_before,
        } => {
            assert_eq!(ctx.player.7.instances().len(), 1);
            assert_eq!(
                ctx.player.7.instances()[0].key,
                key,
                "the confirmed staff hit grants under the battlemage perk identity"
            );
            assert!(!ctx.player.7.is_cooling_down(&key));
            assert!(ctx.player.4.current() >= uumma_before);
            let rows = ctx.status_hud.displayed();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].state, StatusHudState::Active);
            let hud = ctx.power_hud.displayed().expect("Power HUD visible");
            assert_eq!(hud.badge, format_cost_badge(discounted_cost));
            assert_eq!(hud.state, DisplayedPowerState::Discounted);
            *ctx.phase = StatusesCheck::EmitRefresh {
                base_cost,
                discounted_cost,
                uumma_before,
            };
        }
        StatusesCheck::EmitRefresh {
            base_cost,
            discounted_cost,
            uumma_before,
        } => {
            let Ok((nemi, _, _, _)) = ctx.nemi.single() else {
                return;
            };
            ctx.hits.write(staff_hit(player_entity, nemi));
            *ctx.phase = StatusesCheck::AssertRefreshed {
                base_cost,
                discounted_cost,
                uumma_before,
            };
        }
        StatusesCheck::AssertRefreshed {
            base_cost,
            discounted_cost,
            uumma_before,
        } => {
            // Refresh keeps one instance, one use, no spare uses, no cooldown.
            assert_eq!(ctx.player.7.instances().len(), 1);
            let instance = &ctx.player.7.instances()[0];
            assert_eq!(instance.remaining_uses, Some(1));
            assert_eq!(instance.reserved_uses, 0);
            assert!(!ctx.player.7.is_cooling_down(&key));
            assert!(ctx.player.4.current() >= uumma_before);
            let shot = capture(&mut ctx.commands, "statuses-granted");
            *ctx.phase = StatusesCheck::WaitGrantedCapture {
                capture: shot,
                base_cost,
                discounted_cost,
            };
        }
        StatusesCheck::WaitGrantedCapture {
            capture: shot,
            base_cost,
            discounted_cost,
        } if ctx.captures.get(shot).is_err() => {
            *ctx.phase = StatusesCheck::PressCastForCancel {
                base_cost,
                discounted_cost,
            };
        }
        StatusesCheck::PressCastForCancel {
            base_cost,
            discounted_cost,
        } => {
            let target = (discounted_cost + base_cost) * 0.5;
            set_uumma_exact(&mut ctx.player.4, target);
            let uumma_before = ctx.player.4.current();
            ctx.keys.press(KeyCode::KeyQ);
            *ctx.phase = StatusesCheck::AssertReserved {
                base_cost,
                discounted_cost,
                uumma_before,
            };
        }
        StatusesCheck::AssertReserved {
            base_cost,
            discounted_cost,
            uumma_before,
        } => {
            assert!(ctx.player.6.is_casting(), "cast must start under discount");
            assert_eq!(ctx.player.7.instances()[0].reserved_uses, 1);
            assert_eq!(ctx.player.7.instances()[0].available_uses(), Some(0));
            assert!(!ctx.player.7.is_cooling_down(&key));
            let rows = ctx.status_hud.displayed();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].state, StatusHudState::Reserved);
            let shot = capture(&mut ctx.commands, "statuses-reserved");
            *ctx.phase = StatusesCheck::WaitReservedCapture {
                capture: shot,
                base_cost,
                discounted_cost,
                uumma_before,
            };
        }
        StatusesCheck::WaitReservedCapture {
            capture: shot,
            base_cost,
            discounted_cost,
            uumma_before,
        } if ctx.captures.get(shot).is_err() => {
            *ctx.phase = StatusesCheck::PressDodgeCancel {
                base_cost,
                discounted_cost,
                uumma_before,
            };
        }
        _ => {}
    }
}

fn drive_cancel_and_cooldown(ctx: &mut StatusesContext<'_, '_>) {
    let (Some(powers), Some(catalog)) = (ctx.powers.as_deref(), ctx.statuses_catalog.as_deref())
    else {
        return;
    };
    let (base_cost, _) = cost_pair(ctx, powers, catalog);
    let key = staff_source_key(ctx.player.0);
    match *ctx.phase {
        StatusesCheck::PressDodgeCancel {
            base_cost,
            discounted_cost,
            uumma_before,
        } => {
            ctx.keys.press(DODGE_KEY);
            *ctx.phase = StatusesCheck::AssertReleased {
                base_cost,
                discounted_cost,
                uumma_before,
                frames_waited: 0,
            };
        }
        StatusesCheck::AssertReleased {
            base_cost,
            discounted_cost,
            uumma_before,
            frames_waited,
        } => {
            if ctx.player.6.is_casting() && frames_waited < 5 {
                *ctx.phase = StatusesCheck::AssertReleased {
                    base_cost,
                    discounted_cost,
                    uumma_before,
                    frames_waited: frames_waited + 1,
                };
                return;
            }
            assert!(!ctx.player.6.is_casting(), "dodge must cancel the cast");
            assert_eq!(ctx.player.7.instances().len(), 1);
            assert_eq!(ctx.player.7.instances()[0].reserved_uses, 0);
            assert_eq!(ctx.player.7.instances()[0].available_uses(), Some(1));
            assert!(!ctx.player.7.is_cooling_down(&key));
            assert!(
                ctx.player.4.current() >= uumma_before - 0.5,
                "cancelled cast must not spend Uumma"
            );
            let rows = ctx.status_hud.displayed();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].state, StatusHudState::Active);
            *ctx.phase = StatusesCheck::WaitDodgeFinish {
                base_cost,
                discounted_cost,
            };
        }
        StatusesCheck::WaitDodgeFinish {
            base_cost,
            discounted_cost,
        } if !ctx.player.2.active() && ctx.player.1.grounded => {
            *ctx.phase = StatusesCheck::PressCastRetry {
                base_cost,
                discounted_cost,
            };
        }
        StatusesCheck::PressCastRetry {
            base_cost,
            discounted_cost,
        } => {
            let target = (discounted_cost + base_cost) * 0.5;
            set_uumma_exact(&mut ctx.player.4, target);
            let last_uumma = ctx.player.4.current();
            ctx.keys.press(KeyCode::KeyQ);
            *ctx.phase = StatusesCheck::WaitCastComplete {
                base_cost,
                discounted_cost,
                last_uumma,
            };
        }
        StatusesCheck::WaitCastComplete {
            base_cost,
            discounted_cost,
            last_uumma,
        } => {
            if ctx.player.6.is_casting() {
                *ctx.phase = StatusesCheck::WaitCastComplete {
                    base_cost,
                    discounted_cost,
                    last_uumma: ctx.player.4.current(),
                };
                return;
            }
            let paid = last_uumma - ctx.player.4.current();
            assert!(
                (paid - discounted_cost).abs() < 1.0 && (paid - base_cost).abs() > 1.0,
                "retry cast must pay discounted cost {discounted_cost}, not {base_cost}: paid {paid}"
            );
            assert!(
                ctx.player.7.instances().is_empty(),
                "committed charge must be consumed"
            );
            assert!(
                ctx.player.7.is_cooling_down(&key),
                "committing the last use must start the cooldown"
            );
            *ctx.phase = StatusesCheck::AssertCooldown { base_cost };
        }
        StatusesCheck::AssertCooldown { base_cost } => {
            let rows = ctx.status_hud.displayed();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].state, StatusHudState::CoolingDown);
            let hud = ctx.power_hud.displayed().expect("Power HUD visible");
            assert_eq!(hud.badge, format_cost_badge(base_cost));
            assert_eq!(hud.state, DisplayedPowerState::InsufficientUumma);
            let shot = capture(&mut ctx.commands, "statuses-cooldown");
            *ctx.phase = StatusesCheck::WaitCooldownCapture { capture: shot };
        }
        StatusesCheck::WaitCooldownCapture { capture: shot } if ctx.captures.get(shot).is_err() => {
            *ctx.phase = StatusesCheck::WaitCooldownExpire { base_cost };
        }
        StatusesCheck::WaitCooldownExpire { base_cost } if ctx.player.7.is_empty() => {
            assert!(ctx.status_hud.displayed().is_empty());
            let hud = ctx.power_hud.displayed().expect("Power HUD visible");
            assert_eq!(hud.badge, format_cost_badge(base_cost));
            *ctx.phase = StatusesCheck::GoToTentForSleep;
        }
        _ => {}
    }
}

fn drive_sleep_and_reload(ctx: &mut StatusesContext<'_, '_>) {
    let (Some(powers), Some(catalog)) = (ctx.powers.as_deref(), ctx.statuses_catalog.as_deref())
    else {
        return;
    };
    let (base_cost, _) = cost_pair(ctx, powers, catalog);
    let player_entity = ctx.player.0;
    match *ctx.phase {
        StatusesCheck::GoToTentForSleep => {
            ctx.player.3.translation = world::TENT_APPROACH;
            ctx.events.write(staff_grant_event(player_entity, 10));
            ctx.events.write(player_slow_event(player_entity, 11));
            *ctx.phase = StatusesCheck::OpenTentForSleep;
        }
        StatusesCheck::OpenTentForSleep if matches!(*ctx.next, NextState::Unchanged) => {
            if ctx.dialogue.is_open() {
                ctx.keys.press(KeyCode::Escape);
            } else if ctx.player.1.grounded && world::at_bed(&ctx.nearby) {
                assert!(!ctx.status_hud.displayed().is_empty());
                ctx.keys.press(KeyCode::KeyE);
                *ctx.phase = StatusesCheck::SelectPlainSleepMoveUp;
            }
        }
        StatusesCheck::WaitPlainSleep { day_before } => {
            assert_eq!(ctx.clock.day(), day_before + 1);
            *ctx.phase = StatusesCheck::AssertClearedAfterSleep { base_cost };
        }
        StatusesCheck::AssertClearedAfterSleep { base_cost } => {
            assert!(ctx.player.7.is_empty(), "plain sleep must clear statuses");
            assert!(ctx.status_hud.displayed().is_empty());
            let hud = ctx.power_hud.displayed().expect("Power HUD visible");
            assert_eq!(hud.badge, format_cost_badge(base_cost));
            *ctx.phase = StatusesCheck::OpenTentForSave;
        }
        StatusesCheck::OpenTentForSave | StatusesCheck::SleepMenuSave { .. }
            if matches!(*ctx.next, NextState::Unchanged) =>
        {
            if ctx.dialogue.is_open() {
                ctx.keys.press(KeyCode::Escape);
            } else if ctx.player.1.grounded && world::at_bed(&ctx.nearby) {
                ctx.keys.press(KeyCode::KeyE);
                *ctx.phase = StatusesCheck::SleepMenuSave {
                    day_before: ctx.clock.day(),
                };
            }
        }
        StatusesCheck::WaitBedSave { day_before } => {
            world::assert_checkpoint_bed(&ctx.run_save, STARTING_TENT_BED);
            assert_eq!(ctx.clock.day(), day_before + 1);
            *ctx.phase = StatusesCheck::GrantBeforeReload;
        }
        StatusesCheck::GrantBeforeReload => {
            ctx.events.write(staff_grant_event(player_entity, 20));
            ctx.events.write(player_slow_event(player_entity, 21));
            *ctx.phase = StatusesCheck::AssertVisibleBeforeReload;
        }
        StatusesCheck::AssertVisibleBeforeReload => {
            assert!(!ctx.status_hud.displayed().is_empty());
            *ctx.phase = StatusesCheck::CollapseForReload;
        }
        StatusesCheck::CollapseForReload => {
            let defeated = ctx.player.0;
            world::defeat(&mut ctx.hits, defeated);
            *ctx.phase = StatusesCheck::GoToGameOver {
                defeated,
                click: ClickPhase::Move,
                released_at: None,
            };
        }
        StatusesCheck::GoToGameOver {
            released_at: Some(_),
            ..
        } => {
            *ctx.phase = StatusesCheck::AssertClearedAfterReload { base_cost };
        }
        StatusesCheck::AssertClearedAfterReload { base_cost } => {
            assert!(
                ctx.player.7.is_empty(),
                "checkpoint reload must clear stale statuses"
            );
            assert!(ctx.status_hud.displayed().is_empty());
            let hud = ctx.power_hud.displayed().expect("Power HUD visible");
            assert_eq!(hud.badge, format_cost_badge(base_cost));
            *ctx.phase = StatusesCheck::ApproachNemi;
        }
        _ => {}
    }
}

fn drive_nemi_and_transfer(ctx: &mut StatusesContext<'_, '_>) {
    let (Some(powers), Some(catalog)) = (ctx.powers.as_deref(), ctx.statuses_catalog.as_deref())
    else {
        return;
    };
    let (base_cost, _) = cost_pair(ctx, powers, catalog);
    let player_entity = ctx.player.0;
    match *ctx.phase {
        StatusesCheck::ApproachNemi => {
            let Ok((_, nemi_transform, _, _)) = ctx.nemi.single() else {
                return;
            };
            // Isolate Nemi only after the bed checkpoint is saved so the
            // checkpoint snapshot retains every authored guard post.
            for guard in &ctx.guards {
                ctx.commands.ecs.entity(guard).despawn();
            }
            let nemi_pos = nemi_transform.translation;
            place_in_courtyard(ctx);
            let dir = (ctx.player.3.translation - nemi_pos)
                .with_y(0.0)
                .normalize_or(Vec3::Z);
            let stand = nemi_pos + dir * 1.5;
            place_player_at(ctx, &[], Vec3::new(stand.x, GROUND_PROBE_HEIGHT_M, stand.z));
            aim_polearm(&mut ctx.orbit, ctx.player.3.translation, nemi_pos);
            ctx.player.3.rotation = Quat::from_rotation_y(ctx.orbit.yaw + std::f32::consts::PI);
            *ctx.phase = StatusesCheck::AttackNemi;
        }
        StatusesCheck::AttackNemi => {
            let Ok((_, nemi_transform, _, _)) = ctx.nemi.single() else {
                return;
            };
            aim_polearm(
                &mut ctx.orbit,
                ctx.player.3.translation,
                nemi_transform.translation,
            );
            ctx.buttons.press(MouseButton::Left);
            *ctx.phase = StatusesCheck::WaitNemiSlowed {
                started: ctx.time.elapsed(),
            };
        }
        StatusesCheck::WaitNemiSlowed { started } => {
            let Ok((_, _, _, nemi_statuses)) = ctx.nemi.single() else {
                panic!("Nemi must survive the slowing melee hit");
            };
            if !nemi_statuses.instances().is_empty() {
                let (factor, _) = nemi_statuses.movement_adjustment(catalog);
                assert!(
                    factor < 1.0,
                    "confirmed melee hit must apply a movement slow to Nemi: factor={factor}"
                );
                let shot = capture(&mut ctx.commands, "statuses-nemi-slowed");
                *ctx.phase = StatusesCheck::WaitNemiSlowCapture { capture: shot };
            } else if ctx.time.elapsed() - started > Duration::from_secs(3) {
                *ctx.phase = StatusesCheck::AttackNemi;
            }
        }
        StatusesCheck::WaitNemiSlowCapture { capture: shot } if ctx.captures.get(shot).is_err() => {
            *ctx.phase = StatusesCheck::WaitNemiRecovered {
                started: ctx.time.elapsed(),
            };
        }
        StatusesCheck::WaitNemiRecovered { started } => {
            let Ok((_, _, _, nemi_statuses)) = ctx.nemi.single() else {
                panic!("Nemi must stay alive through slow recovery");
            };
            if nemi_statuses.instances().is_empty() {
                let (factor, _) = nemi_statuses.movement_adjustment(catalog);
                assert!(
                    (factor - 1.0).abs() < 1e-6,
                    "Nemi movement factor must return to 1.0 after slow expires: {factor}"
                );
                *ctx.phase = StatusesCheck::GoToHatch;
            } else {
                assert!(
                    ctx.time.elapsed() - started < Duration::from_secs(10),
                    "Nemi slow did not expire within deadline"
                );
            }
        }
        StatusesCheck::GoToHatch => {
            if !ctx.journal.beacon_powered() {
                for action in [QuestAction::RecoveredCore, QuestAction::InstalledCore] {
                    ctx.journal.record(action);
                }
            }
            assert!(
                ctx.journal.beacon_powered(),
                "Old Relay hatch must be unlocked before transfer check"
            );
            let probe = Vec3::new(
                HATCH.x,
                GROUND_PROBE_HEIGHT_M,
                HATCH.z + HATCH_APPROACH_OFFSET_M,
            );
            place_player_at(ctx, &[], probe);
            let to_hatch = HATCH - ctx.player.3.translation;
            let yaw = (-to_hatch.x).atan2(-to_hatch.z);
            ctx.player.3.rotation = Quat::from_rotation_y(yaw);
            ctx.orbit.yaw = yaw;
            *ctx.phase = StatusesCheck::GrantBeforeTransfer;
        }
        StatusesCheck::GrantBeforeTransfer => {
            ctx.events.write(staff_grant_event(player_entity, 30));
            ctx.events.write(player_slow_event(player_entity, 31));
            *ctx.phase = StatusesCheck::AssertVisibleBeforeTransfer;
        }
        StatusesCheck::AssertVisibleBeforeTransfer => {
            assert!(!ctx.status_hud.displayed().is_empty());
            *ctx.phase = StatusesCheck::InteractHatch;
        }
        StatusesCheck::InteractHatch
            if !ctx.dialogue.is_open() && ctx.player.1.grounded && ctx.nearby.0.is_some() =>
        {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = StatusesCheck::WaitRelayArea;
        }
        StatusesCheck::WaitRelayArea if ctx.player.1.area == Area::OldRelay => {
            *ctx.phase = StatusesCheck::AssertClearedAfterTransfer { base_cost };
        }
        StatusesCheck::AssertClearedAfterTransfer { base_cost } => {
            assert!(
                ctx.player.7.is_empty(),
                "successful Area transfer must discard stale statuses"
            );
            assert!(ctx.status_hud.displayed().is_empty());
            let hud = ctx.power_hud.displayed().expect("Power HUD visible");
            assert_eq!(hud.badge, format_cost_badge(base_cost));
            let shot = capture(&mut ctx.commands, "statuses-after-transfer");
            *ctx.phase = StatusesCheck::WaitTransferCapture { capture: shot };
        }
        StatusesCheck::WaitTransferCapture { capture: shot } if ctx.captures.get(shot).is_err() => {
            println!(
                "STATUSES SMOKE PASS: grant, refresh, discount affordability, reservation, dodge release, retry payment, cooldown, Nemi slow/recovery, and clearing on sleep, reload, and Area transfer verified in {:.2}s",
                ctx.run.0.elapsed().as_secs_f32()
            );
            ctx.exit.write(AppExit::Success);
        }
        _ => {}
    }
}

pub(super) fn drive_sleep_menu(
    mut phase: ResMut<StatusesCheck>,
    texts: Query<&Text>,
    allocation: Res<SleepAllocation>,
    clock: Res<RespawnClock>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    keys.reset_all();
    if allocation.is_open() {
        if allocation.accepts_input() {
            keys.press(KeyCode::Enter);
        }
        return;
    }
    match *phase {
        StatusesCheck::SelectPlainSleepMoveUp => {
            world::assert_bed_menu_offers_save(&texts);
            keys.press(KeyCode::ArrowUp);
            *phase = StatusesCheck::SelectPlainSleepConfirm;
        }
        StatusesCheck::SelectPlainSleepConfirm => {
            keys.press(KeyCode::Enter);
            *phase = StatusesCheck::WaitPlainSleep {
                day_before: clock.day(),
            };
        }
        StatusesCheck::SleepMenuSave { day_before } => {
            world::assert_bed_menu_offers_save(&texts);
            keys.press(KeyCode::Enter);
            *phase = StatusesCheck::WaitBedSave { day_before };
        }
        StatusesCheck::WaitPlainSleep { .. } | StatusesCheck::WaitBedSave { .. } => {}
        ref other => panic!("statuses smoke entered sleep menu unexpectedly in {other:?}"),
    }
}

pub(super) fn drive_game_over(
    mut phase: ResMut<StatusesCheck>,
    player: Single<(Entity, &DeathAnimation), (With<Player>, With<Dead>)>,
    animations: Query<&AnimationPlayer>,
    button: Single<(&Visibility, &ComputedNode, &UiGlobalTransform), With<ContinueAfterDeath>>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut pointer: MessageWriter<PointerInput>,
    time: Res<Time<Virtual>>,
) {
    let StatusesCheck::GoToGameOver {
        defeated,
        click,
        released_at,
    } = *phase
    else {
        panic!(
            "statuses smoke entered GameOver unexpectedly in {:?}",
            *phase
        );
    };
    let (entity, death) = *player;
    assert_eq!(entity, defeated);
    let animation = animations
        .get(death.players[0])
        .expect("player animation must stay bound during GameOver")
        .animation(death.clip)
        .expect("collapse clip must remain active during GameOver");
    let (visibility, layout, transform) = *button;
    if let Some(released) = released_at {
        assert!(
            time.elapsed() - released < CONTINUE_RESPONSE_DEADLINE,
            "clicking Continue did not leave Game Over"
        );
        return;
    }
    if *visibility != Visibility::Inherited
        || !animation.is_finished()
        || !send_click_at(*window, &mut pointer, layout, transform, click)
    {
        return;
    }
    let next_click = click.next();
    *phase = StatusesCheck::GoToGameOver {
        defeated,
        click: next_click.unwrap_or(click),
        released_at: next_click.is_none().then(|| time.elapsed()),
    };
}

fn place_player_at(ctx: &mut StatusesContext<'_, '_>, extra_excluded: &[Entity], probe: Vec3) {
    let mut excluded = Vec::with_capacity(1 + extra_excluded.len());
    excluded.push(ctx.player.0);
    excluded.extend_from_slice(extra_excluded);
    let filter = SpatialQueryFilter::from_excluded_entities(excluded);
    let ground = walkable_height(&ctx.spatial, &filter, probe, GROUND_PROBE_RANGE_M, 0.0)
        .unwrap_or_else(|| panic!("smoke fixture needs walkable ground below {probe:?}"));
    let pos = Vec3::new(probe.x, ground + PLAYER_GROUND_OFFSET, probe.z);
    let (_, player, dodge, transform, _, _, _, _, _, _, _, _, _) = &mut *ctx.player;
    player.respawn(dodge, transform, pos);
}

fn place_in_courtyard(ctx: &mut StatusesContext<'_, '_>) {
    place_player_at(ctx, &[], COURTYARD_PROBE);
    let delta = COURTYARD_LOOK_TARGET - ctx.player.3.translation;
    let yaw = (-delta.x).atan2(-delta.z);
    ctx.player.3.rotation = Quat::from_rotation_y(yaw);
    ctx.orbit.yaw = yaw;
    ctx.orbit.pitch = COURTYARD_PITCH_RAD;
}

fn aim_polearm(orbit: &mut Orbit, from: Vec3, target: Vec3) {
    let delta = (target - from).with_y(0.0);
    let offset = (-GRIP_SIDE / delta.length()).clamp(0.0, 1.0).asin();
    orbit.yaw = delta.x.atan2(delta.z) + offset - std::f32::consts::PI;
}
