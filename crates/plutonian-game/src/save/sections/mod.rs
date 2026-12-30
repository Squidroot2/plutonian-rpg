//! The stored checkpoint: the one record that is bitcode-encoded into a save
//! and flattened into the inspector's JSON.
mod actor_restore;
mod actors;
mod checkpoint;
mod gear;
mod player;
mod world;

pub(super) use actor_restore::{
    ActorRecord, ActorRestore, CapturedActor, RestoreHealth, encounter_restore, npc_restore,
};
pub(super) use actors::{
    ActorCheckpoint, ActorCheckpointBuilder, EncounterInput, LootRef, NpcInput, StoredActors,
};
pub(super) use checkpoint::{Checkpoint, StoredCheckpoint};
pub(crate) use gear::GearCheckpoint;
pub(super) use gear::StoredGear;
pub(crate) use player::PlayerCheckpoint;
pub(super) use player::StoredPlayer;
pub(super) use world::StoredWorld;
