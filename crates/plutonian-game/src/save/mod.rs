mod capture;
mod clock;
mod content_ids;
mod header;
mod live;
mod plugin;
mod save;
#[path = "io.rs"]
mod save_io;
mod sections;
mod slot;
mod snapshot;
mod systems;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
pub(crate) mod tests;
mod types;
pub use save::*;

use crate::paths::unique_suffix;
use capture::{collected_pickups_after_renewal, project_resident_actors};
use clock::next_sleep_clock;
use header::FileHeader;
pub use live::LiveAreaRecords;
use live::restore_checkpoint_actors;
pub use live::{LiveRestoreMode, capture_area_records, restore_area_records};
use save_io::{SaveFile, invalid_save, next_save_path, write_save};
use sections::{ActorCheckpoint, ActorCheckpointBuilder, EncounterInput, LootRef, NpcInput};
use systems::{record_disposable_deaths, restore_actors, sleep_without_saving};
use types::{SavedActor, SavedEncounter, SavedWorld};

#[cfg(test)]
use save_io::{read_save, validate_fixture_placements};

#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use strum::VariantArray;

use crate::{
    GameState,
    attributes::{
        AttributeId, AttributeRanks, DerivedPools, DerivedPoolsItem, ValidatedAllocation,
    },
    camera::Orbit,
    combat::{
        ActorDefeated, CombatSystems, ConfirmedHit, ConsumableHit, Dead, Health, Hit, PowerHit,
    },
    content::{
        BackgroundId, CollectedPickups, ContentId, Items, NpcId, Npcs, PlacedPickup, Placements,
        SaveCatalogs, ShopId, Skills,
    },
    crossing::{REPAIRABLE_WAYSTONES, WaystoneRepairs, WaystoneState},
    dialogue::{Dialogue, DialogueClick},
    dungeon::DungeonProgress,
    enemy::EncounterClass,
    equipment::{Equipment, EquipmentSlot},
    experience::{
        DiscoveredLocations, Experience, ExperienceNotice, ExperienceReward, ExperienceUpdates,
        LastDiscovery, LevelGained, VisitedAreas,
    },
    food::Meal,
    guard::{GuardPost, OUTPOST_GROUP},
    hostility::Hostility,
    interaction::{
        ActiveChest, ActiveRack, CorpseLoot, InteractionSystems, LootTarget, Nearby, Target,
    },
    inventory::{
        Inventory, InventoryNotice, ItemKind, Pickup, PickupArea, pickup_scene,
        spawn_pickup_with_scene,
    },
    loading::GameAssets,
    nemi::Nemi,
    npc_flight::{FleeState, SavedFleeState},
    order::OrderRank,
    player::{CharacterProgress, MovementInput, Player, SavedProgress, request_game_over},
    player_menu::PlayerMenu,
    powers::KnownPowers,
    quest::{QuestAction, QuestJournal, SavedJournal},
    skills::{SkillModifiers, SkillRanks, validate_learned_build},
    statuses::{ActorStatuses, ConfirmedStatusEvent, StatusEventLog},
    storage::{ChestStorage, WeaponRackStorage},
    trading::{ActiveMerchant, Merchant, SavedMerchant, Scrip, ShopUnlocks},
    world::{AreaId, AreaInstance, AreaMember, SessionEntity},
};
use avian3d::prelude::Collider;
use bevy::prelude::*;
// Keep `std::io` available as `io` to the existing wire codec.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
