mod capture;
mod clock;
mod content_ids;
mod live;
mod plugin;
mod save;
#[path = "io.rs"]
mod save_io;
mod slot;
mod snapshot;
mod systems;
#[cfg(test)]
mod tests;
mod types;
pub(crate) use save::*;

use capture::{
    capture_corpse_loot, capture_encounters, capture_experience, capture_npcs,
    collected_pickups_after_renewal,
};
use clock::next_sleep_clock;
pub(crate) use live::LiveAreaRecords;
pub(crate) use live::{LiveRestoreMode, capture_area_records, restore_area_records};
use save_io::{invalid_save, next_save_path, set_cavern_defeats, unique_suffix, write_save};
use systems::{record_disposable_deaths, restore_actors, sleep_without_saving};
use types::{SavedActor, SavedEncounter, SavedWorld};

#[cfg(test)]
use save_io::validate_fixture_placements;

#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use strum::VariantArray;

use crate::{
    GameState,
    attributes::{
        AttributeId, AttributeRanks, DerivedPools, DerivedPoolsItem, ValidatedAllocation,
    },
    camera::Orbit,
    combat::{ActorDefeated, CombatSystems, ConfirmedHit, Dead, Health, Hit},
    content::{
        BackgroundId, CollectedPickups, ContentId, Items, NpcId, PlacedPickup, Placements, Powers,
        Recipes, Skills,
    },
    dialogue::{Dialogue, DialogueClick},
    dungeon::DungeonProgress,
    enemy::EncounterClass,
    equipment::{Equipment, EquipmentSlot},
    experience::{
        DiscoveredLocations, Experience, ExperienceNotice, ExperienceReward, ExperienceUpdates,
        LastDiscovery, LevelGained,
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
    skills::{SkillModifiers, SkillRanks, validate_learned_build},
    statuses::{ActorStatuses, ConfirmedStatusEvent, StatusEventLog},
    storage::{ChestStorage, WeaponRackStorage},
    trading::{ActiveMerchant, Merchant, SavedMerchant, Scrip, ShopUnlocks},
    ui::death_screen::request_game_over,
    ui::inventory_ui::InventoryUiState,
    ui::menu_ui::PlayerMenu,
    ui::quest_ui::{QuestSelection, QuestSubtab},
    world::{Area, AreaInstance, AreaMember, SessionEntity},
};
use avian3d::prelude::Collider;
use bevy::prelude::*;
// Keep `std::io` available as `io` to the existing wire codec.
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
