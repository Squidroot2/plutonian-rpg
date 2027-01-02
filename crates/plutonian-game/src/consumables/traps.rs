//! Placed traps: the footing they need, the fixtures they arm,
//! and the hostile enemies that set them off.

use avian3d::prelude::{Collider, ColliderOf, ShapeCastConfig, SpatialQuery, SpatialQueryFilter};
use bevy::{ecs::system::SystemParam, prelude::*};
use plutonian_asset_contracts::models::{
    JAW_TRAP_ARMED_MODEL, JAW_TRAP_SPRUNG_MODEL, METHANE_TRIP_MINE_ARMED_MODEL,
};
use std::{cmp::Ordering, collections::BTreeMap};

use crate::{
    GameState,
    combat::{CombatSystems, ConsumableHit, Dead, Hit},
    enemy::no_dialogue,
    hostility::PlayerFoes,
    interaction::InteractionSystems,
    inventory::ItemKind,
    player::{PLAYER_GROUND_OFFSET, Player},
    terrain::{MIN_WALKABLE_NORMAL_Y, ground_heading},
    world::{AreaId, AreaTerrain, SessionEntity},
};

use super::{
    TransientConsumable,
    bombs::{BlastTargets, BombVisuals, spawn_burst},
};

/// Traps one Area keeps armed at once. Arming another removes the oldest.
pub const MAX_ARMED_TRAPS: usize = 3;

/// Every scene a trap shows in the world, loaded before play.
pub const TRAP_MODELS: [&str; 3] = [
    JAW_TRAP_ARMED_MODEL,
    JAW_TRAP_SPRUNG_MODEL,
    METHANE_TRIP_MINE_ARMED_MODEL,
];

/// How far in front of the player a trap is set down.
const PLACE_DISTANCE_M: f32 = 1.1;
/// Half-width of the open path needed between the player and the spot.
const PATH_CLEARANCE_RADIUS_M: f32 = 0.25;
/// Height the ground may rise or fall between the player's feet and the spot.
const PLACE_MAX_STEP_M: f32 = 0.6;
/// A ball of this radius above the spot must hold no creature, person, or prop.
const SPOT_CLEARANCE_RADIUS_M: f32 = 0.35;
/// Height of that ball's centre, leaving the ground itself out of it.
const SPOT_CLEARANCE_HEIGHT_M: f32 = 0.45;

/// Seconds the sprung jaws stay clenched on the floor.
const SNAP_DURATION_S: f32 = 0.9;
/// Peak flash as the jaws strike together.
const SNAP_LIGHT_LUMENS: f32 = 120_000.0;
const SNAP_LIGHT_RANGE_M: f32 = 6.0;
/// Low glow that keeps an armed trap findable in dim light.
const ARMED_LIGHT_LUMENS: f32 = 9_000.0;
const ARMED_LIGHT_RANGE_M: f32 = 3.0;
/// Height of a trap's light above its footing.
const LIGHT_HEIGHT_M: f32 = 0.35;

const JAW_LIGHT_COLOR: Color = Color::srgb(0.62, 0.94, 0.86);
const MINE_LIGHT_COLOR: Color = Color::srgb(1.0, 0.50, 0.16);

/// Armed and sprung trap scenes keyed by model path,
/// prepared before play by the world loader.
#[derive(Resource, Default)]
pub struct TrapVisuals(BTreeMap<&'static str, Handle<WorldAsset>>);

impl TrapVisuals {
    pub fn new(scenes: BTreeMap<&'static str, Handle<WorldAsset>>) -> Self {
        Self(scenes)
    }
}

/// A trap lying armed on the floor until a hostile enemy crosses it.
#[derive(Component, Clone, Copy, Debug)]
#[require(TransientConsumable)]
pub struct ArmedTrap {
    /// Who armed it, and who its hits are credited to.
    pub owner: Entity,
    pub item: ItemKind,
    pub area: AreaId,
    /// Later traps carry higher numbers, so the lowest in an Area is its oldest.
    order: u64,
    damage: u16,
    trigger_radius_m: f32,
    /// Strikes every hostile enemy in reach, or only the triggering one when absent.
    blast_radius_m: Option<f32>,
}

/// A hostile enemy set off a trap. Its visual and audio cues observe this.
///
/// Kept apart from [`BombDetonated`](super::BombDetonated),
/// because a trip mine is not a demolition charge.
#[derive(Event, Clone, Copy, Debug)]
pub struct TrapTriggered {
    pub item: ItemKind,
    pub area: AreaId,
    pub pose: Transform,
    pub blast_radius_m: Option<f32>,
}

/// The sprung jaws left showing briefly after a bite.
#[derive(Component)]
pub struct TrapSnap {
    elapsed_s: f32,
}

pub(super) fn register(app: &mut App) {
    app.add_observer(show_trigger_cue)
        .add_systems(
            Update,
            spring_traps
                .in_set(CombatSystems::Detect)
                .after(InteractionSystems)
                .run_if(in_state(GameState::Playing))
                .run_if(no_dialogue),
        )
        .add_systems(Update, advance_snaps.run_if(in_state(GameState::Playing)));
}

/// Finds clear, walkable ground in front of whoever is placing a trap.
#[derive(SystemParam)]
pub(super) struct TrapFooting<'w, 's> {
    spatial: SpatialQuery<'w, 's>,
    terrain: Query<'w, 's, (), With<AreaTerrain>>,
    owners: Query<'w, 's, &'static ColliderOf>,
}

impl TrapFooting<'_, '_> {
    /// Where a trap would lie in front of `placer`, tilted to the ground,
    /// or `None` when a wall, drop, slope, or body is in the way.
    pub(super) fn ahead_of(&self, placer: Entity, pose: &Transform) -> Option<Transform> {
        let facing = Dir3::new((pose.rotation * Vec3::Z).with_y(0.0)).ok()?;
        let filter = SpatialQueryFilter::from_excluded_entities([placer]);
        let blocked = self.spatial.cast_shape(
            &Collider::sphere(PATH_CLEARANCE_RADIUS_M),
            pose.translation,
            Quat::IDENTITY,
            facing,
            &ShapeCastConfig::from_max_distance(PLACE_DISTANCE_M),
            &filter,
        );
        if blocked.is_some() {
            return None;
        }
        let above = pose.translation + *facing * PLACE_DISTANCE_M;
        let ground = self
            .spatial
            .cast_ray(
                above,
                Dir3::NEG_Y,
                PLAYER_GROUND_OFFSET + PLACE_MAX_STEP_M,
                true,
                &filter,
            )
            .filter(|hit| {
                self.is_terrain(hit.entity)
                    && hit.normal.y > MIN_WALKABLE_NORMAL_Y
                    && hit.distance >= PLAYER_GROUND_OFFSET - PLACE_MAX_STEP_M
            })?;
        let position = above + Vec3::NEG_Y * ground.distance;
        let occupied = self
            .spatial
            .shape_intersections(
                &Collider::sphere(SPOT_CLEARANCE_RADIUS_M),
                position + ground.normal * SPOT_CLEARANCE_HEIGHT_M,
                Quat::IDENTITY,
                &filter,
            )
            .into_iter()
            .any(|entity| !self.is_terrain(entity));
        if occupied {
            return None;
        }
        let tilt = Quat::from_rotation_arc(Vec3::Y, ground.normal);
        Some(Transform::from_translation(position).with_rotation(tilt * ground_heading(*facing)))
    }

    fn is_terrain(&self, collider: Entity) -> bool {
        self.terrain
            .contains(self.owners.get(collider).map_or(collider, |of| of.body))
    }
}

/// Arm `item` at `pose`, first removing the Area's oldest traps past the cap.
pub(super) fn arm_trap(
    commands: &mut Commands,
    visuals: Option<&TrapVisuals>,
    armed: &Query<(Entity, &ArmedTrap)>,
    pose: Transform,
    owner: Entity,
    item: ItemKind,
    area: AreaId,
    damage: u16,
    trigger_radius_m: f32,
    blast_radius_m: Option<f32>,
) {
    let mut standing: Vec<(u64, Entity)> = armed
        .iter()
        .filter(|(_, trap)| trap.area == area)
        .map(|(entity, trap)| (trap.order, entity))
        .collect();
    standing.sort_unstable();
    let order = standing.last().map_or(0, |&(newest, _)| newest + 1);
    let excess = (standing.len() + 1).saturating_sub(MAX_ARMED_TRAPS);
    for &(_, oldest) in standing.iter().take(excess) {
        commands.entity(oldest).despawn();
    }
    let trap = ArmedTrap {
        owner,
        item,
        area,
        order,
        damage,
        trigger_radius_m,
        blast_radius_m,
    };
    let scene = armed_model(item).and_then(|path| visuals?.0.get(path));
    spawn_fixture(
        commands,
        (Name::new("Armed trap"), trap),
        scene,
        pose,
        area,
        PointLight {
            color: light_color(item),
            intensity: ARMED_LIGHT_LUMENS,
            range: ARMED_LIGHT_RANGE_M,
            ..default()
        },
    );
}

fn armed_model(item: ItemKind) -> Option<&'static str> {
    match item {
        ItemKind::JawTrap => Some(JAW_TRAP_ARMED_MODEL),
        ItemKind::MethaneTripMine => Some(METHANE_TRIP_MINE_ARMED_MODEL),
        _ => None,
    }
}

fn light_color(item: ItemKind) -> Color {
    if item == ItemKind::MethaneTripMine {
        MINE_LIGHT_COLOR
    } else {
        JAW_LIGHT_COLOR
    }
}

fn spawn_fixture(
    commands: &mut Commands,
    identity: impl Bundle,
    scene: Option<&Handle<WorldAsset>>,
    pose: Transform,
    area: AreaId,
    light: PointLight,
) {
    let mut fixture = commands.spawn((SessionEntity, identity, pose, Visibility::default()));
    fixture.with_child((light, Transform::from_xyz(0.0, LIGHT_HEIGHT_M, 0.0)));
    if let Some(scene) = scene {
        fixture.with_child((WorldAssetRoot(scene.clone()), Transform::default()));
    }
    let fixture = fixture.id();
    crate::world::own_in_area(commands, fixture, area);
}

/// Spend each armed trap a hostile enemy has stepped into.
///
/// A blast reaches only hostile enemies too,
/// so a mine in a village never turns on the player or the people there.
fn spring_traps(
    targets: BlastTargets,
    foes: PlayerFoes,
    owners: Query<(), (With<Player>, Without<Dead>)>,
    traps: Query<(Entity, &ArmedTrap, &Transform)>,
    mut hits: MessageWriter<ConsumableHit>,
    mut commands: Commands,
) {
    for (entity, trap, pose) in &traps {
        if !owners.contains(trap.owner) {
            continue;
        }
        let center = pose.translation;
        let up = pose.rotation * Vec3::Y;
        let foes_within = |radius_m: f32| {
            targets
                .within(center, up, radius_m)
                .into_iter()
                .filter(|&(target, _)| foes.contains(target))
        };
        let nearest = foes_within(trap.trigger_radius_m).min_by(|(a, near), (b, far)| {
            let distance = |point: Vec3| point.distance_squared(center);
            match distance(near.position).total_cmp(&distance(far.position)) {
                Ordering::Equal => a.cmp(b),
                unequal => unequal,
            }
        });
        let Some(victim) = nearest else {
            continue;
        };
        let struck = match trap.blast_radius_m {
            Some(radius_m) => foes_within(radius_m).collect(),
            None => vec![victim],
        };
        hits.write_batch(struck.into_iter().map(|(target, contact)| ConsumableHit {
            hit: Hit {
                source: trap.owner,
                target,
                damage: trap.damage,
                contact: Some(contact),
            },
            item: trap.item,
        }));
        commands.trigger(TrapTriggered {
            item: trap.item,
            area: trap.area,
            pose: *pose,
            blast_radius_m: trap.blast_radius_m,
        });
        commands.entity(entity).despawn();
    }
}

fn show_trigger_cue(
    trigger: On<TrapTriggered>,
    traps: Option<Res<TrapVisuals>>,
    bombs: Option<Res<BombVisuals>>,
    mut commands: Commands,
) {
    if let Some(radius_m) = trigger.blast_radius_m {
        // The mine packs the same charge as a Methane Bomb, so it bursts the same way.
        spawn_burst(
            &mut commands,
            bombs.as_deref(),
            ItemKind::MethaneBomb,
            trigger.area,
            trigger.pose.translation,
            radius_m,
        );
        return;
    }
    spawn_fixture(
        &mut commands,
        (
            Name::new("Sprung trap"),
            TransientConsumable,
            TrapSnap { elapsed_s: 0.0 },
        ),
        traps
            .as_deref()
            .and_then(|scenes| scenes.0.get(JAW_TRAP_SPRUNG_MODEL)),
        trigger.pose,
        trigger.area,
        PointLight {
            color: light_color(trigger.item),
            intensity: SNAP_LIGHT_LUMENS,
            range: SNAP_LIGHT_RANGE_M,
            ..default()
        },
    );
}

fn advance_snaps(
    time: Res<Time>,
    mut snaps: Query<(Entity, &mut TrapSnap, &Children)>,
    mut lights: Query<&mut PointLight>,
    mut commands: Commands,
) {
    for (entity, mut snap, children) in &mut snaps {
        snap.elapsed_s += time.delta_secs();
        let progress = snap.elapsed_s / SNAP_DURATION_S;
        if progress >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        for &child in children {
            if let Ok(mut light) = lights.get_mut(child) {
                light.intensity = SNAP_LIGHT_LUMENS * (1.0 - progress).powi(3);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        consumables::{
            DrinkCycle,
            test_support::{consumables_test_app_with, press_key},
        },
        content::{ConsumableEffect, test_items},
        inventory::{Inventory, SelectConsumable},
        player::{DODGE_KEY, Dodge, PlayerWorldExt as _},
        test_app::step_until,
    };
    use avian3d::prelude::RigidBody;

    /// A terrain floor and a player holding `count` Jaw Traps.
    fn trap_app(count: u32) -> (App, Entity) {
        let (mut app, player) = consumables_test_app_with(|_| {});
        let floor = app
            .world_mut()
            .query_filtered::<Entity, With<RigidBody>>()
            .iter(app.world())
            .find(|&body| body != player)
            .expect("the test app spawns a floor");
        app.world_mut().entity_mut(floor).insert(AreaTerrain);
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::JawTrap,
            count,
            test_items()
        ));
        app.world_mut()
            .trigger(SelectConsumable(Some(ItemKind::JawTrap)));
        (app, player)
    }

    fn held(app: &App) -> u32 {
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::JawTrap)
    }

    fn placing(app: &App) -> bool {
        app.world().actor_data::<DrinkCycle>().is_drinking()
    }

    fn standing(app: &mut App) -> Vec<Entity> {
        app.world_mut()
            .query_filtered::<Entity, With<ArmedTrap>>()
            .iter(app.world())
            .collect()
    }

    fn finish_placing(app: &mut App) {
        step_until(app, 100, |world| {
            !world.actor_data::<DrinkCycle>().is_drinking()
        });
    }

    fn wall_ahead(app: &mut App) -> Entity {
        let pose = *app.world().actor_data::<Transform>();
        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(2.0, 2.0, 0.2),
                Transform::from_translation(
                    pose.translation + pose.rotation * Vec3::Z * PLACE_DISTANCE_M,
                )
                .with_rotation(pose.rotation),
            ))
            .id();
        app.update();
        wall
    }

    #[test]
    fn a_trap_is_spent_only_when_it_lands_on_clear_footing() {
        let (mut app, _) = trap_app(2);

        let wall = wall_ahead(&mut app);
        press_key(&mut app, KeyCode::KeyF);
        assert!(!placing(&app), "a wall ahead refuses the placement");
        app.world_mut().despawn(wall);
        app.update();

        press_key(&mut app, KeyCode::KeyF);
        assert!(placing(&app));
        press_key(&mut app, DODGE_KEY);
        app.update();
        assert!(!placing(&app), "dodging cancels the placement");
        step_until(&mut app, 60, |world| {
            !world.actor_data::<Dodge>().active() && world.actor_data::<Player>().grounded
        });
        assert_eq!((held(&app), standing(&mut app).len()), (2, 0));

        press_key(&mut app, KeyCode::KeyF);
        assert!(placing(&app));
        finish_placing(&mut app);
        let first = standing(&mut app);
        assert_eq!((held(&app), first.len()), (1, 1));

        press_key(&mut app, KeyCode::KeyF);
        assert!(placing(&app));
        wall_ahead(&mut app);
        finish_placing(&mut app);
        assert_eq!(
            (held(&app), standing(&mut app)),
            (1, first),
            "footing lost mid-placement spends nothing and keeps the standing trap"
        );
    }

    #[test]
    fn arming_past_the_cap_replaces_the_oldest_and_death_clears_the_rest() {
        let spare = u32::try_from(MAX_ARMED_TRAPS).expect("a small cap") + 1;
        let (mut app, player) = trap_app(spare);
        let mut armed = Vec::new();
        for _ in 0..spare {
            press_key(&mut app, KeyCode::KeyF);
            finish_placing(&mut app);
            let newest = standing(&mut app)
                .into_iter()
                .find(|trap| !armed.contains(trap))
                .expect("each placement arms a trap");
            armed.push(newest);
        }
        let mut left = standing(&mut app);
        left.sort_unstable();
        let mut expected = armed.split_off(1);
        expected.sort_unstable();
        assert_eq!(left, expected);

        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert!(standing(&mut app).is_empty());
    }

    #[test]
    fn every_shipped_trap_has_an_armed_fixture() {
        let items = test_items();
        for item in items.ids() {
            if matches!(
                items[item].consumable_effect(),
                Some(ConsumableEffect::PlacedTrap { .. })
            ) {
                assert!(
                    armed_model(item).is_some_and(|path| TRAP_MODELS.contains(&path)),
                    "{item}"
                );
            }
        }
    }
}
