//! The two wagon parties share a route and carry their own pose and animation state.
use super::{
    CrossingGate, basin_point, courtyard_auditor_post, gate_center, inn_auditor_post,
    offstage_post, village,
};
#[cfg(test)]
use crate::trading::Merchant;
use crate::{
    appearance::bind_actor_appearance,
    combat::{ActorDefeated, Dead, Health, HitReaction, LootedCorpseFade, RemoveColliderOnDeath},
    content::Areas,
    content::{ActorCapability, ActorKind, Items, LocationId, NpcId, Npcs, Placements, Shops},
    dialogue::{Dialogue, Speaker},
    enemy::GroundMovement,
    equipment::bind_equipment_attachments,
    interaction::CorpseLoot,
    inventory::{Inventory, ItemKind, Pickup},
    loading::GameAssets,
    npc_flight::FleeState,
    player::{ActorVisual, NpcGait, PLUTONIAN_COLLIDER_RADIUS_M, Player, bind_actor_animation},
    quest::{AUDITOR_MEETING, QuestAction, QuestJournal},
    save::{RespawnClock, RunSave},
    statuses::{ActorStatuses, StatusProfile},
    terrain::{ground_heading, walkable_height},
    weapon::{WeaponAttack, WeaponStance},
    world::{AreaId, SessionEntity, SpawnAreaContent, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*, world_serialization::WorldInstanceReady};
use plutonian_asset_contracts::crossing::{VELLIK_COLLIDER_SIZE, VELLIK_LEGS, WAGON_WHEEL_PREFIX};

/// Forward crown tilt (radians) when leaning into the player's hand during petting.
pub const PET_CROWN_LEAN_RAD: f32 = 0.26;
/// Ease-in duration (seconds) after stroke contact before the crown reaches full lean.
const PET_CROWN_EASE_IN_S: f32 = 0.25;

/// Explicit petting capability placed only on the tame caravan Vellik rigs.
/// Wagons, villagers, and any future feral Velliks omit this component even if
/// they share the model or name.
#[derive(Component, Clone, Copy, Debug)]
pub struct TameVellik;

/// Deterministic crown lean blend weight `[0.0, 1.0]` driven by the shared
/// `PET_VELLIK` action timeline. Strictly zero before contact so an aborted
/// reach produces no delayed reaction.
pub(crate) fn pet_crown_lean_weight(elapsed_s: f32) -> f32 {
    let pet = crate::player::PET_VELLIK;
    if elapsed_s <= pet.stroke_start_s || elapsed_s >= pet.recovery_end_s {
        return 0.0;
    }
    let smoothstep = |t: f32| {
        let clamped = t.clamp(0.0, 1.0);
        clamped * clamped * (3.0 - 2.0 * clamped)
    };
    let ease_in_end = (pet.stroke_start_s + PET_CROWN_EASE_IN_S).min(pet.stroke_end_s);
    if elapsed_s < ease_in_end {
        let span = (ease_in_end - pet.stroke_start_s).max(f32::EPSILON);
        smoothstep((elapsed_s - pet.stroke_start_s) / span)
    } else if elapsed_s <= pet.stroke_end_s {
        1.0
    } else {
        let span = (pet.recovery_end_s - pet.stroke_end_s).max(f32::EPSILON);
        1.0 - smoothstep((elapsed_s - pet.stroke_end_s) / span)
    }
}

pub(crate) const OVERLOOK_LOCATION_ID: LocationId = LocationId::new("overlook");
pub(crate) const COURTYARD_AUDITOR_FACING: Vec3 = Vec3::new(-0.86, 0.0, -1.58);
/// Shared caravan-villager body size for colliders and settled poses.
pub const VILLAGER_BODY_SIZE: Vec3 = Vec3::new(0.67, 1.66, 2.0 * PLUTONIAN_COLLIDER_RADIUS_M);

/// Build Tovan's baseline workshop stock and purse from the shop catalog.
#[cfg(test)]
pub(crate) fn tovan_merchant() -> Merchant {
    crate::content::build_merchant(
        crate::content::test_shops(),
        crate::content::ShopId::new("tovan"),
    )
}

const ARRIVAL_DISTANCE_M: f32 = 20.0;
const CARAVAN_SPEED_MPS: f32 = 2.1;
/// Writes smaller than this rotation (radians) would only dirty the parked part.
const PART_ROTATION_EPSILON_RAD: f32 = 1e-5;
/// Writes smaller than this lift (meters) would only dirty the parked part.
const PART_LIFT_EPSILON_M: f32 = 1e-5;
const VELLIK_LEAD_M: f32 = 4.20;
const STAGING_Y: f32 = -1.46;
const SUPPORT_PROBE_Y: f32 = 2.0;
const SUPPORT_PROBE_RANGE_M: f32 = 5.0;

/// Where the auditor stands: offstage before the meeting, in front of
/// Nemi in Nivalis on the meeting day, and at the inn station point
/// from the next day on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuditorPost {
    Offstage,
    Courtyard,
    Inn,
}

impl AuditorPost {
    /// Resolve this post into world space through the Basin definition.
    /// Both `spawn_auditor` and `place_auditor` go through here, and the
    /// inn arm reuses the same post as the `InnAuditorStation` entity.
    fn pose(self, areas: &Areas) -> (Vec3, Vec3) {
        match self {
            Self::Offstage => (offstage_post(areas), Vec3::Z),
            Self::Courtyard => (courtyard_auditor_post(areas), COURTYARD_AUDITOR_FACING),
            Self::Inn => (inn_auditor_post(areas), Vec3::NEG_Z),
        }
    }
}

/// The post [`place_auditor`] last applied to the auditor. Spawning leaves
/// it unset so checkpoint and live-area restore, which may overwrite the
/// freshly spawned pose afterwards, cannot leave a stale post in place.
#[derive(Component)]
pub(super) struct AuditorPlacement {
    applied: Option<AuditorPost>,
}

impl AuditorPlacement {
    /// Record that the auditor has been dismissed offstage, so placement
    /// does not immediately re-apply a post the overlook just undid.
    pub(super) fn mark_offstage(&mut self) {
        self.applied = Some(AuditorPost::Offstage);
    }
}

/// Pure residency rule: the meeting day gates on days slept, so any sleep
/// after the meeting day moves the auditor to the inn.
fn auditor_post_for(meeting_complete: bool, meeting_day: Option<u32>, day: u32) -> AuditorPost {
    if !meeting_complete {
        AuditorPost::Offstage
    } else if meeting_day.is_some_and(|meeting| day > meeting) {
        AuditorPost::Inn
    } else {
        AuditorPost::Courtyard
    }
}

const AUDITOR_PROBE_LIFT_M: f32 = 1.0;
const AUDITOR_PROBE_RANGE_M: f32 = 5.0;
const COURTYARD_ARRIVAL_TOLERANCE_M: f32 = 0.5;

/// Stamp the meeting day once the meeting completes, then walk the
/// auditor to the courtyard on the meeting day or stand them at the inn
/// from the next day on. Dead or fleeing auditors are left where they
/// are; a deferred move retries once they are calm.
pub(super) fn place_auditor(
    dialogue: Res<Dialogue>,
    mut clock: ResMut<RespawnClock>,
    mut journal: ResMut<QuestJournal>,
    layout: Res<WorldLayout>,
    areas: Res<Areas>,
    npcs: Res<Npcs>,
    mut auditors: Query<(
        Entity,
        &mut Transform,
        &mut Visibility,
        &mut FleeState,
        &mut NpcGait,
        &mut AuditorPlacement,
        Option<&mut GroundMovement>,
        Has<village::Homebound>,
        Has<Dead>,
    )>,
    players: Query<Entity, With<Player>>,
    spatial: SpatialQuery,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let meeting_complete = journal.is_complete(AUDITOR_MEETING);
    if meeting_complete {
        clock.record_auditor_meeting();
        // Keep the speaker in reach until the last page closes.
        if dialogue.is_open() {
            return;
        }
    }
    let desired = auditor_post_for(meeting_complete, clock.auditor_meeting_day(), clock.day());
    let (post, facing) = desired.pose(&areas);
    let player = players.iter().next();
    for (
        entity,
        mut transform,
        mut visible,
        mut flee,
        mut gait,
        mut placement,
        movement,
        has_homebound,
        dead,
    ) in &mut auditors
    {
        if placement.applied == Some(desired) || dead || !flee.can_talk() {
            continue;
        }
        if desired == AuditorPost::Offstage {
            transform.translation = post;
            visible.set_if_neq(Visibility::Hidden);
            commands.entity(entity).remove::<Speaker>();
            placement.mark_offstage();
            continue;
        }
        if desired == AuditorPost::Courtyard {
            if has_homebound {
                placement.applied = Some(desired);
                continue;
            }
            if transform.translation.xz().distance(post.xz()) > COURTYARD_ARRIVAL_TOLERANCE_M {
                visible.set_if_neq(Visibility::Inherited);
                if let Some(mut walk) = movement {
                    walk.destination = None;
                } else {
                    commands.entity(entity).insert(village::travel());
                }
                commands
                    .entity(entity)
                    .insert(village::Homebound::new(&areas, NpcId::Auditor));
                placement.applied = Some(desired);
                continue;
            }
        }
        // Exclude the auditor too: after a restore it may already stand at
        // this post, and the ray would otherwise land on its own capsule.
        let origin = post + Vec3::Y * AUDITOR_PROBE_LIFT_M;
        let filter = SpatialQueryFilter::from_excluded_entities(player.into_iter().chain([entity]));
        let y = walkable_height(&spatial, &filter, origin, AUDITOR_PROBE_RANGE_M, 0.0)
            .unwrap_or(transform.translation.y);
        transform.translation = Vec3::new(post.x, y, post.z);
        transform.rotation = ground_heading(facing);
        visible.set_if_neq(Visibility::Inherited);
        // Appearing at a post makes the auditor speakable again; the
        // courtyard walk grants the same speaker when it settles.
        commands
            .entity(entity)
            .insert(village::speaker(&npcs, NpcId::Auditor));
        flee.set_residence(transform.translation);
        if let Some(mut walk) = movement {
            walk.destination = None;
        }
        if has_homebound {
            commands
                .entity(entity)
                .remove::<(village::Homebound, GroundMovement)>();
        }
        gait.set_if_neq(NpcGait::Idle);
        placement.applied = Some(desired);
        if desired == AuditorPost::Inn {
            journal.record(QuestAction::AuditorAtInn);
        }
    }
}

/// The auditor's post follows the meeting, so it is not a data placement.
pub(super) fn spawn_auditor(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    (npcs, items, shops): (Res<Npcs>, Res<Items>, Res<Shops>),
    journal: Res<QuestJournal>,
    clock: Res<RespawnClock>,
    areas: Res<Areas>,
    mut commands: Commands,
) {
    if event.area != AreaId::NivalisBasin || *layout != WorldLayout::Campaign {
        return;
    }
    let character = models
        .get(&assets.character)
        .expect("the validated character rig must remain loaded")
        .scenes[0]
        .clone();
    let desired = auditor_post_for(
        journal.is_complete(AUDITOR_MEETING),
        clock.auditor_meeting_day(),
        clock.day(),
    );
    let (post, facing) = desired.pose(&areas);
    let entity = spawn_stationed_speaker(
        &mut commands,
        &npcs,
        &items,
        &shops,
        &character,
        NpcId::Auditor,
        post,
        facing,
        &journal,
    );
    commands
        .entity(entity)
        .insert(AuditorPlacement { applied: None });
    if desired == AuditorPost::Offstage {
        // Explicit offstage state: hidden and silent until placement or
        // the overlook brings the auditor onstage.
        commands
            .entity(entity)
            .insert(Visibility::Hidden)
            .remove::<Speaker>();
    }
}

/// Spawn civilian (and optionally merchant) NPCs authored in
/// `Placements::npc_placements` for the requested Area, reusing the same
/// speaker assembly path as stationed speakers.
pub(crate) fn spawn_npc_placements(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    (placements, areas, npcs, items, shops): (
        Res<Placements>,
        Res<crate::content::Areas>,
        Res<Npcs>,
        Res<Items>,
        Res<Shops>,
    ),
    journal: Res<QuestJournal>,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let mut matching = placements
        .npc_placements()
        .filter(|entry| entry.area == event.area)
        .peekable();
    if matching.peek().is_none() {
        return;
    }
    let character = models
        .get(&assets.character)
        .expect("the validated character rig must remain loaded")
        .scenes[0]
        .clone();
    for entry in matching {
        let hollis_settled =
            entry.npc == NpcId::Hollis && journal.has_fact(crate::clara_abbey::HOLLIS_FREED);
        let miner_post = journal
            .has_fact(crate::content::MINE_LIBERATED)
            .then(|| crate::methane_mine::liberated_post(&areas, entry.npc))
            .flatten();
        let settled = hollis_settled || miner_post.is_some();
        let (post, facing) = if hollis_settled {
            (
                crate::clara_abbey::hollis_abbey_post(&areas),
                crate::clara_abbey::HOLLIS_ABBEY_FACING,
            )
        } else if let Some((post, facing, _)) = miner_post {
            (post, facing)
        } else {
            (
                entry
                    .position_world(&areas)
                    .expect("NPC placements are validated against the Areas")
                    .into(),
                Vec3::new(entry.facing_xz[0], 0.0, entry.facing_xz[1]),
            )
        };
        let entity = spawn_stationed_speaker(
            &mut commands,
            &npcs,
            &items,
            &shops,
            &character,
            entry.npc,
            post,
            facing,
            &journal,
        );
        commands.entity(entity).insert(Speaker::new(
            entry.npc,
            entry.area,
            entry.interaction_height_m,
        ));
        if settled {
            commands.entity(entity).insert(village::HomeboundSettled);
        }
    }
}

/// Spawn one civilian standing at `post`, with the villagers' body and behavior.
pub fn spawn_stationed_speaker(
    commands: &mut Commands,
    npcs: &Npcs,
    items: &Items,
    shops: &Shops,
    character: &Handle<WorldAsset>,
    id: NpcId,
    post: Vec3,
    facing: Vec3,
    journal: &QuestJournal,
) -> Entity {
    let (ranks, mut inventory, equipment) = crate::content::npc_loadout(npcs, id, items);
    let appearance = npcs.appearance(id);
    // An issued unique item lives with the player; a fresh spawn
    // must not duplicate the catalog copy its holder starts with.
    strip_issued_unique_items(id, items, journal, &mut inventory);
    let mut speaker = commands.spawn((
        id,
        Name::new(npcs.name(id).to_owned()),
        ranks.actor_components(),
        inventory,
        equipment,
        WeaponStance::Holstered,
        WeaponAttack::default(),
        StatusProfile::new(ActorKind::Npc, [ActorCapability::Movement]),
        ActorStatuses::default(),
        village::travel(),
        settled_components(VILLAGER_BODY_SIZE),
        Transform::from_translation(post).with_rotation(ground_heading(facing)),
        Visibility::default(),
    ));
    crate::content::npc_hit_behaviors(npcs, id).insert_into(&mut speaker);
    if let Some(merchant) = crate::content::npc_merchant(npcs, id, shops) {
        speaker.insert(merchant);
    }
    // Ordinary placed speakers always stand speakable on their
    // already-resolved world post; hiding an offstage auditor is the
    // auditor's own spawn/placement state, not a coordinate test here.
    speaker.insert(village::speaker(npcs, id));
    if items
        .ids()
        .any(|item| items[item].initial_holder() == Some(id))
    {
        // Empty until death moves the holder's possessions (its
        // unique item unless already issued) into lootable stacks.
        speaker.insert(CorpseLoot {
            stacks: Vec::new(),
            scrip: 0,
            area: AreaId::NivalisBasin,
        });
    }
    speaker.with_children(|parent| {
        parent
            .spawn((
                ActorVisual::Npc,
                crate::loading::PendingScene,
                WorldAssetRoot(character.clone()),
                Transform::default().with_scale(Vec3::splat(appearance.scale())),
                appearance,
            ))
            .observe(crate::loading::scene_ready)
            .observe(bind_actor_animation)
            .observe(bind_equipment_attachments)
            .observe(bind_actor_appearance);
    });
    speaker.id()
}

/// Remove every already-issued unique item this NPC starts with
/// from a fresh catalog bag: the single copy lives with the player,
/// so a rebuilt holder must not resurrect a second one. Rolling
/// back to a checkpoint restores issuance together with the
/// player's inventory and the holder's state, so counts still agree.
pub(super) fn strip_issued_unique_items(
    id: NpcId,
    items: &Items,
    journal: &QuestJournal,
    inventory: &mut Inventory,
) {
    for item in items.ids() {
        if items[item].initial_holder() == Some(id)
            && journal.is_unique_item_issued(item)
            && inventory.count(item) > 0
        {
            assert!(
                inventory.remove(item, 1),
                "the catalogued holder carries {item} until it is issued"
            );
        }
    }
}

/// Withdraw every issued unique item from its living holder,
/// keeping exactly one copy in play between holder, corpse and
/// player. Handover and corpse loot already move the copy
/// atomically, and every spawn or restore path that rebuilds a
/// holder strips issued copies at rebuild time; this reconciles
/// anything those paths missed. Issuance itself bumps the journal
/// revision, so the scan only runs in the wake of a journal
/// change: idle frames neither allocate nor deref-mutate NPC
/// inventories (change-detection hygiene).
pub(super) fn withdraw_issued_unique_items(
    journal: Res<QuestJournal>,
    items: Res<Items>,
    mut holders: Query<(&NpcId, &mut Inventory)>,
    mut last_revision: Local<Option<u64>>,
) {
    if *last_revision == Some(journal.revision()) {
        return;
    }
    *last_revision = Some(journal.revision());
    let issued: Vec<ItemKind> = items
        .ids()
        .filter(|&item| items[item].is_unique_transferable() && journal.is_unique_item_issued(item))
        .collect();
    if issued.is_empty() {
        return;
    }
    for (&id, mut inventory) in &mut holders {
        for &item in &issued {
            if items[item].initial_holder() == Some(id) && inventory.count(item) > 0 {
                assert!(
                    inventory.remove(item, 1),
                    "the catalogued holder carries {item} until it is issued"
                );
            }
        }
    }
}

/// Move a dead holder's possessions into lootable corpse stacks:
/// every carried stack survives, except the holder's unique item
/// when it was already issued, which can never be duplicated from
/// the corpse.
pub(super) fn resolve_holder_corpse_loot(
    mut defeats: MessageReader<ActorDefeated>,
    journal: Res<QuestJournal>,
    items: Res<Items>,
    mut holders: Query<(&NpcId, &mut Inventory, &mut CorpseLoot)>,
    mut commands: Commands,
) {
    if defeats.is_empty() {
        return;
    }
    // Only initial holders resolve this way; other corpses (guards,
    // encounters) keep their own loot resolution untouched.
    let holder_ids: std::collections::BTreeSet<NpcId> = items
        .ids()
        .filter_map(|item| items[item].initial_holder())
        .collect();
    for ActorDefeated(entity) in defeats.read() {
        let Ok((&id, mut inventory, mut loot)) = holders.get_mut(*entity) else {
            continue;
        };
        if !holder_ids.contains(&id) {
            continue;
        }
        let carried = std::mem::take(&mut inventory.entries);
        loot.stacks = carried
            .into_iter()
            .filter(|entry| {
                !(items.require(entry.item).is_ok()
                    && items[entry.item].initial_holder() == Some(id)
                    && journal.is_unique_item_issued(entry.item))
            })
            .map(|entry| Pickup {
                item: entry.item,
                quantity: entry.quantity(),
            })
            .collect();
        loot.scrip = 0;
        if loot.is_empty() {
            commands.entity(*entity).insert(LootedCorpseFade(0.0));
        }
    }
}

/// Seating and carried kit for one wagon villager. Presentation (scale
/// and cloak tint) lives in the NPC catalog profile for `id`, not here.
struct Villager {
    id: NpcId,
    name: &'static str,
    side: f32,
    kit: Vec3,
}

const VILLAGERS: [Villager; 4] = [
    Villager {
        id: NpcId::Isera,
        name: "Isera",
        side: 1.0,
        kit: Vec3::new(0.40, 0.18, 0.12),
    },
    Villager {
        id: NpcId::Vey,
        name: "Vey",
        side: -1.0,
        kit: Vec3::new(0.25, 0.31, 0.14),
    },
    Villager {
        id: NpcId::Tovan,
        name: "Tovan",
        side: -1.0,
        kit: Vec3::new(0.46, 0.20, 0.16),
    },
    Villager {
        id: NpcId::Orla,
        name: "Orla",
        side: 1.0,
        kit: Vec3::new(0.26, 0.24, 0.12),
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrival {
    Waiting,
    Moving,
    Parked,
}

/// Route progress captured while Nivalis Basin is absent, so a convoy that
/// was waiting or moving resumes where it paused instead of restarting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedCaravan {
    pub(crate) arrival: Arrival,
    pub distance: f32,
}

#[derive(Component)]
pub struct Caravan {
    arrival: Arrival,
    distance: f32,
}

impl Caravan {
    pub(crate) fn new(arrival: Arrival, distance: f32) -> Self {
        Self { arrival, distance }
    }

    pub fn snapshot(&self) -> SavedCaravan {
        SavedCaravan {
            arrival: self.arrival,
            distance: self.distance,
        }
    }

    pub fn restore(&mut self, saved: &SavedCaravan) {
        self.arrival = saved.arrival;
        self.distance = saved.distance;
    }

    pub fn is_parked(&self) -> bool {
        self.arrival == Arrival::Parked
    }
}

#[derive(Component)]
pub struct WagonUnit {
    index: usize,
    distance: f32,
    walking: bool,
}

#[allow(
    dead_code,
    reason = "distance and walking getters are asserted by live-record tests in #534"
)]
impl WagonUnit {
    pub(crate) fn new(index: usize, distance: f32, walking: bool) -> Self {
        Self {
            index,
            distance,
            walking,
        }
    }

    pub(crate) fn distance(&self) -> f32 {
        self.distance
    }

    pub fn walking(&self) -> bool {
        self.walking
    }
}

#[derive(Component)]
pub(crate) struct CaravanBody {
    pub(crate) size: Vec3,
    pub(crate) npc: Option<NpcId>,
}

/// The components a villager gains when released from its wagon at its
/// parked pose, shared by caravan settling and live restoration.
pub(crate) fn settled_components(size: Vec3) -> impl Bundle {
    (
        SessionEntity,
        RigidBody::Kinematic,
        CustomPositionIntegration,
        villager_collider(size.y),
        RemoveColliderOnDeath,
        HitReaction::new(crate::enemy::HIT_REACTION_SECONDS),
        NpcGait::Idle,
    )
}

/// Restore the convoy counter and pose each wagon on its route at the
/// captured distance, keeping the freshly grounded height at each unit.
/// The next movement tick re-probes the ground height along the route.
pub(crate) fn apply_saved_pose(world: &mut World, saved: &SavedCaravan) {
    if let Ok(mut caravan) = world.query::<&mut Caravan>().single_mut(world) {
        caravan.restore(saved);
    }
    let units: Vec<(Entity, usize)> = {
        let mut query = world.query::<(Entity, &WagonUnit)>();
        query
            .iter(world)
            .map(|(entity, unit)| (entity, unit.index))
            .collect()
    };
    for (entity, index) in units {
        let Some(route) = PATHS.get(index) else {
            continue;
        };
        let (point, direction, distance, parked) =
            world_route_pose(world.resource::<Areas>(), route, saved.distance);
        if let Some(mut unit) = world.get_mut::<WagonUnit>(entity) {
            unit.distance = distance;
            unit.walking = !parked && saved.arrival == Arrival::Moving;
        }
        if let Some(mut transform) = world.get_mut::<Transform>(entity) {
            transform.translation.x = point.x;
            transform.translation.z = point.y;
            transform.rotation = ground_heading(direction);
        }
    }
}

#[derive(Component)]
struct ConvoyVisual;

#[derive(Component)]
pub(super) struct MovingPart {
    wagon: Entity,
    rig: Entity,
    rest_y: f32,
    kind: Mechanism,
}

enum Mechanism {
    Leg(f32),
    Crown,
    Wheel,
}

/// Nivalis-Basin-local XZ waypoints, one route per wagon.
const PATHS: [[Vec2; 4]; 2] = [
    [
        Vec2::new(-30.0, 34.2),
        Vec2::new(-30.0, 24.1),
        Vec2::new(-31.3, 21.9),
        Vec2::new(-35.0, 19.1),
    ],
    [
        Vec2::new(-30.0, 42.8),
        Vec2::new(-30.0, 24.1),
        Vec2::new(-28.7, 21.9),
        Vec2::new(-25.0, 19.1),
    ],
];

fn route_pose(route: &[Vec2; 4], mut distance: f32) -> (Vec2, Vec3, f32, bool) {
    let traveled = distance;
    let mut total = 0.0;
    for [a, b] in route.array_windows::<2>().copied() {
        let edge = b - a;
        let length = edge.length();
        if distance < length {
            return (
                a + edge * (distance / length),
                Vec3::new(edge.x, 0.0, edge.y),
                traveled,
                false,
            );
        }
        distance -= length;
        total += length;
    }
    let delta = route[3] - route[2];
    (route[3], Vec3::new(delta.x, 0.0, delta.y), total, true)
}

/// [`route_pose`] with the sampled point resolved to world XZ.
/// Headings, distances and route length are the same in both frames.
fn world_route_pose(areas: &Areas, route: &[Vec2; 4], distance: f32) -> (Vec2, Vec3, f32, bool) {
    let (local, direction, distance, parked) = route_pose(route, distance);
    let point = basin_point(areas, Vec3::new(local.x, 0.0, local.y)).xz();
    (point, direction, distance, parked)
}

/// Resolve a Nivalis-Basin-local height to world space.
fn basin_height(areas: &Areas, local_y: f32) -> f32 {
    basin_point(areas, Vec3::Y * local_y).y
}

pub(super) fn stage_caravan(
    assets: Res<GameAssets>,
    (npcs, items, areas): (Res<Npcs>, Res<Items>, Res<Areas>),
    models: Res<Assets<Gltf>>,
    gates: Query<&CrossingGate>,
    existing: Query<(), With<Caravan>>,
    journal: Res<QuestJournal>,
    spatial: SpatialQuery,
    players: Query<Entity, With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let Some(assets_crossing) = &assets.crossing else {
        return;
    };
    if !existing.is_empty() || !gates.single().is_ok_and(CrossingGate::open) {
        return;
    }
    let resolve = |handle| {
        models
            .get(handle)
            .expect("validated caravan models must remain loaded")
    };
    let wagon = resolve(&assets_crossing.wagon).scenes[0].clone();
    let vellik = resolve(&assets_crossing.vellik).scenes[0].clone();
    let character = resolve(&assets.character);
    let parked = journal.has_occurred(QuestAction::CaravanArrived);
    let filter = SpatialQueryFilter::from_excluded_entities(players.iter());
    let staging_y = basin_height(&areas, STAGING_Y);
    let probe_y = basin_height(&areas, SUPPORT_PROBE_Y);
    let entity = commands
        .spawn((
            SessionEntity,
            Name::new("Crossing caravan"),
            Transform::default(),
            Visibility::default(),
            Caravan::new(
                if parked {
                    Arrival::Parked
                } else {
                    Arrival::Waiting
                },
                0.0,
            ),
        ))
        .with_children(|caravan| {
            for (index, route) in PATHS.iter().enumerate() {
                let (point, direction, distance, _) =
                    world_route_pose(&areas, route, if parked { f32::INFINITY } else { 0.0 });
                let grounded = ground_pose(&spatial, &filter, point, probe_y, staging_y);
                let unit =
                    Transform::from_translation(grounded).with_rotation(ground_heading(direction));
                caravan
                    .spawn((
                        WagonUnit::new(index, distance, false),
                        unit,
                        Visibility::default(),
                    ))
                    .with_children(|unit| {
                        spawn_rig(
                            unit,
                            "Crossing wagon",
                            wagon.clone(),
                            Vec3::ZERO,
                            Vec3::new(3.16, 2.9, 3.8),
                            parked,
                            false,
                        );
                        spawn_rig(
                            unit,
                            "Vellik",
                            vellik.clone(),
                            Vec3::Z * VELLIK_LEAD_M,
                            VELLIK_COLLIDER_SIZE,
                            parked,
                            true,
                        );
                        unit.spawn((
                            Name::new("Crossing wagon lantern"),
                            Transform::from_xyz(0.0, 2.55, -2.1),
                            PointLight {
                                color: Color::srgb(1.0, 0.57, 0.27),
                                intensity: 11_000.0,
                                range: 9.0,
                                ..default()
                            },
                        ));
                        for villager in &VILLAGERS[index * 2..index * 2 + 2] {
                            spawn_villager(
                                (&npcs, &items),
                                unit,
                                villager,
                                character.scenes[0].clone(),
                                &mut meshes,
                                &mut materials,
                            );
                        }
                    });
            }
        })
        .id();
    crate::world::own_in_area(&mut commands, entity, AreaId::NivalisBasin);
}

fn spawn_rig(
    unit: &mut ChildSpawnerCommands,
    name: &'static str,
    model: Handle<WorldAsset>,
    at: Vec3,
    size: Vec3,
    parked: bool,
    tame_vellik: bool,
) {
    let body = CaravanBody { size, npc: None };
    let mut entity = unit.spawn((
        Name::new(name),
        Transform::from_translation(at),
        Visibility::default(),
        ConvoyVisual,
        WorldAssetRoot(model),
        crate::loading::PendingScene,
    ));
    if parked {
        enable_parked(&mut entity, &body);
    }
    if tame_vellik {
        entity.insert(TameVellik);
    }
    entity
        .insert(body)
        .observe(crate::loading::scene_ready)
        .observe(bind_moving_parts);
}

fn spawn_villager(
    (npcs, items): (&Npcs, &Items),
    unit: &mut ChildSpawnerCommands,
    villager: &Villager,
    model: Handle<WorldAsset>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let appearance = npcs.appearance(villager.id);
    let kit_color = materials.add(StandardMaterial {
        base_color: Color::srgb(0.34, 0.24, 0.16),
        perceptual_roughness: 0.84,
        ..default()
    });
    let body = CaravanBody {
        size: VILLAGER_BODY_SIZE,
        npc: Some(villager.id),
    };
    let (ranks, inventory, equipment) = crate::content::npc_loadout(npcs, villager.id, items);
    let mut entity = unit.spawn((
        villager.id,
        ranks.actor_components(),
        inventory,
        equipment,
        WeaponStance::Holstered,
        WeaponAttack::default(),
        NpcGait::default(),
        StatusProfile::new(ActorKind::Npc, [ActorCapability::Movement]),
        ActorStatuses::default(),
        Name::new(villager.name),
        // Seating only: presentation scale lives on the visual child, so
        // settling and restoration move the actor at unit scale.
        Transform::from_xyz(villager.side * 2.38, 0.0, -0.2),
        Visibility::default(),
    ));
    entity.insert(body).with_children(|villager_root| {
        villager_root
            .spawn((
                Transform::default().with_scale(Vec3::splat(appearance.scale())),
                WorldAssetRoot(model),
                crate::loading::PendingScene,
                ActorVisual::Npc,
                appearance,
            ))
            .observe(crate::loading::scene_ready)
            .observe(bind_actor_animation)
            .observe(bind_equipment_attachments)
            .observe(bind_actor_appearance)
            // The kit rides the visual child so it keeps the scaled size
            // and offset the actor-level scale used to give it.
            .with_children(|visual_root| {
                visual_root.spawn((
                    Mesh3d(meshes.add(Cuboid::from_size(villager.kit))),
                    MeshMaterial3d(kit_color),
                    Transform::from_xyz(0.0, 0.92, -0.22),
                ));
            });
    });
}

fn enable_parked(entity: &mut EntityCommands, body: &CaravanBody) {
    entity.insert((RigidBody::Static, parked_collider(body.size)));
}

fn parked_collider(size: Vec3) -> Collider {
    Collider::compound(vec![(
        Vec3::Y * size.y * 0.5,
        Quat::IDENTITY,
        Collider::cuboid(size.x, size.y, size.z),
    )])
}

/// A feet-origin humanoid collider: the capsule for a body `height_m`
/// tall, raised inside a compound so its rounded foot clears the floor.
pub(crate) fn villager_collider(height_m: f32) -> Collider {
    const SOLE_CLEARANCE_M: f32 = 0.035;
    let radius = PLUTONIAN_COLLIDER_RADIUS_M;
    // The rounded foot clears threshold ramps while the model stays grounded.
    Collider::compound(vec![(
        Vec3::Y * (height_m * 0.5 + SOLE_CLEARANCE_M),
        Quat::IDENTITY,
        Collider::capsule(radius, height_m - 2.0 * radius),
    )])
}

pub(super) fn move_caravan(
    mut caravan: Query<&mut Caravan>,
    mut wagons: Query<(&mut WagonUnit, &mut Transform)>,
    bodies: Query<(Entity, &CaravanBody)>,
    players: Query<(Entity, &Player, &Transform), Without<WagonUnit>>,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    mut journal: ResMut<QuestJournal>,
    areas: Res<Areas>,
    mut commands: Commands,
) {
    let Ok(mut caravan) = caravan.single_mut() else {
        return;
    };
    let Ok((player_entity, player, player_at)) = players.single() else {
        return;
    };
    if caravan.is_parked() {
        return;
    }
    if caravan.arrival == Arrival::Waiting {
        if player.area != AreaId::NivalisBasin
            || player_at
                .translation
                .xz()
                .distance(gate_center(&areas).xz())
                > ARRIVAL_DISTANCE_M
        {
            return;
        }
        caravan.arrival = Arrival::Moving;
    }
    caravan.distance += CARAVAN_SPEED_MPS * time.delta_secs();
    let mut all_parked = true;
    let filter = SpatialQueryFilter::from_excluded_entities([player_entity]);
    let probe_y = basin_height(&areas, SUPPORT_PROBE_Y);
    for (mut unit, mut transform) in &mut wagons {
        let (point, direction, distance, parked) =
            world_route_pose(&areas, &PATHS[unit.index], caravan.distance);
        if unit.distance == distance && !unit.walking {
            continue;
        }
        unit.distance = distance;
        unit.walking = !parked;
        transform.translation =
            ground_pose(&spatial, &filter, point, probe_y, transform.translation.y);
        transform.rotation = transform.rotation.slerp(
            ground_heading(direction),
            (time.delta_secs() * 5.0).min(1.0),
        );
        if parked {
            transform.rotation = ground_heading(direction);
        }
        all_parked &= parked;
    }
    if all_parked {
        for (entity, body) in &bodies {
            if body.npc.is_none() {
                enable_parked(&mut commands.entity(entity), body);
            }
        }
        caravan.arrival = Arrival::Parked;
        journal.record(QuestAction::CaravanArrived);
    }
}

/// Release each actor in its current world pose when the wagon party parks.
pub(super) fn settle_villagers(
    caravan: Query<&Caravan>,
    wagons: Query<&Transform, With<WagonUnit>>,
    mut members: Query<(
        Entity,
        &NpcId,
        &CaravanBody,
        &ChildOf,
        &Transform,
        &mut Health,
    )>,
    players: Query<Entity, With<Player>>,
    spatial: SpatialQuery,
    (run, npcs, shops, areas): (Res<RunSave>, Res<Npcs>, Res<Shops>, Res<Areas>),
    mut commands: Commands,
) {
    if !caravan.single().is_ok_and(Caravan::is_parked) {
        return;
    }
    let checkpoint = run.checkpoint().filter(|save| {
        save.player
            .journal
            .has_occurred(QuestAction::CaravanArrived)
    });
    let player = players.single().ok();
    for (entity, &id, body, parent, local, mut health) in &mut members {
        let Ok(wagon) = wagons.get(parent.parent()) else {
            continue;
        };
        let mut pose = wagon.mul_transform(*local);
        let residence = village::residence(id);
        let mut behaviors = crate::content::npc_hit_behaviors(&npcs, id);
        let mut flee = behaviors
            .flee
            .take()
            .expect("validated caravan villagers carry a flight profile");
        let mut entity = commands.entity(entity);
        entity
            .remove::<ChildOf>()
            .insert(settled_components(body.size));
        if let Some(checkpoint) = checkpoint {
            if let Some(saved) = checkpoint.caravan_speaker(id) {
                saved.restore(&mut pose, &mut health, &mut flee, &mut entity);
            }
            let home = residence.pose(&areas, pose, &spatial, player);
            if health.current() > 0.0 {
                if flee.can_talk() {
                    pose = home;
                }
                flee.set_residence(home.translation);
            }
            entity.insert(village::speaker(&npcs, id));
        } else {
            entity.insert((village::Homebound::new(&areas, id), village::travel()));
        }
        if let Some(mut merchant) = crate::content::npc_merchant(&npcs, id, &shops) {
            if let Some(saved) = checkpoint.and_then(|save| save.merchant(merchant.id())) {
                merchant.apply_saved(saved);
            }
            entity.insert(merchant);
        }
        entity.insert(pose);
        behaviors.flee = Some(flee);
        behaviors.insert_into(&mut entity);
    }
}

fn ground_pose(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    point: Vec2,
    probe_y: f32,
    fallback: f32,
) -> Vec3 {
    let probe = Vec3::new(point.x, probe_y, point.y);
    probe.with_y(
        walkable_height(spatial, filter, probe, SUPPORT_PROBE_RANGE_M, 0.0).unwrap_or(fallback),
    )
}

fn bind_moving_parts(
    ready: On<WorldInstanceReady>,
    visuals: Query<(), With<ConvoyVisual>>,
    parts: Query<(&Name, &Transform)>,
    parents: Query<&ChildOf>,
    wagons: Query<(), With<WagonUnit>>,
    hierarchy: Query<&Children>,
    mut commands: Commands,
) {
    if visuals.get(ready.entity).is_err() {
        return;
    }
    let Some(wagon) = parents
        .iter_ancestors(ready.entity)
        .find(|entity| wagons.contains(*entity))
    else {
        return;
    };
    for child in hierarchy.iter_descendants(ready.entity) {
        let Ok((name, transform)) = parts.get(child) else {
            continue;
        };
        let part = match name.as_str() {
            "Vellik Crown" => Mechanism::Crown,
            name if VELLIK_LEGS[0].contains(&name) => Mechanism::Leg(0.0),
            name if VELLIK_LEGS[1].contains(&name) => Mechanism::Leg(std::f32::consts::PI),
            name if name.starts_with(WAGON_WHEEL_PREFIX) => Mechanism::Wheel,
            _ => continue,
        };
        commands.entity(child).insert(MovingPart {
            wagon,
            rig: ready.entity,
            rest_y: transform.translation.y,
            kind: part,
        });
    }
}

pub(super) fn animate(
    wagons: Query<&WagonUnit>,
    players: Query<(&Player, Option<&crate::player::Petting>), Without<Dead>>,
    time: Res<Time>,
    mut parts: Query<(&MovingPart, &mut Transform)>,
    mut villagers: Query<(&ChildOf, &mut NpcGait), With<NpcId>>,
) {
    let player_state = players.single().ok();
    let on_surface = player_state.is_none_or(|(player, _)| player.area == AreaId::NivalisBasin);
    let active_pet = player_state
        .filter(|(player, _)| player.area == AreaId::NivalisBasin)
        .and_then(|(_, petting)| petting.and_then(crate::player::Petting::active_target_elapsed));
    for (part, mut transform) in &mut parts {
        let Ok(wagon) = wagons.get(part.wagon) else {
            continue;
        };
        if matches!(part.kind, Mechanism::Crown) && !on_surface {
            continue;
        }
        let (rotation, lift) = match part.kind {
            Mechanism::Leg(phase) if wagon.walking => {
                let stride = wagon.distance * 4.4 + phase;
                (stride.sin() * 0.27, stride.cos().max(0.0) * 0.12)
            }
            Mechanism::Leg(_) => (0.0, 0.0),
            Mechanism::Crown => {
                let sway =
                    (time.elapsed_secs() * 1.55).sin() * if wagon.walking { 0.135 } else { 0.052 };
                let lean = match active_pet {
                    Some((target, elapsed)) if target == part.rig => {
                        let weight = pet_crown_lean_weight(elapsed);
                        sway * (1.0 - weight) + PET_CROWN_LEAN_RAD * weight
                    }
                    _ => sway,
                };
                (lean, 0.0)
            }
            Mechanism::Wheel => (wagon.distance / 0.63, 0.0),
        };
        let next_rotation = Quat::from_rotation_x(rotation);
        if transform.rotation.angle_between(next_rotation) > PART_ROTATION_EPSILON_RAD {
            transform.rotation = next_rotation;
        }
        let next_y = part.rest_y + lift;
        if (transform.translation.y - next_y).abs() > PART_LIFT_EPSILON_M {
            transform.translation.y = next_y;
        }
    }
    for (parent, mut gait) in &mut villagers {
        if let Ok(wagon) = wagons.get(parent.parent()) {
            gait.set_if_neq(if wagon.walking {
                NpcGait::Walk(CARAVAN_SPEED_MPS)
            } else {
                NpcGait::Idle
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::PriceMultiplier,
        content::{ContentId, test_items},
        crafting::KnownRecipes,
        dialogue::{DialogueContextMut, choose_shipped_topic},
        inventory::Inventory,
        order::OrderRank,
        powers::KnownPowers,
        quest::{
            CONTAIN_THE_HUSHCAPS, FactId, INN_INFESTATION, MYCELIUM_GOAL, QuestStatus,
            TOVANS_MYCELIUM, test_relay_journal,
        },
        skills::SkillRanks,
        trading::{Scrip, ShopUnlocks, item_prices},
    };

    #[test]
    fn auditor_posts_translate_with_the_basin() {
        let delta = Vec3::new(120.0, 35.0, -240.0);
        let mut shifted = crate::content::test_areas();
        crate::content::shift_area_origin(&mut shifted, AreaId::NivalisBasin, delta);
        let base = crate::content::test_areas();
        for post in [
            AuditorPost::Offstage,
            AuditorPost::Courtyard,
            AuditorPost::Inn,
        ] {
            assert_eq!(
                post.pose(&shifted).0,
                post.pose(&base).0 + delta,
                "{post:?}"
            );
        }
        // The inn post the auditor is placed at is the station's post.
        assert_eq!(
            AuditorPost::Inn.pose(&shifted).0,
            inn_auditor_post(&shifted)
        );
    }

    #[test]
    fn a_civilian_at_the_offstage_point_still_speaks_and_shows() {
        let mut world = World::new();
        let entity = {
            let mut commands = world.commands();
            spawn_stationed_speaker(
                &mut commands,
                &crate::content::test_npcs(),
                crate::content::test_items(),
                crate::content::test_shops(),
                &Handle::default(),
                NpcId::Isera,
                offstage_post(&crate::content::test_areas()),
                Vec3::Z,
                &QuestJournal::default(),
            )
        };
        world.flush();
        assert!(
            world.get::<Speaker>(entity).is_some(),
            "a civilian's voice never depends on sharing the offstage coordinate"
        );
        assert!(
            matches!(world.get::<Visibility>(entity), Some(Visibility::Inherited)),
            "a civilian at the offstage coordinate stays visible"
        );
    }

    #[test]
    fn auditor_post_gates_on_the_meeting_day() {
        assert_eq!(auditor_post_for(false, None, 0), AuditorPost::Offstage);
        assert_eq!(auditor_post_for(false, None, 9), AuditorPost::Offstage);
        assert_eq!(auditor_post_for(true, Some(3), 3), AuditorPost::Courtyard);
        assert_eq!(auditor_post_for(true, Some(3), 4), AuditorPost::Inn);
        assert_eq!(auditor_post_for(true, Some(3), 9), AuditorPost::Inn);
        assert_eq!(auditor_post_for(true, None, 9), AuditorPost::Courtyard);
    }

    #[test]
    fn tovan_buys_five_samples_unlocks_his_shop_and_never_stocks_mycelium() {
        let merchant = tovan_merchant();
        assert_eq!(merchant.stock_of(ItemKind::Mycelium), 0);
        assert!(merchant.stock_of(ItemKind::MethanePouch) > 0);
        assert!(merchant.stock_of(ItemKind::Scrap) > 0);
        assert!(merchant.stock_of(ItemKind::MethaneIce) > 0);

        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record_fact(FactId::new("reported_archive_hushcap"));
        for id in journal
            .defeat_requirement(
                crate::quest::CONTAIN_THE_HUSHCAPS,
                crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
            )
            .expect("cavern defeat requirement")
            .placements
        {
            journal.record_defeat(id);
        }
        assert!(!journal.is_complete(CONTAIN_THE_HUSHCAPS));
        assert!(journal.expects_fact(FactId::new("reported_cavern_hushcaps")));
        assert_eq!(journal.take_completion_xp(), 0);
        journal.record_fact(FactId::new("reported_cavern_hushcaps"));
        assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
        let contain_reward = journal
            .completion_reward(CONTAIN_THE_HUSHCAPS)
            .expect("contain reward");
        assert_eq!(journal.take_completion_xp(), contain_reward);
        assert_eq!(journal.status(TOVANS_MYCELIUM), None);

        journal.record(QuestAction::CaravanArrived);
        assert_eq!(journal.status(TOVANS_MYCELIUM), None);
        journal.record_fact(FactId::new("accepted_tovan_mycelium"));
        assert!(journal.expects_fact(FactId::new("showed_tovan_mycelium")));

        let items = test_items();
        let charm = PriceMultiplier::for_rank(50);
        let show_samples = |context: &mut DialogueContextMut<'_>| {
            choose_shipped_topic(context, NpcId::Tovan, "show_mycelium")
        };
        let expected_payout = item_prices(items, ItemKind::Mycelium, charm)
            .expect("Mycelium is tradable")
            .sell
            * u64::from(MYCELIUM_GOAL);

        let mut world = World::new();
        world.insert_resource(journal);
        world.init_resource::<ShopUnlocks>();
        world.spawn(Player::default());
        world.resource_scope(|world: &mut World, journal: Mut<QuestJournal>| {
            world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
                let mut query = world.query::<(
                    &mut Inventory,
                    &mut Scrip,
                    &mut KnownRecipes,
                    &SkillRanks,
                    &KnownPowers,
                    &mut OrderRank,
                )>();
                let (inventory, scrip, known_recipes, skills, known_powers, order_rank) = query
                    .single_mut(world)
                    .expect("the player must have inventory and scrip");
                let mut context = DialogueContextMut {
                    journal,
                    inventory,
                    speaker_inventory: None,
                    scrip,
                    known_recipes,
                    items,
                    skills,
                    known_powers,
                    order_rank,
                    background: None,
                    charm,
                    shop_unlocks,
                    can_trade: false,
                    guards_hostile: false,
                    pending_alarms: None,
                };

                assert!(
                    context
                        .inventory
                        .add(ItemKind::Mycelium, MYCELIUM_GOAL - 1, items)
                );
                assert_eq!(
                    show_samples(&mut context).as_deref(),
                    Some("samples_needed")
                );
                assert!(!context.journal.is_complete(TOVANS_MYCELIUM));
                assert!(
                    !context
                        .shop_unlocks
                        .is_unlocked(crate::content::ShopId::new("tovan"))
                );
                assert_eq!(context.scrip.get(), 0);

                assert!(context.inventory.add(ItemKind::Mycelium, 1, items));
                assert_eq!(
                    show_samples(&mut context).as_deref(),
                    Some("samples_examined")
                );
                assert_eq!(context.inventory.count(ItemKind::Mycelium), 0);
                assert_eq!(context.scrip.get(), expected_payout);
                assert!(
                    context
                        .shop_unlocks
                        .is_unlocked(crate::content::ShopId::new("tovan"))
                );
                assert!(context.journal.is_complete(TOVANS_MYCELIUM));
                assert_eq!(context.journal.take_completion_xp(), 60);

                assert_eq!(
                    show_samples(&mut context),
                    None,
                    "the sale closes with the quest"
                );
                assert_eq!(context.journal.take_completion_xp(), 0);
                assert_eq!(context.scrip.get(), expected_payout);
            });
        });
    }

    fn with_keeper_context(world: &mut World, run: impl FnOnce(&mut DialogueContextMut<'_>)) {
        // The keeper stands in the world with the catalogued bag the
        // handover draws from. Its inventory is taken out for the
        // duration of the synchronous dialogue call (no systems run
        // meanwhile) and put back afterwards, so assertions can read
        // the bag the transfer left behind.
        let keeper = world
            .spawn((
                NpcId::Innkeeper,
                crate::content::npc_loadout(
                    &crate::content::test_npcs(),
                    NpcId::Innkeeper,
                    crate::content::test_items(),
                )
                .1,
            ))
            .id();
        let mut keeper_inventory =
            std::mem::take(&mut *world.get_mut::<Inventory>(keeper).expect("keeper bag"));
        world.resource_scope(|world: &mut World, journal: Mut<QuestJournal>| {
            world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
                world.resource_scope(|world: &mut World, items: Mut<Items>| {
                    let mut query = world.query::<(
                        &mut Inventory,
                        &mut Scrip,
                        &mut KnownRecipes,
                        &SkillRanks,
                        &KnownPowers,
                        &mut OrderRank,
                    )>();
                    let (inventory, scrip, known_recipes, skills, known_powers, order_rank) = query
                        .single_mut(world)
                        .expect("the player carries the handover state");
                    let mut context = DialogueContextMut {
                        journal,
                        inventory,
                        speaker_inventory: Some(&mut keeper_inventory),
                        scrip,
                        known_recipes,
                        items: &items,
                        skills,
                        known_powers,
                        order_rank,
                        background: None,
                        charm: PriceMultiplier::default(),
                        shop_unlocks,
                        can_trade: false,
                        guards_hostile: false,
                        pending_alarms: None,
                    };
                    run(&mut context);
                });
            });
        });
        *world.get_mut::<Inventory>(keeper).expect("keeper bag") = keeper_inventory;
    }

    fn keeper_death_loot(issued: bool, keep_scrap: bool) -> (Vec<Pickup>, bool) {
        let mut journal = crate::quest::test_journal();
        if issued {
            journal.record_unique_item_issued(ItemKind::CellarKey);
        }
        let mut app = crate::enemy::tests::test_app_builder();
        app.insert_resource(journal)
            .insert_resource(crate::content::test_items().clone())
            .add_message::<ActorDefeated>()
            .add_systems(Update, resolve_holder_corpse_loot);
        app.finish();
        app.cleanup();
        let items = crate::content::test_items();
        let (_, mut inventory, _) =
            crate::content::npc_loadout(&crate::content::test_npcs(), NpcId::Innkeeper, items);
        if keep_scrap {
            assert!(inventory.add(ItemKind::Scrap, 2, items));
        }
        let keeper = app
            .world_mut()
            .spawn((
                NpcId::Innkeeper,
                inventory,
                CorpseLoot {
                    stacks: Vec::new(),
                    scrip: 0,
                    area: AreaId::NivalisBasin,
                },
            ))
            .id();
        app.world_mut().write_message(ActorDefeated(keeper));
        app.update();
        let loot = app
            .world()
            .get::<CorpseLoot>(keeper)
            .expect("keeper corpse")
            .stacks
            .clone();
        let faded = app.world().get::<LootedCorpseFade>(keeper).is_some();
        (loot, faded)
    }

    #[test]
    fn keeper_corpse_carries_the_key_until_it_is_issued() {
        let key = Pickup {
            item: ItemKind::CellarKey,
            quantity: 1,
        };
        let scrap = Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        };
        let (loot, faded) = keeper_death_loot(false, true);
        assert_eq!(
            loot,
            [key, scrap],
            "the unissued key and every other possession reach the corpse"
        );
        assert!(!faded, "a corpse with loot does not start fading");

        let (loot, faded) = keeper_death_loot(true, true);
        assert_eq!(
            loot,
            [scrap],
            "an issued key never duplicates into the corpse, others remain"
        );
        assert!(!faded);

        let (loot, faded) = keeper_death_loot(true, false);
        assert!(loot.is_empty(), "nothing remains to loot");
        assert!(faded, "an empty corpse starts the looted fade");
    }

    fn keeper_world() -> World {
        let mut world = World::new();
        world.insert_resource(crate::content::test_items().clone());
        world.insert_resource(crate::quest::test_journal());
        world.init_resource::<ShopUnlocks>();
        world.spawn(Player::default());
        world
    }

    fn choose_keeper_topic(context: &mut DialogueContextMut<'_>, topic: &str) -> Option<String> {
        choose_shipped_topic(context, NpcId::Innkeeper, topic)
    }

    #[test]
    fn keeper_briefing_can_be_refused_then_acceptance_hands_over_the_key_once() {
        with_keeper_context(&mut keeper_world(), |context| {
            assert_eq!(choose_keeper_topic(context, "accept_infestation"), None);
            assert_eq!(choose_keeper_topic(context, "report_infestation"), None);

            // Hearing the briefing starts nothing: leaving here is the
            // refusal, and the offer stays open for a later visit.
            assert_eq!(
                choose_keeper_topic(context, "ask_infestation").as_deref(),
                Some("infestation_briefed")
            );
            assert_eq!(context.journal.status(INN_INFESTATION), None);
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 0);
            assert_eq!(choose_keeper_topic(context, "ask_infestation"), None);

            // A full pack cannot take the key, so acceptance waits
            // rather than starting a job with no way below.
            context.inventory.next_key = u32::MAX;
            assert_eq!(
                choose_keeper_topic(context, "accept_infestation").as_deref(),
                Some("infestation_key_bag_full")
            );
            assert_eq!(context.journal.status(INN_INFESTATION), None);
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 0);
            assert!(!context.journal.is_unique_item_issued(ItemKind::CellarKey));
            assert_eq!(
                context
                    .speaker_inventory
                    .as_deref()
                    .expect("the keeper carries the handover bag")
                    .count(ItemKind::CellarKey),
                1,
                "the failed handover leaves the keeper's copy in place"
            );
            context.inventory.next_key = 1;

            assert_eq!(
                choose_keeper_topic(context, "accept_infestation").as_deref(),
                Some("infestation_accepted")
            );
            assert_eq!(
                context.journal.status(INN_INFESTATION),
                Some(QuestStatus::Active)
            );
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 1);
            assert!(context.journal.is_unique_item_issued(ItemKind::CellarKey));
            assert_eq!(
                context
                    .speaker_inventory
                    .as_deref()
                    .expect("the keeper carries the handover bag")
                    .count(ItemKind::CellarKey),
                0,
                "the handover itself moves the keeper's copy"
            );

            // Repeated dialogue issues no second key and pays nothing.
            assert_eq!(choose_keeper_topic(context, "accept_infestation"), None);
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 1);
            assert_eq!(context.journal.take_completion_xp(), 0);
        });
    }

    #[test]
    fn accepting_with_a_carried_cellar_key_keeps_it_the_only_one() {
        with_keeper_context(&mut keeper_world(), |context| {
            // Already holding the key the way every shipped path
            // grants it: transferred from the keeper and issued.
            let items = crate::content::test_items();
            let holder = context
                .speaker_inventory
                .as_deref_mut()
                .expect("the keeper carries the handover bag");
            crate::inventory::transfer_unique_item_from_inventory(
                ItemKind::CellarKey,
                items,
                &mut context.journal,
                holder,
                &mut context.inventory,
            )
            .expect("the earlier grant issued the key");
            choose_keeper_topic(context, "ask_infestation");
            assert_eq!(
                choose_keeper_topic(context, "accept_infestation").as_deref(),
                Some("infestation_already_has_key")
            );
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 1);
            assert!(
                context.journal.is_unique_item_issued(ItemKind::CellarKey),
                "acceptance keeps the one issued copy"
            );
            assert_eq!(
                context
                    .speaker_inventory
                    .as_deref()
                    .expect("the keeper carries the handover bag")
                    .count(ItemKind::CellarKey),
                0,
                "no second copy waits with the keeper"
            );
        });
    }

    #[test]
    fn keeper_report_stays_directions_until_the_clear_then_completes_once() {
        with_keeper_context(&mut keeper_world(), |context| {
            let storeroom = context
                .journal
                .defeat_requirement(
                    INN_INFESTATION,
                    crate::quest::INN_INFESTATION_STOREROOM_OBJECTIVE,
                )
                .expect("inn storeroom defeat requirement")
                .placements[0];
            let cellar = context
                .journal
                .defeat_requirement(
                    INN_INFESTATION,
                    crate::quest::INN_INFESTATION_CELLAR_OBJECTIVE,
                )
                .expect("inn cellar defeat requirement")
                .placements;
            context
                .journal
                .record_fact(crate::quest::FactId::new("accepted_inn_infestation"));

            // An incomplete report only redirects the player; the
            // storeroom comes first, then the rest of the cellar.
            assert_eq!(
                choose_keeper_topic(context, "report_infestation").as_deref(),
                Some("infestation_still_storeroom")
            );
            context.journal.record_defeat(storeroom);
            assert_eq!(
                choose_keeper_topic(context, "report_infestation").as_deref(),
                Some("infestation_still_cellar")
            );
            assert!(!context.journal.is_complete(INN_INFESTATION));
            assert_eq!(context.journal.take_completion_xp(), 0);

            for id in cellar {
                context.journal.record_defeat(id);
            }
            assert_eq!(
                choose_keeper_topic(context, "report_infestation").as_deref(),
                Some("infestation_reported")
            );
            assert!(context.journal.is_complete(INN_INFESTATION));
            let reward = context
                .journal
                .completion_reward(INN_INFESTATION)
                .expect("inn infestation reward");
            assert_eq!(context.journal.take_completion_xp(), reward);

            // The report choice closes with the quest; a repeated
            // conversation grants no second reward.
            assert_eq!(choose_keeper_topic(context, "report_infestation"), None);
            assert_eq!(context.journal.take_completion_xp(), 0);
        });
    }

    #[test]
    fn inn_defeat_system_credits_only_new_distinct_named_encounters() {
        use crate::save::EncounterId;
        use bevy::ecs::system::RunSystemOnce;

        let probe = crate::quest::test_journal();
        let storeroom = probe
            .defeat_requirement(
                INN_INFESTATION,
                crate::quest::INN_INFESTATION_STOREROOM_OBJECTIVE,
            )
            .expect("inn storeroom defeat requirement")
            .placements[0];
        let cellar_first = probe
            .defeat_requirement(
                INN_INFESTATION,
                crate::quest::INN_INFESTATION_CELLAR_OBJECTIVE,
            )
            .expect("inn cellar defeat requirement")
            .placements[0];
        let mut world = World::new();
        world.init_resource::<Messages<ActorDefeated>>();
        world.insert_resource(crate::quest::test_journal());
        world.insert_resource(crate::content::test_npcs());
        for id in [
            storeroom,
            ContentId::new("near_trail_worm"),
            storeroom,
            cellar_first,
        ] {
            let entity = world.spawn(EncounterId::Added(id)).id();
            world.write_message(ActorDefeated(entity));
        }
        world
            .run_system_once(crate::quest::record_defeats)
            .expect("read inn defeats");
        let journal = world.resource::<QuestJournal>();
        assert_eq!(
            journal.defeat_count(
                INN_INFESTATION,
                crate::quest::INN_INFESTATION_STOREROOM_OBJECTIVE
            ),
            1
        );
        assert_eq!(
            journal.defeat_count(
                INN_INFESTATION,
                crate::quest::INN_INFESTATION_CELLAR_OBJECTIVE
            ),
            1
        );
        assert!(journal.defeat_satisfied(
            INN_INFESTATION,
            crate::quest::INN_INFESTATION_STOREROOM_OBJECTIVE
        ));
        assert!(!journal.defeat_satisfied(
            INN_INFESTATION,
            crate::quest::INN_INFESTATION_CELLAR_OBJECTIVE
        ));
    }

    #[test]
    fn pet_crown_lean_weight_stays_zero_before_contact_and_returns_to_idle() {
        let pet = crate::player::PET_VELLIK;
        assert_eq!(pet_crown_lean_weight(0.0), 0.0);
        assert_eq!(pet_crown_lean_weight(pet.stroke_start_s - 0.001), 0.0);
        assert_eq!(pet_crown_lean_weight(pet.stroke_start_s), 0.0);

        let ease_mid = pet.stroke_start_s + PET_CROWN_EASE_IN_S * 0.5;
        let ease_weight = pet_crown_lean_weight(ease_mid);
        assert!(ease_weight > 0.0 && ease_weight < 1.0);

        let stroke_mid = (pet.stroke_start_s + PET_CROWN_EASE_IN_S).min(pet.stroke_end_s);
        assert_eq!(pet_crown_lean_weight(stroke_mid), 1.0);
        assert_eq!(pet_crown_lean_weight(pet.stroke_end_s), 1.0);

        let withdraw_mid = (pet.stroke_end_s + pet.recovery_end_s) * 0.5;
        let withdraw_weight = pet_crown_lean_weight(withdraw_mid);
        assert!(withdraw_weight > 0.0 && withdraw_weight < 1.0);

        assert_eq!(pet_crown_lean_weight(pet.recovery_end_s), 0.0);
        assert_eq!(pet_crown_lean_weight(pet.recovery_end_s + 1.0), 0.0);
    }
}
