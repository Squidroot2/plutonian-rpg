use super::{
    SmokeCommands, capture,
    inventory::{click, walk},
    spear::SpearSmoke,
};
use crate::{
    GameState,
    camera::Orbit,
    combat::{Dead, Health, LootedCorpseFade},
    combat_feedback::{AttackImpact, BitePulse},
    content::{Enemies, EnemyArchetype},
    enemy::{MeleePhase, MeleePursuit},
    interaction::{CorpseLoot, InteractionTarget, Nearby},
    inventory::{Inventory, ItemKind},
    loading::EnemyVisuals,
    player::PlayerRead,
    player::{DODGE_KEY, Player},
    trading::Scrip,
    ui::loot_ui::LootAction,
    ui::{HealthBar, HealthBarFill},
    weapon::{GRIP_SIDE, WeaponAttack},
    world::{AreaId, AreaMember},
    worm::{self, GROUND_OFFSET, MOUTH_MATERIAL, Worm},
};
use avian3d::prelude::Collider;
use bevy::{gltf::GltfMaterialName, prelude::*};

#[derive(Resource, Default)]
pub(super) enum Encounter {
    #[default]
    Spawn,
    Pursuit(Vec3),
    Dodge {
        start: Option<Vec3>,
    },
    TakeBite,
    Fight {
        captured: bool,
    },
    Collapse {
        elapsed: f32,
        captured: bool,
    },
    Loot,
    CloseLoot,
    OpenScripLoot {
        corpse: Entity,
        before: u64,
    },
    TakeScripLoot {
        corpse: Entity,
        before: u64,
    },
    CloseScripLoot {
        corpse: Entity,
        before: u64,
    },
    Finish,
}

/// Seeded scrip balance on the smoke scrip-only corpse.
const SMOKE_CORPSE_SCRIP: u64 = 25;

/// Downstream arena phases were tuned from where the removed encounter
/// chain left the player; ending elsewhere shifts walks onto incidental pickups.
const DOWNSTREAM_START: Vec3 = Vec3::new(11.39, 0.0, -9.74);

pub(super) fn fight(
    mut phase: ResMut<Encounter>,
    smoke: ResMut<SpearSmoke>,
    (visuals, enemies): (Option<Res<EnemyVisuals>>, Option<Res<Enemies>>),
    mut player: Query<(&Player, &mut Transform, &Health, &WeaponAttack), Without<Worm>>,
    worms: Query<
        (
            Entity,
            &MeleePursuit,
            &Transform,
            &Health,
            Has<Dead>,
            Option<&Collider>,
            Option<&AreaMember>,
        ),
        With<Worm>,
    >,
    (state, time, nearby, (bag, scrip)): (
        Res<State<GameState>>,
        Res<Time>,
        Res<Nearby>,
        (PlayerRead<Inventory>, PlayerRead<Scrip>),
    ),
    actions: Query<(Entity, &LootAction)>,
    corpses: Query<(&CorpseLoot, Has<LootedCorpseFade>)>,
    health_bar: Query<&Node, With<HealthBarFill>>,
    bar_visibility: Query<&Visibility, With<HealthBar>>,
    feedback: (
        Query<&Visibility, With<BitePulse>>,
        Query<(), With<AttackImpact>>,
    ),
    (hierarchy, mouth_parts, materials): (
        Query<&Children>,
        Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
        Res<Assets<StandardMaterial>>,
    ),
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mouse: ResMut<ButtonInput<MouseButton>>,
    mut commands: SmokeCommands,
) {
    if *smoke != SpearSmoke::WormEncounter {
        return;
    }
    let (controller, mut transform, player_health, thrust) =
        player.single_mut().expect("worm smoke requires a player");
    let (pulse, impacts) = feedback;
    if matches!(*phase, Encounter::Spawn) {
        let fight_position = Vec3::new(9.5, 0.0, 0.0);
        if transform.translation.xz().distance(fight_position.xz()) > 0.2 {
            walk(&mut keys, &mut orbit, transform.translation, fight_position);
            return;
        }
        let home = (transform.translation - Vec3::Z * 4.0).with_y(GROUND_OFFSET);
        worm::spawn(
            &mut commands.ecs,
            &visuals.expect("the loaded smoke arena must provide the worm visuals"),
            enemies
                .as_ref()
                .expect("the smoke catalog must load")
                .get(EnemyArchetype::Worm.id())
                .expect("the shipped worm definition must exist"),
            Transform::from_translation(home),
            AreaId::NivalisBasin,
            crate::enemy::EncounterClass::Disposable,
        );
        *phase = Encounter::Pursuit(home);
        orbit.yaw = 0.0;
        orbit.distance = 3.8;
        return;
    }
    let (entity, worm, enemy, worm_health, dead, collider, area_member) = worms
        .single()
        .expect("the encounter worm must remain spawned");
    if matches!(*phase, Encounter::Fight { captured: false }) && !dead {
        check_mouth(entity, &hierarchy, &mouth_parts, &materials, true);
    }
    if matches!(*phase, Encounter::Collapse { elapsed, captured: false }
        if elapsed + time.delta_secs() >= 0.90)
    {
        check_mouth(entity, &hierarchy, &mouth_parts, &materials, false);
    }
    match *phase {
        Encounter::Pursuit(..)
        | Encounter::Dodge { .. }
        | Encounter::TakeBite
        | Encounter::Fight { .. } => check_worm_combat(
            phase,
            health_bar,
            bar_visibility,
            orbit,
            keys,
            mouse,
            commands,
            controller,
            &transform,
            player_health,
            thrust,
            pulse,
            impacts,
            worm,
            enemy,
            worm_health,
            collider,
        ),
        Encounter::Collapse { .. }
        | Encounter::Loot
        | Encounter::CloseLoot
        | Encounter::OpenScripLoot { .. }
        | Encounter::TakeScripLoot { .. }
        | Encounter::CloseScripLoot { .. }
        | Encounter::Finish => check_worm_loot(
            phase,
            smoke,
            state,
            time,
            nearby,
            (bag, scrip),
            actions,
            corpses,
            orbit,
            keys,
            commands,
            &mut transform,
            enemy,
            dead,
            collider,
            area_member.copied(),
        ),
        _ => {}
    }
}

fn check_mouth(
    worm: Entity,
    hierarchy: &Query<&Children>,
    parts: &Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
    materials: &Assets<StandardMaterial>,
    glowing: bool,
) {
    let mouth = hierarchy
        .iter_descendants(worm)
        .filter_map(|entity| parts.get(entity).ok())
        .filter(|(name, _)| name.0 == MOUTH_MATERIAL);
    let mut count = 0;
    for (_, handle) in mouth {
        let material = materials
            .get(&handle.0)
            .expect("loaded worm mouth material");
        assert_eq!(material.emissive != LinearRgba::BLACK, glowing);
        count += 1;
    }
    assert_eq!(count, 2, "check the jaws and inner mouth");
}

fn check_worm_combat(
    mut phase: ResMut<Encounter>,
    health_bar: Query<&Node, With<HealthBarFill>>,
    bar_visibility: Query<&Visibility, With<HealthBar>>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut commands: SmokeCommands,
    controller: &Player,
    transform: &Transform,
    player_health: &Health,
    thrust: &WeaponAttack,
    pulse: Query<&Visibility, With<BitePulse>>,
    impacts: Query<(), With<AttackImpact>>,
    worm: &MeleePursuit,
    enemy: &Transform,
    worm_health: &Health,
    collider: Option<&Collider>,
) {
    match *phase {
        Encounter::Pursuit(home) if matches!(worm.phase, MeleePhase::Windup(_)) => {
            assert!(
                enemy.translation.distance(home) > 1.0,
                "worm must pursue before biting"
            );
            assert_eq!(
                player_health.current(),
                100.0,
                "wind-up must not deal damage"
            );
            assert_eq!(bar_visibility.single().ok(), Some(&Visibility::Hidden));
            orbit.yaw = 1.1;
            orbit.pitch = 0.44;
            capture(&mut commands, "worm-windup");
            *phase = Encounter::Dodge { start: None };
        }
        Encounter::Dodge { start } => {
            if let MeleePhase::Windup(remaining) = worm.phase {
                if remaining <= 0.27 && start.is_none() && controller.grounded {
                    orbit.yaw = 0.0;
                    keys.press(KeyCode::KeyS);
                    keys.press(DODGE_KEY);
                    *phase = Encounter::Dodge {
                        start: Some(transform.translation),
                    };
                }
            } else if matches!(worm.phase, MeleePhase::Recovery(_)) {
                let start = start.expect("the player must dodge before the worm bites");
                assert!(
                    transform.translation.z - start.z > 0.95,
                    "one dodge press must hop back out of bite range"
                );
                assert_eq!(
                    player_health.current(),
                    100.0,
                    "the dodge hop must evade the bite"
                );
                assert_eq!(
                    pulse.single().ok(),
                    Some(&Visibility::Hidden),
                    "a dodged attack must leave the screen clear"
                );
                *phase = Encounter::TakeBite;
            }
        }
        Encounter::TakeBite if player_health.current() < 100.0 => {
            assert_eq!(
                player_health.current(),
                80.0,
                "one unarmored bite must deal 20 damage"
            );
            assert_eq!(
                health_bar.single().map(|bar| bar.width).ok(),
                Some(percent(80))
            );
            assert_eq!(bar_visibility.single().ok(), Some(&Visibility::Inherited));
            assert_eq!(
                pulse.single().ok(),
                Some(&Visibility::Visible),
                "an accepted bite must show the screen pulse"
            );
            assert!(matches!(worm.phase, MeleePhase::Recovery(_)));
            orbit.yaw = 1.05;
            capture(&mut commands, "worm-bite");
            *phase = Encounter::Fight { captured: false };
        }
        Encounter::Fight { captured: false }
            if (1.0..worm_health.maximum()).contains(&worm_health.current()) =>
        {
            assert_eq!(
                impacts.iter().count(),
                1,
                "one worm hit must spawn one impact"
            );
            orbit.yaw += 0.74;
            capture(&mut commands, "worm-hit");
            *phase = Encounter::Fight { captured: true };
        }
        Encounter::Fight { .. } if worm_health.current() == 0.0 => {
            assert!(
                collider.is_none(),
                "the collapsed worm must release its collider"
            );
            orbit.yaw = 1.05;
            *phase = Encounter::Collapse {
                elapsed: 0.0,
                captured: false,
            };
        }
        Encounter::Fight { .. } if !thrust.active() && controller.grounded => {
            let delta = (enemy.translation - transform.translation).with_y(0.0);
            // Aim slightly to the right of the center to align the offset shaft.
            let offset = (-GRIP_SIDE / delta.length()).clamp(0.0, 1.0).asin();
            orbit.yaw = delta.x.atan2(delta.z) + offset - std::f32::consts::PI;
            mouse.press(MouseButton::Left);
        }
        _ => {}
    }
}

fn check_worm_loot(
    mut phase: ResMut<Encounter>,
    mut smoke: ResMut<SpearSmoke>,
    state: Res<State<GameState>>,
    time: Res<Time>,
    nearby: Res<Nearby>,
    (bag, scrip): (PlayerRead<Inventory>, PlayerRead<Scrip>),
    actions: Query<(Entity, &LootAction)>,
    corpses: Query<(&CorpseLoot, Has<LootedCorpseFade>)>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    transform: &mut Transform,
    enemy: &Transform,
    dead: bool,
    collider: Option<&Collider>,
    area_member: Option<AreaMember>,
) {
    match *phase {
        Encounter::Collapse {
            elapsed,
            mut captured,
        } => {
            let elapsed = elapsed + time.delta_secs();
            if !captured && elapsed >= 0.90 {
                capture(&mut commands, "worm-collapse");
                captured = true;
            }
            if elapsed >= 0.90 && matches!(nearby.0, Some((_, InteractionTarget::Corpse))) {
                assert!(dead && collider.is_none());
                keys.press(KeyCode::KeyE);
                *phase = Encounter::Loot;
            } else {
                if elapsed >= 0.90 {
                    walk(
                        &mut keys,
                        &mut orbit,
                        transform.translation,
                        enemy.translation,
                    );
                }
                *phase = Encounter::Collapse { elapsed, captured };
            }
        }
        Encounter::Loot if *state.get() == GameState::Looting => {
            assert_eq!(bag.count(ItemKind::WormMeat), 0);
            capture(&mut commands, "worm-loot");
            click(&mut commands.ecs, LootAction::Take(0), &actions);
            *phase = Encounter::CloseLoot;
        }
        Encounter::CloseLoot => {
            assert_eq!(bag.count(ItemKind::WormMeat), 1);
            keys.press(KeyCode::Escape);
            let before = scrip.get();
            let mut spawned = commands.ecs.spawn((
                Dead,
                Name::new("Scrip corpse"),
                Transform::from_translation(enemy.translation),
                CorpseLoot {
                    stacks: Vec::new(),
                    scrip: SMOKE_CORPSE_SCRIP,
                    area: AreaId::NivalisBasin,
                },
            ));
            if let Some(member) = area_member {
                spawned.insert(member);
            }
            let corpse = spawned.id();
            *phase = Encounter::OpenScripLoot { corpse, before };
        }
        Encounter::OpenScripLoot { corpse, before }
            if *state.get() == GameState::Playing
                && !keys.just_pressed(KeyCode::Escape)
                && matches!(nearby.0, Some((entity, InteractionTarget::Corpse)) if entity == corpse) =>
        {
            keys.press(KeyCode::KeyE);
            *phase = Encounter::TakeScripLoot { corpse, before };
        }
        Encounter::TakeScripLoot { corpse, before } if *state.get() == GameState::Looting => {
            assert!(
                actions
                    .iter()
                    .any(|(_, action)| *action == LootAction::TakeScrip),
                "scrip-only corpse must expose TakeScrip"
            );
            assert!(
                !actions
                    .iter()
                    .any(|(_, action)| matches!(action, LootAction::Take(_))),
                "scrip-only corpse must not expose item Take rows"
            );
            click(&mut commands.ecs, LootAction::TakeScrip, &actions);
            *phase = Encounter::CloseScripLoot { corpse, before };
        }
        Encounter::CloseScripLoot { corpse, before } => {
            assert_eq!(scrip.get(), before + SMOKE_CORPSE_SCRIP);
            let (loot, fading) = corpses
                .get(corpse)
                .expect("scrip-only corpse remains while fading");
            assert!(loot.is_empty());
            assert!(fading, "taking the last scrip must start the corpse fade");
            keys.press(KeyCode::Escape);
            *phase = Encounter::Finish;
        }
        Encounter::Finish if *state.get() == GameState::Playing => {
            assert!(dead && collider.is_none());
            info!("WORM SMOKE PASS: dodged, fought, and looted persistent item and scrip corpses");
            transform.translation.x = DOWNSTREAM_START.x;
            transform.translation.z = DOWNSTREAM_START.z;
            orbit.pitch = 0.22;
            keys.press(KeyCode::KeyI);
            *smoke = SpearSmoke::Unequip;
        }
        _ => {}
    }
}
