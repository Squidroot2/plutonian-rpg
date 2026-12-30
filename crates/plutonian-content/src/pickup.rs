//! A quantity of one item, as loot, placements, loadouts and saves name it.

use crate::ItemKind;

#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(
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
