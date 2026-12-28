use crate::workload::{Counter, count};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    blocking::BlockStance,
    combat::{CombatState, CombatSystems, Dead},
    consumables::DrinkCycle,
    content::{BackgroundId, CollectedPickups, ContentId, NpcId, PlacedPickup, RecipeStation},
    controls::{Control, Keybinds},
    crafting::ActiveCraftingStation,
    crossing::{
        Caravan, RepairWaystone, RepairableWaystone, TameVellik, WAYSTONE_INTERACTION_OFFSET_M,
        WaystoneRepairs, WaystoneState,
    },
    dialogue::{
        self, Dialogue, DialogueCatalog, DialogueClick, DialogueContextRef, NoticeId, Speaker,
    },
    dungeon::{DungeonTarget, PortalMouth, UseDungeonTarget},
    guard::OUTPOST_GROUP,
    hostility::Hostility,
    inventory::{Inventory, ItemKind, Pickup},
    order::OrderRank,
    player::{
        Dodge, MovementInput, PET_VELLIK, Petting, Player, PlayerRead, PlayerWrite, Stamina,
        caravan_parked_and_ready, pet_approach_allowed, resolve_pet_stance,
    },
    player_menu::PlayerMenu,
    powers::{CastCycle, KnownPowers},
    quest::{INN_INFESTATION, QuestAction, QuestJournal, QuestStatus},
    ranged::{Aiming, RangedCycle},
    save::{ActiveBed, Bed, CROSSING_INN_BED, CheckpointBed, SaveNotice, checkpoint_origin},
    skills::{HasSkill, SkillRanks},
    storage::{ChestId, WeaponRack},
    trading::{ActiveMerchant, Merchant, ShopUnlocks},
    weapon::{WeaponAttack, WeaponStance},
    world::{AreaId, AreaInstance, AreaMember},
};
use avian3d::prelude::*;
use bevy::camera::NormalizedRenderTarget;
use bevy::picking::{
    backend::HitData,
    pointer::{Location, PointerButton, PointerId},
};
use bevy::{ecs::query::QueryData, prelude::*};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Core,
    BeaconSocket,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionTarget {
    Quest(Target),
    Talk,
    Pickup(Pickup),
    Dungeon(DungeonTarget),
    Portal(ContentId),
    Corpse,
    Chest(ChestId),
    WeaponRack,
    Craft(RecipeStation),
    Bed,
    PetVellik,
    Inspect,
    Read,
    /// The repair step a dead waystone offers in this state.
    Waystone(WaystoneState),
}

/// A readable world object (ledger, plaque, or book) that opens a catalog notice.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadableNotice {
    pub area: AreaId,
    pub label: &'static str,
    pub notice: NoticeId,
}

/// An optional skill-gated inspection authored on an existing world
/// entity, offered in place of the entity's default interaction while
/// the player's confirmed ranks qualify. Using it removes the component,
/// so the default interaction is offered again afterwards and stays
/// available throughout for players without the rank. It grants no
/// items and records no quest progress, so repeat use, save reloads and
/// checkpoint rollback cannot duplicate either; losing the rank only
/// hides the inspection again.
#[derive(Component, Clone, Copy)]
pub struct SkillInspect {
    pub area: AreaId,
    pub height: f32,
    pub label: &'static str,
    pub requires: HasSkill,
    pub notice: NoticeId,
}

impl SkillInspect {
    /// Check the authored skill reference against the Orbit catalog, so
    /// content validation rejects an unknown perk or a rank it cannot reach.
    pub(crate) fn validate(self, catalog: &crate::content::Skills) -> Result<(), String> {
        self.requires
            .validate(catalog)
            .map_err(|error| format!("skill inspect {}: {error}", self.label))
    }

    fn offered(self, area: AreaId, skills: &SkillRanks) -> bool {
        self.area == area && self.requires.matches(skills)
    }
}
#[derive(Component)]
pub struct CorpseLoot {
    pub stacks: Vec<Pickup>,
    pub area: AreaId,
}

impl CorpseLoot {
    pub fn empty(area: AreaId) -> Self {
        Self {
            stacks: Vec::new(),
            area,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.stacks.is_empty()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn new(item: ItemKind, area: AreaId) -> Self {
        Self {
            stacks: vec![Pickup { item, quantity: 1 }],
            area,
        }
    }
}

pub const INTERACT_RANGE: f32 = 3.0;
pub const INTERACT_HEIGHT: f32 = 0.45;
pub(crate) const PICKUP_INTERACTION_OFFSET: f32 = 0.18;
pub const HATCH_INTERACTION_OFFSET: f32 = 0.65;

/// Build a primary pointer click on `entity` for unit tests, headless tests,
/// shots, and smoke drivers that trigger UI observers directly instead of
/// synthesizing OS input.
///
/// Uses [`NormalizedRenderTarget::None`] rather than
/// [`NormalizedRenderTarget::Window`]: in Bevy, `PointerClick` propagates via
/// `PointerTraversal`, which walks `ChildOf` ancestors and then jumps to the
/// target window entity whenever the current entity lacks a `Window`
/// component. Wrapping an unchecked entity in `NormalizedRenderTarget::Window`
/// therefore loops back onto that entity forever in any world where `Window`
/// is registered, whereas `NormalizedRenderTarget::None` preserves `ChildOf`
/// bubbling and `propagate(false)` while guaranteeing root termination.
pub fn pointer_click(entity: Entity) -> PointerClick {
    PointerClick {
        entity,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: NormalizedRenderTarget::None {
                    width: 0,
                    height: 0,
                },
                position: Vec2::ZERO,
            },
        ),
        button: PointerButton::Primary,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        duration: std::time::Duration::from_millis(50),
        count: 1,
    }
}

/// The refusal notice for the crossing inn bed, or `None` when the
/// completed *Something in the Stores* hand-in leaves both sleep
/// choices open. A dead keeper never gets directions to their counter:
/// their death hides or fails the hunt, and only a completed quest
/// survives them, so the dead-keeper case is told first.
pub(crate) fn inn_bed_refusal_notice(quest: &QuestJournal) -> Option<NoticeId> {
    match quest.status(INN_INFESTATION) {
        Some(QuestStatus::Completed) => None,
        Some(QuestStatus::Failed) => Some(NoticeId::InnBedKeeperGone),
        None if quest.is_npc_dead(NpcId::Innkeeper) => Some(NoticeId::InnBedKeeperGone),
        None => Some(NoticeId::InnBedTalkToKeeper),
        Some(QuestStatus::Active) if quest.is_npc_dead(NpcId::Innkeeper) => {
            Some(NoticeId::InnBedKeeperGone)
        }
        Some(QuestStatus::Active) if quest.expects(QuestAction::ReportedInnInfestation) => {
            Some(NoticeId::InnBedReturnToKeeper)
        }
        Some(QuestStatus::Active)
            if !quest.has_occurred(QuestAction::DefeatedInnStoreroomRoach) =>
        {
            Some(NoticeId::InnBedStoreroomRemains)
        }
        Some(QuestStatus::Active) => Some(NoticeId::InnBedCellarRemains),
    }
}

#[derive(Resource, Default)]
pub struct LootTarget(pub Option<Entity>);

#[derive(Resource, Default)]
pub struct ActiveChest(pub Option<Entity>);

#[derive(Resource, Default)]
pub struct ActiveRack(pub Option<Entity>);

#[derive(Resource, Default, PartialEq, Eq)]
pub struct Nearby(pub Option<(Entity, InteractionTarget)>);
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InteractionSystems;

pub struct InteractionPlugin;
#[derive(Message)]
struct BedRequest(Entity);

// Interaction precedes hit resolution. Wait for this frame's guard alarms and deaths.
fn open_bed_menu(
    mut requests: MessageReader<BedRequest>,
    combat: Res<CombatState>,
    mut notice: ResMut<SaveNotice>,
    mut bed: ResMut<ActiveBed>,
    mut next: ResMut<NextState<GameState>>,
) {
    let Some(request) = requests.read().last() else {
        return;
    };
    if !matches!(*next, NextState::Unchanged) {
        return;
    }
    if *combat == CombatState::Engaged {
        notice.sleep_blocked();
        return;
    }
    bed.0 = Some(request.0);
    next.set(GameState::SleepMenu);
}

impl Plugin for InteractionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CollectedPickups>()
            .init_resource::<WaystoneRepairs>()
            .init_resource::<Nearby>()
            .init_resource::<Dialogue>()
            .init_resource::<DialogueCatalog>()
            .init_resource::<DialogueClick>()
            .init_resource::<LootTarget>()
            .init_resource::<ActiveChest>()
            .init_resource::<ActiveRack>()
            .init_resource::<ActiveBed>()
            .init_resource::<CombatState>()
            .init_resource::<SaveNotice>()
            .add_message::<BedRequest>()
            .add_systems(
                Update,
                open_bed_menu
                    .after(InteractionSystems)
                    .after(CombatSystems::Engagement)
                    .run_if(in_state(GameState::Playing)),
            )
            .init_resource::<ActiveMerchant>()
            .init_resource::<ActiveCraftingStation>()
            .init_resource::<ShopUnlocks>()
            .add_systems(
                Update,
                (dialogue::handle_input, find_target, interact)
                    .chain()
                    .in_set(InteractionSystems)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Last, dialogue::finish_close);
    }
}
/// Collects the interaction capabilities that may be present on an entity.
#[derive(QueryData)]
pub(crate) struct Candidate {
    entity: Entity,
    owner: Option<&'static AreaMember>,
    transform: &'static Transform,
    global_transform: Option<&'static GlobalTransform>,
    quest: Option<&'static Target>,
    pickup: Option<&'static Pickup>,
    placement: Option<&'static PlacedPickup>,
    dungeon: Option<&'static DungeonTarget>,
    portal: Option<&'static PortalMouth>,
    corpse: Option<&'static CorpseLoot>,
    dead: Has<Dead>,
    speaker: Option<&'static Speaker>,
    chest: Option<&'static ChestId>,
    rack: Has<WeaponRack>,
    station: Option<&'static RecipeStation>,
    bed: Has<Bed>,
    checkpoint: Option<&'static CheckpointBed>,
    pettable: Has<TameVellik>,
    inspect: Option<&'static SkillInspect>,
    readable: Option<&'static ReadableNotice>,
    waystone: Option<&'static RepairableWaystone>,
}

impl CandidateItem<'_, '_> {
    /// Minimum squared distance from `origin` to any point [`Self::interaction`]
    /// could return for this candidate, without evaluating eligibility.
    ///
    /// Every branch point is in the set, or is the plain local translation
    /// for the zero-height branches: the inspection and speaker heights,
    /// the pickup and hatch offsets, and the global-transform points for
    /// petting (the contact point) and waystones. Points are computed from
    /// the same transforms `interaction` reads, so transformed children
    /// keep its exact local/global split. Skipping a candidate whose
    /// nearest possible point is already at or beyond the current best
    /// distance therefore cannot change selection, including ties.
    fn nearest_possible_distance_squared(&self, origin: Vec3) -> f32 {
        let local = self.transform.translation;
        let mut nearest = origin.distance_squared(local);
        let mut consider = |point: Vec3| {
            nearest = nearest.min(origin.distance_squared(point));
        };
        if let Some(inspect) = self.inspect {
            consider(local + Vec3::Y * inspect.height);
        }
        if let Some(speaker) = self.speaker {
            consider(speaker.point(self.transform));
        }
        if self.pickup.is_some() {
            consider(local + Vec3::Y * PICKUP_INTERACTION_OFFSET);
        }
        if self.dungeon.is_some() {
            consider(local + Vec3::Y * HATCH_INTERACTION_OFFSET);
        }
        if self.pettable
            && let Some(world) = self.global_transform
        {
            consider(world.transform_point(PET_VELLIK.contact_point_m));
        }
        if self.waystone.is_some()
            && let Some(world) = self.global_transform
        {
            consider(world.translation() + Vec3::Y * WAYSTONE_INTERACTION_OFFSET_M);
        }
        nearest
    }

    fn interaction(
        &self,
        area: AreaId,
        caravan_parked: bool,
        player_pos: Vec3,
        quest: &QuestJournal,
        catalog: &DialogueCatalog,
        skills: &SkillRanks,
        waystones: &WaystoneRepairs,
    ) -> Option<(InteractionTarget, Vec3)> {
        // A ready inspection is offered before the entity's default
        // interaction; using it removes the component, after which the
        // default below resumes. The same check runs when offering the
        // prompt and when executing a request, so a stale prompt from
        // an earlier build cannot force the inspection.
        if let Some(site) = self.inspect.filter(|site| site.offered(area, skills)) {
            return Some((
                InteractionTarget::Inspect,
                self.transform.translation + Vec3::Y * site.height,
            ));
        }
        if let Some(speaker) = self.speaker.filter(|speaker| {
            !self.dead
                && catalog
                    .profile(speaker.profile)
                    .is_some_and(|profile| speaker.can_interact(profile))
        }) {
            return Some((InteractionTarget::Talk, speaker.point(self.transform)));
        }
        if self.pettable {
            if area != AreaId::NivalisBasin || !caravan_parked {
                return None;
            }
            let world = self.global_transform?;
            if !pet_approach_allowed(world, player_pos) {
                return None;
            }
            return Some((
                InteractionTarget::PetVellik,
                world.transform_point(PET_VELLIK.contact_point_m),
            ));
        }
        if self.readable.is_some_and(|item| item.area == area) {
            return Some((InteractionTarget::Read, self.transform.translation));
        }
        if let Some(waystone) = self.waystone {
            let state = waystones.state(waystone.0);
            // The glass is a node inside the Flats scene, so aim in world space.
            return (state != WaystoneState::Lit).then_some((
                InteractionTarget::Waystone(state),
                self.global_transform?.translation() + Vec3::Y * WAYSTONE_INTERACTION_OFFSET_M,
            ));
        }
        let (interaction, height) = if let Some(&target) = self.quest {
            let height = match target {
                Target::Core if !quest.has_occurred(QuestAction::RecoveredCore) => 0.0,
                Target::BeaconSocket if quest.expects(QuestAction::InstalledCore) => 0.0,
                _ => return None,
            };
            (InteractionTarget::Quest(target), height)
        } else if let Some(&pickup) = self.pickup {
            (InteractionTarget::Pickup(pickup), PICKUP_INTERACTION_OFFSET)
        } else if let Some(&dungeon) = self.dungeon {
            let height = match dungeon {
                DungeonTarget::Hatch
                | DungeonTarget::Exit
                | DungeonTarget::WormNestEntrance
                | DungeonTarget::WormNestExit
                | DungeonTarget::InnCellarEntrance
                | DungeonTarget::InnCellarExit
                | DungeonTarget::ClaraPassEntrance
                | DungeonTarget::ClaraPassExit => HATCH_INTERACTION_OFFSET,
                _ => 0.0,
            };
            (InteractionTarget::Dungeon(dungeon), height)
        } else if let Some(mouth) = self.portal {
            (
                InteractionTarget::Portal(mouth.key),
                HATCH_INTERACTION_OFFSET,
            )
        } else if self
            .corpse
            .is_some_and(|loot| self.dead && !loot.is_empty())
        {
            (InteractionTarget::Corpse, 0.0)
        } else if let Some(&chest) = self.chest {
            (InteractionTarget::Chest(chest), 0.0)
        } else if self.rack {
            (InteractionTarget::WeaponRack, 0.0)
        } else if let Some(&station) = self.station {
            (InteractionTarget::Craft(station), 0.0)
        // A checkpoint bed is a candidate only in the Area its identity
        // resolves to, matching the sleep systems' dispatch check, so
        // the menu never opens for a bed in another Area. The crossing
        // inn bed stays a candidate before its quest completes, so the
        // room stays accessible and `interact` can explain the refusal;
        // the sleep systems refuse the execution as well.
        // Plain beds belong to the resident instance via `belongs_to`.
        } else if self.bed
            && self.checkpoint.is_none_or(|bed| {
                checkpoint_origin(bed.0).is_some_and(|origin| origin.area == area)
            })
        {
            (InteractionTarget::Bed, 0.0)
        } else {
            return None;
        };
        Some((interaction, self.transform.translation + Vec3::Y * height))
    }

    fn belongs_to(&self, area: AreaId, instances: &Query<&AreaInstance>) -> bool {
        self.owner.map_or_else(
            // Isolated systems can run without a world instance.
            || instances.is_empty(),
            |owner| {
                instances
                    .get(owner.0)
                    .is_ok_and(|instance| instance.area == area && instance.ready())
            },
        ) && self.placement.is_none_or(|pickup| pickup.area == area)
            && self.speaker.is_none_or(|speaker| speaker.area == area)
            && self.corpse.is_none_or(|loot| loot.area == area)
    }
}

pub(crate) fn find_target(
    players: Query<(Entity, &Transform, &Player, Option<&Petting>, &SkillRanks), Without<Dead>>,
    targets: Query<
        Candidate,
        Or<(
            With<Target>,
            With<Speaker>,
            With<Pickup>,
            With<DungeonTarget>,
            With<PortalMouth>,
            With<CorpseLoot>,
            With<ChestId>,
            With<WeaponRack>,
            With<RecipeStation>,
            With<Bed>,
            With<TameVellik>,
            With<SkillInspect>,
            With<ReadableNotice>,
            With<RepairableWaystone>,
        )>,
    >,
    caravans: Query<(&Caravan, Option<&AreaMember>)>,
    instances: Query<&AreaInstance>,
    (quest, waystones): (Res<QuestJournal>, Res<WaystoneRepairs>),
    catalog: Res<DialogueCatalog>,
    dialogue: Res<Dialogue>,
    spatial: SpatialQuery,
    log: Option<Res<PlayerMenu>>,
    mut nearby: ResMut<Nearby>,
) {
    if dialogue.is_open() || log.is_some_and(|log| log.is_open()) {
        nearby.set_if_neq(Nearby::default());
        return;
    }
    let Ok((player_entity, transform, player, petting, skills)) = players.single() else {
        nearby.set_if_neq(Nearby::default());
        return;
    };
    if petting.is_some_and(Petting::is_active) {
        nearby.set_if_neq(Nearby::default());
        return;
    }
    let caravan_parked = caravan_parked_and_ready(&caravans, &instances);
    let mut selected = None;
    let origin = transform.translation + Vec3::Y * INTERACT_HEIGHT;
    let mut closest = INTERACT_RANGE;
    for candidate in &targets {
        count(Counter::InteractionCandidates);
        // Distant candidates cannot win, so their eligibility (catalog,
        // quest, pet-approach and waystone lookups) is never evaluated.
        if candidate.nearest_possible_distance_squared(origin) >= closest * closest {
            continue;
        }
        count(Counter::InteractionEligibilityChecks);
        let Some((interaction, point)) = candidate.interaction(
            player.area,
            caravan_parked,
            transform.translation,
            &quest,
            &catalog,
            skills,
            &waystones,
        ) else {
            continue;
        };
        let entity = candidate.entity;
        let delta = point - origin;
        let distance = delta.length();
        if distance >= closest {
            continue;
        }
        if unobstructed(&spatial, origin, delta, distance, player_entity, entity) {
            closest = distance;
            selected = Some((entity, interaction));
        }
    }
    nearby.set_if_neq(Nearby(selected));
}

/// Check line of sight between the player and target, excluding their own colliders.
pub fn unobstructed(
    spatial: &SpatialQuery,
    origin: Vec3,
    delta: Vec3,
    distance: f32,
    player: Entity,
    target: Entity,
) -> bool {
    count(Counter::LineProbes);
    Dir3::new(delta).is_ok_and(|direction| {
        interaction_blocker(spatial, origin, direction, distance, player, target).is_none()
    })
}

fn interaction_blocker(
    spatial: &SpatialQuery,
    origin: Vec3,
    direction: Dir3,
    distance: f32,
    player: Entity,
    target: Entity,
) -> Option<Entity> {
    spatial
        .cast_ray(
            origin,
            direction,
            distance,
            true,
            &SpatialQueryFilter::from_excluded_entities([player, target]),
        )
        .map(|hit| hit.entity)
}

/// Inspect the expected target's sightline after `find_target` selects something else.
#[cfg(any(test, feature = "test-support"))]
pub fn target_sightline(
    world: &mut World,
    target: Entity,
) -> Result<(f32, Option<Entity>), &'static str> {
    use bevy::ecs::system::RunSystemOnce;

    world
        .run_system_once(
            move |player: Single<(Entity, &Transform, &Player, &SkillRanks), Without<Dead>>,
                  targets: Query<Candidate>,
                  caravans: Query<(&Caravan, Option<&AreaMember>)>,
                  instances: Query<&AreaInstance>,
                  quest: Res<QuestJournal>,
                  catalog: Res<DialogueCatalog>,
                  waystones: Res<WaystoneRepairs>,
                  spatial: SpatialQuery| {
                let (entity, pose, player, skills) = *player;
                let caravan_parked = caravan_parked_and_ready(&caravans, &instances);
                let candidate = targets.get(target).map_err(|_| "target is missing")?;
                let (_, point) = candidate
                    .interaction(
                        player.area,
                        caravan_parked,
                        pose.translation,
                        &quest,
                        &catalog,
                        skills,
                        &waystones,
                    )
                    .ok_or("target is ineligible")?;
                let origin = pose.translation + Vec3::Y * INTERACT_HEIGHT;
                let delta = point - origin;
                let direction = Dir3::new(delta).map_err(|_| "invalid sightline direction")?;
                let distance = delta.length();
                let blocker =
                    interaction_blocker(&spatial, origin, direction, distance, entity, target);
                Ok((distance, blocker))
            },
        )
        .expect("target sightline needs a live player and the shipped world")
}
/// Run one `interact` pass against a forced `Nearby` prompt, for tests
/// that need the execution recheck without `find_target` recomputing
/// the prompt first.
#[cfg(any(test, feature = "test-support"))]
pub fn run_interact_once(world: &mut World) {
    use bevy::ecs::system::RunSystemOnce;

    world
        .run_system_once(interact)
        .expect("the interact system runs against the fixture world");
}
type PetPlayerQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Player,
        &'static Transform,
        Option<&'static Dodge>,
        Option<&'static Stamina>,
        Option<&'static crate::attributes::MovementCosts>,
        Option<&'static WeaponAttack>,
        Option<&'static BlockStance>,
        Option<&'static CastCycle>,
        Option<&'static DrinkCycle>,
        (
            Has<Aiming>,
            Option<&'static RangedCycle>,
            Option<&'static crate::equipment::Equipment>,
            Option<&'static crate::attributes::CarryLimits>,
        ),
        Option<&'static mut WeaponStance>,
        Option<&'static mut Petting>,
    ),
    Without<Dead>,
>;

fn try_start_petting(
    entity: Entity,
    player_row: (
        Entity,
        &Player,
        &Transform,
        Option<&Dodge>,
        Option<&Stamina>,
        Option<&crate::attributes::MovementCosts>,
        Option<&WeaponAttack>,
        Option<&BlockStance>,
        Option<&CastCycle>,
        Option<&DrinkCycle>,
        (
            bool,
            Option<&RangedCycle>,
            Option<&crate::equipment::Equipment>,
            Option<&crate::attributes::CarryLimits>,
        ),
        Option<Mut<'_, WeaponStance>>,
        Option<Mut<'_, Petting>>,
    ),
    vellik_world: &GlobalTransform,
    movement: Option<&MovementInput>,
    inventory: &Inventory,
    items: &crate::content::Items,
    spatial: &SpatialQuery,
) {
    let (
        player_entity,
        player,
        player_transform,
        dodge,
        stamina,
        costs,
        attack,
        block,
        cast,
        drink,
        (aiming, ranged, equipment, limits),
        weapon_stance,
        petting,
    ) = player_row;
    let (Some(mut weapon_stance), Some(mut petting)) = (weapon_stance, petting) else {
        return;
    };
    let can_move = match (equipment, limits) {
        (Some(equipment), Some(limits)) => {
            limits.allows_movement(inventory.carried_weight_hg(equipment, items))
        }
        _ => true,
    };
    let dodge_pending = matches!((movement, dodge, stamina, costs), (Some(movement), Some(dodge), Some(stamina), Some(costs)) if movement.dodge_pending(player.grounded, dodge, stamina, costs.dodge));
    let busy = petting.is_active()
        || dodge.is_some_and(Dodge::active)
        || dodge_pending
        || attack.is_some_and(WeaponAttack::active)
        || block.is_some_and(|block| block.prevents_action())
        || cast.is_some_and(CastCycle::is_casting)
        || drink.is_some_and(DrinkCycle::is_drinking)
        || aiming
        || ranged.is_some_and(|ranged| ranged.active());
    if !player.grounded || player.area != AreaId::NivalisBasin || !can_move || busy {
        return;
    }
    let Some((stance, facing, corner)) = resolve_pet_stance(
        spatial,
        player_entity,
        entity,
        vellik_world,
        player_transform.translation,
    ) else {
        return;
    };
    let restore_stance = *weapon_stance;
    if *weapon_stance != WeaponStance::Holstered {
        *weapon_stance = WeaponStance::Holstered;
    }
    *petting = Petting::begin(
        entity,
        stance,
        corner,
        facing,
        restore_stance,
        player_transform.translation,
    );
}

/// What the player brings to a lesson topic.
type LessonFacts<'w, 's> = Single<
    'w,
    's,
    (
        &'static KnownPowers,
        &'static OrderRank,
        Option<&'static BackgroundId>,
    ),
    With<Player>,
>;

fn trigger_waystone_repair(commands: &mut Commands, entity: Entity, from: WaystoneState) {
    commands.trigger(RepairWaystone {
        waystone: entity,
        from,
    });
}

fn interact(
    (keys, mouse): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    bindings: Res<Keybinds>,
    items: Res<crate::content::Items>,
    nearby: Res<Nearby>,
    mut dialogue: ResMut<Dialogue>,
    mut quest: ResMut<QuestJournal>,
    (mut inventory, mut collected): (PlayerWrite<Inventory>, ResMut<CollectedPickups>),
    (ranks, skills, lessons): (
        PlayerRead<AttributeRanks>,
        PlayerRead<SkillRanks>,
        LessonFacts,
    ),
    mut commands: Commands,
    pickups: Query<(&Pickup, Option<&PlacedPickup>)>,
    speakers: Query<(&Speaker, Option<&Merchant>), Without<Dead>>,
    (mut player, targets, instances, caravans): (
        PetPlayerQuery,
        Query<Candidate>,
        Query<&AreaInstance>,
        Query<(&Caravan, Option<&AreaMember>)>,
    ),
    (catalog, shop_unlocks, waystones, movement): (
        Res<DialogueCatalog>,
        Res<ShopUnlocks>,
        Res<WaystoneRepairs>,
        Option<Res<MovementInput>>,
    ),
    (mut loot, mut chest, mut rack, mut station, mut bed_requests): (
        ResMut<LootTarget>,
        ResMut<ActiveChest>,
        ResMut<ActiveRack>,
        ResMut<ActiveCraftingStation>,
        MessageWriter<BedRequest>,
    ),
    spatial: SpatialQuery,
    (mut next, log, hostility): (
        ResMut<NextState<GameState>>,
        Option<Res<PlayerMenu>>,
        Option<Res<Hostility>>,
    ),
) {
    if dialogue.is_open()
        || keys.just_pressed(KeyCode::Escape)
        || log.is_some_and(|log| log.is_open())
    {
        return;
    }
    let interact_pressed = bindings.just_pressed_any(Control::Interact, &keys, &mouse);
    if !interact_pressed && !bindings.just_pressed(Control::MenuAction, &keys) {
        return;
    }
    if let Some((entity, target)) = nearby.0 {
        let (Ok(player_row), Ok(candidate)) = (player.single_mut(), targets.get(entity)) else {
            return;
        };
        let player_area = player_row.1.area;
        let player_pos = player_row.2.translation;
        let caravan_parked = caravan_parked_and_ready(&caravans, &instances);
        if !candidate.belongs_to(player_area, &instances)
            || candidate
                .interaction(
                    player_area,
                    caravan_parked,
                    player_pos,
                    &quest,
                    &catalog,
                    &skills,
                    &waystones,
                )
                .is_none_or(|(current, _)| current != target)
        {
            return;
        }
        match target {
            InteractionTarget::Inspect if interact_pressed => {
                if let Some(site) = candidate.inspect {
                    dialogue.show_notice(&catalog, site.notice);
                    commands.entity(entity).remove::<SkillInspect>();
                }
            }
            InteractionTarget::Read if interact_pressed => {
                if let Some(readable) = candidate.readable {
                    dialogue.show_notice(&catalog, readable.notice);
                }
            }
            InteractionTarget::Talk => {
                if let Ok((speaker, merchant)) = speakers.get(entity)
                    && let Some(profile) = catalog.profile(speaker.profile)
                {
                    let can_trade =
                        merchant.is_some_and(|merchant| shop_unlocks.is_unlocked(merchant.id()));
                    let context = DialogueContextRef {
                        journal: &quest,
                        inventory: &inventory,
                        items: &items,
                        skills: &skills,
                        known_powers: lessons.0,
                        order_rank: *lessons.1,
                        background: lessons.2.copied(),
                        can_trade,
                        guards_hostile: quest.guard_hostile()
                            || hostility
                                .as_deref()
                                .is_some_and(|hostility| hostility.is_hostile(OUTPOST_GROUP)),
                    };
                    let first =
                        profile.first_eligible_topic(&context, ranks.rank(AttributeId::Charm));
                    dialogue.start(entity, speaker, profile, first);
                }
            }
            InteractionTarget::Quest(Target::Core) => {
                if let Some(notice) = recover_beacon_core(&mut quest, &mut inventory, &items) {
                    dialogue.show_notice(&catalog, notice);
                    finish_pickup(&mut commands, entity);
                }
            }
            InteractionTarget::Quest(Target::BeaconSocket) => {
                dialogue.show_notice(&catalog, install_core(&mut quest, &mut inventory));
            }
            InteractionTarget::Pickup(_) if interact_pressed => {
                // Re-read the live component before transferring the stack.
                if let Ok((pickup, placement)) = pickups.get(entity)
                    && inventory.add(pickup.item, pickup.quantity, &items)
                {
                    if let Some(placement) = placement {
                        collected.0.insert(placement.id);
                    }
                    finish_pickup(&mut commands, entity);
                }
            }
            InteractionTarget::Dungeon(_) | InteractionTarget::Portal(_) => {
                commands.trigger(UseDungeonTarget(entity))
            }
            InteractionTarget::Waystone(from) if interact_pressed => {
                trigger_waystone_repair(&mut commands, entity, from)
            }
            InteractionTarget::Corpse
                if interact_pressed && matches!(*next, NextState::Unchanged) =>
            {
                loot.0 = Some(entity);
                next.set(GameState::Looting);
            }
            InteractionTarget::Chest(_)
                if interact_pressed && matches!(*next, NextState::Unchanged) =>
            {
                chest.0 = Some(entity);
                next.set(GameState::Storage);
            }
            InteractionTarget::WeaponRack
                if interact_pressed && matches!(*next, NextState::Unchanged) =>
            {
                rack.0 = Some(entity);
                next.set(GameState::Storage);
            }
            InteractionTarget::Craft(_)
                if interact_pressed && matches!(*next, NextState::Unchanged) =>
            {
                station.0 = Some(entity);
                next.set(GameState::Crafting);
            }
            InteractionTarget::Bed if interact_pressed && matches!(*next, NextState::Unchanged) => {
                // The inn guest room refuses both choices until the
                // infestation hand-in completes; the notice says what
                // stands in the way instead of opening the menu.
                let refusal = candidate
                    .checkpoint
                    .is_some_and(|bed| bed.0 == CROSSING_INN_BED)
                    .then(|| inn_bed_refusal_notice(&quest))
                    .flatten();
                match refusal {
                    Some(notice) => dialogue.show_notice(&catalog, notice),
                    None => {
                        bed_requests.write(BedRequest(entity));
                    }
                }
            }
            InteractionTarget::PetVellik
                if interact_pressed && matches!(*next, NextState::Unchanged) =>
            {
                if let Some(world) = candidate.global_transform {
                    try_start_petting(
                        entity,
                        player_row,
                        world,
                        movement.as_deref(),
                        &inventory,
                        &items,
                        &spatial,
                    );
                }
            }
            _ => (),
        }
    }
}

fn finish_pickup(commands: &mut Commands, entity: Entity) {
    commands.entity(entity).despawn();
    commands.trigger(crate::combat_audio::ItemPickedUp);
}

fn recover_beacon_core(
    quest: &mut QuestJournal,
    inventory: &mut Inventory,
    items: &crate::content::Items,
) -> Option<NoticeId> {
    if quest.has_occurred(QuestAction::RecoveredCore)
        || !inventory.add(ItemKind::BeaconCore, 1, items)
    {
        return None;
    }
    quest.record(QuestAction::RecoveredCore);
    Some(if quest.expects(QuestAction::InstalledCore) {
        NoticeId::BeaconCoreRecoveredSolo
    } else if quest.expects(QuestAction::TalkedToNemi) {
        NoticeId::BeaconCoreRecoveredBeforeMeeting
    } else {
        NoticeId::BeaconCoreRecoveredAfterMeeting
    })
}

pub(super) fn install_core(quest: &mut QuestJournal, inventory: &mut Inventory) -> NoticeId {
    if quest.expects(QuestAction::InstalledCore) && inventory.consume_core() {
        quest.record(QuestAction::InstalledCore);
        NoticeId::BeaconRestored
    } else {
        NoticeId::BeaconSocketEmpty
    }
}
