//! Shared civilian flight, return navigation and speaker availability.
//!
//! Any actor carrying [`FleeState`] flees a nearby player, waits until it
//! feels safe, then walks its captured home back before resuming normal
//! interaction. Character-specific configuration (such as refusal on
//! return) is supplied at spawn; every actor's origin is at its feet.

use crate::{
    GameState,
    attributes::CarryLimits,
    combat::{CombatSystems, ConfirmedHit, Dead},
    content::{Items, NpcId, Npcs, Statuses},
    crossing::village::Homebound,
    dialogue::{Availability, Speaker},
    equipment::Equipment,
    interaction::InteractionSystems,
    inventory::Inventory,
    navigation::{
        AgentSize, PathFollower, PathKey, PathPriority, PathQueue, PathSlot, cancel_slot_on_remove,
    },
    npc_route::NpcRoute,
    player::{NpcGait, Pace, Player},
    simulation_level::ActorRelevance,
    statuses::ActorStatuses,
    terrain::{MAX_GROUND_STEP, ground_heading, walkable_height},
    world::AreaId,
};
use avian3d::prelude::*;
use bevy::prelude::*;

const FLEE_SPEED: f32 = 4.5;
const RETURN_SPEED: f32 = 3.0;
const SAFE_DISTANCE: f32 = 8.0;
const PURSUED_DISTANCE: f32 = 4.0;
const SAFE_TIME: f32 = 3.0;
const HOME_ARRIVAL_RADIUS_SQUARED: f32 = 0.04;
const AVOIDANCE_ANGLES_DEGREES: [f32; 7] = [0.0, 45.0, -45.0, 75.0, -75.0, 100.0, -100.0];
const MIN_TRAVEL_FRACTION: f32 = 0.35;
const GROUND_PROBE_MARGIN_M: f32 = 0.6;
const TURN_SPEED: f32 = 12.0;

/// Flight and return state for a peaceful actor.
///
/// The saved form ([`SavedFleeState`]) keeps only the captured home and
/// the current behavior; the return path is transient and replans after
/// a restore. `refuses_on_return` is spawn-time configuration, so a
/// restored actor keeps the value it was built with.
#[derive(Component)]
#[require(ActorRelevance)]
pub struct FleeState {
    home: Option<Vec3>,
    behavior: Behavior,
    refuses_on_return: bool,
    /// The way home while returning. Transient, so never saved.
    path: PathFollower,
}

impl FleeState {
    /// An ordinary civilian: grounded on the floor and talkable again
    /// once it reaches home.
    pub(crate) fn civilian() -> Self {
        Self::new(false)
    }

    pub(crate) fn new(refuses_on_return: bool) -> Self {
        Self {
            home: None,
            behavior: Behavior::Peaceful,
            refuses_on_return,
            path: PathFollower::new(AgentSize::Humanoid),
        }
    }
}

#[derive(
    Default,
    Clone,
    Copy,
    Debug,
    PartialEq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
enum Behavior {
    #[default]
    Peaceful,
    Fleeing {
        safe_for: f32,
    },
    Returning,
    Refuses,
}

#[derive(
    Clone,
    Debug,
    PartialEq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub struct SavedFleeState {
    home: Option<[f32; 3]>,
    behavior: Behavior,
}

impl SavedFleeState {
    pub(crate) fn is_valid(&self) -> bool {
        self.home
            .is_none_or(|home| Vec3::from_array(home).is_finite())
            && match self.behavior {
                Behavior::Peaceful => true,
                Behavior::Fleeing { safe_for } => {
                    self.home.is_some() && (0.0..SAFE_TIME).contains(&safe_for)
                }
                Behavior::Returning | Behavior::Refuses => self.home.is_some(),
            }
    }

    pub(crate) fn is_calm(&self) -> bool {
        matches!(self.behavior, Behavior::Peaceful | Behavior::Refuses)
    }

    /// The captured home in the actor's feet coordinates, if flight
    /// has captured one.
    pub fn home(&self) -> Option<Vec3> {
        self.home.map(Vec3::from_array)
    }
}

impl FleeState {
    pub fn snapshot(&self) -> SavedFleeState {
        SavedFleeState {
            home: self.home.map(|home| home.to_array()),
            behavior: self.behavior,
        }
    }

    pub fn restore(&mut self, state: &SavedFleeState) {
        self.home = state.home.map(Vec3::from_array);
        self.behavior = state.behavior;
        self.path.clear();
    }

    pub(crate) fn set_residence(&mut self, home: Vec3) {
        self.home = Some(home);
    }

    /// Capture the actor's current position as home, once. Later calls
    /// keep the first home so repeated hits do not move it.
    pub(crate) fn capture_home(&mut self, position: Vec3) {
        self.home.get_or_insert(position);
    }

    /// Start running away, dropping any path so the next return plans afresh.
    pub(crate) fn flee(&mut self) {
        self.behavior = Behavior::Fleeing { safe_for: 0.0 };
        self.path.clear();
    }

    pub fn can_talk(&self) -> bool {
        matches!(self.behavior, Behavior::Peaceful | Behavior::Refuses)
    }

    pub fn refuses(&self) -> bool {
        matches!(self.behavior, Behavior::Refuses)
    }

    #[cfg(test)]
    pub(crate) fn home(&self) -> Option<Vec3> {
        self.home
    }

    /// Advance flee and return behavior, then choose the desired ground motion.
    fn plan_motion(
        &mut self,
        entity: Entity,
        queue: &mut PathQueue,
        layout: Option<crate::world::WorldLayout>,
        (area, position): (AreaId, Vec3),
        away: Vec3,
        delta: f32,
    ) -> Option<(Vec3, f32)> {
        self.path.sync_cancellation(queue);
        let home = self.home?;
        let distance = away.length();
        if matches!(self.behavior, Behavior::Returning) && distance < PURSUED_DISTANCE {
            self.flee();
            self.path.sync_cancellation(queue);
        }
        match self.behavior {
            Behavior::Fleeing { safe_for } if distance >= SAFE_DISTANCE => {
                let safe_for = safe_for + delta;
                self.behavior = if safe_for >= SAFE_TIME {
                    Behavior::Returning
                } else {
                    Behavior::Fleeing { safe_for }
                };
                None
            }
            Behavior::Fleeing { .. } => {
                self.behavior = Behavior::Fleeing { safe_for: 0.0 };
                Some((away.try_normalize().unwrap_or(Vec3::Z), FLEE_SPEED))
            }
            Behavior::Returning => {
                let toward_home = (home - position).with_y(0.0);
                if toward_home.length_squared() < HOME_ARRIVAL_RADIUS_SQUARED {
                    self.behavior = if self.refuses_on_return {
                        Behavior::Refuses
                    } else {
                        Behavior::Peaceful
                    };
                    return None;
                }
                let waypoint = self.path.next_point(
                    queue,
                    PathKey::new(entity, PathSlot::Flee),
                    area,
                    PathPriority::Observable,
                    position,
                    home,
                    0.0,
                    delta,
                    layout,
                )?;
                let toward_waypoint = (waypoint - position).with_y(0.0);
                Some((
                    toward_waypoint.normalize_or_zero(),
                    RETURN_SPEED.min(toward_waypoint.length() / delta),
                ))
            }
            Behavior::Peaceful | Behavior::Refuses => None,
        }
    }
}

/// Registers the shared flight movement and speaker synchronization.
///
/// Fixed-step order is unchanged from when these systems lived with
/// Nemi: movement runs after the player's in `FixedUpdate`, and speaker
/// availability syncs in `Update` before interaction.
pub struct NpcFlightPlugin;

impl Plugin for NpcFlightPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(cancel_slot_on_remove::<FleeState>(PathSlot::Flee))
            .add_message::<ConfirmedHit>()
            .add_systems(
                Update,
                sync_speaker
                    .before(InteractionSystems)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                flee_on_player_hit
                    .in_set(CombatSystems::React)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                move_fleeing_actors
                    .after(crate::player::movement)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub(crate) fn flee_on_player_hit(
    mut hits: MessageReader<ConfirmedHit>,
    players: Query<(), With<Player>>,
    mut actors: Query<
        (&mut FleeState, &Transform, Has<Dead>),
        Without<crate::allied::AlliedFighter>,
    >,
) {
    for hit in hits.read() {
        if !players.contains(hit.source) {
            continue;
        }
        let Ok((mut flee, transform, dead)) = actors.get_mut(hit.target) else {
            continue;
        };
        if !dead {
            flee.capture_home(transform.translation);
            flee.flee();
        }
    }
}

pub(crate) fn sync_speaker(
    mut speakers: Query<(&FleeState, &mut Speaker), Without<crate::allied::AlliedFighter>>,
) {
    for (flee, mut speaker) in &mut speakers {
        let availability = if flee.refuses() {
            Availability::Refuses
        } else if flee.can_talk() {
            Availability::Friendly
        } else {
            Availability::Unavailable
        };
        if speaker.availability != availability {
            speaker.availability = availability;
        }
    }
}

/// The Area whose navigation mesh leads a fleeing actor home.
fn area_of(npcs: &Npcs, id: Option<&NpcId>) -> AreaId {
    id.map_or_else(AreaId::default, |&id| npcs.area(id))
}

pub(crate) fn move_fleeing_actors(
    time: Res<Time<Fixed>>,
    (items, npcs): (Res<Items>, Res<Npcs>),
    catalog: Option<Res<Statuses>>,
    players: Query<(Entity, &Transform), (With<Player>, Without<FleeState>)>,
    mut actors: Query<
        (
            Entity,
            Option<&NpcId>,
            &mut FleeState,
            &mut Transform,
            &Collider,
            &mut NpcGait,
            Has<Homebound>,
            Has<NpcRoute>,
            &CarryLimits,
            &Inventory,
            &Equipment,
            Option<&ActorStatuses>,
        ),
        (
            Without<Dead>,
            Without<Player>,
            Without<crate::allied::AlliedFighter>,
        ),
    >,
    spatial: SpatialQuery,
    mover: MoveAndSlide,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<crate::world::WorldLayout>>,
) {
    let Ok((player, player_transform)) = players.single() else {
        return;
    };
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    for (
        entity,
        id,
        mut flee,
        mut transform,
        collider,
        mut gait,
        homebound,
        on_route,
        limits,
        bag,
        equipment,
        statuses,
    ) in &mut actors
    {
        if (homebound || on_route) && flee.can_talk() {
            flee.bypass_change_detection()
                .path
                .sync_cancellation(&mut queue);
            continue;
        }
        let mut next_gait = NpcGait::Idle;
        let position = transform.translation;
        let away = (position - player_transform.translation).with_y(0.0);
        let Some((direction, speed)) = flee.bypass_change_detection().plan_motion(
            entity,
            &mut queue,
            layout,
            (area_of(&npcs, id), position),
            away,
            delta,
        ) else {
            gait.set_if_neq(next_gait);
            continue;
        };
        let speed = limits.ground_speed(bag.carried_weight_hg(equipment, &items), speed);
        let (factor, flat_delta) = match (catalog.as_deref(), statuses) {
            (Some(catalog), Some(statuses)) => statuses.movement_adjustment(catalog),
            _ => (1.0, 0.0),
        };
        let speed = crate::enemy::effective_ground_speed(speed, factor, flat_delta);
        if speed == 0.0 {
            gait.set_if_neq(next_gait);
            continue;
        }
        let collision = SpatialQueryFilter::from_excluded_entities([entity]);
        let support = SpatialQueryFilter::from_excluded_entities([entity, player]);
        // Sample alternate headings if a wall or the shelf's edge blocks the direct route.
        for angle in AVOIDANCE_ANGLES_DEGREES {
            let direction = Quat::from_rotation_y(angle.to_radians()) * direction;
            let velocity = direction * speed;
            let output = mover.move_and_slide(
                collider,
                position,
                transform.rotation,
                velocity,
                time.delta(),
                &MoveAndSlideConfig::default(),
                &collision,
                |_| MoveAndSlideHitResponse::Accept,
            );
            let movement = (output.position - position).with_y(0.0);
            if movement.dot(direction) < speed * delta * MIN_TRAVEL_FRACTION {
                continue;
            }
            let Some(height) = walkable_height(
                &spatial,
                &support,
                output.position + Vec3::Y * MAX_GROUND_STEP,
                GROUND_PROBE_MARGIN_M,
                0.0,
            ) else {
                continue;
            };
            if (height - position.y).abs() > MAX_GROUND_STEP {
                continue;
            }
            transform.translation = output.position.with_y(height);
            transform.rotation = transform
                .rotation
                .slerp(ground_heading(movement), (TURN_SPEED * delta).min(1.0));
            next_gait = if matches!(flee.behavior, Behavior::Fleeing { .. })
                && speed > Pace::Walk.speed()
            {
                NpcGait::Run(speed)
            } else {
                NpcGait::Walk(speed)
            };
            break;
        }
        gait.set_if_neq(next_gait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::NpcId,
        navigation::NavigationMeshes,
        player::PLUTONIAN_COLLIDER_RADIUS_M,
        test_app::{STEP, base_app, finish_app, spawn_static_floor, step_until},
        world::WorldLayout,
    };
    use std::time::Duration;

    const STEP_BUDGET: usize = 10_000;
    const ARRIVAL_TOLERANCE_M: f32 = 0.3;
    /// How far from home a flight must carry the civilian before the
    /// return is exercised. Far outside the arrival radius, so a return
    /// that never moves cannot pass as having come home.
    const RETURN_LEG_MIN_M: f32 = 5.0;
    const FAR_FROM_HOME: Vec3 = Vec3::new(-8.0, 0.0, -8.0);

    fn flee_state(world: &World, civilian: Entity) -> &FleeState {
        world
            .get::<FleeState>(civilian)
            .expect("civilian flee state")
    }

    fn position(world: &World, civilian: Entity) -> Vec3 {
        world
            .get::<Transform>(civilian)
            .expect("civilian pose")
            .translation
    }

    fn distance_home(world: &World, civilian: Entity, home: Vec3) -> f32 {
        position(world, civilian).xz().distance(home.xz())
    }

    fn place_player(world: &mut World, player: Entity, at: Vec3) {
        world
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = at;
    }

    /// A civilian on a bare floor with only the shared flight plugin:
    /// no Nemi plugin, so nothing keeper-specific can start or move it.
    /// With no navigation meshes the return heads straight home.
    fn civilian_app() -> (App, Entity, Entity, Vec3) {
        let mut app = base_app(STEP);
        app.add_plugins((NpcFlightPlugin, crate::navigation::PathQueuePlugin))
            .insert_resource(Time::<Fixed>::from_duration(STEP))
            .insert_resource(WorldLayout::SmokeArena)
            .insert_resource(crate::content::test_npcs())
            .init_resource::<NavigationMeshes>();
        finish_app(&mut app, 0);
        spawn_static_floor(&mut app);
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Transform::from_xyz(0.0, 0.0, 0.0),
                Collider::sphere(PLUTONIAN_COLLIDER_RADIUS_M),
                RigidBody::Kinematic,
                CustomPositionIntegration,
            ))
            .id();
        let home = Vec3::new(0.0, 0.0, 1.5);
        let mut flee = FleeState::civilian();
        flee.set_residence(home);
        let civilian = app
            .world_mut()
            .spawn((
                flee,
                Speaker::new(NpcId::Ilo, AreaId::NivalisBasin, 0.35),
                Transform::from_translation(home),
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, 1.0),
                RigidBody::Kinematic,
                CustomPositionIntegration,
                NpcGait::default(),
                CarryLimits::default(),
                Inventory::<crate::content::ItemKind>::default(),
                Equipment::<crate::content::ItemKind>::default(),
            ))
            .id();
        (app, player, civilian, home)
    }

    fn start_flight(app: &mut App, civilian: Entity) {
        app.world_mut()
            .get_mut::<FleeState>(civilian)
            .expect("civilian flee state")
            .flee();
    }

    fn availability(world: &World, civilian: Entity) -> Availability {
        world
            .get::<Speaker>(civilian)
            .expect("civilian speaker")
            .availability
    }

    #[test]
    fn civilian_without_the_nemi_plugin_flees_returns_and_re_flees_when_pursued() {
        let (mut app, player, civilian, home) = civilian_app();

        // Flight makes the civilian unavailable to talk.
        start_flight(&mut app, civilian);
        app.update();
        assert!(!flee_state(app.world(), civilian).can_talk());
        assert_eq!(
            availability(app.world(), civilian),
            Availability::Unavailable
        );

        // Let the flight carry it well away from home while the player
        // stays near home, so the return has a real leg to walk. Ending
        // up back home proves nothing if it never actually left.
        step_until(&mut app, STEP_BUDGET, |world| {
            distance_home(world, civilian, home) > RETURN_LEG_MIN_M
        });
        let fled_to = position(app.world(), civilian);

        // Safe once distant, the civilian walks home and is talkable again.
        place_player(app.world_mut(), player, FAR_FROM_HOME);
        step_until(&mut app, STEP_BUDGET, |world| {
            flee_state(world, civilian).can_talk()
        });
        assert!(
            distance_home(app.world(), civilian, home) < ARRIVAL_TOLERANCE_M,
            "civilian must return home from {fled_to}, stopped at {}",
            position(app.world(), civilian)
        );
        assert_eq!(availability(app.world(), civilian), Availability::Friendly);

        // A second flight interrupted on its way home starts over: the
        // player closes in while the civilian is returning, still well
        // away from home.
        place_player(app.world_mut(), player, Vec3::ZERO);
        start_flight(&mut app, civilian);
        step_until(&mut app, STEP_BUDGET, |world| {
            distance_home(world, civilian, home) > RETURN_LEG_MIN_M
        });
        place_player(app.world_mut(), player, FAR_FROM_HOME);
        step_until(&mut app, STEP_BUDGET, |world| {
            matches!(flee_state(world, civilian).behavior, Behavior::Returning)
                && distance_home(world, civilian, home) > RETURN_LEG_MIN_M
        });
        let pursued_at = position(app.world(), civilian);
        place_player(
            app.world_mut(),
            player,
            pursued_at + Vec3::new(-2.0, 0.0, 0.0),
        );
        step_until(&mut app, STEP_BUDGET, |world| {
            matches!(
                flee_state(world, civilian).behavior,
                Behavior::Fleeing { .. }
            )
        });
        assert!(
            distance_home(app.world(), civilian, home) > RETURN_LEG_MIN_M,
            "pursued civilian must re-flee from {pursued_at} before reaching home, \
             stopped at {}",
            position(app.world(), civilian)
        );

        // Restoring the flight snapshot preserves home and behavior, so
        // the re-fled civilian still completes its return once the
        // player backs off.
        let saved = flee_state(app.world(), civilian).snapshot();
        let mut restored = FleeState::civilian();
        restored.restore(&saved);
        assert_eq!(restored.snapshot(), saved);
        *app.world_mut()
            .get_mut::<FleeState>(civilian)
            .expect("civilian flee state") = restored;
        place_player(app.world_mut(), player, FAR_FROM_HOME);
        step_until(&mut app, STEP_BUDGET, |world| {
            matches!(flee_state(world, civilian).behavior, Behavior::Returning)
                && distance_home(world, civilian, home) > RETURN_LEG_MIN_M
        });

        // Restoring the return snapshot drops the transient path; the
        // return must rebuild it and still complete from well away from
        // home.
        let returning_at = position(app.world(), civilian);
        let saved = flee_state(app.world(), civilian).snapshot();
        let mut restored = FleeState::civilian();
        restored.restore(&saved);
        assert_eq!(restored.snapshot(), saved);
        *app.world_mut()
            .get_mut::<FleeState>(civilian)
            .expect("civilian flee state") = restored;
        step_until(&mut app, STEP_BUDGET, |world| {
            flee_state(world, civilian).can_talk()
        });
        assert!(
            distance_home(app.world(), civilian, home) < ARRIVAL_TOLERANCE_M,
            "restored civilian must return home from {returning_at}, stopped at {}",
            position(app.world(), civilian)
        );
        assert_eq!(availability(app.world(), civilian), Availability::Friendly);

        // Dead actors never move, even mid-flight. A second is long
        // enough for a live fleeing actor to cover several meters, so
        // staying put over that window proves the corpse is not moving.
        start_flight(&mut app, civilian);
        app.world_mut().entity_mut(civilian).insert(Dead);
        let corpse = position(app.world(), civilian);
        let ticks = u32::try_from(Duration::from_secs(1).as_millis() / STEP.as_millis())
            .expect("one second of steps fits in u32");
        for _ in 0..ticks {
            app.update();
        }
        assert_eq!(position(app.world(), civilian), corpse);
    }
}
