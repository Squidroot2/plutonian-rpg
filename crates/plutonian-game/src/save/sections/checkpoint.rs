use super::{StoredActors, StoredGear, StoredPlayer, StoredWorld};
use crate::{inventory::ItemKind, save::invalid_save};
use std::io;

/// A durable morning split by owning domain.
/// Field order is the binary payload order;
/// JSON flattens all four sections into one object.
#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub struct Checkpoint<P, G, A, W> {
    #[serde(flatten)]
    pub(crate) player: P,
    #[serde(flatten)]
    pub(crate) gear: G,
    #[serde(flatten)]
    pub(crate) actors: A,
    #[serde(flatten)]
    pub(crate) world: W,
}

/// The checkpoint with authored IDs stored as stable strings.
pub(in crate::save) type StoredCheckpoint =
    Checkpoint<StoredPlayer, StoredGear, StoredActors, StoredWorld>;

pub(in crate::save) fn string_item(id: ItemKind) -> String {
    id.as_str().to_owned()
}

pub(in crate::save) fn parse_item(id: &str) -> io::Result<ItemKind> {
    ItemKind::parse(id).map_err(invalid_save)
}
