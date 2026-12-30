//! The player's chosen look, from character creation through a loaded save.
use super::{
    crossing::{assert_profile_pieces, descendants},
    power_relay, trigger_mouse_click, use_dungeon, use_portal, wait_for_transfer,
};
use crate::{
    GameState,
    combat::{Health, Hit},
    content::{
        AppearanceChoices, BodyBuild, GrowthStyle, ItemKind, MarkingStyle, Npcs,
        PlutonianAppearance, SurfaceRole,
    },
    dungeon::{DungeonTarget, ShippedMouth},
    equipment::{Equipment, EquipmentSlot},
    headless_harness::{game, load_session, place_player, save_at_checkpoint_bed, step_until},
    loading::PendingScene,
    player::{
        ActorVisual, NewAppearance, PLAYER_APPEARANCE_SCALE, PlayerAppearance, PlayerWorldExt,
    },
    save::{RunSave, SaveSlot},
    weapon::{WeaponAttack, WeaponStance},
    world::AreaId,
};
use avian3d::prelude::{Collider, RigidBody};
use bevy::{gltf::GltfMaterialName, mesh::morph::MorphWeights, prelude::*};
use std::collections::BTreeMap;

pub(super) fn title() -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app
}

fn choose(app: &mut App, choices: AppearanceChoices) -> PlayerAppearance {
    let look = PlayerAppearance::new(choices).expect("a valid player look");
    app.world_mut().resource_mut::<NewAppearance>().0 = look.clone();
    look
}

fn custom_choices() -> AppearanceChoices {
    AppearanceChoices {
        scale: *PLAYER_APPEARANCE_SCALE.end(),
        build: BodyBuild::Broad,
        growth: Some(GrowthStyle::TallCrest),
        marking: Some(MarkingStyle::ShoulderBand),
        tints: BTreeMap::from([
            (SurfaceRole::Skin, [0.375, 0.25, 0.5]),
            (SurfaceRole::Phosphor, [1.0, 0.5, 0.25]),
            (SurfaceRole::Eyes, [1.0, 0.75, 0.25]),
            (SurfaceRole::Nacre, [0.75, 0.5, 1.0]),
            (SurfaceRole::Cloak, [0.5, 0.25, 0.125]),
            (SurfaceRole::Growth, [0.125, 0.5, 0.25]),
            (SurfaceRole::Marking, [0.25, 0.125, 0.5]),
        ]),
    }
}

fn player_visual(world: &World) -> Entity {
    let visuals: Vec<Entity> = descendants(world, world.player_entity())
        .into_iter()
        .filter(|&part| world.get::<ActorVisual>(part).is_some())
        .collect();
    let [visual] = visuals.as_slice() else {
        panic!("one player visual, found {visuals:?}");
    };
    *visual
}

/// The material on every named surface under `root`.
pub(super) fn surfaces(
    world: &World,
    root: Entity,
) -> BTreeMap<Entity, (&str, Handle<StandardMaterial>)> {
    descendants(world, root)
        .into_iter()
        .filter_map(|part| {
            let name = world.get::<GltfMaterialName>(part)?;
            let material = world.get::<MeshMaterial3d<StandardMaterial>>(part)?;
            Some((part, (name.0.as_str(), material.0.clone())))
        })
        .collect()
}

fn weights(world: &World, root: Entity) -> Vec<Vec<f32>> {
    descendants(world, root)
        .into_iter()
        .filter_map(|part| Some(world.get::<MorphWeights>(part)?.weights().to_vec()))
        .collect()
}

/// The player was given `look`, and shows it.
pub(super) fn assert_wears(app: &App, look: &PlayerAppearance, when: &str) {
    assert_eq!(app.world().actor_data::<PlayerAppearance>(), look, "{when}");
    assert_shows(app, look.profile(), when);
}

/// Every trait of `profile` is visible on the player's one visual child.
fn assert_shows(app: &App, profile: &PlutonianAppearance, when: &str) {
    let world = app.world();
    let player = world.player_entity();
    assert_shows_on(world, player, player_visual(world), profile, when);
}

/// Every trait of `profile` is visible under `root`, whose visual child is
/// `visual`: its pieces, scale, build, and tints.
pub(super) fn assert_shows_on(
    world: &World,
    root: Entity,
    visual: Entity,
    profile: &PlutonianAppearance,
    when: &str,
) {
    assert_profile_pieces(world, root, profile, when);
    assert_eq!(
        world.get::<Transform>(visual).expect("visual pose").scale,
        Vec3::splat(profile.scale()),
        "{when}: scale"
    );
    let shaped = weights(world, root)
        .into_iter()
        .flatten()
        .any(|weight| weight > 0.0);
    assert_eq!(
        shaped,
        profile.choices().build != BodyBuild::Neutral,
        "{when}: build"
    );
    for (&role, &[red, green, blue]) in &profile.choices().tints {
        let materials = world.resource::<Assets<StandardMaterial>>();
        let colours: Vec<Color> = surfaces(world, root)
            .values()
            .filter(|(name, _)| *name == role.material_name())
            .filter_map(|(_, material)| materials.get(material))
            .map(|material| material.base_color)
            .collect();
        assert!(
            !colours.is_empty() && colours.iter().all(|&c| c == Color::srgb(red, green, blue)),
            "{when}: {} tint, found {colours:?}",
            role.key()
        );
    }
}

fn set_worn(app: &mut App, slot: EquipmentSlot, item: Option<ItemKind>) {
    let mut equipment = app.world_mut().actor_data_mut::<Equipment>();
    match item {
        Some(item) => equipment.slots.insert(slot, item),
        None => equipment.slots.remove(&slot),
    };
    app.update();
}

fn die_and_restart(app: &mut App) {
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    load_session(app);
}

pub(super) fn load_newest_save(app: &mut App) {
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("smoke save directory")
        .to_path_buf();
    let mut run = RunSave::default();
    assert!(SaveSlot::open(Some(directory)).load_into(
        0,
        &mut run,
        crate::content::SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: crate::content::test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        },
    ));
    *app.world_mut().resource_mut::<RunSave>() = run;
    load_session(app);
}

#[test]
fn a_chosen_look_survives_death_travel_and_a_loaded_save() {
    let mut app = title();
    // Nobody else wears a growth or marking, so loading them cannot depend on the NPC catalog.
    app.world_mut().resource_mut::<Npcs>().clear_appearances();
    let look = choose(&mut app, custom_choices());
    load_session(&mut app);
    assert_wears(&app, &look, "fresh run");

    for (slot, item) in [
        (EquipmentSlot::Helmet, ItemKind::ReinforcedHelmet),
        (EquipmentSlot::Body, ItemKind::ReinforcedArmor),
        (EquipmentSlot::Body, ItemKind::FieldArmor),
    ] {
        set_worn(&mut app, slot, Some(item));
        assert_wears(&app, &look, &format!("{item} on"));
    }
    for slot in [EquipmentSlot::Helmet, EquipmentSlot::Body] {
        set_worn(&mut app, slot, None);
        assert_wears(&app, &look, &format!("{slot:?} off"));
    }

    die_and_restart(&mut app);
    assert_wears(&app, &look, "restart before the first save");

    power_relay(app.world_mut());
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, AreaId::OldRelay);
    assert_wears(&app, &look, "another area");
    use_portal(&mut app, ShippedMouth::EXIT);
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    assert_wears(&app, &look, "return");

    save_at_checkpoint_bed(&mut app);
    // A look left over from another new game never replaces the saved one.
    choose(&mut app, AppearanceChoices::default());
    load_newest_save(&mut app);
    assert_wears(&app, &look, "loaded save");
}

/// Give the player's live visual another profile, and let any newly
/// mounted piece load.
fn change_live(app: &mut App, choices: AppearanceChoices, when: &str) {
    let look = PlayerAppearance::new(choices).expect("a valid player look");
    let visual = player_visual(app.world());
    app.world_mut()
        .entity_mut(visual)
        .insert(look.profile().clone());
    app.update();
    step_until(app, 500, |world| {
        let player = world.player_entity();
        descendants(world, player)
            .into_iter()
            .all(|part| world.get::<PendingScene>(part).is_none())
    });
    assert_eq!(player_visual(app.world()), visual, "{when}: same scene");
    assert_shows(app, look.profile(), when);
}

#[test]
fn a_live_character_changes_looks_in_place_without_touching_anyone_else() {
    let mut app = title();
    load_session(&mut app);
    let player = app.world().player_entity();
    let neighbours: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, (With<PlutonianAppearance>, With<ActorVisual>)>()
        .iter(app.world())
        .filter(|&visual| visual != player_visual(app.world()))
        .collect();
    assert!(!neighbours.is_empty(), "somebody else is around");
    let others = |app: &App| -> Vec<_> {
        neighbours
            .iter()
            .map(|&visual| {
                let worn: Vec<_> = surfaces(app.world(), visual)
                    .into_iter()
                    .map(|(part, (_, material))| (part, material))
                    .collect();
                (worn, weights(app.world(), visual))
            })
            .collect()
    };
    let untouched = others(&app);
    let original: Vec<_> = surfaces(app.world(), player)
        .into_iter()
        .map(|(part, (_, material))| (part, material))
        .collect();

    let second = AppearanceChoices {
        scale: *PLAYER_APPEARANCE_SCALE.start(),
        build: BodyBuild::Slim,
        growth: Some(GrowthStyle::SweptFan),
        marking: Some(MarkingStyle::CentreStripe),
        // The skin and cloak give their first tints up.
        tints: BTreeMap::from([
            (SurfaceRole::Phosphor, [0.5, 0.25, 1.0]),
            (SurfaceRole::Growth, [0.5, 0.5, 0.25]),
            (SurfaceRole::Marking, [0.25, 0.5, 0.5]),
        ]),
    };
    let mut builds = Vec::new();
    for (when, choices) in [
        ("first look", custom_choices()),
        ("second look", second),
        ("neutral again", AppearanceChoices::default()),
    ] {
        change_live(&mut app, choices.clone(), when);
        builds.push(weights(app.world(), player));
        assert!(others(&app) == untouched, "{when}: somebody else changed");
        for (part, material) in &original {
            let (name, worn) = &surfaces(app.world(), player)[part];
            let tinted = choices
                .tints
                .keys()
                .any(|role| role.material_name() == *name);
            assert_eq!(worn != material, tinted, "{when}: {name}");
        }
    }

    assert_ne!(builds[0], builds[1], "each look has its own build");

    // Every surface is present, so every swatch reaches one.
    let mut choices = custom_choices();
    let mut counts = Vec::new();
    for _ in 0..3 {
        for role in SurfaceRole::ALL {
            for swatch in role.swatches() {
                choices.paint(role, swatch);
                change_live(&mut app, choices.clone(), swatch.key);
            }
        }
        counts.push(app.world().resource::<Assets<StandardMaterial>>().len());
    }
    assert_eq!(counts[1..], [counts[0]; 2], "later passes add no material");
}

/// The farthest distance, in probe steps, at which a real spear thrust hits
/// a wall. The step is finer than the scale range would move any reach that
/// followed the visual.
fn thrust_reach(app: &mut App) -> u8 {
    const NEAREST_STEP: u8 = 10;
    const FARTHEST_STEP: u8 = 60;
    // Open ground on the Listening Flats, with nothing but the wall in front.
    place_player(app, Vec3::new(-40.0, 3.0, 60.0));
    let mut equipment = Equipment::default();
    equipment
        .slots
        .insert(EquipmentSlot::MainHand, ItemKind::FieldSpear);
    app.world_mut()
        .set_player_data((equipment, WeaponStance::Drawn));
    app.update();
    assert!(
        thrust_hits_wall(app, NEAREST_STEP) && !thrust_hits_wall(app, FARTHEST_STEP),
        "the probe range must bracket the spear's reach"
    );
    let (mut hit, mut miss) = (NEAREST_STEP, FARTHEST_STEP);
    while miss - hit > 1 {
        let middle = u8::midpoint(hit, miss);
        if thrust_hits_wall(app, middle) {
            hit = middle;
        } else {
            miss = middle;
        }
    }
    hit
}

fn thrust_hits_wall(app: &mut App, step: u8) -> bool {
    const STEP_M: f32 = 0.1;
    const WALL_SIZE_M: Vec3 = Vec3::new(3.0, 3.0, 0.02);
    const WALL_HEALTH: f64 = 1_000.0;
    let pose = *app.world().actor_data::<Transform>();
    let wall = app
        .world_mut()
        .spawn((
            Health::new(WALL_HEALTH),
            RigidBody::Static,
            Collider::cuboid(WALL_SIZE_M.x, WALL_SIZE_M.y, WALL_SIZE_M.z),
            Transform::from_translation(
                pose.translation + pose.rotation * Vec3::Z * f32::from(step) * STEP_M,
            )
            .with_rotation(pose.rotation),
        ))
        .id();
    app.update();
    trigger_mouse_click(app, MouseButton::Left);
    assert!(
        app.world().actor_data::<WeaponAttack>().active(),
        "the thrust starts"
    );
    step_until(app, 150, |world| {
        !world.actor_data::<WeaponAttack>().active()
    });
    app.update();
    let hit = app
        .world()
        .get::<Health>(wall)
        .expect("the wall outlasts one thrust")
        .current()
        < WALL_HEALTH;
    app.world_mut().despawn(wall);
    hit
}

#[test]
fn the_default_look_is_neutral_and_scale_never_reaches_the_actor() {
    let mut app = title();
    load_session(&mut app);
    let neutral = PlayerAppearance::default();
    assert_eq!(neutral.profile(), &PlutonianAppearance::default());
    assert_wears(&app, &neutral, "no choice made");
    let body = |app: &App| {
        let world = app.world();
        let player = world.player_entity();
        let colliders: Vec<Entity> = descendants(world, player)
            .into_iter()
            .filter(|&part| world.get::<Collider>(part).is_some())
            .collect();
        assert_eq!(colliders, [player], "the visual adds no collider");
        (
            world.actor_data::<Transform>().scale,
            world
                .actor_data::<Collider>()
                .shape_scaled()
                .as_capsule()
                .map(|capsule| (capsule.radius, capsule.height())),
        )
    };
    let expected = body(&app);
    let reach = thrust_reach(&mut app);
    for scale in [
        *PLAYER_APPEARANCE_SCALE.start(),
        *PLAYER_APPEARANCE_SCALE.end(),
    ] {
        let look = choose(&mut app, AppearanceChoices { scale, ..default() });
        load_session(&mut app);
        assert_wears(&app, &look, "scaled");
        assert_eq!(body(&app), expected, "scale {scale}");
        assert_eq!(thrust_reach(&mut app), reach, "reach at scale {scale}");
    }
}
