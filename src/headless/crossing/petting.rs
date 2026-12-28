//! Headless verification of petting both parked caravan Velliks along the shipped crossing flow.

use super::super::{
    assert_resident, outpost::place_player, use_dungeon, use_portal, wait_for_transfer,
};
use crate::{
    crossing::{PET_CROWN_LEAN_RAD, TameVellik, VELLIK_LEGS, WAGON_WHEEL_PREFIX, WagonUnit},
    dungeon::{DungeonTarget, ShippedMouth},
    equipment::{Equipment, EquipmentSlot},
    headless_harness::{queue_key, step_until},
    interaction::{InteractionTarget, Nearby},
    inventory::{Inventory, ItemKind},
    player::{
        AnimationLibrary, PET_VELLIK, PET_VELLIK_CLIP, PLAYER_GROUND_OFFSET, Petting, Player,
        PlayerWorldExt,
    },
    weapon::WeaponStance,
    world::AreaId,
};
use bevy::prelude::*;

pub(super) fn tame_velliks(world: &mut World) -> [Entity; 2] {
    let mut query = world.query_filtered::<(Entity, &GlobalTransform), With<TameVellik>>();
    let mut found: Vec<(Entity, f32)> = query
        .iter(world)
        .map(|(entity, transform)| (entity, transform.translation().x))
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(found.len(), 2, "the crossing spawns two tame Vellik rigs");
    [found[0].0, found[1].0]
}

fn find_named_descendant(world: &mut World, root: Entity, wanted: &str) -> Entity {
    let mut children = world.query::<&Children>();
    children
        .query(world)
        .iter_descendants(root)
        .find(|&entity| {
            world
                .get::<Name>(entity)
                .is_some_and(|name| name.as_str() == wanted)
        })
        .unwrap_or_else(|| panic!("{root} must contain child named {wanted}"))
}

fn crown_pitch_x(world: &World, crown: Entity) -> f32 {
    let rotation = world
        .get::<Transform>(crown)
        .expect("crown transform")
        .rotation;
    let (pitch, _, _) = rotation.to_euler(EulerRot::XYZ);
    pitch
}

fn snapshot_legs_and_wheels(world: &mut World, velliks: [Entity; 2]) -> Vec<(Entity, Transform)> {
    let mut wagon_entities = Vec::new();
    for vellik in velliks {
        if let Some(parent) = world.get::<ChildOf>(vellik) {
            wagon_entities.push(parent.parent());
        }
    }
    let mut snapshot = Vec::new();
    let mut children = world.query::<&Children>();
    for wagon in wagon_entities {
        for entity in children.query(world).iter_descendants(wagon) {
            let is_part = world.get::<Name>(entity).is_some_and(|name| {
                let s = name.as_str();
                VELLIK_LEGS.iter().flatten().any(|leg| *leg == s)
                    || s.starts_with(WAGON_WHEEL_PREFIX)
            });
            if is_part && let Some(transform) = world.get::<Transform>(entity) {
                snapshot.push((entity, *transform));
            }
        }
    }
    snapshot
}

fn approach_pose(world: &World, vellik: Entity, offset: Vec3) -> Vec3 {
    let global = world
        .get::<GlobalTransform>(vellik)
        .expect("vellik world transform");
    let (_, rotation, translation) = global.to_scale_rotation_translation();
    let forward = (rotation * Vec3::Z).with_y(0.0).normalize_or(Vec3::Z);
    let yaw = crate::terrain::ground_heading(forward);
    translation + yaw * offset + Vec3::Y * PLAYER_GROUND_OFFSET
}

fn player_anim_entity(world: &mut World) -> Entity {
    let player = world.player_entity();
    let mut children = world.query::<&Children>();
    children
        .query(world)
        .iter_descendants(player)
        .find(|&entity| world.get::<AnimationPlayer>(entity).is_some())
        .expect("player rig has an animation player")
}

fn equip_drawn_shortsword(app: &mut App) {
    let world = app.world_mut();
    let has_sword = world
        .actor_data::<Equipment>()
        .get(EquipmentSlot::MainHand)
        .is_some();
    if !has_sword {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Shortsword, 1, crate::content::test_items()));
        assert_eq!(
            world.actor_data_mut::<Equipment>().equip(
                &mut bag,
                ItemKind::Shortsword,
                10,
                10,
                crate::content::test_items()
            ),
            Ok(true)
        );
    }
    *world.actor_data_mut::<WeaponStance>() = WeaponStance::Drawn;
}

/// Assert neither caravan Vellik offers petting before the entire convoy has parked.
pub(super) fn assert_velliks_not_pettable(app: &mut App) {
    let velliks = tame_velliks(app.world_mut());
    for vellik in velliks {
        let pose = approach_pose(app.world(), vellik, PET_VELLIK.stance_offset_m);
        place_player(app, pose);
        for _ in 0..4 {
            app.update();
        }
        assert_ne!(
            app.world().resource::<Nearby>().0,
            Some((vellik, InteractionTarget::PetVellik)),
            "unparked Vellik must not offer petting"
        );
    }
}

/// Confirm the real intermediate state where the lead wagon has parked while
/// the trailing wagon is still moving still refuses petting on both Velliks.
pub(super) fn assert_only_lead_stopped_is_insufficient(app: &mut App) {
    use crate::crossing::Caravan;

    let mut caravans = app.world_mut().query::<&Caravan>();
    let mut wagons = app.world_mut().query::<&WagonUnit>();
    step_until(app, 1_500, |world| {
        let stopped = wagons.iter(world).filter(|unit| !unit.walking()).count();
        let walking = wagons.iter(world).filter(|unit| unit.walking()).count();
        let parked = caravans.single(world).is_ok_and(Caravan::is_parked);
        !parked && stopped == 1 && walking == 1
    });
    assert_velliks_not_pettable(app);
    let stopped = wagons
        .iter(app.world())
        .filter(|unit| !unit.walking())
        .count();
    let walking = wagons
        .iter(app.world())
        .filter(|unit| unit.walking())
        .count();
    let parked = caravans.single(app.world()).is_ok_and(Caravan::is_parked);
    assert!(
        !parked && stopped == 1 && walking == 1,
        "assertion must stay inside the lead-stopped / trailing-moving window (parked={parked}, stopped={stopped}, walking={walking})"
    );
}

fn hold_key(app: &mut App, key: KeyCode, pressed: bool) {
    let state = if pressed {
        bevy::input::ButtonState::Pressed
    } else {
        bevy::input::ButtonState::Released
    };
    let text = match key {
        KeyCode::KeyE => "e",
        KeyCode::KeyW => "w",
        _ => "",
    };
    queue_key(app, key, text, state);
}

fn pet_once_and_verify_sequence(
    app: &mut App,
    target: Entity,
    other: Entity,
    start_offset: Vec3,
    drawn: bool,
) {
    let velliks = [target, other];
    let target_crown = find_named_descendant(app.world_mut(), target, "Vellik Crown");
    let other_crown = find_named_descendant(app.world_mut(), other, "Vellik Crown");
    let parts_before = snapshot_legs_and_wheels(app.world_mut(), velliks);
    let anim_entity = player_anim_entity(app.world_mut());
    let pet_node = app.world().resource::<AnimationLibrary>().nodes[PET_VELLIK_CLIP];

    if drawn {
        equip_drawn_shortsword(app);
    } else {
        *app.world_mut().actor_data_mut::<WeaponStance>() = WeaponStance::Holstered;
    }
    let expected_restore = *app.world().actor_data::<WeaponStance>();
    let expected_main = app
        .world()
        .actor_data::<Equipment>()
        .get(EquipmentSlot::MainHand);

    let start = approach_pose(app.world(), target, start_offset);
    place_player(app, start);
    step_until(app, 20, |world| {
        world.actor_data::<Player>().grounded
            && world.resource::<Nearby>().0 == Some((target, InteractionTarget::PetVellik))
    });

    // Press and hold Interact to start; holding must not restart during playback.
    hold_key(app, KeyCode::KeyE, true);
    app.update();
    assert!(
        app.world().actor_data::<Petting>().is_active(),
        "Interact must start petting at parked bay"
    );
    assert_eq!(
        *app.world().actor_data::<WeaponStance>(),
        WeaponStance::Holstered,
        "hands must be freed by holstering during petting"
    );
    assert_eq!(
        app.world()
            .actor_data::<Equipment>()
            .get(EquipmentSlot::MainHand),
        expected_main,
        "holstering must preserve the loadout"
    );
    step_until(app, 80, |world| {
        world.actor_data::<Petting>().active_elapsed().is_some()
    });
    hold_key(app, KeyCode::KeyE, false);

    // Wait until player animation shows the PetVellik clip during reach.
    app.update();
    let reach_elapsed = app
        .world()
        .actor_data::<Petting>()
        .active_elapsed()
        .expect("petting must be active in reach phase");
    assert!(reach_elapsed < PET_VELLIK.stroke_start_s);
    assert!(
        app.world()
            .get::<AnimationPlayer>(anim_entity)
            .expect("animation player")
            .is_playing_animation(pet_node),
        "player must play PetVellik during the reach phase"
    );

    // Advance into mid-stroke; a repeated press must not reset elapsed.
    let stroke_target_s = (PET_VELLIK.stroke_start_s + PET_VELLIK.stroke_end_s) * 0.5;
    step_until(app, 200, |world| {
        world
            .actor_data::<Petting>()
            .active_elapsed()
            .is_some_and(|e| e >= stroke_target_s)
    });
    let before_repeat = app
        .world()
        .actor_data::<Petting>()
        .active_elapsed()
        .expect("active stroke");
    hold_key(app, KeyCode::KeyE, true);
    app.update();
    hold_key(app, KeyCode::KeyE, false);
    let after_repeat = app
        .world()
        .actor_data::<Petting>()
        .active_elapsed()
        .expect("still active after repeated press");
    assert!(
        after_repeat >= before_repeat,
        "repeated Interact press must not restart petting"
    );

    let target_pitch = crown_pitch_x(app.world(), target_crown);
    let other_pitch = crown_pitch_x(app.world(), other_crown);
    assert!(
        target_pitch > PET_CROWN_LEAN_RAD * 0.6,
        "petted Vellik crown must lean forward toward hand, got {target_pitch}"
    );
    assert!(
        other_pitch.abs() < 0.08,
        "other Vellik crown must stay in idle wind sway, got {other_pitch}"
    );
    for (part, before) in parts_before {
        let after = *app.world().get::<Transform>(part).expect("part transform");
        assert_eq!(
            after, before,
            "legs and wheels must remain untouched while petting"
        );
    }

    // Complete recovery back to idle and restored stance.
    step_until(app, 250, |world| !world.actor_data::<Petting>().is_active());
    assert_eq!(*app.world().actor_data::<WeaponStance>(), expected_restore);
    assert_eq!(
        app.world()
            .actor_data::<Equipment>()
            .get(EquipmentSlot::MainHand),
        expected_main
    );
    app.update();
    assert!(
        crown_pitch_x(app.world(), target_crown).abs() < 0.08,
        "crown must return to idle wind sway after recovery"
    );
}

fn interrupt_before_contact(app: &mut App, target: Entity) {
    let crown = find_named_descendant(app.world_mut(), target, "Vellik Crown");
    equip_drawn_shortsword(app);
    let start = approach_pose(app.world(), target, PET_VELLIK.stance_offset_m);
    place_player(app, start);
    step_until(app, 20, |world| {
        world.actor_data::<Player>().grounded
            && world.resource::<Nearby>().0 == Some((target, InteractionTarget::PetVellik))
    });
    hold_key(app, KeyCode::KeyE, true);
    app.update();
    hold_key(app, KeyCode::KeyE, false);
    assert!(
        app.world()
            .actor_data::<Petting>()
            .active_elapsed()
            .is_some_and(|e| e < PET_VELLIK.stroke_start_s),
        "must still be before contact"
    );
    assert!(
        crown_pitch_x(app.world(), crown).abs() < 0.08,
        "crown must not lean before contact"
    );
    hold_key(app, KeyCode::KeyW, true);
    for _ in 0..4 {
        app.update();
    }
    hold_key(app, KeyCode::KeyW, false);
    assert!(
        !app.world().actor_data::<Petting>().is_active(),
        "moving away must cancel petting"
    );
    assert_eq!(
        *app.world().actor_data::<WeaponStance>(),
        WeaponStance::Drawn,
        "cancelling must restore prior weapon stance"
    );
    for _ in 0..30 {
        app.update();
        assert!(
            crown_pitch_x(app.world(), crown).abs() < 0.08,
            "interruption before contact must produce no delayed crown reaction"
        );
    }
}

/// Exercise both parked Velliks through interruption, approach, stroke,
/// recovery, repeatability, and a Nivalis Basin round trip.
pub(super) fn exercise_parked_velliks(app: &mut App) {
    let [left, right] = tame_velliks(app.world_mut());
    interrupt_before_contact(app, left);
    // Approach slightly offset so Approaching walks into the authored stance.
    pet_once_and_verify_sequence(
        app,
        left,
        right,
        PET_VELLIK.stance_offset_m + Vec3::new(0.45, 0.0, 0.25),
        true,
    );
    // Second pet on the other Vellik, starting holstered.
    pet_once_and_verify_sequence(app, right, left, PET_VELLIK.stance_offset_m, false);

    // Leaving and returning to Nivalis Basin restores a usable idle pair.
    use_dungeon(app, DungeonTarget::Hatch);
    wait_for_transfer(app, AreaId::OldRelay);
    use_portal(app, ShippedMouth::EXIT);
    wait_for_transfer(app, AreaId::NivalisBasin);
    assert_resident(app.world_mut(), AreaId::NivalisBasin);
    let [left, right] = tame_velliks(app.world_mut());
    assert!(!app.world().actor_data::<Petting>().is_active());
    pet_once_and_verify_sequence(app, left, right, PET_VELLIK.stance_offset_m, false);
}

/// Verify a checkpoint-reloaded parked caravan keeps both Velliks pettable.
pub(super) fn exercise_reloaded_pair(app: &mut App) {
    let [left, right] = tame_velliks(app.world_mut());
    assert!(!app.world().actor_data::<Petting>().is_active());
    pet_once_and_verify_sequence(app, right, left, PET_VELLIK.stance_offset_m, true);
}
