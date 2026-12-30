use std::collections::BTreeMap;

use bevy::{gltf::Gltf, prelude::*};
use strum::VariantArray;

use crate::{
    content::Items,
    inventory::{Inventory, ItemKind},
    loading::{GameAssets, PendingScene, scene_ready},
    world::{SessionEntity, SpawnAreaContent, WorldLayout},
};

mod transfer;
pub use transfer::{
    ChestMove, RackMove, StorageError, TransferAmount, transfer_chest, transfer_rack,
};

pub struct StoragePlugin;

impl Plugin for StoragePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ChestStorage>()
            .init_resource::<WeaponRackStorage>()
            .add_observer(spawn_chests)
            .add_systems(Update, sync_rack_display);
    }
}

#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    VariantArray,
    bitcode::Encode,
    bitcode::Decode,
    serde::Deserialize,
    serde::Serialize,
    schemars::JsonSchema,
)]
pub enum ChestId {
    Lamp,
    Supply,
    Gear,
}

impl ChestId {
    pub fn name(self) -> &'static str {
        match self {
            Self::Lamp => "Lamp chest",
            Self::Supply => "Supply chest",
            Self::Gear => "Gear chest",
        }
    }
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

fn spawn_chests(event: On<SpawnAreaContent>, layout: Res<WorldLayout>, mut commands: Commands) {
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
            Transform::from_translation(position),
        ));
    }
    commands.spawn((
        SessionEntity,
        WeaponRack,
        Name::new(RACK_NAME),
        Transform::from_translation(RACK_POSITION),
        Visibility::default(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_items;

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
