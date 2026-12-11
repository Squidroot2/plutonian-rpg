#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::Dead,
    content::{CollectedPickups, PlacedPickup, RecipeStation},
    controls::{Control, Keybinds},
    crafting::ActiveCraftingStation,
    dialogue::{
        self, Dialogue, DialogueCatalog, DialogueClick, DialogueContextRef, DialogueRegistry,
        NoticeId, Speaker,
    },
    dungeon::{DungeonTarget, UseDungeonTarget},
    inventory::{Inventory, ItemKind, Pickup},
    player::{Player, PlayerRead, PlayerWrite},
    quest::{QuestAction, QuestJournal},
    save::{ActiveBed, Bed},
    storage::{ChestId, WeaponRack},
    trading::{ActiveMerchant, Merchant, ShopUnlocks},
    ui::menu_ui::PlayerMenu,
    world::{Area, AreaInstance, AreaMember},
};
use avian3d::prelude::*;
#[cfg(any(test, feature = "smoke", feature = "headless"))]
use bevy::camera::NormalizedRenderTarget;
#[cfg(any(test, feature = "smoke", feature = "headless"))]
use bevy::picking::{
    backend::HitData,
    pointer::{Location, PointerButton, PointerId},
};
#[cfg(any(test, feature = "smoke", feature = "headless"))]
use bevy::window::WindowRef;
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
    Corpse,
    Chest(ChestId),
    WeaponRack,
    Craft(RecipeStation),
    Bed,
}
#[derive(Component)]
pub(crate) struct CorpseLoot {
    pub(crate) stacks: Vec<Pickup>,
    pub(crate) area: Area,
}

impl CorpseLoot {
    pub(crate) fn empty(area: Area) -> Self {
        Self {
            stacks: Vec::new(),
            area,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.stacks.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn new(item: ItemKind, area: Area) -> Self {
        Self {
            stacks: vec![Pickup { item, quantity: 1 }],
            area,
        }
    }
}

pub(crate) const INTERACT_RANGE: f32 = 3.0;
pub(crate) const INTERACT_HEIGHT: f32 = 0.45;
const PICKUP_INTERACTION_OFFSET: f32 = 0.18;
const HATCH_INTERACTION_OFFSET: f32 = 0.65;

/// Build a primary pointer click on `entity` for unit tests and smoke drivers,
/// which trigger UI observers directly instead of synthesizing OS input.
#[cfg(any(test, feature = "smoke", feature = "headless"))]
pub(crate) fn pointer_click(entity: Entity, window: Entity, camera: Entity) -> PointerClick {
    PointerClick {
        entity,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: NormalizedRenderTarget::Window(
                    WindowRef::Entity(window)
                        .normalize(Some(window))
                        .expect("an explicit test window reference must always normalize"),
                ),
                position: Vec2::ZERO,
            },
        ),
        button: PointerButton::Primary,
        hit: HitData::new(camera, 0.0, None, None),
        duration: std::time::Duration::from_millis(50),
        count: 1,
    }
}

// Match the beacon notice IDs in data/dialogue/catalog.dialogue.ron.
pub(crate) const CORE_RECOVERED_SOLO: NoticeId = NoticeId("beacon.core_recovered_solo");
pub(crate) const CORE_RECOVERED_BEFORE_MEETING: NoticeId =
    NoticeId("beacon.core_recovered_before_meeting");
pub(crate) const CORE_RECOVERED_AFTER_MEETING: NoticeId =
    NoticeId("beacon.core_recovered_after_meeting");
pub(crate) const BEACON_RESTORED: NoticeId = NoticeId("beacon.restored");
pub(crate) const BEACON_SOCKET_EMPTY: NoticeId = NoticeId("beacon.socket_empty");
pub(crate) const BEACON_NOTICES: &[NoticeId] = &[
    CORE_RECOVERED_SOLO,
    CORE_RECOVERED_BEFORE_MEETING,
    CORE_RECOVERED_AFTER_MEETING,
    BEACON_RESTORED,
    BEACON_SOCKET_EMPTY,
];

#[derive(Resource, Default)]
pub(crate) struct LootTarget(pub(crate) Option<Entity>);

#[derive(Resource, Default)]
pub(crate) struct ActiveChest(pub(crate) Option<Entity>);

#[derive(Resource, Default)]
pub(crate) struct ActiveRack(pub(crate) Option<Entity>);

#[derive(Resource, Default, PartialEq, Eq)]
pub struct Nearby(pub Option<(Entity, InteractionTarget)>);
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InteractionSystems;

pub struct InteractionPlugin;
impl Plugin for InteractionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DialogueRegistry>()
            .world_mut()
            .resource_mut::<DialogueRegistry>()
            .require_notices(BEACON_NOTICES);
        app.init_resource::<CollectedPickups>()
            .init_resource::<Nearby>()
            .init_resource::<Dialogue>()
            .init_resource::<DialogueCatalog>()
            .init_resource::<DialogueClick>()
            .init_resource::<LootTarget>()
            .init_resource::<ActiveChest>()
            .init_resource::<ActiveRack>()
            .init_resource::<ActiveBed>()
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
struct Candidate {
    entity: Entity,
    owner: Option<&'static AreaMember>,
    transform: &'static Transform,
    quest: Option<&'static Target>,
    pickup: Option<&'static Pickup>,
    placement: Option<&'static PlacedPickup>,
    dungeon: Option<&'static DungeonTarget>,
    corpse: Option<&'static CorpseLoot>,
    dead: Has<Dead>,
    speaker: Option<&'static Speaker>,
    chest: Option<&'static ChestId>,
    rack: Has<WeaponRack>,
    station: Option<&'static RecipeStation>,
    bed: Has<Bed>,
}

impl CandidateItem<'_, '_> {
    fn interaction(
        &self,
        area: Area,
        quest: &QuestJournal,
        catalog: &DialogueCatalog,
    ) -> Option<(InteractionTarget, Vec3)> {
        if let Some(speaker) = self.speaker.filter(|speaker| {
            !self.dead
                && catalog
                    .profile(speaker.profile)
                    .is_some_and(|profile| speaker.can_interact(profile))
        }) {
            return Some((InteractionTarget::Talk, speaker.point(self.transform)));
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
                | DungeonTarget::WormNestExit => HATCH_INTERACTION_OFFSET,
                _ => 0.0,
            };
            (InteractionTarget::Dungeon(dungeon), height)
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
        } else if self.bed && area == Area::Surface {
            (InteractionTarget::Bed, 0.0)
        } else {
            return None;
        };
        Some((interaction, self.transform.translation + Vec3::Y * height))
    }

    fn belongs_to(&self, area: Area, instances: &Query<&AreaInstance>) -> bool {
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

fn find_target(
    players: Query<(Entity, &Transform, &Player), Without<Dead>>,
    targets: Query<
        Candidate,
        Or<(
            With<Target>,
            With<Speaker>,
            With<Pickup>,
            With<DungeonTarget>,
            With<CorpseLoot>,
            With<ChestId>,
            With<WeaponRack>,
            With<RecipeStation>,
            With<Bed>,
        )>,
    >,
    quest: Res<QuestJournal>,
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
    let Ok((player_entity, transform, player)) = players.single() else {
        nearby.set_if_neq(Nearby::default());
        return;
    };
    let mut selected = None;
    let origin = transform.translation + Vec3::Y * INTERACT_HEIGHT;
    let mut closest = INTERACT_RANGE;
    for candidate in &targets {
        let Some((interaction, point)) = candidate.interaction(player.area, &quest, &catalog)
        else {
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
pub(crate) fn unobstructed(
    spatial: &SpatialQuery,
    origin: Vec3,
    delta: Vec3,
    distance: f32,
    player: Entity,
    target: Entity,
) -> bool {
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
#[cfg(test)]
pub(crate) fn target_sightline(
    world: &mut World,
    target: Entity,
) -> Result<(f32, Option<Entity>), &'static str> {
    use bevy::ecs::system::RunSystemOnce;

    world
        .run_system_once(
            move |player: Single<(Entity, &Transform, &Player), Without<Dead>>,
                  targets: Query<Candidate>,
                  quest: Res<QuestJournal>,
                  catalog: Res<DialogueCatalog>,
                  spatial: SpatialQuery| {
                let (entity, pose, player) = *player;
                let candidate = targets.get(target).map_err(|_| "target is missing")?;
                let (_, point) = candidate
                    .interaction(player.area, &quest, &catalog)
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
fn interact(
    (keys, mouse): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    bindings: Res<Keybinds>,
    items: Res<crate::content::Items>,
    nearby: Res<Nearby>,
    mut dialogue: ResMut<Dialogue>,
    mut quest: ResMut<QuestJournal>,
    (mut inventory, mut collected): (PlayerWrite<Inventory>, ResMut<CollectedPickups>),
    ranks: PlayerRead<AttributeRanks>,
    mut commands: Commands,
    pickups: Query<(&Pickup, Option<&PlacedPickup>)>,
    speakers: Query<(&Speaker, Option<&Merchant>), Without<Dead>>,
    (player, targets, instances): (
        Query<&Player, Without<Dead>>,
        Query<Candidate>,
        Query<&AreaInstance>,
    ),
    (catalog, handlers, shop_unlocks): (
        Res<DialogueCatalog>,
        Res<DialogueRegistry>,
        Res<ShopUnlocks>,
    ),
    (mut loot, mut chest, mut rack, mut station, mut bed): (
        ResMut<LootTarget>,
        ResMut<ActiveChest>,
        ResMut<ActiveRack>,
        ResMut<ActiveCraftingStation>,
        ResMut<ActiveBed>,
    ),
    mut next: ResMut<NextState<GameState>>,
    log: Option<Res<PlayerMenu>>,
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
        let (Ok(player), Ok(candidate)) = (player.single(), targets.get(entity)) else {
            return;
        };
        if !candidate.belongs_to(player.area, &instances)
            || candidate
                .interaction(player.area, &quest, &catalog)
                .is_none_or(|(current, _)| current != target)
        {
            return;
        }
        match target {
            InteractionTarget::Talk => {
                if let Ok((speaker, merchant)) = speakers.get(entity)
                    && let Some(profile) = catalog.profile(speaker.profile)
                {
                    let can_trade =
                        merchant.is_some_and(|merchant| shop_unlocks.is_unlocked(merchant.id()));
                    let context = DialogueContextRef {
                        journal: &quest,
                        inventory: &inventory,
                        can_trade,
                    };
                    let first = profile.first_eligible_topic(
                        &handlers,
                        &context,
                        ranks.rank(AttributeId::Charm),
                    );
                    dialogue.start(entity, speaker, profile, first);
                }
            }
            InteractionTarget::Quest(Target::Core) => {
                if !quest.has_occurred(QuestAction::RecoveredCore)
                    && inventory.add(ItemKind::BeaconCore, 1, &items)
                {
                    quest.record(QuestAction::RecoveredCore);
                    let notice = if quest.expects(QuestAction::InstalledCore) {
                        CORE_RECOVERED_SOLO
                    } else if quest.expects(QuestAction::TalkedToNemi) {
                        CORE_RECOVERED_BEFORE_MEETING
                    } else {
                        CORE_RECOVERED_AFTER_MEETING
                    };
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
            InteractionTarget::Dungeon(_) => commands.trigger(UseDungeonTarget(entity)),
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
                bed.0 = Some(entity);
                next.set(GameState::SleepMenu);
            }
            _ => (),
        }
    }
}

fn finish_pickup(commands: &mut Commands, entity: Entity) {
    commands.entity(entity).despawn();
    commands.trigger(crate::combat_audio::ItemPickedUp);
}

fn install_core(quest: &mut QuestJournal, inventory: &mut Inventory) -> NoticeId {
    if quest.expects(QuestAction::InstalledCore) && inventory.consume_core() {
        quest.record(QuestAction::InstalledCore);
        BEACON_RESTORED
    } else {
        BEACON_SOCKET_EMPTY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{ActorDefeated, ConfirmedHit, Hit},
        content::{ContentId, Locations, NpcId, Recipe, Recipes, test_recipes},
        crafting::{
            BRAISED_WORM_RECIPE, CraftAmount, CraftRequest, Crafted, CraftingPlugin,
            HEALING_POTION_RECIPE, KnownRecipes, METHANE_POUCH_RECIPE,
        },
        experience::{Experience, ExperiencePlugin},
        food::{EatFood, Meal},
        headless_harness::{place_player, step_until, tap_key},
        nemi::{
            self,
            dialogue::{
                CORE_MISSING, CORE_RETURNED, EARLY_CORE_RETURNED, EARLY_CORE_STORED, PROFILE,
                RETURN_BEACON_CORE, register_topics,
            },
        },
        player::CharacterProgress,
        quest::{
            AUDITOR_MEETING, INN_DEBRIEF, LAST_LIGHT, LEARN_TO_COOK, MYCELIUM_GOAL,
            QuestDefinition, QuestPlugin, QuestProgress, QuestStatus, REST_BEFORE_THE_RELAY,
            TOVANS_CRAFTING, TOVANS_MYCELIUM, WALK_THE_LOOP, restore_test_journal,
            test_relay_journal,
        },
        save::RespawnClock,
        storage::{ChestStorage, StoragePlugin},
        test_app::finish_app,
        trading::{BuyFromMerchant, Scrip, TradingPlugin, item_prices},
        ui::storage_ui::{
            StorageAction, StorageRow, StorageSide, StorageUiPlugin, StorageUiState, TransferAmount,
        },
    };
    use bevy::{
        asset::AssetPlugin, input::mouse::AccumulatedMouseScroll, mesh::MeshPlugin,
        state::app::StatesPlugin, time::TimeUpdateStrategy, transform::TransformPlugin,
    };
    use std::time::Duration;
    #[test]
    fn turn_in_requires_and_consumes_the_core() {
        let mut app = test_app();
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        press_interact(&mut app);
        press_key(&mut app, KeyCode::Enter);

        let world = app.world_mut();
        world
            .resource_mut::<QuestJournal>()
            .record(QuestAction::RecoveredCore);
        let mut inventory = world.actor_data_mut::<Inventory>();
        assert!(inventory.add(ItemKind::BeaconCore, 1, crate::content::test_items()));
        let mut chest = ChestStorage::default();
        let supplies = chest.get_mut(ChestId::Supply);
        let key = inventory
            .entries_of(ItemKind::BeaconCore)
            .next()
            .expect("carried Core")
            .key;
        assert!(inventory.transfer_entry(supplies, key, 1));

        press_interact(&mut app);
        press_key(&mut app, KeyCode::Enter);
        assert_nemi_reply(app.world(), CORE_MISSING);
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::ReturnedCore)
        );

        return_stored_core(&mut app, supplies);
    }

    #[test]
    fn an_early_core_in_storage_advances_to_turn_in_on_the_first_meeting() {
        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        world
            .resource_mut::<QuestJournal>()
            .record(QuestAction::RecoveredCore);
        let mut inventory = world.actor_data_mut::<Inventory>();
        assert!(inventory.add(ItemKind::BeaconCore, 1, crate::content::test_items()));
        let mut chest = ChestStorage::default();
        let supplies = chest.get_mut(ChestId::Supply);
        let key = inventory
            .entries_of(ItemKind::BeaconCore)
            .next()
            .expect("carried Core")
            .key;
        assert!(inventory.transfer_entry(supplies, key, 1));

        press_interact(&mut app);
        press_key(&mut app, KeyCode::Enter);
        assert_nemi_reply(app.world(), EARLY_CORE_STORED);
        let journal = app.world().resource::<QuestJournal>();
        assert!(journal.expects(QuestAction::ReturnedCore));
        assert!(!journal.beacon_powered());
        assert_eq!(supplies.count(ItemKind::BeaconCore), 1);

        return_stored_core(&mut app, supplies);
    }

    fn return_stored_core(app: &mut App, supplies: &mut Inventory) {
        let key = supplies
            .entries_of(ItemKind::BeaconCore)
            .next()
            .expect("stored Core")
            .key;
        assert!(supplies.transfer_entry(
            &mut app.world_mut().actor_data_mut::<Inventory>(),
            key,
            1,
        ));
        press_interact(app);
        press_key(app, KeyCode::Enter);
        let world = app.world();
        assert_nemi_reply(world, CORE_RETURNED);
        assert!(world.resource::<QuestJournal>().is_complete(LAST_LIGHT));
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::BeaconCore),
            0
        );
    }

    #[test]
    fn installing_the_core_consumes_it_once_and_requires_the_solo_objective() {
        let mut journal = crate::quest::test_journal();
        let mut inventory = Inventory::default();
        journal.record(QuestAction::TalkedToNemi);
        assert!(inventory.add(ItemKind::BeaconCore, 1, crate::content::test_items()));
        journal.record(QuestAction::RecoveredCore);
        install_core(&mut journal, &mut inventory);
        assert_eq!(inventory.count(ItemKind::BeaconCore), 1);
        journal.record(QuestAction::AttackedNemi);
        install_core(&mut journal, &mut inventory);
        assert!(journal.beacon_powered());
        assert_eq!(inventory.count(ItemKind::BeaconCore), 0);
        assert!(inventory.add(ItemKind::BeaconCore, 1, crate::content::test_items()));
        install_core(&mut journal, &mut inventory);
        assert_eq!(inventory.count(ItemKind::BeaconCore), 1);
    }

    fn test_app() -> App {
        let mut app = interaction_app();
        finish_app(&mut app, 3);
        app
    }

    fn interaction_app() -> App {
        let mut app = App::new();
        app.insert_resource(crate::content::test_items().clone());
        app.insert_resource(
            crate::content::test_placements()
                .stock(crate::content::test_items())
                .expect("starter stock"),
        );
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            TransformPlugin,
            AssetPlugin::default(),
            MeshPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            1.0 / 60.0,
        )))
        .init_state::<GameState>()
        .insert_resource(crate::quest::test_journal())
        .init_resource::<Dialogue>()
        .init_resource::<Keybinds>()
        .init_resource::<PlayerMenu>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<AccumulatedMouseScroll>()
        .add_plugins((
            InteractionPlugin,
            crate::ui::loot_ui::LootUiPlugin,
            crate::ui::dialogue_ui::DialogueUiPlugin,
            StoragePlugin,
            StorageUiPlugin,
        ));
        app.insert_resource(dialogue::test_catalog());
        let registry = &mut app.world_mut().resource_mut::<DialogueRegistry>();
        register_topics(registry);
        crate::crossing::register_topics(registry);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.world_mut()
            .spawn((Player::default(), Transform::default()));
        app
    }
    fn press_interact(app: &mut App) {
        press_key(app, KeyCode::KeyE);
    }

    fn press_key(app: &mut App, key: KeyCode) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        input.press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
    }

    #[test]
    fn bed_requires_the_interact_key_and_clear_reach() {
        let mut app = test_app();
        let bed = app
            .world_mut()
            .spawn((Bed, Transform::from_xyz(0.0, 0.45, -4.0)))
            .id();
        press_interact(&mut app);

        app.world_mut()
            .get_mut::<Transform>(bed)
            .expect("bed position")
            .translation
            .z = -2.0;
        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(3.0, 3.0, 0.2),
                Transform::from_xyz(0.0, 0.0, -1.0),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        press_interact(&mut app);

        app.world_mut().despawn(wall);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((bed, InteractionTarget::Bed))
        );
        press_interact(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::SleepMenu
        );
    }

    #[test]
    fn menu_action_alone_starts_dialogue_but_does_not_collect_pickups_or_loot_corpses() {
        // Talk responds to Menu Action alone (Enter is its default secondary).
        let mut app = test_app();
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        press_key(&mut app, KeyCode::Enter);
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::TalkedToNemi)
        );
        // The Menu Action primary selects the highlighted topic,
        // and advances past the reply back to the topics.
        assert!(app.world().resource::<Dialogue>().text().is_none());
        press_key(&mut app, KeyCode::KeyE);
        assert!(app.world().resource::<Dialogue>().text().is_some());
        press_key(&mut app, KeyCode::KeyE);
        assert!(app.world().resource::<Dialogue>().text().is_none());

        // A ground pickup needs the Interact binding, not Menu Action alone.
        let mut app = test_app();
        let pickup = app
            .world_mut()
            .spawn((
                Pickup {
                    item: ItemKind::Battery,
                    quantity: 2,
                },
                Transform::from_xyz(0.0, 0.0, -1.0),
            ))
            .id();
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            0
        );
        assert!(app.world().get_entity(pickup).is_ok());
        press_interact(&mut app);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            2
        );
        assert!(app.world().get_entity(pickup).is_err());

        // A corpse needs the Interact binding, not Menu Action alone.
        let mut app = test_app();
        app.world_mut().spawn((
            Name::new("Ice worm"),
            Transform::from_xyz(0.0, 0.0, -2.0),
            CorpseLoot::new(ItemKind::WormMeat, Area::Surface),
            Dead,
        ));
        press_key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<LootTarget>().0.is_none());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
        press_interact(&mut app);
        assert!(app.world().resource::<LootTarget>().0.is_some());
    }

    #[test]
    fn reachable_crafting_stations_require_the_interact_key_to_open() {
        for kind in [RecipeStation::CookingPot, RecipeStation::CraftingStation] {
            let mut app = test_app();
            let station = app
                .world_mut()
                .spawn((
                    kind,
                    Transform::from_xyz(0.0, INTERACT_HEIGHT, -(INTERACT_RANGE + 1.0)),
                ))
                .id();
            press_interact(&mut app);
            assert_eq!(app.world().resource::<Nearby>().0, None);
            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Playing
            );

            app.world_mut()
                .get_mut::<Transform>(station)
                .expect("station position")
                .translation
                .z = -INTERACT_RANGE / 2.0;
            press_key(&mut app, KeyCode::Enter);
            assert_eq!(
                app.world().resource::<Nearby>().0,
                Some((station, InteractionTarget::Craft(kind)))
            );
            assert_eq!(app.world().resource::<ActiveCraftingStation>().0, None);
            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Playing
            );

            press_interact(&mut app);
            assert_eq!(
                app.world().resource::<ActiveCraftingStation>().0,
                Some(station)
            );
            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Crafting
            );
        }
    }

    #[test]
    fn the_player_can_collect_the_core_and_turn_it_in_at_the_first_meeting() {
        let mut app = test_app();
        let core = app
            .world_mut()
            .spawn((Target::Core, Transform::from_xyz(0.0, 0.45, -1.0)))
            .id();
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));

        press_interact(&mut app);
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert!(journal.has_occurred(QuestAction::RecoveredCore));
        assert!(journal.expects(QuestAction::TalkedToNemi));
        assert!(!journal.beacon_powered());
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::BeaconCore),
            1
        );
        assert!(world.get_entity(core).is_err());
        assert_eq!(
            world.resource::<Dialogue>().text(),
            Some(
                world
                    .resource::<DialogueCatalog>()
                    .notice_text(CORE_RECOVERED_BEFORE_MEETING)
            )
        );

        press_interact(&mut app);
        assert!(app.world().resource::<Dialogue>().text().is_none());
        press_key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<Dialogue>().is_open());
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::TalkedToNemi)
        );
        press_key(&mut app, KeyCode::Enter);
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert!(journal.has_occurred(QuestAction::TalkedToNemi));
        assert!(journal.is_complete(LAST_LIGHT));
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::BeaconCore),
            0
        );
        assert_nemi_reply(world, EARLY_CORE_RETURNED);
    }

    fn shows_topic(app: &mut App, id: &str) -> bool {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        let label = &nemi_profile(world)
            .topic(id)
            .expect("a checked topic ID must exist in the Nemi profile")
            .label;
        texts.iter(world).any(|text| text.0 == *label)
    }

    fn nemi_profile(world: &World) -> &dialogue::Profile {
        world
            .resource::<DialogueCatalog>()
            .profile(PROFILE)
            .expect("Nemi's profile must be loaded")
    }

    fn assert_nemi_reply(world: &World, reply: dialogue::ReplyId) {
        assert_eq!(
            world.resource::<Dialogue>().text(),
            Some(nemi_profile(world).reply_text(reply))
        );
    }

    #[test]
    fn a_removed_turn_in_choice_does_not_redirect_enter_to_a_different_topic() {
        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        world
            .resource_mut::<QuestJournal>()
            .record(QuestAction::RecoveredCore);
        assert!(world.actor_data_mut::<Inventory>().add(
            ItemKind::BeaconCore,
            1,
            crate::content::test_items()
        ));
        press_interact(&mut app);
        assert!(shows_topic(&mut app, RETURN_BEACON_CORE));

        assert!(app.world_mut().actor_data_mut::<Inventory>().consume_core());
        press_key(&mut app, KeyCode::Enter);
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::TalkedToNemi)
        );
        assert!(app.world().resource::<Dialogue>().text().is_none());
        assert!(!shows_topic(&mut app, RETURN_BEACON_CORE));
        assert!(shows_topic(&mut app, LAST_LIGHT));
        press_key(&mut app, KeyCode::Enter);
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::ReturnedCore)
        );
    }

    #[test]
    fn charm_gated_topic_cannot_be_chosen_below_requirement_and_succeeds_at_or_above() {
        let mut app = test_app();
        let catalog: DialogueCatalog = ron::from_str(
            r#"(profiles: [
            (id: "traveller", name: "Traveller", topics: [
                (id: "persuade", label: "Tell me the truth", min_charm: Some(10), reply: Text("Fine, here is the truth.")),
                (id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps.")),
            ]),
        ])"#,
        )
        .expect("the traveller profile with min_charm must parse");
        let world = app.world_mut();
        world.insert_resource(catalog);
        *world.actor_data_mut::<AttributeRanks>() =
            AttributeRanks::default().with_rank(AttributeId::Charm, 5);
        world.spawn((
            Speaker::new("traveller", Area::Surface, 0.35),
            Transform::from_xyz(0.0, 0.0, -2.0),
        ));
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();

        press_interact(&mut app);
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("route")
        );

        let world = app.world_mut();
        let gated_button = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| {
                (text.0 == "[Charm 10] Tell me the truth").then_some(parent.parent())
            })
            .expect("the gated topic must render with its Charm requirement");
        world.trigger(crate::interaction::pointer_click(
            gated_button,
            window,
            camera,
        ));
        app.update();
        assert!(app.world().resource::<Dialogue>().is_open());
        assert_eq!(app.world().resource::<Dialogue>().text(), None);

        let revision = app.world().resource::<Dialogue>().revision();
        app.world_mut().resource_mut::<DialogueClick>().0 =
            Some((revision, dialogue::Choice::Topic("persuade".into())));
        app.update();
        assert_eq!(app.world().resource::<Dialogue>().text(), None);

        press_key(&mut app, KeyCode::ArrowUp);
        assert_eq!(app.world().resource::<Dialogue>().selected_topic(), None);

        *app.world_mut().actor_data_mut::<AttributeRanks>() =
            AttributeRanks::default().with_rank(AttributeId::Charm, 10);
        app.update();
        let world = app.world_mut();
        let gated_button = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| {
                (text.0 == "[Charm 10] Tell me the truth").then_some(parent.parent())
            })
            .expect("the gated topic must still render at Charm 10");
        world.trigger(crate::interaction::pointer_click(
            gated_button,
            window,
            camera,
        ));
        app.update();
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some("Fine, here is the truth.")
        );
    }

    #[test]
    fn a_catalogue_only_speaker_repeats_replies_through_mouse_and_keyboard() {
        let mut app = test_app();
        let catalog: DialogueCatalog = ron::from_str(
            r#"(profiles: [
            (id: "traveller", name: "Traveller", topics: [
                (id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps.")),
            ]),
        ])"#,
        )
        .expect("the traveller profile must parse");
        let world = app.world_mut();
        world.insert_resource(catalog);
        world.spawn((
            Speaker::new("traveller", Area::Surface, 0.35),
            Transform::from_xyz(0.0, 0.0, -2.0),
        ));
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();

        press_interact(&mut app);
        let world = app.world_mut();
        let button = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| (text.0 == "Ask about the route").then_some(parent.parent()))
            .expect("the authored topic must render as a button");
        app.update();
        let world = app.world_mut();
        assert!(
            world.get_entity(button).is_ok(),
            "an idle topic list must preserve its buttons between mouse press and release"
        );
        world.trigger(crate::interaction::pointer_click(button, window, camera));
        app.update();
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some("Follow the blue lamps.")
        );
        press_interact(&mut app);
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some("Follow the blue lamps.")
        );
        press_interact(&mut app);
        press_key(&mut app, KeyCode::KeyS);
        press_key(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::TalkedToNemi)
        );
    }

    #[test]
    fn an_old_choice_cannot_turn_in_the_core_in_a_new_conversation() {
        let mut app = test_app();
        let world = app.world_mut();
        let speaker = world
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)))
            .id();
        let mut journal = world.resource_mut::<QuestJournal>();
        journal.record(QuestAction::RecoveredCore);
        assert!(world.actor_data_mut::<Inventory>().add(
            ItemKind::BeaconCore,
            1,
            crate::content::test_items()
        ));

        press_interact(&mut app);
        let revision = app.world().resource::<Dialogue>().revision();
        press_key(&mut app, KeyCode::Escape);
        press_interact(&mut app);
        let world = app.world_mut();
        world.resource_mut::<DialogueClick>().0 =
            Some((revision, dialogue::Choice::Topic(RETURN_BEACON_CORE.into())));
        app.update();
        assert!(app.world().resource::<Dialogue>().is_open());
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::TalkedToNemi)
        );

        let world = app.world_mut();
        let revision = world.resource::<Dialogue>().revision();
        world.resource_mut::<DialogueClick>().0 =
            Some((revision, dialogue::Choice::Topic(RETURN_BEACON_CORE.into())));
        world.despawn(speaker);
        app.update();
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::TalkedToNemi)
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::BeaconCore),
            1
        );
    }

    #[test]
    fn each_chest_keeps_its_own_contents_and_does_not_restock_on_reopen() {
        let mut app = test_app();
        let world = app.world_mut();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        let lamp = world
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)))
            .id();
        let gear = world
            .spawn((ChestId::Gear, Transform::from_xyz(0.0, 0.0, -2.0)))
            .id();
        let click = |app: &mut App, action| {
            let world = app.world_mut();
            let button = world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find(|(_, current)| **current == action)
                .expect("storage action")
                .0;
            world.trigger(crate::interaction::pointer_click(button, window, camera));
            world.flush();
        };
        press_interact(&mut app);
        assert_eq!(app.world().resource::<ActiveChest>().0, Some(lamp));
        let item = ItemKind::Battery;
        let key = app
            .world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .entries_of(item)
            .next()
            .expect("lamp chest batteries")
            .key;
        let take = StorageAction::Transfer(
            StorageRow::Entry(StorageSide::Chest, item, key),
            TransferAmount::Stack,
        );
        click(&mut app, take);
        // The old button can still be clicked before the next UI refresh.
        click(&mut app, take);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            2
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::Battery),
            0
        );
        click(&mut app, StorageAction::Close);
        app.update();
        assert_eq!(app.world().resource::<ActiveChest>().0, None);
        press_interact(&mut app);
        let world = app.world_mut();
        assert!(
            !world
                .query::<&StorageAction>()
                .iter(world)
                .any(|action| *action == take)
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            2
        );
        click(&mut app, StorageAction::Close);
        app.update();

        app.world_mut()
            .get_mut::<Transform>(lamp)
            .expect("lamp position")
            .translation
            .z = -4.0;
        press_interact(&mut app);
        assert_eq!(app.world().resource::<ActiveChest>().0, Some(gear));
        let key = app
            .world()
            .actor_data::<Inventory>()
            .entries_of(item)
            .next()
            .expect("backpack batteries")
            .key;
        let store = StorageAction::Transfer(
            StorageRow::Entry(StorageSide::Backpack, item, key),
            TransferAmount::One,
        );
        click(&mut app, store);
        let storage = app.world().resource::<ChestStorage>();
        assert_eq!(storage.get(ChestId::Gear).count(ItemKind::Battery), 1);
        assert_eq!(storage.get(ChestId::Gear).count(ItemKind::FieldHelmet), 1);
        assert_eq!(storage.get(ChestId::Lamp).count(ItemKind::Battery), 0);
    }

    #[test]
    fn chest_rows_keep_identical_items_separate_and_transfer_the_chosen_pistol() {
        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
        let item = ItemKind::ScatterPistol;
        let material = ItemKind::Mycelium;
        let items = crate::content::test_items();
        let mut storage = world.resource_mut::<ChestStorage>();
        let chest = storage.get_mut(ChestId::Lamp);
        assert!(chest.deposit(item, 2, 1, items));
        assert!(chest.add(material, 2, items));
        let loaded = chest
            .entries_of(item)
            .find(|entry| entry.loaded())
            .expect("loaded pistol")
            .key;
        let empty = chest
            .entries_of(item)
            .find(|entry| !entry.loaded())
            .expect("empty pistol")
            .key;
        let stack = chest
            .entries_of(material)
            .next()
            .expect("mycelium stack")
            .key;

        let button = |world: &mut World, row, amount| {
            world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find_map(|(entity, &action)| {
                    (action == StorageAction::Transfer(row, amount)).then_some(entity)
                })
        };
        let click = |world: &mut World, entity| {
            world.trigger(pointer_click(
                entity,
                Entity::PLACEHOLDER,
                Entity::PLACEHOLDER,
            ));
            world.flush();
        };
        let chest_row = |item, key| StorageRow::Entry(StorageSide::Chest, item, key);
        press_interact(&mut app);
        let world = app.world_mut();
        let take_loaded =
            button(world, chest_row(item, loaded), TransferAmount::One).expect("loaded chest row");
        let take_empty =
            button(world, chest_row(item, empty), TransferAmount::One).expect("empty chest row");
        assert_ne!(take_loaded, take_empty);
        assert!(button(world, chest_row(item, loaded), TransferAmount::Stack).is_none());
        assert!(button(world, chest_row(item, empty), TransferAmount::Stack).is_none());
        assert!(button(world, chest_row(material, stack), TransferAmount::Stack).is_some());

        click(world, take_empty);
        click(world, take_empty);
        app.update();
        let world = app.world_mut();
        assert_eq!(
            button(world, chest_row(item, loaded), TransferAmount::One),
            Some(take_loaded)
        );
        assert!(world.get_entity(take_empty).is_err());
        let bag = world.actor_data::<Inventory>();
        assert_eq!(bag.loaded_count(item), 0);
        let key = bag.entries_of(item).next().expect("withdrawn pistol").key;
        let store = button(
            world,
            StorageRow::Entry(StorageSide::Backpack, item, key),
            TransferAmount::One,
        )
        .expect("pistol backpack row");
        click(world, store);
        let chest = world.resource::<ChestStorage>().get(ChestId::Lamp);
        assert_eq!(chest.count(item), 2);
        assert!(
            chest
                .entry(loaded)
                .expect("original loaded pistol")
                .loaded()
        );
        assert!(chest.entry(empty).is_none());
        assert_eq!(chest.entry(stack).expect("untouched stack").quantity(), 2);
    }

    #[test]
    fn weapon_rack_only_accepts_weapons_and_holds_one_per_slot() {
        use crate::storage::{WeaponRack, WeaponRackStorage};

        let mut app = test_app();
        let world = app.world_mut();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        world.spawn((WeaponRack, Transform::from_xyz(0.0, 0.0, -1.0)));
        {
            let mut inventory = world.actor_data_mut::<Inventory>();
            assert!(inventory.add(ItemKind::Battery, 1, crate::content::test_items()));
            assert!(inventory.add(ItemKind::FieldSpear, 1, crate::content::test_items()));
            assert!(inventory.add(ItemKind::Trident, 1, crate::content::test_items()));
            assert!(inventory.add(ItemKind::Shortsword, 1, crate::content::test_items()));
        }
        let click = |app: &mut App, action| {
            let world = app.world_mut();
            let button = world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find(|(_, current)| **current == action)
                .expect("storage action")
                .0;
            world.trigger(crate::interaction::pointer_click(button, window, camera));
            world.flush();
        };
        let store = |app: &App, item| {
            let key = app
                .world()
                .actor_data::<Inventory>()
                .entries_of(item)
                .next()
                .expect("backpack item")
                .key;
            StorageAction::Transfer(
                StorageRow::Entry(StorageSide::Backpack, item, key),
                TransferAmount::One,
            )
        };

        press_interact(&mut app);
        assert!(app.world().resource::<ActiveRack>().0.is_some());
        let battery = store(&app, ItemKind::Battery);
        let spear = store(&app, ItemKind::FieldSpear);
        let trident = store(&app, ItemKind::Trident);
        let sword = store(&app, ItemKind::Shortsword);
        click(&mut app, battery);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            1,
            "a non-weapon must stay in the backpack"
        );
        assert!(
            app.world()
                .resource::<WeaponRackStorage>()
                .slots
                .iter()
                .all(Option::is_none)
        );

        click(&mut app, spear);
        click(&mut app, trident);
        assert_eq!(
            app.world().resource::<WeaponRackStorage>().slots,
            [Some(ItemKind::FieldSpear), Some(ItemKind::Trident)]
        );
        click(&mut app, sword);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Shortsword),
            1,
            "a third weapon must stay in the backpack while both slots are full"
        );

        app.update();
        click(
            &mut app,
            StorageAction::Transfer(
                StorageRow::Rack(0, ItemKind::FieldSpear),
                TransferAmount::One,
            ),
        );
        assert_eq!(
            app.world().resource::<WeaponRackStorage>().slots,
            [None, Some(ItemKind::Trident)]
        );
        click(&mut app, sword);
        assert_eq!(
            app.world().resource::<WeaponRackStorage>().slots,
            [Some(ItemKind::Shortsword), Some(ItemKind::Trident)]
        );
        click(&mut app, StorageAction::Close);
        app.update();
        assert_eq!(app.world().resource::<ActiveRack>().0, None);
    }

    #[test]
    fn storage_keyboard_navigation_moves_between_panes_and_transfers_one() {
        let mut app = test_app();
        let items = crate::content::test_items();
        app.world_mut()
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
        {
            let mut chest = app.world_mut().resource_mut::<ChestStorage>();
            let lamp = chest.get_mut(ChestId::Lamp);
            *lamp = Inventory::default();
            assert!(lamp.add(ItemKind::Mycelium, 2, items));
            assert!(lamp.add(ItemKind::Scrap, 1, items));
        }
        {
            let mut bag = app.world_mut().actor_data_mut::<Inventory>();
            assert!(bag.add(ItemKind::WormMeat, 3, items));
            assert!(bag.add(ItemKind::FieldSpear, 1, items));
        }
        let rows = |inventory: &Inventory, side: StorageSide| {
            inventory
                .entries()
                .map(|entry| StorageRow::Entry(side, entry.item, entry.key))
                .collect::<Vec<_>>()
        };
        let chest_rows = |app: &App| {
            rows(
                app.world().resource::<ChestStorage>().get(ChestId::Lamp),
                StorageSide::Chest,
            )
        };
        let backpack_rows =
            |app: &App| rows(app.world().actor_data::<Inventory>(), StorageSide::Backpack);
        let selected = |app: &App| app.world().resource::<StorageUiState>().selected();

        press_interact(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Storage
        );
        let chest = chest_rows(&app);
        assert_eq!(chest.len(), 2);
        // Opening focuses the first container row.
        assert_eq!(selected(&app), Some(chest[0]));

        press_key(&mut app, KeyCode::KeyS);
        assert_eq!(selected(&app), Some(chest[1]));
        // Movement wraps at both ends of the container list.
        press_key(&mut app, KeyCode::KeyS);
        assert_eq!(selected(&app), Some(chest[0]));
        press_key(&mut app, KeyCode::KeyW);
        assert_eq!(selected(&app), Some(chest[1]));

        // Menu Action takes one from the focused container row; its last
        // unit leaves focus on the row that took its place.
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::Scrap),
            0
        );
        assert_eq!(
            app.world().actor_data::<Inventory>().count(ItemKind::Scrap),
            1
        );
        let chest = chest_rows(&app);
        assert_eq!(selected(&app), Some(chest[0]));

        // A stack row keeps focus while units remain.
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::Mycelium),
            1
        );
        assert_eq!(selected(&app), Some(chest[0]));

        // Left moves to the backpack's first row, right back to the chest.
        press_key(&mut app, KeyCode::KeyA);
        assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
        press_key(&mut app, KeyCode::KeyD);
        assert_eq!(selected(&app), Some(chest[0]));

        // Taking the container's last item falls back to the backpack,
        // where Menu Action stores one of the focused row back.
        press_key(&mut app, KeyCode::Enter);
        assert!(chest_rows(&app).is_empty());
        assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
        let stored = selected(&app).expect("focused backpack row").item();
        let carried = app.world().actor_data::<Inventory>().count(stored);
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(stored),
            carried - 1
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(stored),
            1
        );
        assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
    }

    #[test]
    fn storage_hover_and_click_focus_the_row_without_overriding_keyboard_selection() {
        let mut app = test_app();
        let items = crate::content::test_items();
        app.world_mut()
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
        {
            let mut chest = app.world_mut().resource_mut::<ChestStorage>();
            let lamp = chest.get_mut(ChestId::Lamp);
            *lamp = Inventory::default();
            assert!(lamp.add(ItemKind::Mycelium, 2, items));
            assert!(lamp.add(ItemKind::Scrap, 1, items));
        }
        {
            let mut bag = app.world_mut().actor_data_mut::<Inventory>();
            assert!(bag.add(ItemKind::WormMeat, 3, items));
        }
        let chest_row = |app: &App, index: usize| {
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .entries()
                .nth(index)
                .map(|entry| StorageRow::Entry(StorageSide::Chest, entry.item, entry.key))
                .expect("chest row")
        };
        let selected = |app: &App| app.world().resource::<StorageUiState>().selected();
        let button = |app: &mut App, row: StorageRow, amount: TransferAmount| {
            let world = app.world_mut();
            world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find_map(|(entity, &action)| {
                    (action == StorageAction::Transfer(row, amount)).then_some(entity)
                })
                .expect("storage button")
        };

        press_interact(&mut app);
        let second = chest_row(&app, 1);
        let second_button = button(&mut app, second, TransferAmount::One);
        app.world_mut()
            .entity_mut(second_button)
            .insert(bevy::picking::hover::PickingInteraction::Hovered);
        app.update();
        assert_eq!(selected(&app), Some(second));

        // Moving with the keyboard wraps to the first row and a stationary
        // pointer over the second row does not steal the focus back.
        press_key(&mut app, KeyCode::KeyW);
        assert_eq!(selected(&app), Some(chest_row(&app, 0)));

        // Clicking a backpack row focuses it and stores one.
        let backpack_row = {
            let bag = app.world().actor_data::<Inventory>();
            let entry = bag.entries().next().expect("backpack row");
            StorageRow::Entry(StorageSide::Backpack, entry.item, entry.key)
        };
        let store_button = button(&mut app, backpack_row, TransferAmount::One);
        app.world_mut().trigger(pointer_click(
            store_button,
            Entity::PLACEHOLDER,
            Entity::PLACEHOLDER,
        ));
        app.update();
        assert_eq!(selected(&app), Some(backpack_row));
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            2
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::WormMeat),
            1
        );
    }

    #[test]
    fn storage_hover_does_not_steal_focus_when_the_hovered_row_leaves_the_list() {
        let mut app = test_app();
        let items = crate::content::test_items();
        app.world_mut()
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
        {
            let mut chest = app.world_mut().resource_mut::<ChestStorage>();
            let lamp = chest.get_mut(ChestId::Lamp);
            *lamp = Inventory::default();
            assert!(lamp.add(ItemKind::Mycelium, 2, items));
            assert!(lamp.add(ItemKind::Scrap, 1, items));
            assert!(lamp.add(ItemKind::MethanePouch, 1, items));
        }
        let chest_row = |app: &App, index: usize| {
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .entries()
                .nth(index)
                .map(|entry| StorageRow::Entry(StorageSide::Chest, entry.item, entry.key))
                .expect("chest row")
        };
        let selected = |app: &App| app.world().resource::<StorageUiState>().selected();
        let button = |app: &mut App, row: StorageRow| {
            let world = app.world_mut();
            world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find_map(|(entity, &action)| {
                    (action == StorageAction::Transfer(row, TransferAmount::One)).then_some(entity)
                })
                .expect("storage button")
        };

        press_interact(&mut app);
        let first = chest_row(&app, 0);
        let second = chest_row(&app, 1);
        let third = chest_row(&app, 2);
        let second_button = button(&mut app, second);
        app.world_mut()
            .entity_mut(second_button)
            .insert(bevy::picking::hover::PickingInteraction::Hovered);
        app.update();
        assert_eq!(selected(&app), Some(second));

        // The hovered row leaves the container and the first row's button
        // is the one under the stationary pointer now. Reconciliation
        // lands focus on the row taking the second row's place, and the
        // row under the pointer must not steal it.
        let second_key = {
            let chest = app.world().resource::<ChestStorage>();
            chest
                .get(ChestId::Lamp)
                .entries_of(ItemKind::Scrap)
                .next()
                .expect("scrap row")
                .key
        };
        app.world_mut()
            .resource_mut::<ChestStorage>()
            .get_mut(ChestId::Lamp)
            .take_entry(second_key, 1)
            .expect("scrap entry");
        let first_button = button(&mut app, first);
        app.world_mut()
            .entity_mut(first_button)
            .insert(bevy::picking::hover::PickingInteraction::Hovered);
        app.update();
        app.update();
        assert_eq!(selected(&app), Some(third));
    }

    #[test]
    fn corpse_selection_checks_sight_and_reach_and_looting_rejects_the_wrong_area() {
        let mut app = test_app();
        let corpse = app
            .world_mut()
            .spawn((
                Name::new("Ice worm"),
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot::new(ItemKind::WormMeat, Area::Surface),
            ))
            .id();

        press_interact(&mut app);
        assert!(app.world().resource::<Nearby>().0.is_none());

        app.world_mut().entity_mut(corpse).insert(Dead);
        app.world_mut()
            .get_mut::<CorpseLoot>(corpse)
            .expect("loot")
            .area = Area::OldRelay;
        press_interact(&mut app);
        assert!(app.world().resource::<LootTarget>().0.is_none());

        app.world_mut()
            .get_mut::<CorpseLoot>(corpse)
            .expect("loot")
            .area = Area::Surface;
        app.world_mut()
            .get_mut::<Transform>(corpse)
            .expect("position")
            .translation
            .z = -4.0;
        press_interact(&mut app);
        assert!(app.world().resource::<Nearby>().0.is_none());

        app.world_mut()
            .get_mut::<Transform>(corpse)
            .expect("position")
            .translation
            .z = -2.0;
        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(3.0, 3.0, 0.2),
                Transform::from_xyz(0.0, 0.0, -1.0),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        press_interact(&mut app);
        assert!(app.world().resource::<Nearby>().0.is_none());

        app.world_mut().despawn(wall);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((corpse, InteractionTarget::Corpse))
        );
    }

    #[test]
    fn loot_panel_transfers_each_corpse_stack_once_and_keeps_the_body() {
        use crate::{interaction::pointer_click, ui::loot_ui::LootAction};

        let mut app = test_app();
        let window = app.world_mut().spawn_empty().id();
        let camera = app.world_mut().spawn_empty().id();
        let click = |app: &mut App, action| {
            let world = app.world_mut();
            let button = world
                .query::<(Entity, &LootAction)>()
                .iter(world)
                .find(|(_, current)| **current == action)
                .expect("loot action")
                .0;
            world.trigger(pointer_click(button, window, camera));
        };
        for item in [ItemKind::WormMeat, ItemKind::RoachMeat, ItemKind::Mycelium] {
            let corpse = app
                .world_mut()
                .spawn((
                    Dead,
                    Name::new(crate::content::test_items()[item].name().to_owned()),
                    Transform::from_xyz(0.0, 0.0, -2.0),
                    CorpseLoot::new(item, Area::Surface),
                ))
                .id();

            press_interact(&mut app);
            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Looting
            );
            click(&mut app, LootAction::Close);
            app.update();
            assert_eq!(app.world().actor_data::<Inventory>().count(item), 0);

            press_interact(&mut app);
            // A full stack must leave the loot available for a later attempt.
            assert!(app.world_mut().actor_data_mut::<Inventory>().add(
                item,
                u32::MAX,
                crate::content::test_items()
            ));
            click(&mut app, LootAction::Take(0));
            assert!(
                !app.world()
                    .get::<CorpseLoot>(corpse)
                    .expect("loot")
                    .is_empty()
            );
            assert!(
                app.world_mut()
                    .actor_data_mut::<Inventory>()
                    .remove(item, u32::MAX)
            );

            click(&mut app, LootAction::Take(0));
            assert_eq!(app.world().actor_data::<Inventory>().count(item), 1);
            assert!(
                app.world()
                    .get::<CorpseLoot>(corpse)
                    .expect("corpse remains")
                    .is_empty()
            );
            click(&mut app, LootAction::Close);
            app.update();
            press_interact(&mut app);
            assert!(app.world().resource::<Nearby>().0.is_none());
            assert_eq!(app.world().actor_data::<Inventory>().count(item), 1);
        }
    }

    #[test]
    fn multi_stack_corpse_stays_lootable_until_last_stack_starts_fade() {
        use crate::{
            combat::LootedCorpseFade, interaction::pointer_click, ui::loot_ui::LootAction,
        };

        let mut app = test_app();
        let window = app.world_mut().spawn_empty().id();
        let camera = app.world_mut().spawn_empty().id();
        let click = |app: &mut App, action| {
            let world = app.world_mut();
            let button = world
                .query::<(Entity, &LootAction)>()
                .iter(world)
                .find(|(_, current)| **current == action)
                .expect("loot action")
                .0;
            world.trigger(pointer_click(button, window, camera));
        };

        let empty_corpse = app
            .world_mut()
            .spawn((
                Dead,
                Name::new("Empty corpse"),
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot::empty(Area::Surface),
            ))
            .id();
        app.update();
        assert!(
            app.world().resource::<Nearby>().0.is_none(),
            "zero-stack corpse must not offer an interaction prompt"
        );
        app.world_mut().despawn(empty_corpse);

        let corpse = app
            .world_mut()
            .spawn((
                Dead,
                Name::new("Multi-stack corpse"),
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot {
                    stacks: vec![
                        Pickup {
                            item: ItemKind::WormMeat,
                            quantity: 2,
                        },
                        Pickup {
                            item: ItemKind::RoachMeat,
                            quantity: 1,
                        },
                    ],
                    area: Area::Surface,
                },
            ))
            .id();

        press_interact(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );
        click(&mut app, LootAction::Take(0));
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            2
        );
        assert!(
            app.world().get::<LootedCorpseFade>(corpse).is_none(),
            "corpse with remaining loot must not start fading"
        );
        click(&mut app, LootAction::Close);
        app.update();

        press_interact(&mut app);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((corpse, InteractionTarget::Corpse)),
            "closing with remaining loot must leave the corpse lootable"
        );
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );
        click(&mut app, LootAction::Take(0));
        app.world_mut().flush();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::RoachMeat),
            1
        );
        assert!(
            app.world()
                .get::<CorpseLoot>(corpse)
                .expect("corpse remains")
                .is_empty()
        );
        assert!(
            app.world().get::<LootedCorpseFade>(corpse).is_some(),
            "taking the last stack must start the fade"
        );
        click(&mut app, LootAction::Close);
        app.update();
        assert!(app.world().resource::<Nearby>().0.is_none());
    }

    #[test]
    fn dead_tovan_leaves_no_interaction_or_trade_before_or_after_unlock() {
        use crate::content::NpcId;
        use crate::quest::{TOVANS_MYCELIUM, test_relay_journal};

        let mut app = test_app();
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record(QuestAction::ReportedArchiveHushcap);
        journal.record(QuestAction::DefeatedFiveCavernHushcaps);
        journal.record(QuestAction::CaravanArrived);
        app.insert_resource(journal);
        let world = app.world_mut();
        for id in NpcId::CARAVAN.into_iter().filter(|id| *id != NpcId::Tovan) {
            world.spawn((id, Dead));
        }
        world.spawn((
            NpcId::Tovan,
            Speaker::new(NpcId::Tovan.key(), Area::Surface, 1.0),
            crate::crossing::tovan_merchant(),
            Dead,
            Transform::from_xyz(0.0, 0.0, -1.0),
        ));
        assert!(world.actor_data_mut::<Inventory>().add(
            ItemKind::Mycelium,
            5,
            crate::content::test_items()
        ));
        app.update();
        assert!(app.world().resource::<Nearby>().0.is_none());
        press_interact(&mut app);
        assert!(app.world().resource::<Dialogue>().text().is_none());
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .is_complete(TOVANS_MYCELIUM)
        );

        app.world_mut().resource_mut::<ShopUnlocks>().tovan = true;
        press_interact(&mut app);
        assert!(app.world().resource::<Nearby>().0.is_none());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
    }

    #[test]
    fn living_tovan_unlocks_trade_after_buying_five_samples() {
        let mut app = test_app();
        let tovan = setup_tovan_tutorial(app.world_mut());
        app.update();

        // Speak to Tovan -> first eligible topic is show_mycelium (Trade is locked).
        press_interact(&mut app);
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("show_mycelium")
        );
        press_key(&mut app, KeyCode::Enter);
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(TOVANS_MYCELIUM)
        );
        assert!(app.world().resource::<ShopUnlocks>().tovan);
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("show_mycelium")
        );

        // Advance past the reply back to topics -> Trade is now first eligible topic.
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("trade")
        );

        // Activate Trade -> closes dialogue, sets ActiveMerchant, enters GameState::Trading.
        press_key(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert_eq!(app.world().resource::<ActiveMerchant>().0, Some(tovan));
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Trading
        );
    }

    fn crafting_quest_app() -> (App, Entity) {
        let mut app = interaction_app();
        app.insert_resource(test_recipes().clone())
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<RespawnClock>()
            .add_message::<ActorDefeated>()
            .add_message::<ConfirmedHit>()
            .add_plugins((QuestPlugin, ExperiencePlugin, CraftingPlugin, TradingPlugin));
        let tovan = setup_tovan_tutorial(app.world_mut());
        finish_app(&mut app, 3);
        (app, tovan)
    }

    fn setup_tovan_tutorial(world: &mut World) -> Entity {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record(QuestAction::ReportedArchiveHushcap);
        journal.record(QuestAction::DefeatedFiveCavernHushcaps);
        journal.record(QuestAction::CaravanArrived);
        journal.take_completion_xp();
        world.insert_resource(journal);
        assert!(world.actor_data_mut::<Inventory>().add(
            ItemKind::Mycelium,
            MYCELIUM_GOAL,
            crate::content::test_items()
        ));
        world
            .spawn((
                NpcId::Tovan,
                Speaker::new(NpcId::Tovan.key(), Area::Surface, 1.0),
                crate::crossing::tovan_merchant(),
                Transform::from_xyz(0.0, 0.0, -1.0),
            ))
            .id()
    }

    fn choose_topic(app: &mut App, id: &str) {
        let revision = app.world().resource::<Dialogue>().revision();
        app.world_mut().resource_mut::<DialogueClick>().0 =
            Some((revision, dialogue::Choice::Topic(id.into())));
        app.update();
    }

    fn crafting_entry(app: &App) -> (&QuestDefinition, &QuestProgress) {
        app.world()
            .resource::<QuestJournal>()
            .entries()
            .find(|(quest, _)| quest.id == TOVANS_CRAFTING)
            .expect("accepted crafting quest")
    }

    fn leave_modal(app: &mut App) {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
    }

    fn buy_pouches(app: &mut App, tovan: Entity, quantity: u32) {
        let world = app.world_mut();
        let item = ItemKind::MethanePouch;
        let price = item_prices(
            world.resource::<crate::content::Items>(),
            item,
            *world.actor_data::<crate::attributes::PriceMultiplier>(),
        )
        .expect("pouches are tradable")
        .buy;
        world.actor_data_mut::<Scrip>().0 += price * u64::from(quantity);
        world.trigger(BuyFromMerchant {
            merchant: tovan,
            item,
            quantity,
        });
        assert_eq!(world.actor_data::<Inventory>().count(item), quantity);
    }

    fn use_workshop_station(app: &mut App, recipe: &Recipe, runs: u32) {
        let world = app.world_mut();
        let station_x = INTERACT_RANGE + 1.0;
        world.spawn((
            recipe.station,
            Transform::from_xyz(station_x, INTERACT_HEIGHT, -1.0),
        ));
        world.actor_data_mut::<Transform>().translation.x = station_x;
        for ingredient in &recipe.ingredients {
            assert!(world.actor_data_mut::<Inventory>().add(
                ingredient.item,
                ingredient.quantity * runs,
                crate::content::test_items()
            ));
        }
        press_interact(app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Crafting
        );
    }

    fn craft_potions(app: &mut App, amount: CraftAmount) {
        app.world_mut().trigger(CraftRequest {
            recipe: HEALING_POTION_RECIPE,
            amount,
        });
        app.world_mut().flush();
    }

    #[test]
    fn tovan_teaches_crafting_and_rewards_crafted_potions_once_at_turn_in() {
        let (mut app, tovan) = crafting_quest_app();
        press_interact(&mut app);
        choose_topic(&mut app, "learn_crafting");
        assert!(
            !app.world()
                .actor_data::<KnownRecipes>()
                .knows(HEALING_POTION_RECIPE)
        );
        assert!(
            !app.world()
                .actor_data::<KnownRecipes>()
                .knows(METHANE_POUCH_RECIPE)
        );
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(TOVANS_CRAFTING),
            None
        );

        press_key(&mut app, KeyCode::Enter); // Sell the samples.
        press_key(&mut app, KeyCode::Enter); // Continue to topics.
        assert!(app.world().resource::<ShopUnlocks>().tovan);
        choose_topic(&mut app, "learn_crafting");
        assert!(
            app.world()
                .actor_data::<KnownRecipes>()
                .knows(HEALING_POTION_RECIPE)
        );
        assert!(
            !app.world()
                .actor_data::<KnownRecipes>()
                .knows(METHANE_POUCH_RECIPE)
        );
        let (quest, _) = crafting_entry(&app);
        let (item, goal) = quest.objectives[0].craft_goal().expect("craft goal");
        assert_eq!(item, ItemKind::HealingPotion);
        let reward = u64::from(quest.completion_xp);
        let mut expected_xp = *app.world().actor_data::<Experience>();
        let mut expected_progress = *app.world().actor_data::<CharacterProgress>();
        press_key(&mut app, KeyCode::Enter);
        choose_topic(&mut app, "report_crafting");
        assert_eq!(crafting_entry(&app).1.status(), QuestStatus::Active);
        choose_topic(&mut app, "trade");
        app.update();
        assert_eq!(app.world().resource::<ActiveMerchant>().0, Some(tovan));
        buy_pouches(&mut app, tovan, goal);
        let (_, progress) = crafting_entry(&app);
        assert_eq!(progress.crafted, 0);
        assert!(progress.completed.is_empty());
        let gained_potions = 1;
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::HealingPotion,
            gained_potions,
            crate::content::test_items()
        ));
        assert_eq!(crafting_entry(&app).1.crafted, 0);
        leave_modal(&mut app);

        let recipe = test_recipes()
            .get(HEALING_POTION_RECIPE)
            .expect("healing potion recipe");
        let runs = goal.div_ceil(recipe.output.quantity);
        assert!(
            runs > 1,
            "the lesson should exercise a partly completed craft goal"
        );
        use_workshop_station(&mut app, recipe, runs);
        craft_potions(&mut app, CraftAmount::One);
        assert_eq!(crafting_entry(&app).1.crafted, recipe.output.quantity);
        let snapshot = app.world().resource::<QuestJournal>().snapshot();
        let decoded = bitcode::decode(&bitcode::encode(&snapshot)).expect("saved quest journal");
        app.insert_resource(restore_test_journal(&decoded));
        assert_eq!(crafting_entry(&app).1.crafted, recipe.output.quantity);
        craft_potions(&mut app, CraftAmount::All);
        assert!(!crafting_entry(&app).1.completed.is_empty());
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::HealingPotion),
            gained_potions + runs * recipe.output.quantity
        );
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::ReportedTovanCrafting)
        );
        leave_modal(&mut app);

        app.world_mut().actor_data_mut::<Transform>().translation.x = 0.0;
        assert_eq!(*app.world().actor_data::<Experience>(), expected_xp);
        assert_eq!(
            *app.world().actor_data::<CharacterProgress>(),
            expected_progress
        );
        expected_xp.gain(reward, &mut expected_progress);
        press_interact(&mut app);
        choose_topic(&mut app, "report_crafting");
        assert_eq!(crafting_entry(&app).1.status(), QuestStatus::Completed);
        assert_eq!(*app.world().actor_data::<Experience>(), expected_xp);
        press_key(&mut app, KeyCode::Enter);
        choose_topic(&mut app, "report_crafting");
        assert_eq!(*app.world().actor_data::<Experience>(), expected_xp);
        assert_eq!(
            *app.world().actor_data::<CharacterProgress>(),
            expected_progress
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::HealingPotion),
            gained_potions + runs * recipe.output.quantity
        );
    }

    #[test]
    fn orla_teaches_cooking_and_rewards_the_meal_once_after_sleep_and_report() {
        let mut app = crate::headless::playing_game();
        let recipe = app
            .world()
            .resource::<Recipes>()
            .get(BRAISED_WORM_RECIPE)
            .expect("shipped braised worm recipe")
            .clone();
        let item = recipe.output.item;
        let world = app.world_mut();
        let origin = world.actor_data::<Transform>().translation + Vec3::Y * INTERACT_HEIGHT;
        let orla = world
            .spawn((
                NpcId::Orla,
                Speaker::new(NpcId::Orla.key(), Area::Surface, 0.0),
                Transform::from_translation(origin + Vec3::X * 0.3),
            ))
            .id();
        crate::world::own_in_area(&mut world.commands(), orla, Area::Surface);
        world.flush();
        tap_key(&mut app, KeyCode::KeyE, "e");
        assert!(app.world().resource::<Dialogue>().is_open());
        choose_topic(&mut app, "learn_cooking");
        assert_eq!(
            app.world().resource::<QuestJournal>().status(LEARN_TO_COOK),
            None
        );
        assert!(!app.world().actor_data::<KnownRecipes>().knows(recipe.id));

        complete_crafting_prerequisite(&mut app);
        choose_topic(&mut app, "learn_cooking");
        assert!(app.world().actor_data::<KnownRecipes>().knows(recipe.id));
        tap_key(&mut app, KeyCode::Enter, "");
        choose_topic(&mut app, "learn_cooking");
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("home")
        );
        choose_topic(&mut app, "report_cooking");
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .has_occurred(QuestAction::ReportedOrlaCooking)
        );
        app.world_mut().resource_mut::<Dialogue>().clear();

        let mut xp = *app.world().actor_data::<Experience>();
        let mut progress = *app.world().actor_data::<CharacterProgress>();
        let before_eating = cook_braised_worm(&mut app, &recipe);

        stock_cooking_inventory(&mut app, ItemKind::Tuber, 1);
        eat_cooking_item(&mut app, ItemKind::Tuber);
        assert!(app.world().actor_data::<Meal>().has_eaten());
        eat_cooking_item(&mut app, item);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(item),
            before_eating
        );
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::AteBraisedWorm)
        );
        sleep_during_cooking_lesson(&mut app);
        assert!(!app.world().actor_data::<Meal>().has_eaten());
        // The sleep also completes Rest Before the Relay, whose prerequisite
        // relay journal has a lit beacon; account for its live XP award.
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(REST_BEFORE_THE_RELAY)
        );
        let rest_reward = app
            .world()
            .resource::<QuestJournal>()
            .completion_reward(REST_BEFORE_THE_RELAY)
            .expect("rest quest XP reward");
        xp.gain(rest_reward, &mut progress);
        eat_cooking_item(&mut app, item);
        eat_cooking_item(&mut app, item);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(item),
            before_eating - 1
        );
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::ReportedOrlaCooking)
        );

        let world = app.world();
        assert_eq!(*world.actor_data::<Experience>(), xp);
        let reward = world
            .resource::<QuestJournal>()
            .completion_reward(LEARN_TO_COOK)
            .expect("Orla's catalog XP reward");
        xp.gain(reward, &mut progress);
        tap_key(&mut app, KeyCode::KeyE, "e");
        choose_topic(&mut app, "report_cooking");
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(LEARN_TO_COOK)
        );
        assert_eq!(*app.world().actor_data::<Experience>(), xp);
        tap_key(&mut app, KeyCode::Enter, "");
        choose_topic(&mut app, "report_cooking");
        assert_eq!(*app.world().actor_data::<Experience>(), xp);
        assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(item),
            before_eating - 1
        );
    }

    fn catalog_location(app: &App, id: &str) -> (Vec3, u64) {
        let location = app
            .world()
            .resource::<Locations>()
            .locations
            .iter()
            .find(|location| location.id == ContentId::new(id))
            .unwrap_or_else(|| panic!("shipped {id} location"));
        (Vec3::from_array(location.position), u64::from(location.xp))
    }

    fn walk_entry_completed(app: &App) -> Vec<usize> {
        app.world()
            .resource::<QuestJournal>()
            .entries()
            .find(|(quest, _)| quest.id == WALK_THE_LOOP)
            .expect("accepted walk")
            .1
            .completed
            .clone()
    }

    #[test]
    fn isera_sends_the_player_around_the_loop_and_rewards_the_report_once() {
        let mut app = crate::headless::playing_game();
        let home = app.world().actor_data::<Transform>().translation;
        let spawn_speaker = |app: &mut App, npc: NpcId| {
            let world = app.world_mut();
            let entity = world
                .spawn((
                    npc,
                    Speaker::new(npc.key(), Area::Surface, 0.0),
                    Transform::from_translation(home + Vec3::Y * INTERACT_HEIGHT + Vec3::X * 0.3),
                ))
                .id();
            crate::world::own_in_area(&mut world.commands(), entity, Area::Surface);
            world.flush();
            entity
        };
        let isera = spawn_speaker(&mut app, NpcId::Isera);

        // Before the caravan parks the walk is not offered.
        tap_key(&mut app, KeyCode::KeyE, "e");
        choose_topic(&mut app, "walk_the_loop");
        assert_eq!(
            app.world().resource::<QuestJournal>().status(WALK_THE_LOOP),
            None
        );
        app.world_mut().resource_mut::<Dialogue>().clear();

        // Discovering the crossing before the quest starts still records it.
        let (crossing, _) = catalog_location(&app, "crossing");
        place_player(
            &mut app,
            crossing + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
        );
        {
            let journal = app.world().resource::<QuestJournal>();
            assert!(journal.has_occurred(QuestAction::DiscoveredCrossing));
            assert_eq!(journal.status(WALK_THE_LOOP), None);
        }

        app.world_mut()
            .resource_mut::<QuestJournal>()
            .record(QuestAction::CaravanArrived);
        place_player(&mut app, home);
        tap_key(&mut app, KeyCode::KeyE, "e");
        choose_topic(&mut app, "walk_the_loop");
        assert_eq!(
            app.world().resource::<QuestJournal>().status(WALK_THE_LOOP),
            Some(QuestStatus::Active)
        );
        assert_eq!(walk_entry_completed(&app), [0]);
        tap_key(&mut app, KeyCode::Enter, "");
        choose_topic(&mut app, "report_walk_the_loop");
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .has_occurred(QuestAction::ReportedIseraWalk)
        );
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .is_complete(WALK_THE_LOOP)
        );
        app.world_mut().resource_mut::<Dialogue>().clear();

        // Standing the overlook pays its discovery XP and fires the notice once.
        let (overlook, overlook_xp) = catalog_location(&app, "overlook");
        let mut xp = *app.world().actor_data::<Experience>();
        let mut progress = *app.world().actor_data::<CharacterProgress>();
        xp.gain(overlook_xp, &mut progress);
        place_player(
            &mut app,
            overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
        );
        {
            let world = app.world();
            let journal = world.resource::<QuestJournal>();
            assert!(journal.has_occurred(QuestAction::DiscoveredOverlook));
            assert!(journal.expects(QuestAction::ReportedIseraWalk));
            assert_eq!(*world.actor_data::<Experience>(), xp);
            assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
            assert!(
                world
                    .resource::<Dialogue>()
                    .text()
                    .is_some_and(|text| text.contains("FOOTSTEPS AHEAD")),
                "overlook notice must fire on first standing it"
            );
        }
        tap_key(&mut app, KeyCode::Enter, "");
        assert!(
            app.world()
                .resource::<Dialogue>()
                .text()
                .is_some_and(|text| text.starts_with("BEHIND YOU")),
            "the figure notice must follow the scare notice"
        );
        tap_key(&mut app, KeyCode::Enter, "");
        step_until(&mut app, 20, |world| {
            !world.resource::<Dialogue>().is_open()
        });
        app.update();
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert_eq!(*app.world().actor_data::<Experience>(), xp);

        // Nemi frames the echoes once the overlook has been stood.
        app.world_mut().despawn(isera);
        let nemi = spawn_speaker(&mut app, NpcId::Nemi);
        place_player(&mut app, home);
        tap_key(&mut app, KeyCode::KeyE, "e");
        choose_topic(&mut app, "footsteps_ahead");
        assert!(
            app.world()
                .resource::<Dialogue>()
                .text()
                .is_some_and(|text| text.contains("returns what it hears"))
        );
        app.world_mut().resource_mut::<Dialogue>().clear();
        app.world_mut().despawn(nemi);
        let _isera = spawn_speaker(&mut app, NpcId::Isera);

        // Reporting completes the walk and pays the catalog reward once.
        let reward = app
            .world()
            .resource::<QuestJournal>()
            .completion_reward(WALK_THE_LOOP)
            .expect("walk catalog reward");
        xp.gain(reward, &mut progress);
        place_player(&mut app, home);
        tap_key(&mut app, KeyCode::KeyE, "e");
        choose_topic(&mut app, "report_walk_the_loop");
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(WALK_THE_LOOP)
        );
        assert_eq!(*app.world().actor_data::<Experience>(), xp);
        assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
        tap_key(&mut app, KeyCode::Enter, "");
        choose_topic(&mut app, "report_walk_the_loop");
        app.update();
        assert_eq!(*app.world().actor_data::<Experience>(), xp);
        assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    }

    fn auditor_in(app: &mut App) -> (Entity, Vec3) {
        let mut query = app
            .world_mut()
            .query::<(Entity, &NpcId, &Speaker, &Transform)>();
        query
            .iter(app.world())
            .find_map(|(entity, id, speaker, transform)| {
                (*id == NpcId::Auditor && speaker.profile == NpcId::Auditor.key())
                    .then_some((entity, transform.translation))
            })
            .expect("the shipped world stations the auditor with a speaker profile")
    }

    #[test]
    fn the_auditor_meets_the_player_on_the_overlook_after_the_scare_notice() {
        let mut app = crate::headless::playing_game();
        let (_auditor, post) = auditor_in(&mut app);
        assert!(
            post.xz()
                .distance(crate::crossing::OVERLOOK_AUDITOR_POST.xz())
                < 0.01,
            "auditor post: {post}"
        );
        assert!(
            (post.y - crate::crossing::OVERLOOK_AUDITOR_POST.y).abs() < 0.25,
            "auditor grounded on the terrace, not above it: {post}"
        );
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(AUDITOR_MEETING),
            None
        );

        // Standing the overlook starts the meeting after the scare notice,
        // and the figure behind the player is a second, queued notice.
        let (overlook, overlook_xp) = catalog_location(&app, "overlook");
        let mut xp = *app.world().actor_data::<Experience>();
        let mut progress = *app.world().actor_data::<CharacterProgress>();
        xp.gain(overlook_xp, &mut progress);
        place_player(
            &mut app,
            overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
        );
        {
            let world = app.world();
            let journal = world.resource::<QuestJournal>();
            assert!(journal.has_occurred(QuestAction::DiscoveredOverlook));
            assert_eq!(journal.status(AUDITOR_MEETING), Some(QuestStatus::Active));
            assert!(journal.expects(QuestAction::SpokeToAuditor));
            assert_eq!(*world.actor_data::<Experience>(), xp);
            assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
            assert!(
                world
                    .resource::<Dialogue>()
                    .text()
                    .is_some_and(|text| text.starts_with("FOOTSTEPS AHEAD")),
                "the scare notice fires first"
            );
        }
        tap_key(&mut app, KeyCode::Enter, "");
        assert!(
            app.world()
                .resource::<Dialogue>()
                .text()
                .is_some_and(|text| text.starts_with("BEHIND YOU")),
            "the figure notice follows the scare notice"
        );
        tap_key(&mut app, KeyCode::Enter, "");
        step_until(&mut app, 20, |world| {
            !world.resource::<Dialogue>().is_open()
        });
        // Nothing auto-opens: the player must initiate the conversation.
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(AUDITOR_MEETING),
            Some(QuestStatus::Active)
        );

        // Speaking with the auditor completes the meeting for the catalog XP, once.
        let reward = app
            .world()
            .resource::<QuestJournal>()
            .completion_reward(AUDITOR_MEETING)
            .expect("auditor meeting catalog reward");
        xp.gain(reward, &mut progress);
        let (_, post) = auditor_in(&mut app);
        place_player(
            &mut app,
            post + Vec3::new(0.5, crate::player::PLAYER_GROUND_OFFSET, 0.0),
        );
        tap_key(&mut app, KeyCode::KeyE, "e");
        choose_topic(&mut app, "auditor_meeting");
        {
            let world = app.world();
            let text = world.resource::<Dialogue>().text().expect("auditor reply");
            assert!(text.starts_with("Sorry"), "first line: {text}");
            assert!(text.contains("Gelida Survey"), "reply: {text}");
            assert!(text.contains("Nivalis"), "reply: {text}");
            assert!(text.contains("inn down the crossing road"), "reply: {text}");
            assert!(text.contains("tomorrow"), "reply: {text}");
            assert!(
                world
                    .resource::<QuestJournal>()
                    .is_complete(AUDITOR_MEETING)
            );
            assert_eq!(*world.actor_data::<Experience>(), xp);
            assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
        }
        tap_key(&mut app, KeyCode::Enter, "");
        choose_topic(&mut app, "auditor_meeting");
        app.update();
        assert_eq!(*app.world().actor_data::<Experience>(), xp);
        assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    }

    #[test]
    fn a_dead_auditor_hides_the_meeting_but_not_the_scare_notice() {
        let mut app = crate::headless::playing_game();
        let (auditor, _) = auditor_in(&mut app);
        let player = app.world().player_entity();
        app.world_mut().write_message(Hit {
            source: player,
            target: auditor,
            damage: u16::MAX,
            contact: None,
        });
        app.update();
        step_until(&mut app, 50, |world| world.get::<Dead>(auditor).is_some());
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(AUDITOR_MEETING),
            None
        );

        let (overlook, _) = catalog_location(&app, "overlook");
        place_player(
            &mut app,
            overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
        );
        assert!(
            app.world()
                .resource::<Dialogue>()
                .text()
                .is_some_and(|text| text.starts_with("FOOTSTEPS AHEAD")),
            "the Walk the Loop scare notice still fires"
        );
        tap_key(&mut app, KeyCode::Enter, "");
        step_until(&mut app, 20, |world| {
            !world.resource::<Dialogue>().is_open()
        });
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(AUDITOR_MEETING),
            None,
            "no figure waits behind the player, and the quest never starts"
        );
    }

    fn meet_the_auditor(app: &mut App) -> (Entity, u32) {
        let (overlook, _) = catalog_location(app, "overlook");
        place_player(
            app,
            overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
        );
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(AUDITOR_MEETING),
            Some(QuestStatus::Active)
        );
        tap_key(app, KeyCode::Enter, "");
        tap_key(app, KeyCode::Enter, "");
        step_until(app, 20, |world| !world.resource::<Dialogue>().is_open());
        let (auditor, post) = auditor_in(app);
        place_player(
            app,
            post + Vec3::new(0.5, crate::player::PLAYER_GROUND_OFFSET, 0.0),
        );
        tap_key(app, KeyCode::KeyE, "e");
        choose_topic(app, "auditor_meeting");
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(AUDITOR_MEETING)
        );
        tap_key(app, KeyCode::Escape, "");
        (auditor, app.world().resource::<RespawnClock>().day())
    }

    fn auditor_at(app: &App, auditor: Entity, post: Vec3) -> bool {
        app.world()
            .get::<Transform>(auditor)
            .is_some_and(|transform| transform.translation.xz().distance(post.xz()) < 0.01)
    }

    fn sleep_at_cot_plain(app: &mut App) {
        let before = app.world().resource::<RespawnClock>().day();
        place_player(app, Vec3::new(9.45, 0.08, -3.55));
        tap_key(app, KeyCode::KeyE, "e");
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::SleepMenu
        );
        // The cot defaults to Sleep and Save; one step up wraps to plain Sleep.
        tap_key(app, KeyCode::ArrowUp, "");
        tap_key(app, KeyCode::Enter, "");
        step_until(app, 250, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Playing
        });
        assert_eq!(app.world().resource::<RespawnClock>().day(), before + 1);
    }

    fn sleep_and_save_at_cot(app: &mut App) {
        let before = app.world().resource::<RespawnClock>().day();
        place_player(app, Vec3::new(9.45, 0.08, -3.55));
        tap_key(app, KeyCode::KeyE, "e");
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::SleepMenu
        );
        tap_key(app, KeyCode::Enter, "");
        step_until(app, 250, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Playing
        });
        assert_eq!(
            app.world().resource::<RespawnClock>().day(),
            before + 1,
            "sleep must save a new checkpoint: {:?}",
            app.world().resource::<crate::save::SaveNotice>().text,
        );
    }

    fn reload_checkpoint(app: &mut App) {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        step_until(app, 20_000, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Playing
                && world.actor_data::<Player>().grounded
        });
    }

    #[test]
    fn auditor_moves_to_the_inn_after_sleep_and_the_debrief_pays_once() {
        let mut app = crate::headless::playing_game();
        let (auditor, meeting_day) = meet_the_auditor(&mut app);
        step_until(&mut app, 100, |world| {
            world.get::<Transform>(auditor).is_some_and(|transform| {
                transform
                    .translation
                    .xz()
                    .distance(crate::crossing::COURTYARD_AUDITOR_POST.xz())
                    < 0.01
            })
        });
        assert!(
            auditor_at(&app, auditor, crate::crossing::COURTYARD_AUDITOR_POST),
            "on the meeting day the auditor stands among the caravan wagons"
        );
        assert_eq!(
            app.world().resource::<RespawnClock>().auditor_meeting_day(),
            Some(meeting_day)
        );
        assert_eq!(
            app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
            Some(QuestStatus::Active)
        );
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::DebriefedAuditor),
            "the inn has not been found yet"
        );

        // Finding the inn on the meeting day does not open the debrief
        // while the auditor is still standing in the courtyard.
        let (inn, _) = catalog_location(&app, "inn");
        place_player(
            &mut app,
            inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
        );
        step_until(&mut app, 50, |world| {
            world
                .resource::<QuestJournal>()
                .has_occurred(QuestAction::DiscoveredInn)
        });
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::DebriefedAuditor),
            "the debrief waits for the day boundary"
        );

        sleep_at_cot_plain(&mut app);
        assert_eq!(
            app.world().resource::<RespawnClock>().day(),
            meeting_day + 1
        );
        step_until(&mut app, 100, |world| {
            world.get::<Transform>(auditor).is_some_and(|transform| {
                transform
                    .translation
                    .xz()
                    .distance(crate::crossing::INN_AUDITOR_POST.xz())
                    < 0.01
            })
        });
        assert!(
            auditor_at(&app, auditor, crate::crossing::INN_AUDITOR_POST),
            "after sleeping anywhere the auditor stands at the inn station"
        );

        let (inn, _) = catalog_location(&app, "inn");
        place_player(
            &mut app,
            inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
        );
        step_until(&mut app, 50, |world| {
            world
                .resource::<QuestJournal>()
                .expects(QuestAction::DebriefedAuditor)
        });

        let reward = app
            .world()
            .resource::<QuestJournal>()
            .completion_reward(INN_DEBRIEF)
            .expect("inn debrief catalog reward");
        let mut xp = *app.world().actor_data::<Experience>();
        let mut progress = *app.world().actor_data::<CharacterProgress>();
        xp.gain(reward, &mut progress);
        let (_, post) = auditor_in(&mut app);
        place_player(
            &mut app,
            post + Vec3::new(0.5, crate::player::PLAYER_GROUND_OFFSET, 0.0),
        );
        tap_key(&mut app, KeyCode::KeyE, "e");
        choose_topic(&mut app, "inn_debrief");
        {
            let world = app.world();
            let text = world.resource::<Dialogue>().text().expect("debrief reply");
            assert!(
                text.contains("caravan"),
                "the auditor interprets the account against the caravan's: {text}"
            );
            assert!(
                text.contains("QUEST COMPLETE / DEBRIEF AT THE INN"),
                "reply: {text}"
            );
            assert!(world.resource::<QuestJournal>().is_complete(INN_DEBRIEF));
            assert_eq!(*world.actor_data::<Experience>(), xp);
            assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
        }
        tap_key(&mut app, KeyCode::Escape, "");
        let (_, post) = auditor_in(&mut app);
        place_player(
            &mut app,
            post + Vec3::new(0.5, crate::player::PLAYER_GROUND_OFFSET, 0.0),
        );
        tap_key(&mut app, KeyCode::KeyE, "e");
        choose_topic(&mut app, "inn_debrief");
        app.update();
        assert_eq!(*app.world().actor_data::<Experience>(), xp);
        assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    }

    #[test]
    fn a_bed_save_reload_keeps_the_auditor_at_the_inn() {
        let mut app = crate::headless::playing_game();
        app.world_mut()
            .actor_data_mut::<crate::player::PlayerName>()
            .0 = "Auditor Test".into();
        let (auditor, meeting_day) = meet_the_auditor(&mut app);
        step_until(&mut app, 100, |world| {
            world.get::<Transform>(auditor).is_some_and(|transform| {
                transform
                    .translation
                    .xz()
                    .distance(crate::crossing::COURTYARD_AUDITOR_POST.xz())
                    < 0.01
            })
        });
        // Sleep and Save captures the courtyard pose with the next day;
        // the persisted meeting day must still place the auditor at the inn.
        sleep_and_save_at_cot(&mut app);
        reload_checkpoint(&mut app);
        let (auditor, _) = auditor_in(&mut app);
        step_until(&mut app, 200, |world| {
            world.get::<Transform>(auditor).is_some_and(|transform| {
                transform
                    .translation
                    .xz()
                    .distance(crate::crossing::INN_AUDITOR_POST.xz())
                    < 0.01
            })
        });
        assert!(
            auditor_at(&app, auditor, crate::crossing::INN_AUDITOR_POST),
            "across reloads the auditor stands at the inn once the meeting day has passed"
        );
        let grounded = app
            .world()
            .get::<Transform>(auditor)
            .expect("restored auditor")
            .translation;
        assert!(
            (grounded.y - crate::crossing::INN_AUDITOR_POST.y).abs() < 0.25,
            "auditor grounded at the inn station height, not lifted: {grounded}"
        );
        assert_eq!(
            app.world().resource::<RespawnClock>().auditor_meeting_day(),
            Some(meeting_day)
        );
        assert!(app.world().resource::<RespawnClock>().day() > meeting_day);
        assert_eq!(
            app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
            Some(QuestStatus::Active)
        );
    }

    #[test]
    fn auditor_death_after_the_meeting_fails_the_debrief_without_doom() {
        let mut app = crate::headless::playing_game();
        let (auditor, _) = meet_the_auditor(&mut app);
        assert_eq!(
            app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
            Some(QuestStatus::Active)
        );
        let player = app.world().player_entity();
        app.world_mut().write_message(Hit {
            source: player,
            target: auditor,
            damage: u16::MAX,
            contact: None,
        });
        app.update();
        step_until(&mut app, 50, |world| world.get::<Dead>(auditor).is_some());
        assert_eq!(
            app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
            Some(QuestStatus::Failed)
        );
        assert!(
            !app.world()
                .resource::<Dialogue>()
                .text()
                .is_some_and(|text| text.contains("THREAD IS BROKEN")),
            "an ordinary depended-on death fires no doom notice"
        );
        let corpse = app
            .world()
            .get::<Transform>(auditor)
            .expect("auditor corpse")
            .translation;
        sleep_at_cot_plain(&mut app);
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Transform>(auditor)
                .expect("auditor corpse")
                .translation,
            corpse,
            "sleep does not move a dead auditor"
        );
    }

    fn cook_braised_worm(app: &mut App, recipe: &Recipe) -> u32 {
        let item = recipe.output.item;
        let goal = app
            .world()
            .resource::<QuestJournal>()
            .entries()
            .find(|(quest, _)| quest.id == LEARN_TO_COOK)
            .and_then(|(quest, _)| quest.objectives[0].craft_goal())
            .expect("Orla's craft objective")
            .1;
        stock_cooking_inventory(app, item, 2);
        eat_cooking_item(app, item);
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::AteBraisedWorm)
        );
        sleep_during_cooking_lesson(app);
        assert!(!app.world().actor_data::<Meal>().has_eaten());

        let runs = goal.div_ceil(recipe.output.quantity);
        for ingredient in &recipe.ingredients {
            stock_cooking_inventory(app, ingredient.item, ingredient.quantity * runs);
        }
        let world = app.world_mut();
        let position = world.actor_data::<Transform>().translation;
        let station = world
            .spawn((
                RecipeStation::CraftingStation,
                Transform::from_translation(position + Vec3::Y * INTERACT_HEIGHT - Vec3::X),
            ))
            .id();
        world.resource_mut::<ActiveCraftingStation>().0 = Some(station);
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Crafting);
        app.update();
        request_braised_worm(app);
        assert_eq!(app.world().actor_data::<Inventory>().count(item), 1);
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::AteBraisedWorm)
        );
        app.world_mut().entity_mut(station).insert(recipe.station);
        request_braised_worm(app);
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::AteBraisedWorm)
        );
        leave_modal(app);
        1 + recipe.output.quantity * runs
    }

    fn complete_crafting_prerequisite(app: &mut App) {
        let mut journal = test_relay_journal();
        for action in [
            QuestAction::CaravanArrived,
            QuestAction::ShowedTovanMycelium,
            QuestAction::AcceptedTovanCrafting,
        ] {
            journal.record(action);
        }
        let (item, quantity) = journal
            .entries()
            .find(|(quest, _)| quest.id == TOVANS_CRAFTING)
            .and_then(|(quest, _)| quest.objectives[0].craft_goal())
            .expect("Tovan's craft objective");
        app.insert_resource(journal);
        let world = app.world_mut();
        world.trigger(Crafted { item, quantity });
        let mut journal = world.resource_mut::<QuestJournal>();
        journal.record(QuestAction::ReportedTovanCrafting);
        assert!(journal.is_complete(TOVANS_CRAFTING));
        journal.take_completion_xp();
    }

    fn stock_cooking_inventory(app: &mut App, item: ItemKind, quantity: u32) {
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            item,
            quantity,
            crate::content::test_items()
        ));
    }

    fn request_braised_worm(app: &mut App) {
        app.world_mut().trigger(CraftRequest {
            recipe: BRAISED_WORM_RECIPE,
            amount: CraftAmount::All,
        });
        app.world_mut().flush();
    }

    fn sleep_during_cooking_lesson(app: &mut App) {
        let world = app.world_mut();
        world.resource_mut::<ActiveBed>().0 = Some(
            world
                .query_filtered::<Entity, With<crate::save::CheckpointBed>>()
                .single(world)
                .expect("starting tent bed"),
        );
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::SleepMenu);
        app.update();
        tap_key(app, KeyCode::ArrowUp, "");
        tap_key(app, KeyCode::Enter, "");
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Sleeping
        );
        step_until(app, 300, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Playing
        });
    }

    fn eat_cooking_item(app: &mut App, item: ItemKind) {
        let world = app.world_mut();
        let key = world
            .actor_data::<Inventory>()
            .entries_of(item)
            .next()
            .expect("food in backpack")
            .key;
        world.trigger(EatFood(key));
        app.update();
    }

    #[test]
    fn killing_tovan_before_trade_unlock_never_offers_crafting() {
        let (mut app, tovan) = crafting_quest_app();
        press_interact(&mut app);
        app.world_mut().entity_mut(tovan).insert(Dead);
        app.world_mut().write_message(ActorDefeated(tovan));
        press_key(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert!(!app.world().resource::<ShopUnlocks>().tovan);
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(TOVANS_MYCELIUM), Some(QuestStatus::Failed));
        assert_eq!(journal.status(TOVANS_CRAFTING), None);
        assert!(!journal.can_start(TOVANS_CRAFTING, QuestAction::AcceptedTovanCrafting));
        assert!(
            !app.world()
                .actor_data::<KnownRecipes>()
                .knows(HEALING_POTION_RECIPE)
        );
        assert!(
            !app.world()
                .actor_data::<KnownRecipes>()
                .knows(METHANE_POUCH_RECIPE)
        );
    }

    #[test]
    fn authored_pickup_records_its_id_only_after_collection_in_the_right_area() {
        use crate::content::tests::{variant_enemies, variant_items, variant_placements};

        let mut app = test_app();
        let items = variant_items();
        let enemies = variant_enemies(&items);
        let placements = variant_placements(&items, &enemies);
        let placement = placements.pickups().next().expect("authored pickup");
        app.insert_resource(items);
        let stack = Pickup {
            quantity: 2,
            ..placement.stack
        };
        let mut marker = PlacedPickup {
            id: placement.id,
            area: Area::OldRelay,
        };
        let entity = app
            .world_mut()
            .spawn((stack, marker, Transform::from_xyz(0.0, 0.0, -1.0)))
            .id();

        press_interact(&mut app);
        assert!(app.world().resource::<CollectedPickups>().0.is_empty());
        assert!(app.world().get_entity(entity).is_ok());

        marker.area = Area::Surface;
        app.world_mut().entity_mut(entity).insert(marker);
        let next_key = {
            let mut bag = app.world_mut().actor_data_mut::<Inventory>();
            std::mem::replace(&mut bag.next_key, u32::MAX - 1)
        };
        press_interact(&mut app);
        assert!(app.world().resource::<CollectedPickups>().0.is_empty());
        assert!(app.world().get_entity(entity).is_ok());

        assert_eq!(app.world().actor_data::<Inventory>().count(stack.item), 0);
        app.world_mut().actor_data_mut::<Inventory>().next_key = next_key;
        press_interact(&mut app);
        let bag = app.world().actor_data::<Inventory>();
        assert_eq!(bag.count(stack.item), stack.quantity);
        assert_eq!(
            bag.entries()
                .filter(|entry| entry.item == stack.item)
                .count(),
            2
        );
        assert!(
            app.world()
                .resource::<CollectedPickups>()
                .0
                .contains(&marker.id)
        );
        assert!(app.world().get_entity(entity).is_err());
    }

    #[test]
    fn one_press_performs_one_interaction_and_dialogue_dismissal_takes_precedence() {
        let mut app = test_app();
        let item = app
            .world_mut()
            .spawn((
                Pickup {
                    item: crate::inventory::ItemKind::Battery,
                    quantity: 2,
                },
                Transform::from_xyz(0.0, 0.0, -1.0),
            ))
            .id();
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyE);
        app.update();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(crate::inventory::ItemKind::Battery),
            2
        );
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects(QuestAction::TalkedToNemi)
        );
        assert!(app.world().get_entity(item).is_err());
        // Dismissal must not collect another nearby stack on the same key press.
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("A conversation");
        app.world_mut().spawn((
            Pickup {
                item: crate::inventory::ItemKind::Battery,
                quantity: 1,
            },
            Transform::from_xyz(0.0, 0.0, -1.0),
        ));
        app.update();
        assert!(app.world().resource::<Dialogue>().text().is_none());
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(crate::inventory::ItemKind::Battery),
            2
        );
    }
    #[test]
    fn range_walls_and_inventory_tab_block_collection() {
        let mut app = test_app();
        let item = app
            .world_mut()
            .spawn((
                Pickup {
                    item: crate::inventory::ItemKind::Scrap,
                    quantity: 1,
                },
                Transform::from_xyz(0.0, 0.0, -4.0),
            ))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyE);
        app.update();
        assert!(app.world().resource::<Nearby>().0.is_none());
        app.world_mut()
            .get_mut::<Transform>(item)
            .expect(
                "an out-of-range pickup must remain spawned with its Transform after interaction",
            )
            .translation
            .z = -2.0;
        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(3.0, 3.0, 0.2),
                Transform::from_xyz(0.0, 0.0, -1.0),
            ))
            .id();
        // Let the physics query tree synchronize before pressing E.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyE);
        app.update();
        assert!(app.world().resource::<Nearby>().0.is_none());
        assert!(app.world().get_entity(item).is_ok());
        app.world_mut().despawn(wall);
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(crate::ui::menu_ui::MenuTab::Inventory);
        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().get_entity(item).is_ok());
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(crate::inventory::ItemKind::Scrap),
            0
        );
    }
    #[test]
    fn opening_inventory_wins_over_same_frame_pickup() {
        let mut app = test_app();
        app.add_systems(PreUpdate, crate::ui::pause);
        app.world_mut().spawn((
            Pickup {
                item: crate::inventory::ItemKind::Scrap,
                quantity: 1,
            },
            Transform::from_xyz(0.0, 0.0, -1.0),
        ));
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyI);
        keys.press(KeyCode::KeyE);
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
        assert!(
            app.world()
                .resource::<PlayerMenu>()
                .is_on(crate::ui::menu_ui::MenuTab::Inventory)
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(crate::inventory::ItemKind::Scrap),
            0
        );
    }
    #[test]
    fn drop_requires_support_and_cannot_pass_through_walls() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = test_app();
        let player = app.world_mut().spawn_empty().id();
        let transform = Transform::from_xyz(0.0, 0.905, 0.0);
        let check = move |spatial: SpatialQuery| {
            crate::inventory::find_drop_position(
                crate::content::test_items(),
                &spatial,
                player,
                &transform,
                crate::inventory::ItemKind::Battery,
            )
        };
        assert!(
            app.world_mut()
                .run_system_once(check)
                .expect(
                    "test_app must initialize the physics resources required to run the drop query"
                )
                .is_none()
        );
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(20.0, 1.0, 20.0),
            Transform::from_xyz(0.0, -0.5, 0.0),
        ));
        for _ in 0..3 {
            app.update();
        }
        let position = app
            .world_mut()
            .run_system_once(check)
            .expect("test_app must initialize the physics resources required to run the drop query")
            .expect("clear floor should allow dropping");
        assert!((position.y - 0.012).abs() < 0.001);
        for (position, size) in [
            (Vec3::new(0.0, 1.0, 0.65), Vec3::new(2.0, 3.0, 0.2)),
            (Vec3::new(0.0, 1.0, -0.65), Vec3::new(2.0, 3.0, 0.2)),
            (Vec3::new(0.65, 1.0, 0.0), Vec3::new(0.2, 3.0, 2.0)),
            (Vec3::new(-0.65, 1.0, 0.0), Vec3::new(0.2, 3.0, 2.0)),
        ] {
            app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(size.x, size.y, size.z),
                Transform::from_translation(position),
            ));
        }
        for _ in 0..3 {
            app.update();
        }
        assert!(
            app.world_mut()
                .run_system_once(check)
                .expect(
                    "test_app must initialize the physics resources required to run the drop query"
                )
                .is_none()
        );
    }
}
