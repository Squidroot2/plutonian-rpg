use super::{
    menu_ui::{BUTTON, SELECTED, button, menu_direction, scroll_pane, scroll_row_into_view},
    power_hud::{POWER_COST_DISPLAY_EPSILON, PowerAvailability, power_availability},
    status_hud::format_strength,
    text_style,
};
use bevy::{prelude::*, ui::UiGlobalTransform};
use plutonian_game::player_menu::{MenuTab, PlayerMenu};
use plutonian_game::{
    attributes::{AttributeRanks, PowerStrengthMultiplier},
    combat::{Dead, Uumma},
    content::{ContentId, PowerDefinition, PowerTargeting, Powers, Statuses},
    controls::Keybinds,
    player::Player,
    powers::{KnownPowers, SelectPower, power_cast_context, quote_power_cost},
    skills::SkillModifiers,
    statuses::ActorStatuses,
};
use std::ops::Bound::{Excluded, Unbounded};

#[derive(Component)]
pub(super) struct PowerList;

#[derive(Component)]
pub(super) struct PowerRow(ContentId);

pub(super) fn spawn(page: &mut ChildSpawnerCommands) {
    page.spawn((PowerList, scroll_pane(MenuTab::Powers, percent(100))));
}

pub(super) fn refresh(
    powers: Option<Res<Powers>>,
    catalog: Option<Res<Statuses>>,
    player: Query<
        (
            Ref<KnownPowers>,
            Ref<PowerStrengthMultiplier>,
            &Player,
            Option<Ref<AttributeRanks>>,
            Option<&Uumma>,
            Option<Ref<SkillModifiers>>,
            Option<Ref<ActorStatuses>>,
        ),
        With<Player>,
    >,
    list: Single<(Entity, Option<&Children>), With<PowerList>>,
    mut rows: Query<(&PowerRow, &Children, &mut BackgroundColor)>,
    mut labels: Query<&mut Text>,
    mut commands: Commands,
    mut last_stationary: Local<Option<bool>>,
    mut last_availability: Local<Vec<(ContentId, PowerAvailability, f64)>>,
    mut last_cost_inputs_present: Local<Option<(bool, bool)>>,
) {
    let (Some(powers), Ok((known, multiplier, caster, ranks, uumma, modifiers, statuses))) =
        (powers, player.single())
    else {
        return;
    };
    let modifiers_changed = modifiers
        .as_ref()
        .is_some_and(|modifiers| modifiers.is_changed());
    let statuses_changed = statuses
        .as_ref()
        .is_some_and(|statuses| statuses.is_changed());
    let ranks_changed = ranks.as_ref().is_some_and(|ranks| ranks.is_changed());
    let context = power_cast_context(caster);
    // Key the rebuild on the stationary bit itself, not the `Player`
    // change tick: movement writes `Player` every fixed tick, so that
    // tick is always fresh and would rebuild rows every frame.
    let stationary_changed = last_stationary.is_none_or(|previous| previous != context.stationary);
    *last_stationary = Some(context.stationary);
    let catalog_changed = catalog.as_ref().is_some_and(|catalog| catalog.is_changed());
    // Re-quote only when an input that can move the price changed; between
    // such changes the cached cost is exact, and only Uumma or ranks can
    // move availability. Component presence is an input too: losing the
    // statuses or modifiers component reprices to the permanent cost.
    let presence = (statuses.is_some(), modifiers.is_some());
    let presence_changed = last_cost_inputs_present.is_none_or(|previous| previous != presence);
    *last_cost_inputs_present = Some(presence);
    let cost_inputs_changed = modifiers_changed
        || statuses_changed
        || catalog_changed
        || stationary_changed
        || presence_changed
        || powers.is_changed();
    let current_uumma = uumma.map_or(f64::INFINITY, Uumma::current);
    let availability_changed = known.known.len() != last_availability.len()
        || known.known.iter().zip(last_availability.iter()).any(
            |(&id, &(prev_id, prev_availability, prev_cost))| {
                if id != prev_id {
                    return true;
                }
                let Ok(power) = powers.get(id) else {
                    return true;
                };
                let cost = if cost_inputs_changed {
                    quote_power_cost(
                        power,
                        modifiers.as_deref(),
                        &context,
                        statuses.as_deref(),
                        catalog.as_deref(),
                    )
                    .cost
                } else {
                    prev_cost
                };
                power_availability(power, ranks.as_deref(), current_uumma, cost)
                    != prev_availability
            },
        );
    let (list, children) = *list;
    if children.is_some()
        && !(known.is_changed()
            || multiplier.is_changed()
            || powers.is_changed()
            || catalog_changed
            || stationary_changed
            || statuses_changed
            || modifiers_changed
            || ranks_changed
            || availability_changed)
    {
        return;
    }

    last_availability.clear();
    let definitions = known.known.iter().filter_map(|&id| powers.get(id).ok());
    if let Some(children) = children
        && !powers.is_changed()
        && children
            .iter()
            .filter_map(|child| rows.get(child).ok().map(|(row, _, _)| row.0))
            .eq(definitions.clone().map(|power| power.id))
    {
        for (row, children, mut background) in &mut rows {
            if let (Ok(power), Ok(mut label)) = (powers.get(row.0), labels.get_mut(children[0])) {
                let active = known.active() == Some(row.0);
                let cost = quote_power_cost(
                    power,
                    modifiers.as_deref(),
                    &context,
                    statuses.as_deref(),
                    catalog.as_deref(),
                )
                .cost;
                let availability = power_availability(power, ranks.as_deref(), current_uumma, cost);
                last_availability.push((row.0, availability, cost));
                background.set_if_neq(row_background(active));
                label.set_if_neq(row_text(
                    power,
                    *multiplier,
                    catalog.as_deref(),
                    cost,
                    active,
                    availability,
                ));
            }
        }
        return;
    }

    for &child in children.into_iter().flatten() {
        commands.entity(child).despawn();
    }
    commands.entity(list).with_children(|list| {
        let mut definitions = definitions.peekable();
        if definitions.peek().is_none() {
            list.spawn((
                Text::new("No Powers known. Read manuals to learn Powers."),
                text_style(17.0),
                Pickable::IGNORE,
            ));
        }
        for power in definitions {
            let active = known.active() == Some(power.id);
            let cost = quote_power_cost(
                power,
                modifiers.as_deref(),
                &context,
                statuses.as_deref(),
                catalog.as_deref(),
            )
            .cost;
            let availability = power_availability(power, ranks.as_deref(), current_uumma, cost);
            last_availability.push((power.id, availability, cost));
            list.spawn((PowerRow(power.id), button()))
                .insert(row_background(active))
                .observe(select)
                .with_child((
                    row_text(
                        power,
                        *multiplier,
                        catalog.as_deref(),
                        cost,
                        active,
                        availability,
                    ),
                    text_style(17.0),
                    Pickable::IGNORE,
                ));
        }
    });
}

fn row_text(
    power: &PowerDefinition,
    multiplier: PowerStrengthMultiplier,
    catalog: Option<&Statuses>,
    cost: f64,
    active: bool,
    availability: PowerAvailability,
) -> Text {
    let base_cost = f64::from(power.cost);
    let discounted = cost + POWER_COST_DISPLAY_EPSILON < base_cost;
    let name = &power.name;
    let status = if active { "  ·  Active" } else { "" };
    let state = match availability {
        PowerAvailability::UnmetFocus { required, current } => {
            format!("  ·  Needs Focus {required} (have {current})")
        }
        PowerAvailability::InsufficientUumma => "  ·  Insufficient Uumma".into(),
        PowerAvailability::Ready if discounted => "  ·  Discounted".into(),
        PowerAvailability::Ready => String::new(),
    };
    let cost_label = if discounted {
        format!("{cost} (base {base_cost})")
    } else {
        format!("{cost}")
    };
    let strength = strength_label(power.targeting, multiplier, catalog);
    Text::new(format!(
        "{name}{status}{state}\nUumma cost: {cost_label}    Strength: {strength}    Minimum Focus: {}",
        power.min_focus,
    ))
}

/// What a cast does at the caster's current Power strength.
fn strength_label(
    targeting: PowerTargeting,
    multiplier: PowerStrengthMultiplier,
    catalog: Option<&Statuses>,
) -> String {
    match targeting {
        PowerTargeting::SelfHeal { strength } | PowerTargeting::SelfStamina { strength } => {
            multiplier.scale(strength).to_string()
        }
        PowerTargeting::Projectile { damage, .. } | PowerTargeting::OutwardPulse { damage, .. } => {
            multiplier.scale(damage).to_string()
        }
        PowerTargeting::SelfStatus { status } => {
            let granted = catalog.and_then(|catalog| {
                let definition = catalog.get(status)?;
                Some((definition, catalog.group(definition.group)?.quantity))
            });
            let Some((definition, quantity)) = granted else {
                return "—".into();
            };
            let mut strength = definition.strength;
            strength.amount = multiplier.scale_amount(strength.amount);
            let strength = format_strength(strength, quantity);
            match definition.duration_s {
                Some(duration_s) => format!("{strength} for {duration_s}s"),
                None => strength,
            }
        }
    }
}

fn row_background(active: bool) -> BackgroundColor {
    BackgroundColor(if active { SELECTED } else { BUTTON })
}

fn select(
    click: On<PointerClick>,
    rows: Query<&PowerRow>,
    menu: Res<PlayerMenu>,
    mut commands: Commands,
) {
    if menu.accepts(MenuTab::Powers)
        && click.button == PointerButton::Primary
        && let Ok(row) = rows.get(click.entity)
    {
        commands.trigger(SelectPower(row.0));
    }
}

pub(super) fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    known: Single<&KnownPowers, (With<Player>, Without<Dead>)>,
    mut list: Single<(&ComputedNode, &UiGlobalTransform, &mut ScrollPosition), With<PowerList>>,
    rows: Query<(&PowerRow, &ComputedNode, &UiGlobalTransform)>,
    mut commands: Commands,
) {
    let direction = menu_direction(&bindings, &keys);
    if direction == 0 {
        return;
    }
    let next = match known.active() {
        None => known.known.first(),
        Some(id) if direction < 0 => known.known.range(..id).next_back(),
        Some(id) => known.known.range((Excluded(id), Unbounded)).next(),
    };
    if let Some(&id) = next {
        commands.trigger(SelectPower(id));
        if let Some((_, row, row_transform)) = rows.iter().find(|(row, _, _)| row.0 == id) {
            let (list, list_transform, scroll) = &mut *list;
            scroll_row_into_view(list, list_transform, scroll, row, row_transform);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        StatusBar, StatusBarKind,
        menu_ui::PlayerMenuPlugin,
        power_hud::{
            DisplayedPowerHud, DisplayedPowerState, PowerHudPlugin, displayed_power,
            format_cost_badge,
        },
        refresh_status_bars, setup,
    };
    use bevy::input::mouse::AccumulatedMouseScroll;
    use plutonian_game::{
        attributes::{AttributeId, AttributeRanks, AttributesPlugin},
        combat::{CombatPlugin, Uumma},
        content::{
            ModifierPolicy, SkillBuilder, SkillCondition, SkillModifierTarget, SkillsBuilder,
            test_conditional_modifier, test_requirement, test_statuses,
        },
        dialogue::Dialogue,
        interaction::pointer_click,
        player::{MovementInput, PlayerWorldExt as _},
        powers::{CastCycle, PowersPlugin},
        skills::{SkillContext, SkillModifiers, SkillRanks},
        statuses::{ActorStatuses, StatusSourceKey},
        test_app::{base_app, finish_app},
    };
    use std::time::Duration;

    const HEAL: ContentId = ContentId::new("heal");
    const CRYSTAL_BOLT: ContentId = ContentId::new("crystal_bolt");

    fn powers_menu_app() -> App {
        let mut app = base_app(Duration::from_millis(50));
        let powers: Powers = ron::from_str(
            r#"[
                (id: "heal", name: "Heal", targeting: SelfHeal(strength: 30),
                    cost: 40, cast_s: 0.5, min_focus: 1),
                (id: "crystal_bolt", name: "Crystal Bolt", targeting: Projectile(
                    damage: 40, speed_mps: 60.0, travel_m: 45.0),
                    cost: 25, cast_s: 0.5, min_focus: 20),
            ]"#,
        )
        .expect("test catalog with a Power above starting Focus");
        app.insert_resource(powers)
            .init_resource::<Dialogue>()
            .init_resource::<MovementInput>()
            .init_resource::<Keybinds>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseScroll>()
            .add_plugins((
                PlayerMenuPlugin,
                PowerHudPlugin,
                AttributesPlugin,
                CombatPlugin,
                PowersPlugin,
            ))
            .add_systems(Startup, setup)
            .add_systems(Update, refresh_status_bars);
        let mut player = Player::default();
        player.grounded = true;
        app.world_mut().spawn((player, Transform::default()));
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Powers);
        finish_app(&mut app, 3);
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn close_menu(app: &mut App) {
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .shortcuts(false, false, false, false, false, false, false, true);
        // First tick finishes the menu close in `Last`; second tick refreshes gameplay HUD.
        app.update();
        app.update();
    }

    fn open_powers_tab(app: &mut App) {
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Powers);
        app.update();
    }

    fn row(app: &mut App, id: ContentId) -> (Entity, String, Color) {
        let world = app.world_mut();
        let (entity, _, children, color) = world
            .query::<(Entity, &PowerRow, &Children, &BackgroundColor)>()
            .iter(world)
            .find(|(_, row, _, _)| row.0 == id)
            .expect("each known Power has a row");
        let text = world.get::<Text>(children[0]).expect("row has a label");
        (entity, text.0.clone(), color.0)
    }

    fn click_row(app: &mut App, id: ContentId) {
        let entity = row(app, id).0;
        app.world_mut().trigger(pointer_click(entity));
        app.update();
    }

    fn uumma_bar_has_text_child(app: &mut App) -> bool {
        let world = app.world_mut();
        let children = world
            .query::<(&StatusBar, Option<&Children>)>()
            .iter(world)
            .find(|(bar, _)| matches!(bar.kind, StatusBarKind::Uumma))
            .expect("HUD has an Uumma bar")
            .1
            .map(|c| c.iter().collect::<Vec<_>>())
            .unwrap_or_default();
        children
            .into_iter()
            .any(|child| world.get::<Text>(child).is_some())
    }

    #[test]
    fn powers_list_only_known_rows_and_select_a_power_above_current_focus() {
        let mut app = powers_menu_app();
        let world = app.world_mut();
        assert!(world.query::<&PowerRow>().iter(world).next().is_none());
        assert!(
            world
                .query::<&Text>()
                .iter(world)
                .any(|text| text.as_str().contains("Read manuals to learn Powers"))
        );
        assert!(!uumma_bar_has_text_child(&mut app));

        // Learning a Power without selecting it leaves no HUD glyph in gameplay.
        app.world_mut()
            .actor_data_mut::<KnownPowers>()
            .learn(CRYSTAL_BOLT);
        app.update();
        close_menu(&mut app);
        assert_eq!(displayed_power(app.world_mut()), None);
        open_powers_tab(&mut app);

        let world = app.world_mut();
        assert_eq!(world.query::<&PowerRow>().iter(world).count(), 1);
        assert_eq!(world.actor_data::<KnownPowers>().active(), None);
        let focus = world
            .actor_data::<AttributeRanks>()
            .rank(AttributeId::Focus);
        let bolt = world
            .resource::<Powers>()
            .get(CRYSTAL_BOLT)
            .expect("test Crystal Bolt");
        let min_focus = bolt.min_focus;
        assert!(focus < min_focus);
        let PowerTargeting::Projectile { damage, .. } = bolt.targeting else {
            panic!("test Crystal Bolt is a projectile");
        };
        let multiplier = *world.actor_data::<PowerStrengthMultiplier>();
        let (_, text, _) = row(&mut app, CRYSTAL_BOLT);
        assert!(text.contains("Crystal Bolt"));

        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            app.world().actor_data::<KnownPowers>().active(),
            Some(CRYSTAL_BOLT)
        );
        assert!(row(&mut app, CRYSTAL_BOLT).1.contains("Active"));
        close_menu(&mut app);
        assert_eq!(uumma_bar_visibility(&mut app), Visibility::Hidden);
        let heal_badge = format_cost_badge(f64::from(
            app.world()
                .resource::<Powers>()
                .get(HEAL)
                .expect("heal")
                .cost,
        ));
        assert_eq!(
            displayed_power(app.world_mut()),
            Some(DisplayedPowerHud {
                power: CRYSTAL_BOLT,
                badge: format!("F{min_focus}"),
                state: DisplayedPowerState::UnmetFocus,
            })
        );
        open_powers_tab(&mut app);
        let (_, unmet_text, _) = row(&mut app, CRYSTAL_BOLT);
        assert!(
            unmet_text.contains(&format!("Needs Focus {min_focus} (have {focus})")),
            "row must explain unmet Focus requirement: {unmet_text}"
        );

        app.world_mut().actor_data_mut::<KnownPowers>().learn(HEAL);
        app.world_mut()
            .set_player_data(AttributeRanks::default().with_rank(AttributeId::Focus, 30));
        app.update();
        let strength = app
            .world()
            .actor_data::<PowerStrengthMultiplier>()
            .scale(damage);
        assert_ne!(strength, multiplier.scale(damage));
        let (_, bolt_text, _) = row(&mut app, CRYSTAL_BOLT);
        assert!(bolt_text.contains(&format!("Strength: {strength}")));
        assert!(
            !bolt_text.contains("Needs Focus"),
            "Focus requirement clears once met: {bolt_text}"
        );
        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(app.world().actor_data::<KnownPowers>().active(), Some(HEAL));
        close_menu(&mut app);
        assert_eq!(
            displayed_power(app.world_mut()),
            Some(DisplayedPowerHud {
                power: HEAL,
                badge: heal_badge,
                state: DisplayedPowerState::Ready,
            })
        );
    }

    #[test]
    fn powers_rows_display_the_effective_cost() {
        let mut app = powers_menu_app();
        app.world_mut().actor_data_mut::<KnownPowers>().learn(HEAL);
        app.update();
        let base = f64::from(
            app.world()
                .resource::<Powers>()
                .get(HEAL)
                .expect("heal")
                .cost,
        );
        let (_, before, _) = row(&mut app, HEAL);
        assert!(
            before.contains(&format!("Uumma cost: {base}")),
            "row starts at catalog cost: {before}"
        );

        // Half price while stationary, from a synthetic catalog.
        let catalog = SkillsBuilder::new()
            .centre_link("discount")
            .modifier_group(
                "power_cost",
                SkillModifierTarget::PowerCost,
                ModifierPolicy::Additive,
            )
            .skill(SkillBuilder::new("discount").rank(
                vec![test_requirement(AttributeId::Focus, 1)],
                vec![test_conditional_modifier(
                    SkillModifierTarget::PowerCost,
                    "power_cost",
                    -50,
                    vec![SkillCondition::Stationary],
                )],
            ))
            .build_validated();
        let ranks = SkillRanks::default().with_rank(ContentId::new("discount"), 1);
        let modifiers =
            SkillModifiers::derive(&catalog, &ranks).expect("stationary discount derives");
        let stationary = SkillContext {
            stationary: true,
            ..SkillContext::default()
        };
        let factor = modifiers.multiplier(SkillModifierTarget::PowerCost, &stationary);
        let effective = base * factor;
        assert!(effective < base, "fixture must discount the effective cost");
        *app.world_mut().actor_data_mut::<SkillModifiers>() = modifiers;
        app.update();

        let (_, text, _) = row(&mut app, HEAL);
        assert!(
            text.contains(&format!("Uumma cost: {effective} (base {base})")),
            "row must display the effective and base cost {effective}/{base}: {text}"
        );
        assert!(
            text.contains("Discounted"),
            "row must label a discounted ready Power: {text}"
        );

        // Losing the stationary condition reprices the row back to catalog.
        app.world_mut().actor_data_mut::<Player>().velocity.x = 2.0;
        app.update();
        let (_, moving, _) = row(&mut app, HEAL);
        assert!(
            moving.contains(&format!("Uumma cost: {base}    ")),
            "moving row must display the catalog cost: {moving}"
        );

        // A temporary status discount reprices the same row through the
        // same quote, without the menu preview spending the charge.
        let catalog = test_statuses().clone();
        let discount = catalog
            .get(ContentId::new("next_cast_discount"))
            .expect("shipped discount");
        let amount = f64::from(discount.strength.amount);
        let status_price = base * (1.0 - amount / 100.0);
        app.insert_resource(catalog.clone());
        let player = app.world().player_entity();
        app.world_mut()
            .entity_mut(player)
            .insert(ActorStatuses::default());
        let instance = {
            let group = catalog.group(discount.group).expect("discount group");
            app.world_mut()
                .get_mut::<ActorStatuses>(player)
                .expect("player statuses")
                .admit(
                    discount,
                    group,
                    StatusSourceKey {
                        effect_id: discount.id,
                        grant_id: ContentId::new("test_grant"),
                        source_actor: player,
                    },
                )
                .expect("test grant admitted")
        };
        app.update();
        let (_, status_text, _) = row(&mut app, HEAL);
        assert!(
            status_text.contains(&format!("Uumma cost: {status_price}")),
            "row must display the status-discounted cost {status_price}: {status_text}"
        );
        app.update();
        let live = app
            .world()
            .get::<ActorStatuses>(player)
            .expect("player statuses")
            .instance(instance)
            .expect("discount live");
        assert_eq!(live.reserved_uses, 0, "menu previews reserve nothing");
        assert_eq!(live.remaining_uses, discount.uses);
    }

    fn uumma_fill(app: &mut App) -> f32 {
        let world = app.world_mut();
        let (bar, visibility) = world
            .query::<(&StatusBar, &Visibility)>()
            .iter(world)
            .find(|(bar, _)| matches!(bar.kind, StatusBarKind::Uumma))
            .expect("HUD has an Uumma bar");
        assert_eq!(*visibility, Visibility::Inherited);
        let Val::Percent(width) = world.get::<Node>(bar.fill).expect("bar has a fill").width else {
            panic!("bar width must represent percentage of Uumma");
        };
        width
    }

    fn uumma_bar_visibility(app: &mut App) -> Visibility {
        let world = app.world_mut();
        let (_, visibility) = world
            .query::<(&StatusBar, &Visibility)>()
            .iter(world)
            .find(|(bar, _)| matches!(bar.kind, StatusBarKind::Uumma))
            .expect("HUD has an Uumma bar");
        *visibility
    }

    #[test]
    fn the_uumma_bar_tracks_a_selected_power_through_cast_completion_and_recovery() {
        let mut app = powers_menu_app();
        app.world_mut().actor_data_mut::<KnownPowers>().learn(HEAL);
        app.update();
        click_row(&mut app, HEAL);
        assert_eq!(uumma_bar_visibility(&mut app), Visibility::Hidden);

        let heal_ready = Some(DisplayedPowerHud {
            power: HEAL,
            badge: format_cost_badge(f64::from(
                app.world()
                    .resource::<Powers>()
                    .get(HEAL)
                    .expect("heal")
                    .cost,
            )),
            state: DisplayedPowerState::Ready,
        });
        close_menu(&mut app);
        assert_eq!(displayed_power(app.world_mut()), heal_ready);
        press(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(uumma_bar_visibility(&mut app), Visibility::Hidden);
        assert_eq!(displayed_power(app.world_mut()), heal_ready);

        for _ in 0..20 {
            app.update();
            if !app.world().actor_data::<CastCycle>().is_casting() {
                break;
            }
            assert_eq!(uumma_bar_visibility(&mut app), Visibility::Hidden);
            assert_eq!(displayed_power(app.world_mut()), heal_ready);
        }
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        let width_after_cast = uumma_fill(&mut app);
        assert!(width_after_cast < 100.0);
        let pool = app.world().actor_data::<Uumma>();
        assert!((f64::from(width_after_cast) - 100.0 * pool.fraction()).abs() < 0.001);
        app.update();
        assert!(uumma_fill(&mut app) > width_after_cast);
        assert_eq!(displayed_power(app.world_mut()), heal_ready);

        // At exactly the cast cost the power stays affordable and casts.
        let mut app = powers_menu_app();
        app.world_mut().actor_data_mut::<KnownPowers>().learn(HEAL);
        app.update();
        click_row(&mut app, HEAL);
        close_menu(&mut app);
        let heal_cost = f64::from(
            app.world()
                .resource::<Powers>()
                .get(HEAL)
                .expect("heal")
                .cost,
        );
        let mut uumma = app.world_mut().actor_data_mut::<Uumma>();
        let spend = uumma.current() - heal_cost;
        uumma.spend(spend);
        app.update();
        assert_eq!(displayed_power(app.world_mut()), heal_ready);
        press(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
    }

    #[test]
    fn rows_describe_what_each_shipped_power_does_at_the_casters_strength() {
        use plutonian_game::content::test_powers;

        let multiplier = PowerStrengthMultiplier::default();
        for id in test_powers().ids() {
            let power = test_powers().get(id).expect("listed Power");
            let label = strength_label(power.targeting, multiplier, Some(test_statuses()));
            assert!(
                label.contains(|c: char| c.is_ascii_digit()),
                "{id}: {label}"
            );
        }
    }
}
