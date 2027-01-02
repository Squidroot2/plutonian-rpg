pub mod allied;
pub mod appearance;
pub mod attributes;
pub mod audio_mix;
pub mod blocking;
pub mod body_build;
pub mod broodmother;
pub mod camera;
pub mod cave;
pub mod centiworm;
pub mod charger_roach;
pub mod clan;
pub mod clara_abbey;
pub mod combat;
pub mod combat_audio;
pub mod combat_feedback;
pub mod config;
pub mod consumables;
pub mod content;
pub mod controls;
pub mod crafting;
pub mod crossing;
pub mod dialogue;
pub mod dungeon;
pub mod enemy;
pub mod equipment;
pub mod experience;
pub mod food;
pub mod footing_drill;
pub mod frost_puff;
pub mod guard;
pub mod gullet_moth;
pub mod hostility;
pub mod hushcap;
pub mod inn_cellar;
pub mod interaction;
pub mod inventory;
pub mod lantern;
pub mod level;
pub mod loading;
pub mod methane_mine;
pub mod music;
pub mod navigation;
pub mod nemi;
pub mod npc_flight;
pub mod npc_route;
pub mod order;
pub mod outward_pulse;
pub mod paths;
pub mod pause;
pub mod player;
pub mod player_menu;
mod pool;
pub mod powers;
pub mod practice_dummy;
pub mod quest;
pub mod ranged;
pub mod roach;
/// Runtime declarations shared with workspace tools.
pub mod runtime;
pub mod save;
pub mod sawjaw;
pub mod simulation_level;
pub mod skills;
pub mod spatial;
pub mod spitter_roach;
pub mod statuses;
pub mod storage;
pub mod terrain;
pub mod test_app;
pub mod trading;
pub mod trapper_ridge;
/// Pure sustained-travel calculations shared by the balance simulator and live tuning trials.
pub mod travel;
pub mod weapon;
pub mod workload;
pub mod world;
pub mod world_rules;
pub mod worm;
pub mod worm_nest;

use bevy::prelude::States;

#[derive(States, Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameState {
    #[default]
    Title,
    Boot,
    Loading,
    Playing,
    Transferring,
    GameOver,
    Paused,
    Console,
    Looting,
    Storage,
    Trading,
    Crafting,
    SleepMenu,
    Sleeping,
    Failed,
}
