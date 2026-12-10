mod capture;
mod clock;
mod content_ids;
mod live;
mod plugin;
// Keep `std::io` available as `io` to the existing wire codec.
#[path = "save/io.rs"]
mod save_io;
mod slot;
mod snapshot;
mod systems;
mod types;

#[cfg(test)]
mod tests;

pub(crate) use clock::{RenewArea, RespawnClock};
pub(crate) use plugin::{SaveNotice, SavePlugin};
pub(crate) use save_io::{
    create_from_json, data_path, inspection_data, inspection_schema, read_save,
};
#[expect(
    unused_imports,
    reason = "Preserve the crate-level SaveEntry path even though callers infer the type"
)]
pub(crate) use slot::SaveEntry;
pub(crate) use slot::{RunSave, SaveSlot};
pub(crate) use snapshot::Snapshot;
pub(crate) use systems::{reset_session, save_at_bed};
pub(crate) use types::{
    Bed, BedSaveSet, EncounterId, SaveAtBed, SavedExperience, SavedNpc, SavedPickup,
    SleepEffectsSet, SleepWithoutSaving,
};

use capture::{
    capture_corpse_loot, capture_encounters, capture_experience, capture_npcs,
    collected_pickups_after_renewal,
};
use clock::next_sleep_clock;
use live::LiveAreaRecords;
#[cfg(test)]
use live::{LiveRestoreMode, capture_area_records, restore_area_records};
use save_io::{invalid_save, next_save_path, set_cavern_defeats, unique_suffix, write_save};
use systems::{record_disposable_deaths, restore_actors, sleep_without_saving};
use types::{SavedActor, SavedEncounter, SavedWorld};

#[cfg(test)]
use plugin::select_save_directory;
#[cfg(test)]
use save_io::validate_fixture_placements;

#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use strum::VariantArray;

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, DerivedPools, DerivedPoolsItem},
    camera::Orbit,
    combat::{ActorDefeated, CombatSystems, ConfirmedHit, Dead, Health, Hit},
    content::{
        BackgroundId, CollectedPickups, ContentId, Items, NpcId, PlacedPickup, Placements, Powers,
        Recipes,
    },
    dialogue::{Dialogue, DialogueClick},
    dungeon::DungeonProgress,
    enemy::EncounterClass,
    equipment::{Equipment, EquipmentSlot},
    experience::{
        DiscoveredLocations, Experience, ExperienceNotice, ExperienceReward, ExperienceUpdates,
        LastDiscovery,
    },
    food::Meal,
    guard::{self, GuardPost, OutpostSecurity},
    interaction::{
        ActiveChest, ActiveRack, CorpseLoot, InteractionSystems, LootTarget, Nearby, Target,
    },
    inventory::{
        Inventory, InventoryNotice, ItemKind, Pickup, PickupArea, pickup_scene,
        spawn_pickup_with_scene,
    },
    loading::GameAssets,
    nemi::{self, FleeState, Nemi, SavedFleeState},
    player::{CharacterProgress, MovementInput, Player, SavedProgress},
    powers::KnownPowers,
    quest::{QuestAction, QuestJournal, SavedJournal},
    storage::{ChestStorage, WeaponRackStorage},
    trading::{ActiveMerchant, Merchant, RESTOCK_DAYS, SavedMerchant, Scrip, ShopUnlocks},
    ui::death_screen::request_game_over,
    ui::inventory_ui::InventoryUiState,
    ui::menu_ui::PlayerMenu,
    ui::quest_ui::{QuestSelection, QuestSubtab},
    world::{Area, SessionEntity},
};
use avian3d::prelude::Collider;
use bevy::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

// Four magic bytes followed by the little-endian save schema version.
const HEADER: &[u8; 6] = b"PLUT\x23\x00";
pub(crate) const SAVE_FORMAT_VERSION: u16 = u16::from_le_bytes([HEADER[4], HEADER[5]]);
const MAX_SAVE_BYTES: usize = 1024 * 1024;

const OLD_RELAY: ContentId = ContentId::new("old_relay");
pub(crate) const RESPAWN_DAYS: u32 = RESTOCK_DAYS;
