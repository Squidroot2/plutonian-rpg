use std::collections::BTreeMap;

use avian3d::prelude::*;
use az::CheckedAs;
use bevy::{gltf::Gltf, prelude::*};

use crate::{
    GameState,
    content::{CollectedPickups, Items, PlacedPickup, Placements, Powers},
    equipment::Equipment,
    loading::{GameAssets, PendingScene, scene_ready},
    player::Player,
    player::PlayerWrite,
    powers::KnownPowers,
    save::RunSave,
    ui::menu_ui::{MenuTab, PlayerMenu},
    world::{SessionEntity, SpawnWorld, WorldLayout},
};

pub use crate::content::ItemKind;

pub(crate) const HECTOGRAMS_PER_KILOGRAM: u64 = 10;

#[derive(
    Component,
    Clone,
    Debug,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub struct Inventory<I: Ord = ItemKind> {
    pub(crate) stacks: BTreeMap<I, u32>,
    /// Loaded ranged weapons per stack; drawing and removing take loaded first.
    pub(crate) loaded: BTreeMap<I, u32>,
}
impl<I: Ord> Default for Inventory<I> {
    fn default() -> Self {
        Self {
            stacks: BTreeMap::new(),
            loaded: BTreeMap::new(),
        }
    }
}

impl Inventory {
    pub(crate) fn valid_stacks(&self) -> bool {
        self.stacks.values().all(|&quantity| quantity > 0)
            && self.count(ItemKind::BeaconCore) <= 1
            && self
                .loaded
                .iter()
                .all(|(&item, &loaded)| loaded > 0 && loaded <= self.count(item))
    }

    pub(crate) fn carried_weight_hg(&self, equipment: &Equipment, items: &Items) -> u64 {
        self.stacks
            .iter()
            .map(|(&item, &quantity)| items[item].stack_weight_hg(quantity))
            .fold(equipment.weight_hg(items), u64::saturating_add)
    }

    pub fn count(&self, item: ItemKind) -> u32 {
        self.stacks.get(&item).copied().unwrap_or(0)
    }
    pub(crate) fn stack_limit(item: ItemKind) -> u32 {
        if item == ItemKind::BeaconCore {
            1
        } else {
            u32::MAX
        }
    }
    /// Loaded ranged weapons in this stack, at most the stack count.
    pub fn loaded_count(&self, item: ItemKind) -> u32 {
        self.loaded.get(&item).copied().unwrap_or(0)
    }
    /// Switch the chamber state of one copy without taking it out of the bag.
    pub(crate) fn set_one_loaded(&mut self, item: ItemKind, loaded: bool) {
        let count = self.loaded_count(item);
        let next = if loaded {
            assert!(count < self.count(item), "an empty copy must exist");
            count + 1
        } else {
            count.checked_sub(1).expect("a loaded copy must exist")
        };
        if next == 0 {
            self.loaded.remove(&item);
        } else {
            self.loaded.insert(item, next);
        }
    }
    pub fn add(&mut self, item: ItemKind, quantity: u32) -> bool {
        self.deposit(item, quantity, 0)
    }
    /// Store `quantity` units of which `loaded` are loaded ranged weapons.
    pub(crate) fn deposit(&mut self, item: ItemKind, quantity: u32, loaded: u32) -> bool {
        if loaded > quantity {
            return false;
        }
        let Some(total) = self.count(item).checked_add(quantity) else {
            return false;
        };
        let Some(loaded_total) = self.loaded_count(item).checked_add(loaded) else {
            return false;
        };
        if quantity == 0 || total > Self::stack_limit(item) {
            return false;
        }
        self.stacks.insert(item, total);
        if loaded_total == 0 {
            self.loaded.remove(&item);
        } else {
            self.loaded.insert(item, loaded_total);
        }
        true
    }
    /// Remove `quantity` units, taking loaded weapons first.
    /// Returns the removed loaded count, or `None` when the stack is short.
    pub(crate) fn take(&mut self, item: ItemKind, quantity: u32) -> Option<u32> {
        let loaded = self.loaded_count(item).min(quantity);
        self.take_with_loaded(item, quantity, loaded)
            .then_some(loaded)
    }

    /// Remove one gear copy with the selected chamber state.
    pub(crate) fn take_copy(&mut self, item: ItemKind, loaded: bool) -> Option<u32> {
        let loaded = u32::from(loaded);
        self.take_with_loaded(item, 1, loaded).then_some(loaded)
    }

    fn take_with_loaded(&mut self, item: ItemKind, quantity: u32, loaded: u32) -> bool {
        let count = self.count(item);
        let loaded_count = self.loaded_count(item);
        if quantity == 0 || loaded > loaded_count || quantity - loaded > count - loaded_count {
            return false;
        }
        if quantity == count {
            self.stacks.remove(&item);
        } else {
            self.stacks.insert(item, count - quantity);
        }
        let remaining = loaded_count - loaded;
        if remaining == 0 {
            self.loaded.remove(&item);
        } else {
            self.loaded.insert(item, remaining);
        }
        true
    }
    pub(crate) fn remove(&mut self, item: ItemKind, quantity: u32) -> bool {
        self.take(item, quantity).is_some()
    }
    pub(crate) fn transfer_to(
        &mut self,
        destination: &mut Self,
        item: ItemKind,
        quantity: u32,
    ) -> bool {
        let Some(loaded) = self.take(item, quantity) else {
            return false;
        };
        if !destination.deposit(item, quantity, loaded) {
            assert!(
                self.deposit(item, quantity, loaded),
                "the source stack was validated"
            );
            return false;
        }
        true
    }
    pub fn consume_core(&mut self) -> bool {
        self.remove(ItemKind::BeaconCore, 1)
    }
    pub fn drop_stack(
        &mut self,
        item: ItemKind,
        quantity: u32,
        placement: Option<Vec3>,
    ) -> Option<Pickup> {
        self.drop_copies(item, quantity, placement, None)
    }

    fn drop_copies(
        &mut self,
        item: ItemKind,
        quantity: u32,
        placement: Option<Vec3>,
        loaded: Option<bool>,
    ) -> Option<Pickup> {
        if item == ItemKind::BeaconCore || placement.is_none() {
            return None;
        }
        let removed = match loaded {
            Some(loaded) => quantity == 1 && self.take_copy(item, loaded).is_some(),
            None => self.remove(item, quantity),
        };
        removed.then_some(Pickup { item, quantity })
    }
}
#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Deserialize,
    serde::Serialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Pickup<I = ItemKind> {
    pub item: I,
    pub quantity: u32,
}
#[derive(Event)]
pub struct DropRequest {
    pub item: ItemKind,
    pub quantity: u32,
    pub loaded_copy: Option<bool>,
}

#[derive(Event)]
pub(crate) struct ReadManual(pub(crate) ItemKind);

pub(crate) fn read_manual(
    request: On<ReadManual>,
    items: Res<Items>,
    powers: Res<Powers>,
    mut players: Query<(&mut Inventory, &mut KnownPowers), With<Player>>,
    mut notice: ResMut<InventoryNotice>,
) {
    let Some(power) = items[request.0].taught_power() else {
        return;
    };
    let Ok((mut inventory, mut known)) = players.single_mut() else {
        return;
    };
    if inventory.count(request.0) == 0 {
        return;
    }
    let Ok(definition) = powers.get(power) else {
        return;
    };
    if known.knows(power) {
        notice.0 = format!("You already know {}.", definition.name);
    } else if inventory.remove(request.0, 1) {
        known.learn(power);
        notice.0 = format!("Learned {}.", definition.name);
    }
}
#[derive(Resource, Default)]
pub struct InventoryNotice(pub String);

pub struct InventoryPlugin;
impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InventoryNotice>()
            .add_observer(spawn_loot)
            .add_observer(drop_items)
            .add_observer(read_manual)
            .add_observer(crate::food::eat_food)
            .add_systems(OnExit(GameState::Loading), ground_pickups);
    }
}
/// Small gap above support for base-origin pickup models.
pub(crate) const PICKUP_GROUND_CLEARANCE_M: f32 = 0.012;
/// How far a pickup's grounding probe reaches below its provisional height.
pub(crate) const PICKUP_GROUND_PROBE_RANGE_M: f32 = 15.0;

#[derive(Component)]
struct NeedsPickupGrounding;

/// Rest a base-origin pickup model on the surface below `position`,
/// leaving it where it is when nothing is below.
fn ground_position(spatial: &SpatialQuery, position: Vec3) -> Vec3 {
    // Stay below the cave roof; provisional heights are authored below any
    // ceiling over the pickup so this probe reaches the floor beneath it.
    let origin = position + Vec3::Y;
    let hit = spatial.cast_ray(
        origin,
        Dir3::NEG_Y,
        PICKUP_GROUND_PROBE_RANGE_M,
        true,
        &SpatialQueryFilter::default(),
    );
    hit.map_or(position, |hit| {
        Vec3::new(
            position.x,
            origin.y - hit.distance + PICKUP_GROUND_CLEARANCE_M,
            position.z,
        )
    })
}

fn spawn_initial_pickup(
    items: &Items,
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    item: ItemKind,
    position: Vec3,
) {
    let entity = spawn_pickup(
        items,
        commands,
        assets,
        gltfs,
        Pickup { item, quantity: 1 },
        position,
    );
    commands.entity(entity).insert(NeedsPickupGrounding);
}

fn spawn_shortswords(
    items: &Items,
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
) {
    for x in [3.25, 5.25] {
        spawn_initial_pickup(
            items,
            commands,
            assets,
            gltfs,
            ItemKind::Shortsword,
            Vec3::new(x, 2.0, 6.5),
        );
    }
}

fn spawn_loot(
    _: On<SpawnWorld>,
    items: Res<Items>,
    mut commands: Commands,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
    layout: Res<WorldLayout>,
    run: Res<RunSave>,
    placements: Res<Placements>,
    collected: Res<CollectedPickups>,
) {
    if *layout == WorldLayout::Outpost {
        spawn_authored_pickups(
            &mut commands,
            &assets,
            &gltfs,
            &items,
            &placements,
            &collected,
        );
    }
    if let Some(save) = run.checkpoint() {
        for pickup in &save.pickups {
            spawn_pickup(
                &items,
                &mut commands,
                &assets,
                &gltfs,
                pickup.stack,
                pickup.position.into(),
            );
        }
        return;
    }
    if *layout == WorldLayout::SmokeArena {
        for (item, x, z) in crate::world::ARENA_LOOT {
            spawn_initial_pickup(
                &items,
                &mut commands,
                &assets,
                &gltfs,
                item,
                Vec3::new(x, 2.0, z),
            );
        }
        return;
    }
    // Two of each material in each region; all positions stay inside the traversable corridor.
    for region_z in [-2.0, -55.0, -110.0] {
        for (index, item) in ItemKind::MATERIALS.into_iter().enumerate() {
            for side in [-1.0, 1.0] {
                let position = Vec3::new(
                    side * 2.0,
                    2.0,
                    // CheckedAs checks range, not precision; region loot counts are below 2^24.
                    region_z
                        - index
                            .checked_as::<f32>()
                            .expect("loot index is small within a region")
                            * 4.0
                        - if side > 0.0 { 1.5 } else { 0.0 },
                );
                spawn_initial_pickup(&items, &mut commands, &assets, &gltfs, item, position);
            }
        }
    }
    for (item, position) in [
        (ItemKind::FieldSpear, Vec3::new(6.0, 2.0, 5.0)),
        (ItemKind::Trident, Vec3::new(1.5, 2.0, 5.0)),
        (ItemKind::ReinforcedArmor, Vec3::new(-3.0, 2.0, -115.0)),
        (ItemKind::ReinforcedHelmet, Vec3::new(3.0, 2.0, -120.0)),
    ] {
        spawn_initial_pickup(&items, &mut commands, &assets, &gltfs, item, position);
    }
    spawn_shortswords(&items, &mut commands, &assets, &gltfs);
}
fn spawn_authored_pickups(
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    items: &Items,
    placements: &Placements,
    collected: &CollectedPickups,
) {
    for placement in placements
        .pickups()
        .filter(|entry| !collected.0.contains(&entry.id))
    {
        let entity = spawn_pickup(
            items,
            commands,
            assets,
            gltfs,
            placement.stack,
            placement.position.into(),
        );
        commands.entity(entity).insert((
            PlacedPickup {
                id: placement.id,
                area: placement.area,
            },
            NeedsPickupGrounding,
        ));
    }
}

pub fn spawn_pickup(
    items: &Items,
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    pickup: Pickup,
    position: Vec3,
) -> Entity {
    commands
        .spawn((
            SessionEntity,
            Name::new(items[pickup.item].name().to_owned()),
            pickup,
            PendingScene,
            WorldAssetRoot(gltfs.get(&assets.pickups[&pickup.item]).expect("pickup glTF assets must remain loaded after validation so initial and dropped pickups can be spawned").scenes[0].clone()),
            Transform::from_translation(position),
        ))
        .observe(scene_ready)
        .id()
}
fn ground_pickups(
    mut pickups: Query<(Entity, &mut Transform), With<NeedsPickupGrounding>>,
    spatial: SpatialQuery,
    mut commands: Commands,
) {
    for (entity, mut transform) in &mut pickups {
        transform.translation = ground_position(&spatial, transform.translation);
        commands.entity(entity).remove::<NeedsPickupGrounding>();
    }
}

/// Return the gathered pickups that renew with their area and forget that they
/// were collected, so the next checkpoint and the live world agree.
pub(crate) fn renew_pickups(
    mut renewals: MessageReader<crate::save::RenewArea>,
    items: Res<Items>,
    mut commands: Commands,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
    placements: Res<Placements>,
    mut collected: ResMut<CollectedPickups>,
    spatial: SpatialQuery,
) {
    for renewal in renewals.read() {
        for placement in placements.renewing_pickups(renewal.0) {
            if !collected.0.remove(&placement.id) {
                continue;
            }
            let entity = spawn_pickup(
                &items,
                &mut commands,
                &assets,
                &gltfs,
                placement.stack,
                ground_position(&spatial, placement.position.into()),
            );
            commands.entity(entity).insert(PlacedPickup {
                id: placement.id,
                area: placement.area,
            });
        }
    }
}
pub fn find_drop_position(
    items: &Items,
    spatial: &SpatialQuery,
    player: Entity,
    transform: &Transform,
    item: ItemKind,
) -> Option<Vec3> {
    let size = items[item].pickup_size();
    let shape = Collider::cuboid(size.x, size.y, size.z);
    let forward = transform.rotation * Vec3::Z;
    let right = transform.rotation * Vec3::X;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    for offset in [
        forward * 1.2,
        forward * 1.7,
        forward + right * 0.8,
        forward - right * 0.8,
        -forward,
    ] {
        let origin = transform.translation + offset + Vec3::Y * 1.3;
        let Some(hit) = spatial.cast_ray(origin, Dir3::NEG_Y, 4.0, true, &filter) else {
            continue;
        };
        if hit.normal.y < 0.7 {
            continue;
        }
        let base = Vec3::new(
            origin.x,
            origin.y - hit.distance + PICKUP_GROUND_CLEARANCE_M,
            origin.z,
        );
        // Prevent a drop through a wall or into a solid object. Pickups have no physics collider.
        let center = base + Vec3::Y * (size.y * 0.5 + 0.02);
        if !spatial
            .shape_intersections(&shape, center, Quat::IDENTITY, &filter)
            .is_empty()
        {
            continue;
        }
        let start = transform.translation + Vec3::Y * 0.15;
        let delta = center - start;
        let Ok(direction) = Dir3::new(delta) else {
            continue;
        };
        if spatial
            .cast_shape(
                &shape,
                start,
                Quat::IDENTITY,
                direction,
                &ShapeCastConfig::from_max_distance(delta.length()),
                &filter,
            )
            .is_none()
        {
            return Some(base);
        }
    }
    None
}
fn drop_items(
    request: On<DropRequest>,
    items: Res<Items>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    mut inventory: PlayerWrite<Inventory>,
    players: Query<(Entity, &Transform), With<Player>>,
    spatial: SpatialQuery,
    mut notice: ResMut<InventoryNotice>,
    mut commands: Commands,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
) {
    if *state.get() != GameState::Playing || !menu.accepts(MenuTab::Inventory) {
        return;
    }
    let Ok((entity, transform)) = players.single() else {
        return;
    };
    let placement = find_drop_position(&items, &spatial, entity, transform, request.item);
    let pickup = if request.loaded_copy.is_some() {
        inventory.drop_copies(
            request.item,
            request.quantity,
            placement,
            request.loaded_copy,
        )
    } else {
        inventory.drop_stack(request.item, request.quantity, placement)
    };
    if let Some(pickup) = pickup {
        spawn_pickup(
            &items,
            &mut commands,
            &assets,
            &gltfs,
            pickup,
            placement.expect("a successful drop_stack call requires an accepted world placement"),
        );
        notice.0 = format!(
            "Dropped {} x{}",
            items[request.item].name(),
            request.quantity
        );
    } else {
        notice.0 = if placement.is_none() {
            "No clear ground nearby. Move to an open area and try again.".into()
        } else {
            "That quantity cannot be dropped.".into()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::{ContentId, test_items, test_powers},
        player::PlayerWorldExt,
    };

    #[test]
    fn manuals_teach_once_without_changing_the_active_power() {
        let mut app = App::new();
        app.insert_resource(test_items().clone())
            .insert_resource(test_powers().clone())
            .init_resource::<InventoryNotice>()
            .add_observer(read_manual);
        app.world_mut().spawn(Player::default());
        let world = app.world_mut();
        for (index, (item, power)) in [
            (ItemKind::HealManual, ContentId::new("heal")),
            (ItemKind::CrystalBoltManual, ContentId::new("crystal_bolt")),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(world.actor_data_mut::<Inventory>().add(item, 2));
            world.trigger(ReadManual(item));
            assert!(world.actor_data::<KnownPowers>().knows(power));
            assert_eq!(
                world.actor_data::<KnownPowers>().active(),
                (index > 0).then_some(ContentId::new("heal"))
            );
            assert_eq!(world.actor_data::<Inventory>().count(item), 1);
            world.trigger(ReadManual(item));
            assert_eq!(world.actor_data::<Inventory>().count(item), 1);
            assert!(
                world
                    .resource::<InventoryNotice>()
                    .0
                    .contains("already know")
            );
            if index == 0 {
                world
                    .actor_data_mut::<KnownPowers>()
                    .set_active(Some(power))
                    .expect("learned power");
            }
        }
    }

    #[test]
    fn fractional_manual_weights_accumulate_across_stacks() {
        let items = test_items();
        let mut bag = Inventory::default();
        let equipment = Equipment::default();
        assert!(bag.add(ItemKind::HealManual, 2));
        assert!(bag.add(ItemKind::CrystalBoltManual, 1));
        let expected_hg = items[ItemKind::HealManual].weight_hg() * 2
            + items[ItemKind::CrystalBoltManual].weight_hg();
        assert_eq!(bag.carried_weight_hg(&equipment, items), expected_hg);
    }

    #[test]
    fn storage_transfers_every_item_kind_in_both_directions() {
        let mut backpack = Inventory::default();
        let mut chest = Inventory::default();
        for item in crate::content::test_items().ids() {
            assert!(backpack.add(item, 1));
            assert!(backpack.transfer_to(&mut chest, item, 1));
            assert_eq!(backpack.count(item), 0);
            assert_eq!(chest.count(item), 1);
            assert!(chest.transfer_to(&mut backpack, item, 1));
            assert_eq!(backpack.count(item), 1);
            assert_eq!(chest.count(item), 0);
        }
    }

    #[test]
    fn rejected_storage_transfers_leave_both_inventories_intact() {
        let mut source = Inventory::default();
        let mut destination = Inventory::default();
        assert!(source.add(ItemKind::Scrap, 2));
        assert!(destination.add(ItemKind::Scrap, u32::MAX - 1));
        for quantity in [0, 2, 3] {
            assert!(!source.transfer_to(&mut destination, ItemKind::Scrap, quantity));
            assert_eq!(source.count(ItemKind::Scrap), 2);
            assert_eq!(destination.count(ItemKind::Scrap), u32::MAX - 1);
        }
        assert!(source.add(ItemKind::BeaconCore, 1));
        assert!(destination.add(ItemKind::BeaconCore, 1));
        assert!(!source.transfer_to(&mut destination, ItemKind::BeaconCore, 1));
        assert_eq!(source.count(ItemKind::BeaconCore), 1);
        assert_eq!(destination.count(ItemKind::BeaconCore), 1);
    }
    #[test]
    fn stacks_and_partial_full_drops_conserve_items() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Battery, 2));
        assert!(bag.add(ItemKind::Battery, 3));
        let stack = bag
            .drop_stack(ItemKind::Battery, 2, Some(Vec3::ZERO))
            .expect("dropping two of five batteries onto a valid position must return a stack");
        assert_eq!(bag.count(ItemKind::Battery), 3);
        assert_eq!(stack.quantity, 2);
        assert!(bag.add(stack.item, stack.quantity));
        assert_eq!(bag.count(ItemKind::Battery), 5);
        bag.drop_stack(ItemKind::Battery, 5, Some(Vec3::ZERO))
            .expect(
                "dropping all five remaining batteries onto a valid position must return a stack",
            );
        assert_eq!(bag.count(ItemKind::Battery), 0);
        assert!(bag.stacks.is_empty() && bag.loaded.is_empty());
    }
    #[test]
    fn rejects_invalid_quantities_and_unsafe_placement_without_loss() {
        let mut bag = Inventory::default();
        bag.add(ItemKind::Scrap, 3);
        for quantity in [0, 4, u32::MAX] {
            assert!(
                bag.drop_stack(ItemKind::Scrap, quantity, Some(Vec3::ZERO))
                    .is_none()
            );
        }
        assert!(bag.drop_stack(ItemKind::Scrap, 2, None).is_none());
        assert!(!bag.add(ItemKind::Scrap, u32::MAX));
        assert_eq!(bag.count(ItemKind::Scrap), 3);
    }
    #[test]
    fn core_cannot_be_duplicated_or_dropped() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::BeaconCore, 1));
        assert!(!bag.add(ItemKind::BeaconCore, 1));
        assert!(
            bag.drop_stack(ItemKind::BeaconCore, 1, Some(Vec3::ZERO))
                .is_none()
        );
        assert!(bag.consume_core());
        assert!(!bag.consume_core());
    }
}
