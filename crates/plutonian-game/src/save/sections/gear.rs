use crate::{
    equipment::Equipment,
    inventory::Inventory,
    lantern::LanternState,
    storage::{ChestStorage, WeaponRackStorage},
    trading::Scrip,
};

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(in crate::save) struct StoredGear {
    pub(in crate::save) inventory: Inventory<String>,
    pub(in crate::save) equipment: Equipment<String>,
    pub(in crate::save) chests: ChestStorage<String>,
    pub(in crate::save) weapon_rack: WeaponRackStorage<String>,
    pub(in crate::save) scrip: Scrip,
    pub(in crate::save) equipped_consumable: Option<String>,
    pub(in crate::save) lantern: LanternState,
}
