use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, CarryLimits},
    combat::{CombatSystems, ConfirmedHit, Dead, HitReaction, RemoveColliderOnDeath},
    content::{BackgroundId, Items, NpcId, Npcs, Statuses},
    crossing::village::Homebound,
    dialogue::{Availability, Dialogue, DialogueCatalog, DialogueContextRef, Speaker},
    equipment::Equipment,
    guard::OutpostSecurity,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, InteractionSystems, unobstructed},
    inventory::Inventory,
    navigation::{AgentSize, Navigation, PathFollower},
    order::OrderRank,
    player::{NpcGait, PLUTONIAN_COLLIDER_RADIUS_M, Pace, Player},
    player_menu::PlayerMenu,
    powers::KnownPowers,
    quest::{QuestAction, QuestJournal},
    skills::SkillRanks,
    statuses::ActorStatuses,
    terrain::{MAX_GROUND_STEP, ground_heading, walkable_height},
    trading::{Merchant, ShopUnlocks},
    world::{Area, WorldLayout},
};
use avian3d::prelude::*;
use bevy::prelude::*;

const INTERACTION_HEIGHT: f32 = 0.35;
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
const HIT_REACTION_SECONDS: f32 = 0.16;
const EXPERIENCE_REWARD: u16 = 35;
pub const GROUND_OFFSET: f32 = 0.9;
/// Nemi stands taller than other Plutonians.
const COLLIDER_HEIGHT_M: f32 = 2.06;
/// Starting shelter bounds (Bevy coordinates, matching `starting_tent` in `assets.py`).
const TENT_DOOR_X: f32 = 6.4;
const TENT_MAX_X: f32 = 13.6;
const TENT_CENTER_Z: f32 = -3.0;
const TENT_HALF_WIDTH_Z: f32 = 3.6;
/// X threshold past the tent doorway where Nemi initiates conversation.
const GREET_EXIT_X: f32 = 5.6;

pub(crate) fn collider() -> Collider {
    Collider::capsule(
        PLUTONIAN_COLLIDER_RADIUS_M,
        COLLIDER_HEIGHT_M - 2.0 * PLUTONIAN_COLLIDER_RADIUS_M,
    )
}

pub struct NemiPlugin;

pub fn speaker() -> Speaker {
    Speaker::new(NpcId::Nemi, Area::Surface, INTERACTION_HEIGHT)
}

#[derive(Component, Default)]
#[require(HitReaction = HitReaction::new(HIT_REACTION_SECONDS), RemoveColliderOnDeath = RemoveColliderOnDeath, FleeState = FleeState::keeper(), OpeningGreeting)]
#[require(crate::experience::ExperienceReward = crate::experience::ExperienceReward::new(EXPERIENCE_REWARD))]
pub struct Nemi;

/// Tracks Nemi's one-time automatic greeting when the player steps out of the starting tent.
#[derive(Component, Default)]
pub(crate) struct OpeningGreeting {
    saw_player_in_tent: bool,
    done: bool,
}

#[derive(Component)]
pub struct FleeState {
    home: Option<Vec3>,
    behavior: Behavior,
    ground_offset: f32,
    refuses_on_return: bool,
    /// The way home while returning. Transient, so never saved.
    path: PathFollower,
}

impl FleeState {
    pub(crate) fn civilian() -> Self {
        Self {
            home: None,
            behavior: Behavior::Peaceful,
            ground_offset: 0.0,
            refuses_on_return: false,
            path: PathFollower::new(AgentSize::Humanoid),
        }
    }

    fn keeper() -> Self {
        Self {
            ground_offset: GROUND_OFFSET,
            refuses_on_return: true,
            ..Self::civilian()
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

    /// Start running away, dropping any path so the next return plans afresh.
    fn flee(&mut self) {
        self.behavior = Behavior::Fleeing { safe_for: 0.0 };
        self.path.clear();
    }

    pub fn can_talk(&self) -> bool {
        matches!(self.behavior, Behavior::Peaceful | Behavior::Refuses)
    }

    pub fn refuses(&self) -> bool {
        matches!(self.behavior, Behavior::Refuses)
    }

    /// Advance flee and return behavior, then choose the desired ground motion.
    fn plan_motion(
        &mut self,
        navigation: &Navigation,
        (area, position): (Area, Vec3),
        away: Vec3,
        delta: f32,
    ) -> Option<(Vec3, f32)> {
        let home = self.home?;
        let distance = away.length();
        if matches!(self.behavior, Behavior::Returning) && distance < PURSUED_DISTANCE {
            self.flee();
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
                    navigation,
                    area,
                    position,
                    home,
                    self.ground_offset,
                    delta,
                );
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

impl Plugin for NemiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            sync_speaker
                .before(InteractionSystems)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            Update,
            initiate_opening_greeting
                .after(sync_speaker)
                .after(InteractionSystems)
                .run_if(in_state(GameState::Playing))
                .run_if(crate::world::transfer::input_unlocked),
        )
        .add_systems(
            Update,
            react_to_player_hit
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

fn sync_speaker(mut speakers: Query<(&FleeState, &mut Speaker)>) {
    for (nemi, mut speaker) in &mut speakers {
        let availability = if nemi.refuses() {
            Availability::Refuses
        } else if nemi.can_talk() {
            Availability::Friendly
        } else {
            Availability::Unavailable
        };
        if speaker.availability != availability {
            speaker.availability = availability;
        }
    }
}

fn initiate_opening_greeting(
    layout: Res<WorldLayout>,
    spatial: SpatialQuery,
    items: Res<Items>,
    journal: Res<QuestJournal>,
    catalog: Option<Res<DialogueCatalog>>,
    security: Option<Res<OutpostSecurity>>,
    shop_unlocks: Option<Res<ShopUnlocks>>,
    mut dialogue: ResMut<Dialogue>,
    menu: Option<Res<PlayerMenu>>,
    players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &Inventory,
            &AttributeRanks,
            &SkillRanks,
            &KnownPowers,
            &OrderRank,
            Option<&BackgroundId>,
        ),
        (Without<Dead>, Without<Nemi>),
    >,
    mut keepers: Query<
        (
            Entity,
            &mut OpeningGreeting,
            &FleeState,
            &Speaker,
            Option<&Merchant>,
            &mut Transform,
        ),
        (With<Nemi>, Without<Dead>, Without<Player>),
    >,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let (
        Ok((
            player,
            controller,
            player_transform,
            inventory,
            ranks,
            skills,
            known_powers,
            &order_rank,
            background,
        )),
        Ok((nemi, mut greeting, flee, speaker, merchant, mut nemi_transform)),
    ) = (players.single(), keepers.single_mut())
    else {
        return;
    };
    if greeting.done || controller.area != Area::Surface {
        return;
    }
    let player_pos = player_transform.translation;
    let in_tent = player_pos.x > TENT_DOOR_X
        && player_pos.x < TENT_MAX_X
        && (player_pos.z - TENT_CENTER_Z).abs() < TENT_HALF_WIDTH_Z;
    if in_tent {
        if !greeting.saw_player_in_tent {
            greeting.saw_player_in_tent = true;
        }
        return;
    }
    if !greeting.saw_player_in_tent
        || player_pos.x > GREET_EXIT_X
        || !controller.grounded
        || !flee.can_talk()
        || flee.refuses()
        || dialogue.is_open()
        || menu.is_some_and(|menu| menu.is_open())
    {
        return;
    }
    if !journal.expects(QuestAction::TalkedToNemi) {
        if journal.has_occurred(QuestAction::TalkedToNemi)
            || journal.has_occurred(QuestAction::AttackedNemi)
        {
            greeting.done = true;
        }
        return;
    }
    let Some(catalog) = catalog else {
        return;
    };
    let eye = player_pos + Vec3::Y * INTERACT_HEIGHT;
    let delta = speaker.point(&nemi_transform) - eye;
    let distance = delta.length();
    // Match the active conversation distance check so dialogue never opens only
    // to close immediately on the next frame.
    if distance >= INTERACT_RANGE || !unobstructed(&spatial, eye, delta, distance, player, nemi) {
        return;
    }
    let Some(profile) = catalog.profile(speaker.profile) else {
        return;
    };
    let can_trade = merchant.is_some_and(|merchant| {
        shop_unlocks
            .as_deref()
            .is_some_and(|unlocks| unlocks.is_unlocked(merchant.id()))
    });
    let context = DialogueContextRef {
        journal: &journal,
        inventory,
        items: &items,
        skills,
        known_powers,
        order_rank,
        background: background.copied(),
        can_trade,
        guards_hostile: journal.guard_hostile()
            || security.as_deref().is_some_and(|alarm| alarm.hostile),
    };
    let first = profile.first_eligible_topic(&context, ranks.rank(AttributeId::Charm));
    nemi_transform.rotation = ground_heading((player_pos - nemi_transform.translation).with_y(0.0));
    dialogue.start(nemi, speaker, profile, first);
    greeting.done = true;
}

fn react_to_player_hit(
    mut hits: MessageReader<ConfirmedHit>,
    players: Query<(), With<Player>>,
    mut keepers: Query<(&mut FleeState, &Transform, Has<Nemi>, Has<Dead>)>,
    mut journal: ResMut<QuestJournal>,
    mut dialogue: ResMut<Dialogue>,
) {
    for hit in hits.read() {
        if !players.contains(hit.source) {
            continue;
        }
        let Ok((mut flee, transform, keeper, dead)) = keepers.get_mut(hit.target) else {
            continue;
        };
        if keeper {
            journal.record(QuestAction::AttackedNemi);
        }
        dialogue.interrupt(hit.target);
        if !dead {
            flee.home.get_or_insert(transform.translation);
            flee.flee();
        }
    }
}

/// The Area whose navigation mesh leads a fleeing actor home.
fn area_of(npcs: &Npcs, id: Option<&NpcId>) -> Area {
    id.map_or(Area::Surface, |&id| npcs.area(id))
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
            Has<crate::npc_route::NpcRoute>,
            &CarryLimits,
            &Inventory,
            &Equipment,
            Option<&ActorStatuses>,
        ),
        (Without<Dead>, Without<Player>),
    >,
    spatial: SpatialQuery,
    mover: MoveAndSlide,
    navigation: Navigation,
) {
    let Ok((player, player_transform)) = players.single() else {
        return;
    };
    let delta = time.delta_secs();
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
            continue;
        }
        let mut next_gait = NpcGait::Idle;
        let position = transform.translation;
        let away = (position - player_transform.translation).with_y(0.0);
        let Some((direction, speed)) = flee.bypass_change_detection().plan_motion(
            &navigation,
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
                flee.ground_offset + GROUND_PROBE_MARGIN_M,
                flee.ground_offset,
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
    use std::time::Duration;

    use crate::{
        combat::{CombatPlugin, Health, Hit},
        content::{ActorCapability, ActorKind, ContentId, ItemKind, test_items, test_statuses},
        navigation::NavigationMeshes,
        quest::{LAST_LIGHT, QuestStatus, test_journal},
        statuses::{ActorStatuses, StatusProfile, StatusesPlugin},
        test_app::{base_app, finish_app, spawn_static_floor},
        weapon::{Hand, WeaponAttack},
        world::WorldLayout,
    };
    use bevy::state::app::StatesPlugin;

    #[test]
    fn only_confirmed_player_damage_fails_the_keeper_quest() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin))
            .insert_state(GameState::Playing)
            .insert_resource(test_journal())
            .init_resource::<Dialogue>()
            .add_systems(Update, react_to_player_hit.in_set(CombatSystems::React));
        let world = app.world_mut();
        let player = world.spawn(Player::default()).id();
        let other = world.spawn_empty().id();
        let keeper = world
            .spawn((
                Nemi,
                Health::new(84.0),
                Transform::default(),
                Collider::sphere(0.4),
            ))
            .id();
        let strike = Hit {
            source: player,
            target: keeper,
            damage: 0,
            contact: None,
        };
        world.write_message(strike);
        world.write_message(Hit {
            source: other,
            damage: 1,
            ..strike
        });
        app.update();
        assert_eq!(
            app.world().resource::<QuestJournal>().status(LAST_LIGHT),
            Some(QuestStatus::Active)
        );
        assert_eq!(
            app.world()
                .get::<Health>(keeper)
                .expect("Nemi health")
                .current(),
            83.0
        );

        app.world_mut().write_message(Hit {
            damage: 10,
            ..strike
        });
        app.update();
        assert_eq!(
            app.world().resource::<QuestJournal>().status(LAST_LIGHT),
            Some(QuestStatus::Failed)
        );
        assert!(
            !app.world()
                .get::<FleeState>(keeper)
                .expect("Nemi")
                .can_talk()
        );
        app.world_mut().write_message(Hit {
            damage: u16::MAX,
            ..strike
        });
        app.update();
        assert!(app.world().get::<Dead>(keeper).is_some());
        assert!(app.world().get::<Collider>(keeper).is_none());
    }

    fn flee_app(armed: bool) -> (App, Entity, Entity) {
        let mut app = base_app(Duration::from_millis(20));
        app.add_plugins((CombatPlugin, StatusesPlugin, NemiPlugin))
            .insert_resource(Time::<Fixed>::from_duration(Duration::from_millis(20)))
            .insert_resource(test_statuses().clone())
            .insert_resource(crate::content::test_npcs())
            .insert_resource(test_journal())
            .init_resource::<Dialogue>()
            // No meshes, so a return heads straight home.
            .insert_resource(WorldLayout::SmokeArena)
            .init_resource::<NavigationMeshes>();
        finish_app(&mut app, 0);
        spawn_static_floor(&mut app);
        let mut equipment = Equipment::default();
        let mut swings = WeaponAttack::default();
        if armed {
            let mut bag = Inventory::default();
            assert!(bag.add(ItemKind::FieldSpear, 1, test_items()));
            equipment
                .equip(&mut bag, ItemKind::FieldSpear, 10, 5, test_items())
                .expect("fixture spear must equip");
            swings.begin(Hand::Main, &equipment, test_items(), None, false);
        } else {
            swings.begin_fist(Hand::Main, &equipment);
        }
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(100.0),
                StatusProfile::new(
                    ActorKind::Player,
                    [ActorCapability::Movement, ActorCapability::MeleeAttack],
                ),
                ActorStatuses::default(),
                Transform::from_xyz(0.0, GROUND_OFFSET, 0.0),
                equipment,
                swings,
            ))
            .id();
        let mut keeper = app.world_mut().spawn((
            Nemi,
            Health::new(1_000.0),
            StatusProfile::new(ActorKind::Npc, [ActorCapability::Movement]),
            ActorStatuses::default(),
            Transform::from_xyz(0.0, GROUND_OFFSET, 1.5),
            collider(),
            RigidBody::Kinematic,
            CustomPositionIntegration,
        ));
        keeper.insert((
            NpcGait::default(),
            CarryLimits::default(),
            crate::inventory::Inventory::<ItemKind>::default(),
            Equipment::<ItemKind>::default(),
        ));
        let keeper = keeper.id();
        (app, player, keeper)
    }

    fn flee_travel(app: &mut App, keeper: Entity, seconds: f64) -> f32 {
        let start = app
            .world()
            .get::<Transform>(keeper)
            .expect("keeper has a transform")
            .translation;
        let ticks = u64::try_from(Duration::from_secs_f64(seconds).as_millis() / u128::from(20u32))
            .expect("test step count fits in u64");
        for _ in 0..ticks {
            app.update();
        }
        let end = app
            .world()
            .get::<Transform>(keeper)
            .expect("keeper has a transform")
            .translation;
        (end - start).xz().length()
    }

    #[test]
    fn fleeing_keeper_is_slowed_by_a_confirmed_spear_hit() {
        let definition = test_statuses()
            .get(ContentId::new("timed_movement_slow"))
            .expect("shipped slow definition");
        let single = 1.0 - f64::from(definition.strength.amount) / 100.0;

        let (mut slowed_app, player, keeper) = flee_app(true);
        slowed_app.world_mut().write_message(Hit {
            source: player,
            target: keeper,
            damage: 1,
            contact: None,
        });
        slowed_app.update();
        assert!(
            !slowed_app
                .world()
                .get::<FleeState>(keeper)
                .expect("keeper flee state")
                .can_talk(),
            "a confirmed player hit must send the keeper fleeing"
        );
        assert_eq!(
            slowed_app
                .world()
                .get::<ActorStatuses>(keeper)
                .expect("keeper statuses")
                .instances()
                .len(),
            1,
            "the spear hit must admit the slow"
        );
        let slowed = flee_travel(&mut slowed_app, keeper, 1.0);

        let (mut plain_app, player, keeper) = flee_app(false);
        plain_app.world_mut().write_message(Hit {
            source: player,
            target: keeper,
            damage: 1,
            contact: None,
        });
        plain_app.update();
        assert!(
            plain_app
                .world()
                .get::<ActorStatuses>(keeper)
                .expect("keeper statuses")
                .instances()
                .is_empty(),
            "an unarmed hit must admit no slow"
        );
        let ordinary = flee_travel(&mut plain_app, keeper, 1.0);

        assert!(ordinary > 3.0, "keeper must actually flee: {ordinary}");
        let ratio = f64::from(slowed / ordinary);
        assert!(
            (ratio - single).abs() < 0.1,
            "flee travel ratio {ratio:.2} must track the slow factor {single:.2}"
        );
    }
}
