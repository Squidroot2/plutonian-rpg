use super::{StoredActors, StoredGear, StoredPlayer, StoredWorld};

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
pub(in crate::save) struct Checkpoint<P, G, A, W> {
    #[serde(flatten)]
    pub(in crate::save) player: P,
    #[serde(flatten)]
    pub(in crate::save) gear: G,
    #[serde(flatten)]
    pub(in crate::save) actors: A,
    #[serde(flatten)]
    pub(in crate::save) world: W,
}

/// The checkpoint with authored IDs stored as stable strings.
pub(in crate::save) type StoredCheckpoint =
    Checkpoint<StoredPlayer, StoredGear, StoredActors, StoredWorld>;
