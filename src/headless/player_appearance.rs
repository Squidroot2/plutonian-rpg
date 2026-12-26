//! The player's chosen look, from character creation through a loaded save.
use super::{
    crossing::{assert_profile_pieces, descendants},
    power_relay, use_dungeon, wait_for_transfer,
};
use crate::{
    GameState,
    combat::Hit,
    content::{
        AppearanceChoices, BodyBuild, GrowthStyle, ItemKind, MarkingStyle, Npcs,
        PlutonianAppearance, SurfaceRole,
    },
    dungeon::DungeonTarget,
    equipment::{Equipment, EquipmentSlot},
    headless_harness::{game, load_session, save_at_checkpoint_bed, step_until},
    player::{
        ActorVisual, NewAppearance, PLAYER_APPEARANCE_SCALE, PlayerAppearance, PlayerWorldExt,
    },
    save::{RunSave, SaveSlot},
    world::Area,
};
use avian3d::prelude::Collider;
use bevy::{gltf::GltfMaterialName, mesh::morph::MorphWeights, prelude::*};
use std::collections::BTreeMap;

fn title() -> App {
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
        marking: Some(MarkingStyle::TorsoWrap),
        tints: BTreeMap::from([
            (SurfaceRole::Cloak, [0.5, 0.25, 0.125]),
            (SurfaceRole::Growth, [0.125, 0.5, 0.25]),
            (SurfaceRole::Marking, [0.25, 0.125, 0.5]),
        ]),
    }
}

/// Every trait of `look` is visible on the player's one visual child.
fn assert_wears(app: &App, look: &PlayerAppearance, when: &str) {
    let world = app.world();
    let player = world.player_entity();
    let profile = look.profile();
    assert_eq!(world.actor_data::<PlayerAppearance>(), look, "{when}");
    assert_profile_pieces(world, player, profile, when);
    let parts = descendants(world, player);
    let visuals: Vec<Entity> = parts
        .iter()
        .copied()
        .filter(|&part| world.get::<ActorVisual>(part).is_some())
        .collect();
    let [visual] = visuals.as_slice() else {
        panic!("{when}: one player visual, found {visuals:?}");
    };
    assert_eq!(
        world.get::<Transform>(*visual).expect("visual pose").scale,
        Vec3::splat(profile.scale()),
        "{when}: scale"
    );
    let shaped = parts
        .iter()
        .filter_map(|&part| world.get::<MorphWeights>(part))
        .any(|morph| morph.weights().iter().any(|&weight| weight > 0.0));
    assert_eq!(
        shaped,
        profile.choices().build != BodyBuild::Neutral,
        "{when}: build"
    );
    for (&role, &[red, green, blue]) in &profile.choices().tints {
        let colours: Vec<Color> = parts
            .iter()
            .filter(|&&part| {
                world
                    .get::<GltfMaterialName>(part)
                    .is_some_and(|name| name.0 == role.material_name())
            })
            .filter_map(|&part| world.get::<MeshMaterial3d<StandardMaterial>>(part))
            .filter_map(|material| {
                world
                    .resource::<Assets<StandardMaterial>>()
                    .get(&material.0)
            })
            .map(|material| material.base_color)
            .collect();
        assert!(
            !colours.is_empty() && colours.iter().all(|&c| c == Color::srgb(red, green, blue)),
            "{when}: {} tint, found {colours:?}",
            role.key()
        );
    }
}

fn set_helmet(app: &mut App, helmet: Option<ItemKind>) {
    let mut equipment = app.world_mut().actor_data_mut::<Equipment>();
    match helmet {
        Some(item) => equipment.slots.insert(EquipmentSlot::Helmet, item),
        None => equipment.slots.remove(&EquipmentSlot::Helmet),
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

fn load_newest_save(app: &mut App) {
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
        crate::content::test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
        crate::content::test_skills(),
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

    set_helmet(&mut app, Some(ItemKind::ReinforcedHelmet));
    assert_wears(&app, &look, "helmet on");
    set_helmet(&mut app, None);
    assert_wears(&app, &look, "helmet off");

    die_and_restart(&mut app);
    assert_wears(&app, &look, "restart before the first save");

    power_relay(app.world_mut());
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::OldRelay);
    assert_wears(&app, &look, "another area");
    use_dungeon(&mut app, DungeonTarget::Exit);
    wait_for_transfer(&mut app, Area::Surface);
    assert_wears(&app, &look, "return");

    save_at_checkpoint_bed(&mut app);
    // A look left over from another new game never replaces the saved one.
    choose(&mut app, AppearanceChoices::default());
    load_newest_save(&mut app);
    assert_wears(&app, &look, "loaded save");
}

#[test]
fn the_default_look_is_neutral_and_scale_never_reaches_the_actor() {
    let mut app = title();
    load_session(&mut app);
    let neutral = PlayerAppearance::default();
    assert_eq!(neutral.profile(), &PlutonianAppearance::default());
    assert_wears(&app, &neutral, "no choice made");
    // Movement and attacks read only the actor's own pose and collider.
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
    for scale in [
        *PLAYER_APPEARANCE_SCALE.start(),
        *PLAYER_APPEARANCE_SCALE.end(),
    ] {
        let look = choose(&mut app, AppearanceChoices { scale, ..default() });
        load_session(&mut app);
        assert_wears(&app, &look, "scaled");
        assert_eq!(body(&app), expected, "scale {scale}");
    }
}
