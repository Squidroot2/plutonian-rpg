//! Keyboard-only tools leave movement and camera control available during play.
use super::{menu_ui::PlayerMenu, mono_text_style};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, AttributeUpdates, MAX_RANK},
    combat::{Dead, Health},
    content::{ItemKind, Items},
    dialogue::Dialogue,
    food::Meal,
    inventory::Inventory,
    player::{MovementTuning, Player, Stamina, TuningField, WALK_STAMINA_RECOVERY_FACTOR},
    quest::{QuestAction, QuestJournal},
};
use bevy::prelude::*;
use std::fmt::Write;
use strum::VariantArray;

pub(super) struct DeveloperPlugin;

impl Plugin for DeveloperPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MovementTuning>()
            .add_observer(apply_edit)
            .add_systems(OnEnter(GameState::Loading), clear_tuning)
            .add_systems(OnEnter(GameState::Title), clear_tuning)
            .add_systems(
                Update,
                input
                    .before(AttributeUpdates)
                    .run_if(crate::world::transfer::input_unlocked)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(PostUpdate, display.run_if(in_state(GameState::Playing)));
    }
}

/// A fresh run, a checkpoint load and a return to the title screen all
/// start from shipped tuning. Pausing, transferring and closing this
/// panel deliberately keep the live trial.
fn clear_tuning(mut tuning: ResMut<MovementTuning>) {
    tuning.reset();
}

#[derive(Component, Default)]
struct Panel {
    row: usize,
    item: usize,
    notice: String,
}

const GOD: usize = 0;
const TRIAL: usize = 1 + AttributeId::VARIANTS.len();
const WALK_SPEED_ROW: usize = TRIAL + 1;
const RUN_SPEED_ROW: usize = TRIAL + 2;
const SPRINT_SPEED_ROW: usize = TRIAL + 3;
const SPRINT_DRAIN_ROW: usize = TRIAL + 4;
const WALKING_RECOVERY_ROW: usize = TRIAL + 5;
const STANDING_RECOVERY_ROW: usize = TRIAL + 6;
const START_GAIT_ROW: usize = TRIAL + 7;
const RESET_TUNING_ROW: usize = TRIAL + 8;
const ITEM: usize = TRIAL + 9;
const ROWS: usize = ITEM + 1;

#[derive(Event)]
enum Edit {
    ToggleGod,
    Adjust(AttributeId, i8),
    Grant(ItemKind),
    CycleTrial(i8),
    AdjustTuning(TuningField, i8),
    SetStartGait(bool),
    ToggleStartGait,
    ResetTuning,
}

/// Developer-only exception: MenuUp/Down and MenuAction normally share W/S/E
/// with movement and interaction. Fixed keys let testers walk with the panel
/// open. Custom gameplay bindings can still fire alongside these shortcuts.
/// Use Keybinds and binding_label for ordinary menus, never copy this pattern.
fn input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    items: Option<Res<Items>>,
    mut panels: Query<(Entity, &mut Panel)>,
) {
    let blocked = menu.is_open() || dialogue.is_open();
    let toggle = keys.just_pressed(KeyCode::Backquote);
    let Ok((entity, mut panel)) = panels.single_mut() else {
        if toggle && !blocked {
            commands.spawn((
                Panel::default(),
                DespawnOnExit(GameState::Playing),
                Text::default(),
                mono_text_style(12.),
                Node {
                    position_type: PositionType::Absolute,
                    right: px(16),
                    top: percent(5),
                    padding: UiRect::all(px(16)),
                    ..default()
                },
                GlobalZIndex(40),
                BackgroundColor(Color::srgba(0.025, 0.055, 0.085, 0.95)),
            ));
        }
        return;
    };
    if blocked || toggle {
        commands.entity(entity).despawn();
        return;
    }
    let Some(items) = items else { return };
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::ArrowUp) {
        let step = if keys.just_pressed(KeyCode::ArrowDown) {
            1
        } else {
            ROWS - 1
        };
        panel.row = (panel.row + step) % ROWS;
        panel.notice.clear();
        return;
    }
    let direction = i8::from(keys.just_pressed(KeyCode::ArrowRight))
        - i8::from(keys.just_pressed(KeyCode::ArrowLeft));
    let enter = keys.just_pressed(KeyCode::Enter);
    match panel.row {
        GOD if enter => commands.trigger(Edit::ToggleGod),
        ITEM if direction != 0 => {
            let count = items.ids().count();
            if count > 0 {
                panel.item = (panel.item + if direction > 0 { 1 } else { count - 1 }) % count;
                panel.notice.clear();
            }
        }
        ITEM if enter => {
            if let Some(id) = items.ids().nth(panel.item) {
                commands.trigger(Edit::Grant(id));
            }
        }
        row if (1..TRIAL).contains(&row) && direction != 0 => {
            commands.trigger(Edit::Adjust(AttributeId::VARIANTS[row - 1], direction));
        }
        TRIAL if direction != 0 => commands.trigger(Edit::CycleTrial(direction)),
        WALK_SPEED_ROW if direction != 0 => {
            commands.trigger(Edit::AdjustTuning(TuningField::WalkSpeed, direction));
        }
        RUN_SPEED_ROW if direction != 0 => {
            commands.trigger(Edit::AdjustTuning(TuningField::RunSpeed, direction));
        }
        SPRINT_SPEED_ROW if direction != 0 => {
            commands.trigger(Edit::AdjustTuning(TuningField::SprintSpeed, direction));
        }
        SPRINT_DRAIN_ROW if direction != 0 => {
            commands.trigger(Edit::AdjustTuning(TuningField::SprintDrain, direction));
        }
        WALKING_RECOVERY_ROW if direction != 0 => {
            commands.trigger(Edit::AdjustTuning(TuningField::WalkingRecovery, direction));
        }
        STANDING_RECOVERY_ROW if direction != 0 => {
            commands.trigger(Edit::AdjustTuning(TuningField::StandingRecovery, direction));
        }
        START_GAIT_ROW if enter => commands.trigger(Edit::ToggleStartGait),
        START_GAIT_ROW if direction != 0 => {
            commands.trigger(Edit::SetStartGait(direction > 0));
        }
        RESET_TUNING_ROW if enter => commands.trigger(Edit::ResetTuning),
        _ => {}
    }
}

/// Push the chosen trial onto the live stamina pool, or restore the
/// shipped derivation (meal bonus included) when no trial is active.
/// [`Pool::set_maximum`] semantics preserve the current balance up to
/// the new cap, so switching trials never refills the bar for free.
fn sync_stamina_from_tuning(
    tuning: &MovementTuning,
    ranks: &AttributeRanks,
    meal: Option<&Meal>,
    stamina: &mut Stamina,
) {
    if tuning.is_active() {
        tuning.apply_stamina(ranks, stamina);
        return;
    }
    let effects = ranks.effects().with_meal(meal.copied().unwrap_or_default());
    let walking = effects.stamina_per_second * f64::from(WALK_STAMINA_RECOVERY_FACTOR);
    if stamina.tuning_full() != (effects.stamina, effects.stamina_per_second, walking) {
        stamina.set_tuning_with_walking(effects.stamina, effects.stamina_per_second, walking);
    }
}

fn apply_edit(
    edit: On<Edit>,
    mut player: Query<
        (
            &mut Player,
            &mut Health,
            &mut AttributeRanks,
            &mut Stamina,
            Option<&Meal>,
            &mut Inventory,
        ),
        (With<Player>, Without<Dead>),
    >,
    items: Res<Items>,
    mut tuning: ResMut<MovementTuning>,
    mut journal: Option<ResMut<QuestJournal>>,
    mut panel: Single<&mut Panel>,
) {
    let Ok((mut player, mut health, mut ranks, mut stamina, meal, mut bag)) = player.single_mut()
    else {
        return;
    };
    match *edit.event() {
        Edit::ToggleGod => health.god_mode = !health.god_mode,
        Edit::Adjust(id, delta) => {
            let value = ranks
                .rank(id)
                .saturating_add_signed(delta)
                .clamp(1, MAX_RANK);
            if value != ranks.rank(id) {
                *ranks = ranks.clone().with_rank(id, value);
            }
            sync_stamina_from_tuning(&tuning, &ranks, meal, &mut stamina);
        }
        Edit::CycleTrial(delta) => {
            tuning.cycle_trial(delta);
            sync_stamina_from_tuning(&tuning, &ranks, meal, &mut stamina);
        }
        Edit::AdjustTuning(field, delta) => {
            if tuning.adjust(field, delta) {
                panel.notice.clear();
                sync_stamina_from_tuning(&tuning, &ranks, meal, &mut stamina);
            } else {
                panel.notice = "Tuning limit reached".into();
            }
        }
        Edit::SetStartGait(run) => {
            player.run_enabled = run;
        }
        Edit::ToggleStartGait => {
            player.run_enabled = !player.run_enabled;
        }
        Edit::ResetTuning => {
            tuning.reset();
            player.run_enabled = false;
            sync_stamina_from_tuning(&tuning, &ranks, meal, &mut stamina);
        }
        Edit::Grant(id) => {
            panel.notice = if bag.add(id, 1, &items) {
                // A granted cellar key is an issued key: record it like
                // the handover and corpse-loot paths do, so checkpoint
                // custody validation stays consistent.
                if id == ItemKind::CellarKey
                    && let Some(journal) = &mut journal
                {
                    journal.record(QuestAction::ReceivedCellarKey);
                }
                format!("Added 1   In bag {}", bag.count(id))
            } else {
                "Cannot add more of this item".into()
            };
        }
    }
}

fn sprint_state(
    tuning: &MovementTuning,
    ranks: &AttributeRanks,
    player: &Player,
    stamina: &Stamina,
) -> &'static str {
    if tuning.sprint_drain_at(ranks.rank(AttributeId::Endurance)) == 0.0 {
        "FREE"
    } else if player.sprint_exhausted || stamina.is_empty() {
        "EXHAUSTED"
    } else {
        "ready"
    }
}

fn write_tuning_section(
    body: &mut String,
    panel: &Panel,
    tuning: &MovementTuning,
    ranks: &AttributeRanks,
    player: &Player,
    stamina: &Stamina,
) {
    let marker = |row| if panel.row == row { ">" } else { " " };
    let candidate = tuning.candidate();
    let endurance = ranks.rank(AttributeId::Endurance);
    let horizontal_speed = Vec3::new(player.velocity.x, 0.0, player.velocity.z).length();
    let gait_suffix = if player.grounded { "" } else { " (air)" };
    write!(
        body,
        "\n  MOVEMENT TUNING\n\
         {} Trial           < {} >  [L/R]\n\
         {} {:16} {:.2} m/s\n\
         {} {:16} {:.2} m/s\n\
         {} {:16} {:.2} m/s\n\
         {} {:16} {:.2} stamina/s\n\
         {} {:16} {:.2} stamina/s ({:.1}s refill)\n\
         {} {:16} {:.2} stamina/s ({:.1}s refill)\n\
         {} Start gait      {}  [Enter]\n\
         {} Reset tuning    [Enter]\n",
        marker(TRIAL),
        tuning.label(),
        marker(WALK_SPEED_ROW),
        "Walk speed",
        candidate.walk_speed_mps,
        marker(RUN_SPEED_ROW),
        "Run speed",
        candidate.run_speed_mps,
        marker(SPRINT_SPEED_ROW),
        "Sprint speed",
        candidate.sprint_speed_mps,
        marker(SPRINT_DRAIN_ROW),
        "Sprint drain",
        candidate.sprint_drain_per_second,
        marker(WALKING_RECOVERY_ROW),
        "Walk recovery",
        candidate.walking_recovery_at(endurance),
        candidate.walk_refill_seconds,
        marker(STANDING_RECOVERY_ROW),
        "Stand recovery",
        candidate.standing_recovery_at(endurance),
        candidate.standing_refill_seconds,
        marker(START_GAIT_ROW),
        if player.run_enabled { "Run" } else { "Walk" },
        marker(RESET_TUNING_ROW),
    )
    .expect("writing to a String");
    // The single notice line renders once, in the item footer below.
    write!(
        body,
        "\n  LIVE  Speed {:.2} m/s  Gait {:?}{}\n\
         Stamina {:.2}/{:.2}  Drain {:.2} stamina/s  Sprint {}\n\
         Recovery walk {:.2} stamina/s  stand {:.2} stamina/s\n",
        horizontal_speed,
        player.pace,
        gait_suffix,
        stamina.current(),
        stamina.maximum(),
        tuning.sprint_drain_at(endurance),
        sprint_state(tuning, ranks, player, stamina),
        stamina.walking_recovery_per_second(),
        stamina.standing_recovery_per_second(),
    )
    .expect("writing to a String");
}

fn display(
    mut body: Local<String>,
    mut panels: Query<(&Panel, &mut Text)>,
    players: Query<(&Player, &Transform, &Health, &AttributeRanks, &Stamina)>,
    tuning: Res<MovementTuning>,
    items: Option<Res<Items>>,
) {
    let Ok((panel, mut text)) = panels.single_mut() else {
        return;
    };
    let (Ok((player, pose, health, ranks, stamina)), Some(items)) = (players.single(), items)
    else {
        return;
    };
    let marker = |row| if panel.row == row { ">" } else { " " };
    let p = pose.translation;
    body.clear();
    write!(
        body,
        "DEVELOPER                 [`] Close\n{:?}   X / Y / Z\n({:.3}, {:.3}, {:.3})\n{} God mode        {}   [Enter]\n  BASE ATTRIBUTES\n",
        player.area,
        p.x,
        p.y,
        p.z,
        marker(GOD),
        if health.god_mode { "ON" } else { "OFF" }
    ).expect("writing to a String");
    for (index, &id) in AttributeId::VARIANTS.iter().enumerate() {
        writeln!(
            body,
            "{} {:16} {:3}",
            marker(index + 1),
            id.name(),
            ranks.rank(id)
        )
        .expect("writing to a String");
    }
    write_tuning_section(&mut body, panel, &tuning, ranks, player, stamina);
    if let Some(id) = items.ids().nth(panel.item) {
        write!(
            body,
            "\n{} Item  {}/{}    [Enter] Add 1\n  {}\n  {}\n  {}\n\nUp/Down select   Left/Right change",
            marker(ITEM),
            panel.item + 1,
            items.ids().count(),
            items[id].name(),
            id,
            panel.notice
        )
        .expect("writing to a String");
    }
    if text.0 != *body {
        std::mem::swap(&mut text.0, &mut *body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{CombatPlugin, CombatSystems, Hit},
        content::test_items,
        player::CharacterProgress,
    };
    use bevy::state::app::StatesPlugin;

    fn setup() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Dialogue>()
            .init_resource::<PlayerMenu>()
            .insert_resource(test_items().clone())
            .add_plugins((CombatPlugin, DeveloperPlugin))
            .configure_sets(Update, AttributeUpdates.before(CombatSystems::Detect));
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default()))
            .id();
        tap(&mut app, KeyCode::Backquote);
        (app, player)
    }

    fn tap(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    #[test]
    fn live_coordinates_and_direct_edits_leave_progress_untouched() {
        let (mut app, player) = setup();
        let id = AttributeId::VARIANTS[0];
        let rank = |app: &App| {
            app.world()
                .entity(player)
                .get::<AttributeRanks>()
                .expect("ranks")
                .rank(id)
        };
        let start = rank(&app);
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Transform>()
            .expect("pose")
            .translation = Vec3::new(-3., 4., 5.);
        tap(&mut app, KeyCode::ArrowDown);
        let world = app.world_mut();
        assert!(
            world
                .query_filtered::<&Text, With<Panel>>()
                .single(world)
                .expect("panel")
                .contains("(-3.000, 4.000, 5.000)")
        );
        tap(&mut app, KeyCode::ArrowRight);
        assert_eq!(rank(&app), start + 1);
        tap(&mut app, KeyCode::ArrowLeft);
        assert_eq!(rank(&app), start);
        assert_eq!(
            *app.world()
                .get::<CharacterProgress>(player)
                .expect("progress"),
            CharacterProgress::default()
        );
        tap(&mut app, KeyCode::Backquote);
        let world = app.world_mut();
        assert!(world.query::<&Panel>().iter(world).next().is_none());
    }

    #[test]
    fn edits_stop_at_saveable_rank_limits() {
        let (mut app, player) = setup();
        let id = AttributeId::Strength;
        for (limit, step) in [(1, -1), (MAX_RANK, 1)] {
            let world = app.world_mut();
            world
                .entity_mut(player)
                .insert(AttributeRanks::default().with_rank(id, limit));
            world.trigger(Edit::Adjust(id, step));
            assert_eq!(
                world.get::<AttributeRanks>(player).expect("ranks").rank(id),
                limit
            );
        }
    }

    #[test]
    fn item_picker_wraps_and_respects_unique_items() {
        let (mut app, player) = setup();
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::ArrowLeft);
        tap(&mut app, KeyCode::Enter);
        let last = test_items().ids().last().expect("catalog");
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .expect("bag")
                .count(last),
            1
        );
        for _ in 0..2 {
            app.world_mut().trigger(Edit::Grant(ItemKind::BeaconCore));
        }
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .expect("bag")
                .count(ItemKind::BeaconCore),
            1
        );
    }

    #[test]
    fn god_mode_allows_zero_health_and_retaliation_until_disabled() {
        let (mut app, player) = setup();
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        let enemy = world.spawn(Health::new(1.)).id();
        let hit = Hit {
            source: enemy,
            target: player,
            damage: u16::MAX,
            contact: None,
        };
        world.write_message(hit);
        world.write_message(Hit {
            source: player,
            target: enemy,
            ..hit
        });
        app.update();
        assert!(
            app.world()
                .get::<Health>(player)
                .expect("health")
                .is_empty()
        );
        assert!(app.world().get::<Dead>(player).is_none());
        assert!(app.world().get::<Dead>(enemy).is_some());
        tap(&mut app, KeyCode::Enter);
        assert!(app.world().get::<Dead>(player).is_some());
    }

    fn panel_text(app: &mut App) -> String {
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<Panel>>()
            .single(world)
            .expect("panel")
            .0
            .clone()
    }

    fn tuning(app: &App) -> MovementTuning {
        *app.world().resource::<MovementTuning>()
    }

    fn press_down(app: &mut App, count: usize) {
        for _ in 0..count {
            tap(app, KeyCode::ArrowDown);
        }
    }

    #[test]
    fn trial_selection_and_live_edits_survive_closing_the_panel() {
        let (mut app, player) = setup();
        app.world_mut()
            .entity_mut(player)
            .insert(AttributeRanks::default().with_rank(AttributeId::Endurance, 50));
        let stamina_before = app
            .world()
            .get::<Stamina>(player)
            .expect("stamina")
            .current();
        press_down(&mut app, TRIAL);
        tap(&mut app, KeyCode::ArrowRight);
        assert_eq!(tuning(&app).label(), "Speeds only");
        tap(&mut app, KeyCode::ArrowRight);
        tap(&mut app, KeyCode::ArrowRight);
        assert_eq!(tuning(&app).label(), "Sprint efficiency");
        let efficiency_pool =
            crate::travel::TravelCandidate::reference_endurance_efficiency().stamina_pool(50);
        let stamina = app.world().get::<Stamina>(player).expect("stamina");
        assert_eq!(stamina.maximum(), efficiency_pool);
        assert_eq!(
            stamina.current(),
            stamina_before,
            "switching trials must not refill"
        );

        press_down(&mut app, RUN_SPEED_ROW - TRIAL);
        tap(&mut app, KeyCode::ArrowRight);
        assert_eq!(tuning(&app).label(), "Custom");
        let expected_run_speed =
            crate::travel::TravelCandidate::reference_speed_only().run_speed_mps + 0.5;
        assert_eq!(
            tuning(&app).candidate().run_speed_mps,
            expected_run_speed,
            "one Right press steps the preset run speed by one adjustment step"
        );

        app.world_mut()
            .trigger(Edit::AdjustTuning(TuningField::SprintDrain, -16));
        assert_eq!(tuning(&app).candidate().sprint_drain_per_second, 0.0);
        app.world_mut()
            .trigger(Edit::AdjustTuning(TuningField::SprintDrain, -1));
        assert_eq!(
            tuning(&app).candidate().sprint_drain_per_second,
            0.0,
            "drain edits stop at the validated floor"
        );
        app.update();
        let text = panel_text(&mut app);
        assert_eq!(
            text.matches("Tuning limit reached").count(),
            1,
            "the notice renders once, not in both sections: {text}"
        );

        tap(&mut app, KeyCode::Backquote);
        assert!(
            app.world_mut()
                .query::<&Panel>()
                .iter(app.world())
                .next()
                .is_none(),
            "the panel closes"
        );
        assert_eq!(tuning(&app).label(), "Custom", "closing keeps the trial");

        tap(&mut app, KeyCode::Backquote);
        let fixture_velocity = Vec3::new(3.0, 9.0, 4.0);
        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .velocity = fixture_velocity;
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("stamina")
            .set_current(0.0);
        tap(&mut app, KeyCode::ArrowDown);
        let text = panel_text(&mut app);
        assert!(text.contains("Custom"), "{text}");
        assert!(
            text.contains(&format!("{expected_run_speed:.2} m/s")),
            "{text}"
        );
        let fixture_speed = Vec3::new(fixture_velocity.x, 0.0, fixture_velocity.z).length();
        assert!(
            text.contains(&format!("Speed {fixture_speed:.2} m/s")),
            "{text}"
        );
        assert!(text.contains("Gait Walk"), "{text}");
        assert!(text.contains("Sprint FREE"), "{text}");
        assert!(text.contains("stamina/s"), "{text}");

        press_down(&mut app, START_GAIT_ROW - 1);
        tap(&mut app, KeyCode::Enter);
        assert!(
            app.world()
                .get::<Player>(player)
                .expect("player")
                .run_enabled
        );
        tap(&mut app, KeyCode::ArrowLeft);
        assert!(
            !app.world()
                .get::<Player>(player)
                .expect("player")
                .run_enabled
        );
    }

    #[test]
    fn resetting_and_replacing_the_run_clear_tuning_overrides() {
        let (mut app, player) = setup();
        app.world_mut()
            .entity_mut(player)
            .insert(AttributeRanks::default().with_rank(AttributeId::Endurance, 50));
        for _ in 0..3 {
            app.world_mut().trigger(Edit::CycleTrial(1));
        }
        assert_eq!(tuning(&app).label(), "Sprint efficiency");
        assert_eq!(
            app.world()
                .get::<Stamina>(player)
                .expect("stamina")
                .maximum(),
            crate::travel::TravelCandidate::reference_endurance_efficiency().stamina_pool(50)
        );
        app.world_mut().trigger(Edit::SetStartGait(true));
        app.world_mut().trigger(Edit::ResetTuning);
        assert_eq!(tuning(&app), MovementTuning::default());
        assert!(
            !app.world()
                .get::<Player>(player)
                .expect("player")
                .run_enabled
        );
        assert_eq!(
            app.world()
                .get::<Stamina>(player)
                .expect("stamina")
                .maximum(),
            crate::travel::TravelCandidate::shipped().stamina_pool(50),
            "resetting restores the shipped pool at this rank"
        );

        app.world_mut().trigger(Edit::CycleTrial(1));
        assert!(tuning(&app).is_active());
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        app.update();
        assert_eq!(
            tuning(&app),
            MovementTuning::default(),
            "loading a checkpoint replaces the run and its tuning"
        );

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.world_mut()
            .insert_resource(MovementTuning::from_candidate(
                crate::travel::TravelCandidate::reference_flat_drain(),
            ));
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
        assert_eq!(
            tuning(&app),
            MovementTuning::default(),
            "returning to the title screen clears tuning"
        );
    }
}
