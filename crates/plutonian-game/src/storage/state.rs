pub use plutonian_content::ChestId;
use std::collections::BTreeMap;

use avian3d::prelude::SpatialQuery;
use bevy::{gltf::Gltf, prelude::*};
use strum::VariantArray;

use super::transfer::{transfer_chest, transfer_rack};
use crate::GameState;
use crate::{
    content::{Areas, Items, world_point},
    interaction::{ActiveChest, ActiveRack, INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::{Inventory, ItemKind},
    loading::{GameAssets, PendingScene, scene_ready},
    player::{Player, PlayerWrite},
    storage::{StorageDestination, StorageTransfer, StorageTransferResolved},
    world::{AreaId, SessionEntity, SpawnAreaContent, WorldLayout},
};

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StorageSystems {
    ValidateAccess,
}

pub struct StoragePlugin;

impl Plugin for StoragePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ChestStorage>()
            .init_resource::<WeaponRackStorage>()
            .add_observer(spawn_chests)
            .add_observer(apply_storage_transfer)
            .add_systems(
                OnEnter(GameState::Storage),
                validate_storage_destination.in_set(StorageSystems::ValidateAccess),
            )
            .add_systems(OnExit(GameState::Storage), clear_storage_destination)
            .add_systems(Update, sync_rack_display);
    }
}

/// Resolve the unique live target selected by the interaction system.
pub fn resolve_active_destination(
    active_chest: Option<Entity>,
    active_rack: Option<Entity>,
    chests: &Query<&ChestId>,
    racks: &Query<(), With<WeaponRack>>,
) -> Option<StorageDestination> {
    match (active_chest, active_rack) {
        (Some(entity), None) => Some(StorageDestination::Chest {
            entity,
            id: *chests.get(entity).ok()?,
        }),
        (None, Some(entity)) => {
            racks.get(entity).ok()?;
            Some(StorageDestination::Rack { entity })
        }
        (None, None) | (Some(_), Some(_)) => None,
    }
}

fn resolve_accessible_destination(
    active_chest: Option<Entity>,
    active_rack: Option<Entity>,
    chests: &Query<&ChestId>,
    racks: &Query<(), With<WeaponRack>>,
    destinations: &Query<&Transform, Or<(With<ChestId>, With<WeaponRack>)>>,
    players: &Query<(Entity, &Player, &Transform)>,
    spatial: &SpatialQuery,
) -> Option<StorageDestination> {
    let destination = resolve_active_destination(active_chest, active_rack, chests, racks)?;
    let Ok((player_entity, player, player_transform)) = players.single() else {
        return None;
    };
    if player.area != AreaId::NivalisBasin {
        return None;
    }
    let entity = match destination {
        StorageDestination::Chest { entity, .. } | StorageDestination::Rack { entity } => entity,
    };
    let position = destinations.get(entity).ok()?;
    let origin = player_transform.translation + Vec3::Y * INTERACT_HEIGHT;
    let delta = position.translation - origin;
    let distance = delta.length();
    (distance < INTERACT_RANGE
        && unobstructed(spatial, origin, delta, distance, player_entity, entity))
    .then_some(destination)
}

fn validate_storage_destination(
    active_chest: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    chests: Query<&ChestId>,
    racks: Query<(), With<WeaponRack>>,
    destinations: Query<&Transform, Or<(With<ChestId>, With<WeaponRack>)>>,
    players: Query<(Entity, &Player, &Transform)>,
    spatial: SpatialQuery,
    mut next: ResMut<NextState<GameState>>,
) {
    if resolve_accessible_destination(
        active_chest.0,
        active_rack.0,
        &chests,
        &racks,
        &destinations,
        &players,
        &spatial,
    )
    .is_none()
    {
        next.set(GameState::Playing);
    }
}

fn clear_storage_destination(
    mut active_chest: ResMut<ActiveChest>,
    mut active_rack: ResMut<ActiveRack>,
) {
    active_chest.0 = None;
    active_rack.0 = None;
}

fn apply_storage_transfer(
    event: On<StorageTransfer>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    active_chest: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    chests: Query<&ChestId>,
    racks: Query<(), With<WeaponRack>>,
    destinations: Query<&Transform, Or<(With<ChestId>, With<WeaponRack>)>>,
    players: Query<(Entity, &Player, &Transform)>,
    spatial: SpatialQuery,
    items: Res<Items>,
    mut chests_storage: ResMut<ChestStorage>,
    mut rack_storage: ResMut<WeaponRackStorage>,
    mut backpack: PlayerWrite<Inventory>,
    mut commands: Commands,
) {
    if *state.get() != GameState::Storage || !matches!(*next, NextState::Unchanged) {
        return;
    }
    let Some(destination) = resolve_accessible_destination(
        active_chest.0,
        active_rack.0,
        &chests,
        &racks,
        &destinations,
        &players,
        &spatial,
    ) else {
        next.set(GameState::Playing);
        return;
    };
    let request = *event;
    if request.destination() != destination {
        return;
    }
    let result = match request {
        StorageTransfer::Chest { id, operation, .. } => {
            transfer_chest(operation, chests_storage.get_mut(id), &mut backpack)
        }
        StorageTransfer::Rack { operation, .. } => {
            transfer_rack(operation, &items, &mut rack_storage, &mut backpack)
        }
    };
    commands.trigger(StorageTransferResolved { request, result });
}

#[derive(
    Resource,
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub struct ChestStorage<I: Ord = ItemKind>(pub(crate) BTreeMap<ChestId, Inventory<I>>);

impl Default for ChestStorage {
    fn default() -> Self {
        Self(
            ChestId::VARIANTS
                .iter()
                .copied()
                .map(|id| (id, Inventory::default()))
                .collect(),
        )
    }
}

impl ChestStorage {
    pub(crate) fn valid_entries(&self) -> bool {
        // Unique quest items may be stored: they still count as
        // carried, and save custody rejects duplicates across the
        // backpack and every chest (see `Snapshot` custody checks).
        self.0.len() == ChestId::VARIANTS.len() && self.0.values().all(Inventory::valid_entries)
    }

    pub fn get(&self, chest: ChestId) -> &Inventory {
        &self.0[&chest]
    }

    pub fn get_mut(&mut self, chest: ChestId) -> &mut Inventory {
        self.0
            .get_mut(&chest)
            .expect("every chest has an inventory")
    }
}

/// Marker for the outpost weapon rack interaction point.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponRack;

/// Between the two grip forks beside the Barracks hatch in `scripts/blender/village.py`.
/// Local (u, v, h) maps to world (-9 - v, deck + h, -10.15 - u).
/// Nivalis Basin local.
pub const RACK_POSITION: Vec3 = Vec3::new(-6.85, 0.078, -7.21);
pub(crate) const RACK_SLOT_BASES: [Vec3; 2] = [
    Vec3::new(-6.45, 0.078, -7.21),
    Vec3::new(-7.25, 0.078, -7.21),
];

pub const RACK_NAME: &str = "Weapon rack";

/// Two rack slots, each empty or holding exactly one weapon item.
#[derive(
    Resource,
    Clone,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub struct WeaponRackStorage<I: Ord = ItemKind> {
    pub slots: [Option<I>; 2],
    /// Loaded flag per slot; only ranged weapons load.
    pub loaded: [bool; 2],
}

impl<I: Ord> Default for WeaponRackStorage<I> {
    fn default() -> Self {
        Self {
            slots: [None, None],
            loaded: [false, false],
        }
    }
}

impl WeaponRackStorage {
    pub fn get(&self, slot: usize) -> Option<(ItemKind, bool)> {
        Some(((*self.slots.get(slot)?)?, self.loaded[slot]))
    }

    /// Place `item` in the first empty slot; false when the rack is full.
    pub fn deposit(&mut self, item: ItemKind, loaded: bool) -> bool {
        let Some(index) = self.slots.iter().position(Option::is_none) else {
            return false;
        };
        self.slots[index] = Some(item);
        self.loaded[index] = loaded;
        true
    }

    pub fn withdraw(&mut self, slot: usize) -> Option<(ItemKind, bool)> {
        let weapon = self.get(slot)?;
        self.slots[slot] = None;
        self.loaded[slot] = false;
        Some(weapon)
    }

    /// Every occupied slot holds a weapon known to the catalog, and every
    /// loaded flag sits on a ranged weapon.
    pub(crate) fn valid_weapons(&self, items: &Items) -> bool {
        self.slots
            .iter()
            .zip(self.loaded)
            .all(|(slot, loaded)| match slot {
                None => !loaded,
                Some(item) => {
                    items.require(*item).is_ok()
                        && items[*item].weapon().is_some()
                        && (!loaded || items[*item].ranged().is_some())
                }
            })
    }
}

/// One displayed weapon in the rack, reconciled by `sync_rack_display`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RackDisplay {
    pub slot: usize,
    pub item: ItemKind,
}

/// Display transform for a racked weapon, local to the rack entity.
/// Worn weapons share a grip origin and +Z blade axis. Keep the blade
/// upright and its broad face toward the aisle.
pub fn rack_display_transform(slot: usize) -> Transform {
    Transform::from_translation(RACK_SLOT_BASES[slot] - RACK_POSITION)
        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
}

fn sync_rack_display(
    rack_storage: Res<WeaponRackStorage>,
    items: Option<Res<Items>>,
    assets: Option<Res<GameAssets>>,
    gltfs: Option<Res<Assets<Gltf>>>,
    racks: Query<(Entity, Ref<WeaponRack>)>,
    displays: Query<(Entity, &RackDisplay, &ChildOf)>,
    mut commands: Commands,
) {
    let Ok((rack, fixture)) = racks.single() else {
        return;
    };
    if !rack_storage.is_changed() && !fixture.is_added() {
        return;
    }
    let mut present: Vec<(usize, ItemKind)> = Vec::new();
    for (entity, display, parent) in &displays {
        let desired = rack_storage.slots[display.slot] == Some(display.item);
        if parent.parent() == rack && desired {
            present.push((display.slot, display.item));
        } else {
            commands.entity(entity).despawn();
        }
    }
    let (Some(assets), Some(gltfs), Some(items)) = (assets, gltfs, items) else {
        return;
    };
    for (slot, item) in rack_storage.slots.iter().enumerate() {
        let Some(item) = item else { continue };
        if present.contains(&(slot, *item)) {
            continue;
        }
        if items[*item].weapon().is_none() {
            continue;
        }
        let Some(handle) = assets.worn.get(item) else {
            continue;
        };
        let Some(gltf) = gltfs.get(handle) else {
            continue;
        };
        commands
            .spawn((
                Name::new(format!("Racked {}", items[*item].name())),
                RackDisplay { slot, item: *item },
                PendingScene,
                WorldAssetRoot(gltf.scenes[0].clone()),
                rack_display_transform(slot),
                ChildOf(rack),
            ))
            .observe(scene_ready);
    }
}

fn spawn_chests(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    areas: Res<Areas>,
    mut commands: Commands,
) {
    if event.area != crate::world::AreaId::NivalisBasin {
        return;
    }
    if *layout != WorldLayout::Campaign {
        return;
    }
    // Target points sit above the lids of the three crates in the starting tent GLB.
    for (chest, position) in [
        (ChestId::Lamp, Vec3::new(7.84, -0.09, -4.75)),
        (ChestId::Supply, Vec3::new(8.15, 0.0, -1.31)),
        (ChestId::Gear, Vec3::new(9.43, -0.22, -0.98)),
    ] {
        commands.spawn((
            SessionEntity,
            chest,
            Name::new(chest.name()),
            Transform::from_translation(world_point(&areas, event.area, position)),
        ));
    }
    commands.spawn((
        SessionEntity,
        WeaponRack,
        Name::new(RACK_NAME),
        Transform::from_translation(world_point(&areas, event.area, RACK_POSITION)),
        Visibility::default(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_items;
    use avian3d::prelude::{Collider, RigidBody};

    use crate::{
        GameState,
        interaction::{INTERACT_RANGE, InteractionTarget, Nearby},
        inventory::InventoryKey,
        player::{Player, PlayerWorldExt as _},
        storage::{ChestMove, RackMove, StorageError, TransferAmount},
        world::AreaId,
    };

    #[derive(Resource, Default)]
    struct ResolvedTransfers(Vec<StorageTransferResolved>);

    fn record_resolved_transfer(
        event: On<StorageTransferResolved>,
        mut results: ResMut<ResolvedTransfers>,
    ) {
        results.0.push(*event);
    }

    fn storage_app() -> App {
        let mut app = crate::interaction::test_support::interaction_app_with(|_| {});
        app.init_resource::<ResolvedTransfers>()
            .add_observer(record_resolved_transfer);
        crate::test_app::finish_app(&mut app, 3);
        app
    }

    fn open_target(app: &mut App, entity: Entity, target: InteractionTarget) {
        let position = app
            .world()
            .get::<Transform>(entity)
            .expect("target transform")
            .translation;
        let player = app.world().player_entity();
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = position + Vec3::Z;
        app.world_mut().resource_mut::<Nearby>().0 = Some((entity, target));
        crate::interaction::test_support::press_interact(app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Storage
        );
    }

    fn request(app: &mut App, request: StorageTransfer) {
        let world = app.world_mut();
        world.trigger(request);
        world.flush();
    }

    fn exit_storage(app: &mut App) {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        assert!(app.world().resource::<ActiveChest>().0.is_none());
        assert!(app.world().resource::<ActiveRack>().0.is_none());
    }

    fn storage_fixture() -> (App, Entity, Entity, Entity) {
        let mut app = storage_app();
        let lamp = app
            .world_mut()
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)))
            .id();
        let gear = app
            .world_mut()
            .spawn((ChestId::Gear, Transform::from_xyz(10.0, 0.0, -1.0)))
            .id();
        let rack = app
            .world_mut()
            .spawn((WeaponRack, Transform::from_xyz(20.0, 0.0, -1.0)))
            .id();
        {
            let mut storage = app.world_mut().resource_mut::<ChestStorage>();
            *storage.get_mut(ChestId::Lamp) = Inventory::default();
            *storage.get_mut(ChestId::Gear) = Inventory::default();
        }
        {
            let items = test_items();
            let mut backpack = app.world_mut().actor_data_mut::<Inventory>();
            assert!(backpack.add(ItemKind::Battery, 1, items));
            assert!(backpack.add(ItemKind::FieldSpear, 1, items));
        }
        (app, lamp, gear, rack)
    }

    #[derive(Clone, Copy)]
    enum TestDestination {
        Chest,
        Rack,
    }

    impl TestDestination {
        fn entity(self, chest: Entity, rack: Entity) -> Entity {
            match self {
                Self::Chest => chest,
                Self::Rack => rack,
            }
        }

        fn interaction(self) -> InteractionTarget {
            match self {
                Self::Chest => InteractionTarget::Chest(ChestId::Lamp),
                Self::Rack => InteractionTarget::WeaponRack,
            }
        }

        fn set_active(self, app: &mut App, entity: Entity) {
            app.world_mut().resource_mut::<ActiveChest>().0 =
                matches!(self, Self::Chest).then_some(entity);
            app.world_mut().resource_mut::<ActiveRack>().0 =
                matches!(self, Self::Rack).then_some(entity);
        }

        fn deposit(self, app: &App, entity: Entity) -> StorageTransfer {
            match self {
                Self::Chest => chest_deposit(
                    entity,
                    ChestId::Lamp,
                    ItemKind::Battery,
                    item_key(app, ItemKind::Battery),
                ),
                Self::Rack => StorageTransfer::Rack {
                    entity,
                    operation: RackMove::Deposit {
                        key: item_key(app, ItemKind::FieldSpear),
                        item: ItemKind::FieldSpear,
                    },
                },
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum AccessFailure {
        WrongArea,
        RangeBoundary,
        Blocked,
    }

    fn make_inaccessible(app: &mut App, entity: Entity, failure: AccessFailure) -> Option<Entity> {
        let player_entity = app.world().player_entity();
        let world = app.world_mut();
        world.actor_data_mut::<Player>().area = AreaId::NivalisBasin;
        world
            .get_mut::<Transform>(player_entity)
            .expect("player transform")
            .translation = Vec3::ZERO;
        let position = match failure {
            AccessFailure::WrongArea | AccessFailure::Blocked => {
                Vec3::new(0.0, INTERACT_HEIGHT, -2.0)
            }
            AccessFailure::RangeBoundary => Vec3::new(INTERACT_RANGE, INTERACT_HEIGHT, 0.0),
        };
        world
            .get_mut::<Transform>(entity)
            .expect("destination transform")
            .translation = position;
        match failure {
            AccessFailure::WrongArea => {
                world.actor_data_mut::<Player>().area = AreaId::ClaraAbbey;
                None
            }
            AccessFailure::RangeBoundary => None,
            AccessFailure::Blocked => Some(
                world
                    .spawn((
                        RigidBody::Static,
                        Collider::cuboid(1.0, 1.0, 0.2),
                        Transform::from_xyz(0.0, INTERACT_HEIGHT, -1.0),
                    ))
                    .id(),
            ),
        }
    }

    fn item_key(app: &App, item: ItemKind) -> InventoryKey {
        app.world()
            .actor_data::<Inventory>()
            .entries_of(item)
            .next()
            .expect("backpack item")
            .key
    }

    fn chest_deposit(
        entity: Entity,
        id: ChestId,
        item: ItemKind,
        key: InventoryKey,
    ) -> StorageTransfer {
        StorageTransfer::Chest {
            entity,
            id,
            operation: ChestMove::Deposit {
                key,
                item,
                amount: TransferAmount::One,
            },
        }
    }

    fn resolved_count(app: &App) -> usize {
        app.world().resource::<ResolvedTransfers>().0.len()
    }

    #[test]
    fn chest_requests_are_keyed_and_refusals_report_typed_errors() {
        let (mut app, lamp, gear, _) = storage_fixture();
        open_target(&mut app, lamp, InteractionTarget::Chest(ChestId::Lamp));
        assert!(app.world().resource::<ActiveChest>().0.is_some());
        assert!(app.world().resource::<ActiveRack>().0.is_none());

        let battery_key = item_key(&app, ItemKind::Battery);

        request(
            &mut app,
            chest_deposit(gear, ChestId::Gear, ItemKind::Battery, battery_key),
        );
        request(
            &mut app,
            chest_deposit(lamp, ChestId::Gear, ItemKind::Battery, battery_key),
        );
        assert!(app.world().resource::<ResolvedTransfers>().0.is_empty());
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            1
        );

        request(
            &mut app,
            StorageTransfer::Chest {
                entity: lamp,
                id: ChestId::Lamp,
                operation: ChestMove::Deposit {
                    key: InventoryKey(u32::MAX),
                    item: ItemKind::Battery,
                    amount: TransferAmount::One,
                },
            },
        );
        assert_eq!(
            app.world()
                .resource::<ResolvedTransfers>()
                .0
                .last()
                .map(|result| result.result),
            Some(Err(StorageError::StaleSource))
        );
        request(
            &mut app,
            chest_deposit(lamp, ChestId::Lamp, ItemKind::Battery, battery_key),
        );
        assert_eq!(
            app.world()
                .resource::<ResolvedTransfers>()
                .0
                .last()
                .map(|result| result.result),
            Some(Ok(()))
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::Battery),
            1
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Gear)
                .count(ItemKind::Battery),
            0
        );
    }

    #[test]
    fn storage_exit_clears_targets_and_reopen_keeps_chests_isolated() {
        let (mut app, lamp, gear, _) = storage_fixture();
        open_target(&mut app, lamp, InteractionTarget::Chest(ChestId::Lamp));
        let battery_key = item_key(&app, ItemKind::Battery);
        request(
            &mut app,
            chest_deposit(lamp, ChestId::Lamp, ItemKind::Battery, battery_key),
        );

        exit_storage(&mut app);
        open_target(&mut app, gear, InteractionTarget::Chest(ChestId::Gear));
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Gear)
                .count(ItemKind::Battery),
            0
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::Battery),
            1
        );

        let spear_key = item_key(&app, ItemKind::FieldSpear);
        let prior_resolved = resolved_count(&app);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        request(
            &mut app,
            chest_deposit(gear, ChestId::Gear, ItemKind::FieldSpear, spear_key),
        );
        assert_eq!(resolved_count(&app), prior_resolved);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::FieldSpear),
            1
        );
        exit_storage(&mut app);

        open_target(&mut app, gear, InteractionTarget::Chest(ChestId::Gear));
        let prior_resolved = resolved_count(&app);
        app.world_mut().despawn(gear);
        request(
            &mut app,
            chest_deposit(
                gear,
                ChestId::Gear,
                ItemKind::Battery,
                InventoryKey(u32::MAX),
            ),
        );
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Playing)
        ));
        assert_eq!(resolved_count(&app), prior_resolved);
        exit_storage(&mut app);
    }

    #[test]
    fn rack_transfers_route_and_ambiguous_targets_are_rejected() {
        let (mut app, lamp, _, rack) = storage_fixture();
        open_target(&mut app, rack, InteractionTarget::WeaponRack);
        let rack_deposit = |key| StorageTransfer::Rack {
            entity: rack,
            operation: RackMove::Deposit {
                key,
                item: ItemKind::FieldSpear,
            },
        };
        let spear_key = item_key(&app, ItemKind::FieldSpear);
        request(&mut app, rack_deposit(spear_key));
        assert_eq!(
            app.world().resource::<WeaponRackStorage>().get(0),
            Some((ItemKind::FieldSpear, false))
        );
        request(
            &mut app,
            StorageTransfer::Rack {
                entity: rack,
                operation: RackMove::Withdraw {
                    slot: 0,
                    item: ItemKind::FieldSpear,
                    loaded: false,
                },
            },
        );
        assert_eq!(app.world().resource::<WeaponRackStorage>().get(0), None);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::FieldSpear),
            1
        );

        app.world_mut().resource_mut::<ActiveChest>().0 = Some(lamp);
        let prior_resolved = resolved_count(&app);
        let spear_key = item_key(&app, ItemKind::FieldSpear);
        request(&mut app, rack_deposit(spear_key));
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Playing)
        ));
        assert_eq!(resolved_count(&app), prior_resolved);
        assert_eq!(app.world().resource::<WeaponRackStorage>().get(0), None);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::FieldSpear),
            1
        );
        exit_storage(&mut app);
    }

    #[test]
    fn storage_entry_without_a_live_destination_returns_to_playing() {
        let mut app = storage_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Storage);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
        assert!(app.world().resource::<ActiveChest>().0.is_none());
        assert!(app.world().resource::<ActiveRack>().0.is_none());
    }

    #[test]
    fn storage_entry_rejects_inaccessible_chests_and_racks() {
        for (destination, failure) in [
            (TestDestination::Chest, AccessFailure::WrongArea),
            (TestDestination::Rack, AccessFailure::RangeBoundary),
            (TestDestination::Chest, AccessFailure::Blocked),
        ] {
            let (mut app, chest, _, rack) = storage_fixture();
            let entity = destination.entity(chest, rack);
            let blocker = make_inaccessible(&mut app, entity, failure);
            destination.set_active(&mut app, entity);
            if blocker.is_some() {
                crate::interaction::test_support::settle(&mut app);
            }
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Storage);
            crate::interaction::test_support::settle(&mut app);

            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Playing
            );
            assert!(app.world().resource::<ActiveChest>().0.is_none());
            assert!(app.world().resource::<ActiveRack>().0.is_none());
            assert_eq!(resolved_count(&app), 0);
        }
    }

    #[test]
    fn storage_transfers_require_live_access_and_reopen_after_access_returns() {
        for (destination, failure) in [
            (TestDestination::Rack, AccessFailure::WrongArea),
            (TestDestination::Chest, AccessFailure::RangeBoundary),
            (TestDestination::Rack, AccessFailure::Blocked),
        ] {
            let (mut app, chest, _, rack) = storage_fixture();
            let entity = destination.entity(chest, rack);
            if matches!(destination, TestDestination::Rack) {
                assert!(
                    app.world_mut()
                        .resource_mut::<WeaponRackStorage>()
                        .deposit(ItemKind::MethaneMusket, true)
                );
            }
            open_target(&mut app, entity, destination.interaction());
            let blocker = make_inaccessible(&mut app, entity, failure);
            if blocker.is_some() {
                crate::interaction::test_support::settle(&mut app);
            }
            let transfer_request = destination.deposit(&app, entity);
            let prior_resolved = resolved_count(&app);
            request(&mut app, transfer_request);

            assert!(matches!(
                app.world().resource::<NextState<GameState>>(),
                NextState::Pending(GameState::Playing)
            ));
            assert_eq!(resolved_count(&app), prior_resolved);
            assert_eq!(
                app.world()
                    .actor_data::<Inventory>()
                    .count(match destination {
                        TestDestination::Chest => ItemKind::Battery,
                        TestDestination::Rack => ItemKind::FieldSpear,
                    }),
                1
            );
            match destination {
                TestDestination::Chest => assert_eq!(
                    app.world()
                        .resource::<ChestStorage>()
                        .get(ChestId::Lamp)
                        .count(ItemKind::Battery),
                    0
                ),
                TestDestination::Rack => {
                    let storage = app.world().resource::<WeaponRackStorage>();
                    assert_eq!(storage.get(0), Some((ItemKind::MethaneMusket, true)));
                    assert_eq!(storage.get(1), None);
                }
            }
            exit_storage(&mut app);

            if failure == AccessFailure::Blocked {
                let blocker = blocker.expect("blocked case creates a collider");
                app.world_mut().despawn(blocker);
                app.world_mut().actor_data_mut::<Player>().area = AreaId::NivalisBasin;
                crate::interaction::test_support::settle(&mut app);
                for other in [chest, rack].into_iter().filter(|other| *other != entity) {
                    app.world_mut()
                        .get_mut::<Transform>(other)
                        .expect("other destination transform")
                        .translation = Vec3::splat(100.0);
                }
                open_target(&mut app, entity, destination.interaction());
                let prior_resolved = resolved_count(&app);
                let transfer_request = destination.deposit(&app, entity);
                request(&mut app, transfer_request);
                assert_eq!(resolved_count(&app), prior_resolved + 1);
                match destination {
                    TestDestination::Chest => {
                        assert_eq!(
                            app.world()
                                .actor_data::<Inventory>()
                                .count(ItemKind::Battery),
                            0
                        );
                        assert_eq!(
                            app.world()
                                .resource::<ChestStorage>()
                                .get(ChestId::Lamp)
                                .count(ItemKind::Battery),
                            1
                        );
                    }
                    TestDestination::Rack => {
                        assert_eq!(
                            app.world()
                                .actor_data::<Inventory>()
                                .count(ItemKind::FieldSpear),
                            0
                        );
                        assert_eq!(
                            app.world().resource::<WeaponRackStorage>().get(0),
                            Some((ItemKind::MethaneMusket, true))
                        );
                        assert_eq!(
                            app.world().resource::<WeaponRackStorage>().get(1),
                            Some((ItemKind::FieldSpear, false))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rack_holds_two_weapons_in_any_combination_and_no_more() {
        let mut rack = WeaponRackStorage::default();
        assert!(rack.deposit(ItemKind::FieldSpear, false));
        assert!(rack.deposit(ItemKind::FieldSpear, false));
        assert_eq!(rack.slots, [Some(ItemKind::FieldSpear); 2]);
        assert!(!rack.deposit(ItemKind::Shortsword, false));
        assert_eq!(rack.withdraw(0), Some((ItemKind::FieldSpear, false)));
        assert_eq!(rack.withdraw(0), None);
        assert!(rack.deposit(ItemKind::Trident, false));
        assert_eq!(rack.get(0), Some((ItemKind::Trident, false)));
        assert!(rack.valid_weapons(test_items()));
    }

    #[test]
    fn rack_withdraws_the_weapon_and_chamber_state_from_the_chosen_slot() {
        let mut rack = WeaponRackStorage::default();
        assert!(rack.deposit(ItemKind::MethaneMusket, false));
        assert!(rack.deposit(ItemKind::MethaneMusket, true));
        assert_eq!(rack.loaded, [false, true]);
        assert_eq!(rack.withdraw(0), Some((ItemKind::MethaneMusket, false)));
        assert_eq!(rack.loaded, [false, true]);
        assert_eq!(rack.withdraw(1), Some((ItemKind::MethaneMusket, true)));
        assert_eq!(rack.loaded, [false, false]);
        assert!(rack.valid_weapons(test_items()));
    }

    #[test]
    fn rack_displays_point_up_from_their_grip_forks() {
        for (slot, grip) in RACK_SLOT_BASES.iter().enumerate() {
            let mount = rack_display_transform(slot);
            assert!((RACK_POSITION + mount.translation).abs_diff_eq(*grip, 0.001));
            assert!((mount.rotation * Vec3::Z).abs_diff_eq(Vec3::Y, 0.001));
        }
    }
}
