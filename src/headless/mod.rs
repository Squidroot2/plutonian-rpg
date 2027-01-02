//! Headless app harnesses for checking gameplay logic without a window or renderer.
//! It also verifies that shipped GLB collision scenes create Avian colliders
//! and that bed-save rollback restores the shipped world's gameplay state.
mod ambient;
mod area_instances;
mod cave;
mod character_creation;
mod clara_abbey;
mod combat_reactions;
mod compass;
mod console;
mod content;
mod crossing;
mod doorway;
mod headless;
mod ice_vault;
mod inn_cellar;
mod interaction;
mod methane_mine;
mod navigation;
mod outdoor_pass;
mod outpost;
mod perimeter;
mod pickup_reachability;
mod placed_traps;
mod player_appearance;
mod progression;
mod relay;
#[cfg(feature = "schedule-shuffle")]
mod schedule_shuffle;
mod sleep_allocation;
mod tholin_burrow;
mod thrown_bombs;
mod transfer;
mod trapper_ridge;
mod worm_nest;
pub(crate) use headless::*;
use transfer::*;

use crate::headless_harness::{encounter, load_session, queue_key, tap_key, tent_bed};
use crate::{
    GameState,
    combat::{Dead, Health, Hit},
    content::Locations,
    dungeon::{DungeonTarget, PortalMouth, UseDungeonTarget},
    equipment::Equipment,
    experience::Experience,
    inventory::{Inventory, ItemKind},
    player::{CharacterProgress, Player, PlayerWorldExt},
    quest::{QuestAction, QuestJournal, QuestStatus},
    save::{EncounterId, RunSave, SaveAtBed},
    world::AreaId,
};
use avian3d::prelude::*;
use bevy::prelude::*;
