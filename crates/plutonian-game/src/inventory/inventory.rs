use super::entries;
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::Dead,
    content::{CollectedPickups, ContentId, Items, PlacedPickup, Placements, Powers},
    equipment::Equipment,
    loading::{GameAssets, PendingScene, scene_ready},
    player::Player,
    player::PlayerWrite,
    player_menu::{MenuTab, PlayerMenu},
    powers::KnownPowers,
    save::{RunSave, SavedPickup},
    world::{Area, SessionEntity, SpawnAreaContent, WorldLayout},
};

pub use crate::content::ItemKind;
pub use entries::InventoryEntry;
pub use entries::{Inventory, InventoryKey};

pub const HECTOGRAMS_PER_KILOGRAM: u64 = 10;

/// Format hectograms as kilograms without rounding or adding a unit suffix.
pub fn format_weight_kg(weight_hg: u64) -> String {
    let whole_kg = weight_hg / HECTOGRAMS_PER_KILOGRAM;
    let tenths = weight_hg % HECTOGRAMS_PER_KILOGRAM;
    if tenths == 0 {
        whole_kg.to_string()
    } else {
        format!("{whole_kg}.{tenths}")
    }
}

impl Inventory {
    pub fn carried_weight_hg(&self, equipment: &Equipment, items: &Items) -> u64 {
        self.entries()
            .map(|entry| items[entry.item].stack_weight_hg(entry.quantity()))
            .fold(equipment.weight_hg(items), u64::saturating_add)
    }
    pub fn consume_core(&mut self) -> bool {
        self.remove(ItemKind::BeaconCore, 1)
    }
    pub(crate) fn drop_entry(
        &mut self,
        key: InventoryKey,
        quantity: u32,
        placement: Option<Vec3>,
    ) -> Option<Pickup> {
        let item = self.entry(key)?.item;
        if item.is_unique_quest_item() || placement.is_none() {
            return None;
        }
        self.take_entry(key, quantity)?;
        Some(Pickup { item, quantity })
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

/// The Area that owns a loose pickup entity.
///
/// Assigned when the pickup is created — arena loot seeds on the
/// Surface, a player drop takes the player's current Area, and a restored
/// pickup takes its saved Area — so ownership never depends on inferring
/// an Area from its position. Authored pickups carry the same marker
/// alongside their [`PlacedPickup`] placement.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickupArea(pub Area);
#[derive(Event)]
pub struct DropRequest {
    pub key: InventoryKey,
    pub quantity: u32,
}

#[derive(Event)]
pub struct ReadManual(pub InventoryKey);

/// Emitted only when a Power is learned by reading a manual.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerLearned {
    pub power: ContentId,
}

/// The selected consumable kind. Its quantity always comes from the bag,
/// and the selection persists even when that quantity is zero.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct EquippedConsumable(Option<ItemKind>);

impl EquippedConsumable {
    pub fn kind(&self) -> Option<ItemKind> {
        self.0
    }

    /// Restores a checkpoint selection that has passed catalog validation.
    pub fn from_checkpoint(kind: Option<ItemKind>) -> Self {
        Self(kind)
    }

    pub fn validate_kind(items: &Items, kind: ItemKind) -> Result<(), String> {
        items.require(kind)?;
        if items[kind].consumable_effect().is_none() {
            return Err(format!("Item {kind} is not a consumable"));
        }
        Ok(())
    }
}

#[derive(Event)]
pub struct SelectConsumable(pub Option<ItemKind>);

pub fn select_consumable(
    request: On<SelectConsumable>,
    items: Res<Items>,
    mut players: Query<(&Inventory, &mut EquippedConsumable), (With<Player>, Without<Dead>)>,
) {
    let Ok((bag, mut equipped)) = players.single_mut() else {
        return;
    };
    if equipped.kind() != request.0
        && request.0.is_none_or(|kind| {
            bag.count(kind) > 0 && EquippedConsumable::validate_kind(&items, kind).is_ok()
        })
    {
        equipped.0 = request.0;
    }
}

pub(crate) fn read_manual(
    request: On<ReadManual>,
    items: Res<Items>,
    powers: Res<Powers>,
    mut commands: Commands,
    mut players: Query<(&mut Inventory, &mut KnownPowers, &AttributeRanks), With<Player>>,
    mut notice: ResMut<InventoryNotice>,
) {
    let Ok((mut inventory, mut known, ranks)) = players.single_mut() else {
        return;
    };
    let Some(power) = inventory
        .entry(request.0)
        .and_then(|entry| items[entry.item].taught_power())
    else {
        return;
    };
    let Ok(definition) = powers.get(power) else {
        return;
    };
    if known.knows(power) {
        notice.0 = format!("You already know {}.", definition.name);
        return;
    }
    let focus = ranks.rank(AttributeId::Focus);
    if focus < definition.min_focus {
        notice.0 = format!(
            "Requires Focus {} to study {} (current: {}).",
            definition.min_focus, definition.name, focus
        );
        return;
    }
    if inventory.take_entry(request.0, 1).is_some() {
        known.learn(power);
        notice.0 = format!("Learned {}.", definition.name);
        commands.trigger(PowerLearned { power });
    }
}
#[derive(Resource, Default)]
pub struct InventoryNotice(pub String);

pub struct InventoryPlugin;
impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InventoryNotice>()
            .add_observer(select_consumable)
            .add_observer(spawn_loot)
            .add_observer(drop_items)
            .add_observer(read_manual)
            .add_observer(crate::food::eat_food)
            .add_systems(crate::world::GroundArea, ground_pickups);
    }
}
/// Small gap above support for base-origin pickup models.
pub const PICKUP_GROUND_CLEARANCE_M: f32 = 0.012;
/// How far a pickup's grounding probe reaches below its provisional height.
pub const PICKUP_GROUND_PROBE_RANGE_M: f32 = 15.0;

#[derive(Component)]
struct NeedsPickupGrounding;

/// Rest a base-origin pickup model on the surface below `position`,
/// leaving it where it is when nothing is below.
fn ground_position(spatial: &SpatialQuery, position: Vec3, filter: &SpatialQueryFilter) -> Vec3 {
    // Stay below the cave roof; provisional heights are authored below any
    // ceiling over the pickup so this probe reaches the floor beneath it.
    let origin = position + Vec3::Y;
    let hit = spatial.cast_ray(
        origin,
        Dir3::NEG_Y,
        PICKUP_GROUND_PROBE_RANGE_M,
        true,
        filter,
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
    // Arena loot lies on the Surface; a checkpoint load replaces this
    // seeding with the saved stacks instead of recreating them.
    let entity = spawn_pickup(
        items,
        commands,
        assets,
        gltfs,
        Pickup { item, quantity: 1 },
        Area::Surface,
        position,
    );
    commands.entity(entity).insert(NeedsPickupGrounding);
}

fn spawn_loot(
    event: On<SpawnAreaContent>,
    items: Res<Items>,
    mut commands: Commands,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
    layout: Res<WorldLayout>,
    run: Res<RunSave>,
    placements: Res<Placements>,
    collected: Res<CollectedPickups>,
) {
    if *layout == WorldLayout::Campaign {
        spawn_authored_pickups(
            &mut commands,
            &assets,
            &gltfs,
            &items,
            &placements,
            &collected,
            event.area,
        );
    }
    if !event.seed_pickups {
        return;
    }
    if let Some(save) = run.checkpoint() {
        // A loose stack saved before a pickup became authored would
        // duplicate the authored copy spawning above, so the authored
        // entry supersedes it while it remains uncollected.
        let remaining: Vec<SavedPickup> = save
            .pickups
            .iter()
            .filter(|pickup| !superseded_by_authored(&placements, &collected, pickup))
            .cloned()
            .collect();
        spawn_saved_pickups_for_area(
            &items,
            &mut commands,
            &assets,
            &gltfs,
            &remaining,
            event.area,
        );
        return;
    }
    if event.area != Area::Surface {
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
    }
    // A fresh campaign run seeds no loose ground loot: starting weapons
    // come from the chosen background, and every world pickup is authored
    // in the placement catalog so its location is deliberate.
}
/// Whether an uncollected authored pickup already provides this saved
/// loose stack, matched on area, item, and ground position.
/// The saved height is grounded while the authored height is provisional,
/// so only the horizontal position can agree.
fn superseded_by_authored(
    placements: &Placements,
    collected: &CollectedPickups,
    pickup: &SavedPickup,
) -> bool {
    placements.pickups().any(|entry| {
        entry.area == pickup.area
            && entry.stack.item == pickup.stack.item
            && entry.position[0] == pickup.position[0]
            && entry.position[2] == pickup.position[2]
            && !collected.0.contains(&entry.id)
    })
}

fn spawn_authored_pickups(
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    items: &Items,
    placements: &Placements,
    collected: &CollectedPickups,
    area: Area,
) {
    for placement in placements
        .pickups()
        .filter(|entry| entry.area == area && !collected.0.contains(&entry.id))
    {
        let entity = spawn_placed_pickup(
            items,
            commands,
            assets,
            gltfs,
            placement,
            placement.position.into(),
        );
        commands.entity(entity).insert(NeedsPickupGrounding);
    }
}

fn spawn_placed_pickup(
    items: &Items,
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    placement: &crate::content::PickupPlacement,
    position: Vec3,
) -> Entity {
    let entity = spawn_pickup_with_scene(
        commands,
        placement_scene(assets, gltfs, placement),
        items[placement.stack.item].name().to_owned(),
        placement.stack,
        placement.area,
        position,
    );
    commands.entity(entity).insert(PlacedPickup {
        id: placement.id,
        area: placement.area,
    });
    entity
}

/// The scene handle an authored placement spawns with: renewing placements use
/// their item's outcrop model when one is defined, and fall back to the loose
/// pickup model otherwise.
pub fn placement_scene(
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    placement: &crate::content::PickupPlacement,
) -> Handle<bevy::world_serialization::WorldAsset> {
    if placement.renews
        && let Some(outcrop) = assets.outcrops.get(&placement.stack.item)
    {
        return gltfs
            .get(outcrop)
            .expect("outcrop glTF assets must remain loaded after validation so renewing placements can be spawned")
            .scenes[0]
            .clone();
    }
    pickup_scene(assets, gltfs, placement.stack.item)
}

/// The scene handle a pickup of `item` spawns with.
pub fn pickup_scene(
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    item: ItemKind,
) -> Handle<bevy::world_serialization::WorldAsset> {
    gltfs
        .get(&assets.pickups[&item])
        .expect("pickup glTF assets must remain loaded after validation so initial and dropped pickups can be spawned")
        .scenes[0]
        .clone()
}

pub fn spawn_pickup(
    items: &Items,
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    pickup: Pickup,
    area: Area,
    position: Vec3,
) -> Entity {
    spawn_pickup_with_scene(
        commands,
        pickup_scene(assets, gltfs, pickup.item),
        items[pickup.item].name().to_owned(),
        pickup,
        area,
        position,
    )
}

/// Spawn a pickup entity from a pre-resolved scene and display name, for
/// callers that hold a `World` rather than asset resources (live-record
/// restoration). The entity carries the same session, ownership, scene,
/// and readiness components as [`spawn_pickup`].
pub fn spawn_pickup_with_scene(
    commands: &mut Commands,
    scene: Handle<bevy::world_serialization::WorldAsset>,
    name: String,
    pickup: Pickup,
    area: Area,
    position: Vec3,
) -> Entity {
    let entity = commands
        .spawn((
            SessionEntity,
            Name::new(name),
            pickup,
            PickupArea(area),
            PendingScene,
            WorldAssetRoot(scene),
            Transform::from_translation(position),
        ))
        .observe(scene_ready)
        .id();
    crate::world::own_in_area(commands, entity, area);
    entity
}

/// Spawn the saved loose stacks owned by one Area, each under its saved
/// ownership. Reconstruction for a requested Area uses this filter so
/// identical stacks at one position in two Areas never cross over.
pub(crate) fn spawn_saved_pickups_for_area(
    items: &Items,
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    pickups: &[SavedPickup],
    area: Area,
) {
    for pickup in pickups.iter().filter(|pickup| pickup.area == area) {
        spawn_pickup(
            items,
            commands,
            assets,
            gltfs,
            pickup.stack,
            pickup.area,
            pickup.position.into(),
        );
    }
}
fn ground_pickups(
    scope: Res<crate::world::GroundingArea>,
    colliders: Query<(Entity, Option<&crate::world::AreaMember>), With<Collider>>,
    mut pickups: Query<
        (Entity, &crate::world::AreaMember, &mut Transform),
        With<NeedsPickupGrounding>,
    >,
    spatial: SpatialQuery,
    mut commands: Commands,
) {
    let filter =
        SpatialQueryFilter::from_excluded_entities(scope.exclude_other_colliders(colliders.iter()));
    for (entity, owner, mut transform) in &mut pickups {
        if !scope.owns(owner) {
            continue;
        }
        transform.translation = ground_position(&spatial, transform.translation, &filter);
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
            let position = ground_position(
                &spatial,
                placement.position.into(),
                &SpatialQueryFilter::default(),
            );
            spawn_placed_pickup(&items, &mut commands, &assets, &gltfs, placement, position);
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
    players: Query<(Entity, &Transform, &Player), With<Player>>,
    spatial: SpatialQuery,
    mut notice: ResMut<InventoryNotice>,
    mut commands: Commands,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
) {
    if *state.get() != GameState::Playing || !menu.accepts(MenuTab::Inventory) {
        return;
    }
    let Ok((entity, transform, player)) = players.single() else {
        return;
    };
    let Some(item) = inventory.entry(request.key).map(|entry| entry.item) else {
        notice.0 = "That item is no longer in the bag.".into();
        return;
    };
    let placement = find_drop_position(&items, &spatial, entity, transform, item);
    let pickup = inventory.drop_entry(request.key, request.quantity, placement);
    if let Some(pickup) = pickup {
        spawn_pickup(
            &items,
            &mut commands,
            &assets,
            &gltfs,
            pickup,
            player.area,
            placement.expect("a successful drop requires an accepted world placement"),
        );
        notice.0 = format!("Dropped {} x{}", items[item].name(), request.quantity);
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
    fn weight_display_omits_zero_tenths_and_keeps_every_nonzero_digit() {
        assert_eq!(format_weight_kg(0), "0");
        assert_eq!(format_weight_kg(5), "0.5");
        assert_eq!(format_weight_kg(20), "2");
        assert_eq!(format_weight_kg(21), "2.1");
        assert_eq!(format_weight_kg(u64::MAX), "1844674407370955161.5");
    }

    #[derive(Resource, Default)]
    struct LearnedLog(Vec<ContentId>);

    #[test]
    fn manuals_teach_once_without_changing_the_active_power() {
        let mut app = App::new();
        app.insert_resource(test_items().clone())
            .insert_resource(test_powers().clone())
            .init_resource::<InventoryNotice>()
            .init_resource::<LearnedLog>()
            .add_observer(read_manual)
            .add_observer(|event: On<PowerLearned>, mut log: ResMut<LearnedLog>| {
                log.0.push(event.power);
            });
        app.world_mut().spawn(Player::default());
        let world = app.world_mut();
        for (index, (item, power)) in [
            (ItemKind::HealManual, ContentId::new("heal")),
            (ItemKind::CrystalBoltManual, ContentId::new("crystal_bolt")),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(
                world
                    .actor_data_mut::<Inventory>()
                    .add(item, 2, test_items())
            );
            let [first, second]: [_; 2] = world
                .actor_data::<Inventory>()
                .entries_of(item)
                .map(|entry| entry.key)
                .collect::<Vec<_>>()
                .try_into()
                .expect("two manuals");
            world.trigger(ReadManual(second));
            world.flush();
            assert!(world.actor_data::<KnownPowers>().knows(power));
            assert_eq!(
                world.actor_data::<KnownPowers>().active(),
                (index > 0).then_some(ContentId::new("heal"))
            );
            assert_eq!(world.actor_data::<Inventory>().count(item), 1);
            assert!(world.actor_data::<Inventory>().entry(second).is_none());
            assert_eq!(world.resource::<LearnedLog>().0.last(), Some(&power));
            let learned_count = world.resource::<LearnedLog>().0.len();
            world.resource_mut::<InventoryNotice>().0.clear();
            world.trigger(ReadManual(second));
            world.flush();
            assert!(world.resource::<InventoryNotice>().0.is_empty());
            assert_eq!(world.resource::<LearnedLog>().0.len(), learned_count);
            world.trigger(ReadManual(first));
            world.flush();
            assert_eq!(world.actor_data::<Inventory>().count(item), 1);
            assert!(
                world
                    .resource::<InventoryNotice>()
                    .0
                    .contains("already know")
            );
            assert_eq!(world.resource::<LearnedLog>().0.len(), learned_count);
            if index == 0 {
                world
                    .actor_data_mut::<KnownPowers>()
                    .set_active(Some(power))
                    .expect("learned power");
            }
        }
        assert_eq!(
            world.resource::<LearnedLog>().0,
            vec![ContentId::new("heal"), ContentId::new("crystal_bolt")]
        );
    }

    #[test]
    fn manual_study_requires_confirmed_focus_and_emits_power_learned() {
        use crate::{
            attributes::AttributeAllocationDraft,
            food::{Meal, MealEffects, PoolBonus},
        };

        let heal = ContentId::new("heal");
        let gated_powers: Powers = ron::from_str(
            r#"[
                (
                    id: "heal",
                    name: "Heal",
                    targeting: SelfHeal(strength: 30),
                    cost: 40,
                    cast_s: 1.0,
                    min_focus: 15,
                ),
            ]"#,
        )
        .expect("gated power catalog");
        let min_focus = gated_powers.get(heal).expect("heal definition").min_focus;
        let below_min = min_focus - 1;

        let mut app = App::new();
        app.insert_resource(test_items().clone())
            .insert_resource(gated_powers)
            .init_resource::<InventoryNotice>()
            .init_resource::<LearnedLog>()
            .add_observer(read_manual)
            .add_observer(|event: On<PowerLearned>, mut log: ResMut<LearnedLog>| {
                log.0.push(event.power);
            });
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                AttributeRanks::default().with_rank(AttributeId::Focus, below_min),
            ))
            .id();

        let world = app.world_mut();
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::HealManual, 1, test_items())
        );
        let key = world
            .actor_data::<Inventory>()
            .entries_of(ItemKind::HealManual)
            .next()
            .expect("carried manual")
            .key;

        // Confirmed Focus below min_focus refuses cleanly without consuming the manual.
        world.trigger(ReadManual(key));
        world.flush();
        assert!(!world.actor_data::<KnownPowers>().knows(heal));
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::HealManual),
            1
        );
        assert!(world.resource::<LearnedLog>().0.is_empty());
        assert!(
            world
                .resource::<InventoryNotice>()
                .0
                .contains(&format!("Focus {min_focus}"))
        );

        // Temporary meal bonuses never satisfy min_focus.
        world.resource_mut::<InventoryNotice>().0.clear();
        world.entity_mut(player).insert(Meal::eaten(MealEffects {
            health: None,
            stamina: None,
            uumma: Some(PoolBonus::Fortify(200)),
        }));
        world.trigger(ReadManual(key));
        world.flush();
        assert!(!world.actor_data::<KnownPowers>().knows(heal));
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::HealManual),
            1
        );
        assert!(world.resource::<LearnedLog>().0.is_empty());
        assert!(
            world
                .resource::<InventoryNotice>()
                .0
                .contains(&format!("Focus {min_focus}"))
        );

        // Confirming Focus up to min_focus allows studying the carried manual and consumes it.
        let mut draft =
            AttributeAllocationDraft::new(world.actor_data::<AttributeRanks>().clone(), 1)
                .expect("valid allocation draft");
        draft
            .increase(AttributeId::Focus)
            .expect("stage focus rank");
        let confirmed = draft.confirm();
        *world.actor_data_mut::<AttributeRanks>() = confirmed.ranks().clone();
        world.entity_mut(player).insert(Meal::default());

        world.trigger(ReadManual(key));
        world.flush();
        assert!(world.actor_data::<KnownPowers>().knows(heal));
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::HealManual),
            0
        );
        assert_eq!(world.resource::<LearnedLog>().0, vec![heal]);
    }

    #[test]
    fn fractional_manual_weights_accumulate_across_stacks() {
        let items = test_items();
        let mut bag = Inventory::default();
        let equipment = Equipment::default();
        assert!(bag.add(ItemKind::HealManual, 2, items));
        assert!(bag.add(ItemKind::CrystalBoltManual, 1, items));
        let expected_hg = items[ItemKind::HealManual].weight_hg() * 2
            + items[ItemKind::CrystalBoltManual].weight_hg();
        assert_eq!(bag.carried_weight_hg(&equipment, items), expected_hg);
    }

    #[test]
    fn storage_transfers_every_item_kind_in_both_directions() {
        let mut backpack = Inventory::default();
        let mut chest = Inventory::default();
        for item in test_items().ids() {
            assert!(backpack.add(item, 1, test_items()));
            let key = backpack
                .entries_of(item)
                .next()
                .expect("backpack entry")
                .key;
            assert!(backpack.transfer_entry(&mut chest, key, 1));
            assert_eq!(backpack.count(item), 0);
            assert_eq!(chest.count(item), 1);
            let key = chest.entries_of(item).next().expect("chest entry").key;
            assert!(chest.transfer_entry(&mut backpack, key, 1));
            assert_eq!(backpack.count(item), 1);
            assert_eq!(chest.count(item), 0);
        }
    }

    #[test]
    fn bag_and_chest_entries_follow_the_catalog_type() {
        let catalog = include_str!("../../../../data/items/catalog.item.ron");
        let quest_catalog: Items =
            ron::from_str(&catalog.replace("kind: Bulky", "kind: QuestItem"))
                .expect("catalog with a second quest item");
        let items = test_items();
        let soup = ItemKind::parse("worm_shroom_soup").expect("food fixture");
        for (catalog, item, entry_count) in [
            (items, ItemKind::MethanePouch, 1),
            (items, soup, 1),
            (items, ItemKind::LargeBoulder, 1),
            (items, ItemKind::MethaneMusket, 3),
            (items, ItemKind::FieldArmor, 3),
            (items, ItemKind::HealManual, 3),
            (&quest_catalog, ItemKind::LargeBoulder, 3),
        ] {
            let mut bag = Inventory::default();
            let mut chest = Inventory::default();
            assert!(bag.add(item, 1, catalog));
            assert!(bag.add(item, 2, catalog));
            assert_eq!(bag.count(item), 3);
            assert_eq!(
                bag.entries().filter(|entry| entry.item == item).count(),
                entry_count
            );
            let entries: Vec<_> = bag.entries_of(item).copied().collect();
            for entry in entries {
                assert!(bag.transfer_entry(&mut chest, entry.key, entry.quantity()));
            }
            assert_eq!(chest.count(item), 3);
            assert_eq!(
                chest.entries().filter(|entry| entry.item == item).count(),
                entry_count
            );
            assert!(chest.validate_catalog(catalog).is_ok());
        }
        let mut bag = Inventory::default();
        assert!(!bag.deposit(ItemKind::FieldArmor, 1, 1, items));
        assert!(!bag.deposit(soup, 1, 1, items));
    }

    #[test]
    fn exact_transfer_is_atomic_and_a_stale_key_does_not_select_another_weapon() {
        let items = test_items();
        let item = ItemKind::MethaneMusket;
        let mut bag = Inventory::default();
        let mut chest = Inventory::default();
        assert!(bag.deposit(item, 2, 1, items));
        let keys: Vec<_> = bag.entries().map(|entry| entry.key).collect();
        assert!(chest.add(ItemKind::Scrap, 1, items));
        chest.next_key = u32::MAX - 1;
        let before = (bag.clone(), chest.clone());
        assert!(!bag.transfer_entry(&mut chest, keys[0], 2));
        assert_eq!((&bag, &chest), (&before.0, &before.1));

        assert!(bag.transfer_entry(&mut chest, keys[1], 1));
        assert!(bag.entry(keys[0]).expect("loaded copy survives").loaded());
        assert_eq!(chest.loaded_count(item), 0);
        let before = (bag.clone(), chest.clone());
        assert!(!bag.transfer_entry(&mut chest, keys[0], 1));
        assert!(!bag.transfer_entry(&mut chest, keys[1], 1));
        assert!(bag.take_entry(keys[1], 1).is_none());
        assert_eq!((bag, chest), before);
    }

    #[test]
    fn rejected_storage_transfers_leave_both_inventories_intact() {
        let mut source = Inventory::default();
        let mut destination = Inventory::default();
        assert!(source.add(ItemKind::Scrap, 2, test_items()));
        assert!(destination.add(ItemKind::Scrap, u32::MAX - 1, test_items()));
        let scrap = source
            .entries_of(ItemKind::Scrap)
            .next()
            .expect("scrap stack")
            .key;
        for quantity in [0, 2, 3] {
            assert!(!source.transfer_entry(&mut destination, scrap, quantity));
            assert_eq!(source.count(ItemKind::Scrap), 2);
            assert_eq!(destination.count(ItemKind::Scrap), u32::MAX - 1);
        }
        assert!(source.add(ItemKind::BeaconCore, 1, test_items()));
        assert!(destination.add(ItemKind::BeaconCore, 1, test_items()));
        let core = source
            .entries_of(ItemKind::BeaconCore)
            .next()
            .expect("beacon core")
            .key;
        assert!(!source.transfer_entry(&mut destination, core, 1));
        assert_eq!(source.count(ItemKind::BeaconCore), 1);
        assert_eq!(destination.count(ItemKind::BeaconCore), 1);
    }
    #[test]
    fn stacks_and_partial_full_drops_conserve_items() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Battery, 2, test_items()));
        assert!(bag.add(ItemKind::Battery, 3, test_items()));
        let key = bag.entries().next().expect("battery stack").key;
        let stack = bag
            .drop_entry(key, 2, Some(Vec3::ZERO))
            .expect("dropping two of five batteries onto a valid position must return a stack");
        assert_eq!(bag.count(ItemKind::Battery), 3);
        assert_eq!(stack.quantity, 2);
        assert!(bag.add(stack.item, stack.quantity, test_items()));
        assert_eq!(bag.count(ItemKind::Battery), 5);
        bag.drop_entry(key, 5, Some(Vec3::ZERO)).expect(
            "dropping all five remaining batteries onto a valid position must return a stack",
        );
        assert_eq!(bag.count(ItemKind::Battery), 0);
        assert!(bag.entries().next().is_none());
    }
    #[test]
    fn dropping_one_individual_entry_leaves_its_neighbor_and_can_be_picked_back_up() {
        let item = ItemKind::ScatterPistol;
        let mut bag = Inventory::default();
        assert!(bag.deposit(item, 2, 1, test_items()));
        let loaded = bag.entries_of(item).next().expect("loaded pistol").key;
        let empty = bag.entries_of(item).last().expect("empty pistol").key;
        assert!(bag.drop_entry(loaded, 2, Some(Vec3::ZERO)).is_none());
        assert!(bag.drop_entry(loaded, 1, None).is_none());
        let pickup = bag
            .drop_entry(loaded, 1, Some(Vec3::ZERO))
            .expect("drop the selected pistol");
        assert!(bag.entry(loaded).is_none());
        assert!(!bag.entry(empty).expect("untouched pistol").loaded());
        assert!(bag.add(pickup.item, pickup.quantity, test_items()));
        assert_eq!(bag.count(item), 2);
        assert_eq!(bag.loaded_count(item), 0);
        assert!(bag.drop_entry(loaded, 1, Some(Vec3::ZERO)).is_none());
    }

    #[test]
    fn rejects_invalid_quantities_and_unsafe_placement_without_loss() {
        let mut bag = Inventory::default();
        bag.add(ItemKind::Scrap, 3, test_items());
        let key = bag.entries().next().expect("scrap stack").key;
        for quantity in [0, 4, u32::MAX] {
            assert!(bag.drop_entry(key, quantity, Some(Vec3::ZERO)).is_none());
        }
        assert!(bag.drop_entry(key, 2, None).is_none());
        assert!(!bag.add(ItemKind::Scrap, u32::MAX, test_items()));
        assert_eq!(bag.count(ItemKind::Scrap), 3);
    }
    #[test]
    fn authored_pickups_supersede_saved_loose_copies_at_the_same_ground_position() {
        use crate::save::SavedPickup as Saved;
        let placements = crate::content::test_placements();
        let authored = placements
            .pickups()
            .find(|entry| entry.stack.item == ItemKind::ReinforcedArmor)
            .expect("the reinforced armor is authored");
        let saved = Saved {
            stack: authored.stack,
            area: authored.area,
            position: [authored.position[0], 0.75, authored.position[2]],
        };
        let collected = CollectedPickups::default();
        assert!(superseded_by_authored(placements, &collected, &saved));

        let mut gathered = CollectedPickups::default();
        gathered.0.insert(authored.id);
        assert!(
            !superseded_by_authored(placements, &gathered, &saved),
            "a collected authored pickup must not supersede a dropped copy"
        );

        let dropped_elsewhere = Saved {
            position: [authored.position[0] + 1.0, 0.75, authored.position[2]],
            ..saved
        };
        assert!(!superseded_by_authored(
            placements,
            &collected,
            &dropped_elsewhere
        ));
    }

    #[test]
    fn saved_pickups_spawn_only_for_the_requested_area_with_their_ownership() {
        use crate::save::SavedPickup as Saved;
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        let items = test_items().clone();
        let mut gltfs = Assets::<Gltf>::default();
        let pickup_handle = gltfs.add(crate::loading::test_gltf());
        app.insert_resource(items.clone())
            .insert_resource(gltfs)
            .insert_resource(crate::loading::GameAssets::test_stub(&items, pickup_handle));
        let stack = Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        };
        let saved = std::sync::Arc::new(vec![
            Saved {
                stack,
                area: Area::Surface,
                position: [1.0, 2.0, 3.0],
            },
            Saved {
                stack,
                area: Area::WormNest,
                position: [1.0, 2.0, 3.0],
            },
        ]);
        let spawned = saved.clone();
        app.world_mut()
            .run_system_once(
                move |items: Res<Items>,
                      mut commands: Commands,
                      assets: Res<GameAssets>,
                      gltfs: Res<Assets<Gltf>>| {
                    spawn_saved_pickups_for_area(
                        &items,
                        &mut commands,
                        &assets,
                        &gltfs,
                        &spawned,
                        Area::WormNest,
                    );
                },
            )
            .expect("saved pickup spawn system");
        app.world_mut().flush();
        let found: Vec<_> = {
            let mut query = app
                .world_mut()
                .query::<(&Pickup, &PickupArea, &Transform, &WorldAssetRoot)>();
            query
                .iter(app.world())
                .map(|(found_stack, owner, transform, _)| {
                    (*found_stack, owner.0, transform.translation)
                })
                .collect()
        };
        assert_eq!(
            found,
            vec![(stack, Area::WormNest, Vec3::new(1.0, 2.0, 3.0))],
            "only the requested Area's identical stack spawns, with its ownership"
        );
        assert_eq!(saved[0].area, Area::Surface);
    }

    #[test]
    fn cellar_key_cannot_be_duplicated_or_dropped() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::CellarKey, 1, test_items()));
        assert!(!bag.add(ItemKind::CellarKey, 1, test_items()));
        assert_eq!(bag.count(ItemKind::CellarKey), 1);
        let key = bag.entries().next().expect("carried cellar key").key;
        assert!(bag.drop_entry(key, 1, Some(Vec3::ZERO)).is_none());
        assert_eq!(
            bag.count(ItemKind::CellarKey),
            1,
            "a refused drop retains the key"
        );
    }

    #[test]
    fn core_cannot_be_duplicated_or_dropped() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::BeaconCore, 1, test_items()));
        assert!(!bag.add(ItemKind::BeaconCore, 1, test_items()));
        let key = bag.entries().next().expect("carried Core").key;
        assert!(bag.drop_entry(key, 1, Some(Vec3::ZERO)).is_none());
        assert!(bag.consume_core());
        assert!(!bag.consume_core());
    }

    #[test]
    fn renewing_placements_use_outcrop_scenes_and_leave_one_time_loot_collected() {
        use bevy::ecs::system::RunSystemOnce;
        use bevy::world_serialization::WorldAsset;

        let mut app = crate::test_app::base_app(std::time::Duration::from_millis(20));
        app.init_asset::<Gltf>()
            .init_asset::<WorldAsset>()
            .init_resource::<Messages<crate::save::RenewArea>>()
            .init_resource::<CollectedPickups>();
        let items = test_items().clone();
        let (pickup_scene_handle, outcrop_scene_handle) = {
            let mut scenes = app.world_mut().resource_mut::<Assets<WorldAsset>>();
            (
                scenes.add(WorldAsset::new(World::new())),
                scenes.add(WorldAsset::new(World::new())),
            )
        };
        assert_ne!(pickup_scene_handle, outcrop_scene_handle);
        let (pickup_gltf, outcrop_gltf) = {
            let mut gltfs = app.world_mut().resource_mut::<Assets<Gltf>>();
            let mut pickup = crate::loading::test_gltf();
            pickup.scenes = vec![pickup_scene_handle.clone()];
            let mut outcrop = crate::loading::test_gltf();
            outcrop.scenes = vec![outcrop_scene_handle.clone()];
            (gltfs.add(pickup), gltfs.add(outcrop))
        };
        let mut assets = GameAssets::test_stub(&items, pickup_gltf);
        assets
            .outcrops
            .insert(ItemKind::TholinResin, outcrop_gltf.clone());
        assets.outcrops.insert(ItemKind::FrostCrystal, outcrop_gltf);
        let placements: Placements = ron::from_str(
            r#"(
                starter_stock: [
                    (chest: Lamp, stacks: []),
                    (chest: Supply, stacks: []),
                    (chest: Gear, stacks: []),
                ],
                pickups: [
                    (id: "renew_tholin", area: Surface, position: (0.0, 1.0, 0.0), stack: (item: "tholin_resin", quantity: 1), renews: true),
                    (id: "renew_frost", area: Surface, position: (2.0, 1.0, 0.0), stack: (item: "frost_crystal", quantity: 1), renews: true),
                    (id: "once_frost", area: Surface, position: (4.0, 1.0, 0.0), stack: (item: "frost_crystal", quantity: 1)),
                    (id: "renew_cord", area: Surface, position: (6.0, 1.0, 0.0), stack: (item: "basalt_cord", quantity: 1), renews: true),
                    (id: "once_scrap", area: Surface, position: (8.0, 1.0, 0.0), stack: (item: "scrap", quantity: 1)),
                ],
                encounters: [],
            )"#,
        )
        .expect("placement fixture parses");

        {
            let gltfs = app.world().resource::<Assets<Gltf>>();
            for (id, expected) in [
                ("renew_tholin", &outcrop_scene_handle),
                ("renew_frost", &outcrop_scene_handle),
                ("once_frost", &pickup_scene_handle),
                ("renew_cord", &pickup_scene_handle),
                ("once_scrap", &pickup_scene_handle),
            ] {
                let placement = placements
                    .pickups()
                    .find(|entry| entry.id == ContentId::new(id))
                    .expect("fixture placement exists");
                assert_eq!(
                    placement_scene(&assets, gltfs, placement),
                    *expected,
                    "{id} must select the expected scene"
                );
            }
        }

        let ids: Vec<_> = placements.pickups().map(|entry| entry.id).collect();
        app.world_mut().resource_mut::<CollectedPickups>().0 = ids.into_iter().collect();
        app.insert_resource(assets).insert_resource(placements);
        app.finish();
        app.cleanup();

        app.world_mut()
            .write_message(crate::save::RenewArea(Area::Surface));
        app.world_mut()
            .run_system_once(renew_pickups)
            .expect("renew_pickups runs");
        app.world_mut().flush();

        let mut query = app.world_mut().query::<(&PlacedPickup, &WorldAssetRoot)>();
        let spawned: std::collections::BTreeMap<_, _> = query
            .iter(app.world())
            .map(|(placed, root)| (placed.id, root.0.clone()))
            .collect();
        assert_eq!(
            spawned,
            std::collections::BTreeMap::from([
                (ContentId::new("renew_tholin"), outcrop_scene_handle.clone()),
                (ContentId::new("renew_frost"), outcrop_scene_handle),
                (ContentId::new("renew_cord"), pickup_scene_handle),
            ])
        );
        let collected = &app.world().resource::<CollectedPickups>().0;
        assert!(collected.contains(&ContentId::new("once_frost")));
        assert!(collected.contains(&ContentId::new("once_scrap")));
    }
}
