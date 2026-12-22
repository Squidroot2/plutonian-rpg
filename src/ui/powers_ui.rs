use super::{
    menu_ui::{
        BUTTON, MenuTab, PlayerMenu, SELECTED, button, menu_direction, scroll_pane,
        scroll_row_into_view,
    },
    text_style,
};
use crate::{
    attributes::PowerStrengthMultiplier,
    combat::Dead,
    content::{ContentId, PowerDefinition, PowerTargeting, Powers, Statuses},
    controls::Keybinds,
    player::Player,
    powers::{KnownPowers, SelectPower, power_cast_context, quote_power_cost},
    skills::SkillModifiers,
    statuses::ActorStatuses,
};
use bevy::{prelude::*, ui::UiGlobalTransform};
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
) {
    let (Some(powers), Ok((known, multiplier, caster, modifiers, statuses))) =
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
    let context = power_cast_context(caster);
    // Key the rebuild on the stationary bit itself, not the `Player`
    // change tick: movement writes `Player` every fixed tick, so that
    // tick is always fresh and would rebuild rows every frame.
    let stationary_changed = last_stationary.is_none_or(|previous| previous != context.stationary);
    *last_stationary = Some(context.stationary);
    let (list, children) = *list;
    let catalog_changed = catalog.as_ref().is_some_and(|catalog| catalog.is_changed());
    if children.is_some()
        && !(known.is_changed()
            || multiplier.is_changed()
            || powers.is_changed()
            || catalog_changed
            || stationary_changed
            || statuses_changed
            || modifiers_changed)
    {
        return;
    }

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
                background.set_if_neq(row_background(active));
                label.set_if_neq(row_text(power, *multiplier, cost, active));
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
            list.spawn((PowerRow(power.id), button()))
                .insert(row_background(active))
                .observe(select)
                .with_child((
                    row_text(power, *multiplier, cost, active),
                    text_style(17.0),
                    Pickable::IGNORE,
                ));
        }
    });
}

fn row_text(
    power: &PowerDefinition,
    multiplier: PowerStrengthMultiplier,
    cost: f64,
    active: bool,
) -> Text {
    let base = match power.targeting {
        PowerTargeting::SelfHeal { strength } => strength,
        PowerTargeting::Projectile { damage, .. } => damage,
    };
    let name = &power.name;
    let status = if active { "  ·  Active" } else { "" };
    let strength = multiplier.scale(base);
    Text::new(format!(
        "{name}{status}\nUumma cost: {cost}    Strength: {strength}    Minimum Focus: {}",
        power.min_focus,
    ))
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
        ui::{
            StatusBar, StatusBarKind,
            menu_ui::PlayerMenuPlugin,
            power_hud::{PowerHudPlugin, displayed_power},
            refresh_status_bars, setup,
        },
    };
    use bevy::input::mouse::AccumulatedMouseScroll;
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
        assert!(focus < bolt.min_focus);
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
        assert_eq!(displayed_power(app.world_mut()), Some((CRYSTAL_BOLT, true)));
        open_powers_tab(&mut app);

        app.world_mut().actor_data_mut::<KnownPowers>().learn(HEAL);
        app.world_mut()
            .set_player_data(AttributeRanks::default().with_rank(AttributeId::Focus, 30));
        app.update();
        let strength = app
            .world()
            .actor_data::<PowerStrengthMultiplier>()
            .scale(damage);
        assert_ne!(strength, multiplier.scale(damage));
        assert!(
            row(&mut app, CRYSTAL_BOLT)
                .1
                .contains(&format!("Strength: {strength}"))
        );
        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(app.world().actor_data::<KnownPowers>().active(), Some(HEAL));
        close_menu(&mut app);
        assert_eq!(displayed_power(app.world_mut()), Some((HEAL, true)));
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
            text.contains(&format!("Uumma cost: {effective}")),
            "row must display the effective cost {effective}: {text}"
        );
        assert!(
            !text.contains(&format!("Uumma cost: {base}    ")),
            "row must not still display the catalog cost: {text}"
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

        close_menu(&mut app);
        assert_eq!(displayed_power(app.world_mut()), Some((HEAL, true)));
        press(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(uumma_bar_visibility(&mut app), Visibility::Hidden);
        assert_eq!(displayed_power(app.world_mut()), Some((HEAL, true)));

        for _ in 0..20 {
            app.update();
            if !app.world().actor_data::<CastCycle>().is_casting() {
                break;
            }
            assert_eq!(uumma_bar_visibility(&mut app), Visibility::Hidden);
            assert_eq!(displayed_power(app.world_mut()), Some((HEAL, true)));
        }
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        let width_after_cast = uumma_fill(&mut app);
        assert!(width_after_cast < 100.0);
        let pool = app.world().actor_data::<Uumma>();
        assert!((f64::from(width_after_cast) - 100.0 * pool.fraction()).abs() < 0.001);
        app.update();
        assert!(uumma_fill(&mut app) > width_after_cast);
        assert_eq!(displayed_power(app.world_mut()), Some((HEAL, true)));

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
        assert_eq!(displayed_power(app.world_mut()), Some((HEAL, true)));
        press(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
    }
}
