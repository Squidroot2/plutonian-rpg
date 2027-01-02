//! Engine-free authored content shared by the game and its tools.
//!
//! IDs, catalog diagnostics, RON reads and the ordered composition of catalogs
//! split across modules live here, so every consumer parses data the same way.

// `catalog_id!` names this crate in derive attributes, which cannot use `$crate`.
#[allow(
    unused_extern_crates,
    reason = "only expansions of the macro inside this crate need the alias"
)]
extern crate self as plutonian_content;

mod appearance;
mod appearance_swatches;
mod areas;
mod attacks;
mod backgrounds;
mod catalog;
mod chest;
mod composition;
mod constraints;
mod defense_groups;
mod diagnostic;
mod dialogue;
mod dialogue_rules;
mod encounter;
mod enemies;
mod facts;
mod guard_post;
mod id;
mod items;
mod level;
mod loading;
mod loadout;
mod locations;
mod loot;
mod meals;
mod mechanics;
mod npc_id;
mod npcs;
mod order_rank;
mod pickup;
mod placements;
mod powers;
mod quest_events;
mod quest_predicate;
mod quests;
mod recipes;
mod shops;
mod skills;
mod statuses;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod validation;
mod world_rules;

pub use appearance::{
    AppearanceChoices, AppearancePiece, BARE_MARKING_FIT, BodyBuild, GROWTH_FACET_MATERIAL,
    GrowthStyle, MARKING_MATERIAL, MarkingStyle, PlutonianAppearance, ROBE_WEAVE_MATERIAL,
    SurfaceRole, marking_fit,
};
pub use appearance_swatches::{Height, PLAYER_HEIGHTS, Swatch};
pub use areas::{
    AreaBackdropDefinition, AreaDefinition, AreaId, AreaKind, AreaPointLightDefinition, AreaScene,
    AreaStationDefinition, AreaTransition, Areas, BedDefinition, CROSSING_INN_BED,
    LightingProfileId, METHANE_MINE_BED, MouthGate, MouthGateKind, MouthObstruction, MouthVisual,
    PointLightProfileDefinition, RELAY_ENTRANCE, REQUIRED_STORY_BINDINGS, ReadableNoticeDefinition,
    RequiredStoryBinding, ResolvedBed, ResolvedTransition, RouteIdentity, STARTING_TENT_BED,
    SheetBorder, StoryEffect, TransitionEnd, TransitionMouth,
};
pub use attacks::{Bite, Charge, SPIT_MUZZLE_OFFSET, SPIT_RELEASE_SECONDS, Spit, SpitterConfig};
pub use backgrounds::{BackgroundId, Backgrounds, StartingInputs, StartingRanks};
pub use catalog::{
    Catalog, catalog_relative_path, is_model_path, parse_ron, positive, read_catalog, read_ron,
};
pub use chest::ChestId;
pub use composition::{
    Entry, ModularCatalog, SourcePath, assemble, compose_from_root, listed_in, parse_entry,
    parse_module,
};
pub use constraints::{
    EquipRefusal, allows_copies, check_equip, checked_total, kind_limit, new_entry_count,
    next_key_after_add,
};
pub use defense_groups::{
    AlarmLifetime, BASIN_PATROL_GROUP, DEFENSE_GROUPS, DefenseGroup, Faction, HUNTING_CAMP_GROUP,
    ICE_VAULT_GROUP, METHANE_MINE_GROUP, OUTPOST_GROUP, alarm_lifetime,
};
pub use diagnostic::{CatalogDiagnostic, DiagnosticSeverity};
pub use dialogue::{
    BedRefusal, BedRefusalOutcome, DialogueCatalog, DialogueProfile, DialogueReply, DialogueTopic,
    NoticeId, NoticeLine,
};
pub use dialogue_rules::{
    DialogueCondition, DialogueEffect, DialogueOutcome, DialogueReferences,
    validate_outcome_references, validate_outcomes,
};
pub use encounter::{EncounterClass, EncounterId};
pub use enemies::{
    CLAN_CASTER_POWERS, ClanCasterConfig, ClanHunterConfig, Enemies, EnemyArchetype, EnemyBehavior,
    EnemyDefinition, FrostPuffConfig,
};
pub use facts::{
    CLEARED_ICE_VAULT, FactCatalog, FactId, MINE_LIBERATED, SPOKE_TO_AUDITOR, TALKED_TO_NEMI,
};
pub use guard_post::GuardPost;
pub use id::ContentId;
pub use items::{
    ConsumableEffect, GearDefinition, ItemDefinition, ItemKind, Items, RangedDetails, RangedStats,
    WeaponStats,
};
pub use level::{Level, MAX_LEVEL};
pub use loading::{LoadedCatalogs, SaveCatalogs, load_catalogs, load_catalogs_with_report};
pub use loadout::{
    ActorRanks, GearEntry, LoadoutPlan, LoadoutRanks, StackPolicy, plan_loadout, plan_stock_stacks,
};
pub use locations::{
    Landmark, LandmarkKind, LocationDefinition, LocationId, LocationKind, Locations, RegionBounds,
    RegionDefinition,
};
pub use loot::{LootEntry, LootReward};
pub use meals::{MealEffects, PoolBonus};
pub use mechanics::{
    AttributeId, DEFAULT_RANK, EquipmentSlot, Handedness, MAX_RANK, MIN_RANK, WeaponKind,
};
pub use npc_id::NpcId;
pub use npcs::{FlightProfile, HitQuestAction, NpcRole, Npcs};
pub use order_rank::OrderRank;
pub use pickup::Pickup;
pub use placements::{
    Footprint, GuardPostPlacement, NpcPlacement, NpcRouteDefinition, NpcRouteId,
    NpcRouteStopDefinition, PickupPlacement, PlacedEncounter, Placements, ResolvedSawjawChamber,
    SPEAKER_HEIGHT_M, SawjawChamber,
};
pub use powers::{PowerDefinition, PowerTargeting, Powers};
pub use quest_events::{QuestAction, QuestEvent};
pub use quest_predicate::QuestPredicate;
pub use quests::{
    AUDITOR_MEETING, CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, CarryGoal,
    Condition, DefeatRequirement, DefeatWindow, Destination, FIND_YOUR_FOOTING, INN_DEBRIEF,
    INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE, INN_INFESTATION_STOREROOM_OBJECTIVE,
    Interrupt, LAST_LIGHT, OLD_RELAY, Objective, QuestCatalog, QuestDefinition, QuestId,
    RELIGHT_BEACON, REST_BEFORE_THE_RELAY, REST_BEFORE_THE_RELAY_OBJECTIVE, Transition, WORM_NEST,
};
#[cfg(any(test, feature = "test-support"))]
pub use quests::{
    GREET_THE_CARAVAN, LEARN_TO_COOK, SECOND_LIGHT, TOVANS_CRAFTING, TOVANS_MYCELIUM,
    WAYSTONE_REPAIR,
};
pub use recipes::{Recipe, RecipeStack, RecipeStation, Recipes};
pub use shops::{ShopDefinition, ShopId, Shops};
pub use skills::{
    AttributeRequirement, HATCH_INSPECT_REQUIREMENT, HasSkill, MIN_MODIFIER_PERCENT,
    ModifierGroupDefinition, ModifierPolicy, SkillCondition, SkillDefinition, SkillEffect,
    SkillInspectRequirement, SkillLink, SkillModifierTarget, SkillPosition, SkillRank, Skills,
    validate_skill_inspects,
};
pub use statuses::{
    ActorCapability, ActorKind, StatusAttackKind, StatusCombinationPolicy, StatusDefinition,
    StatusDirection, StatusEventCondition, StatusGroupDefinition, StatusQuantity,
    StatusReapplicationPolicy, StatusRecipient, StatusStrength, StatusTriggerEvent, StatusUnit,
    Statuses, weapon_attack_kind,
};

pub use validation::{
    CatalogSelection, SessionCatalogs, StoryCatalogs, VALIDATED_CATALOG_PATHS, ValidationCatalogs,
    validate_catalogs, validate_session_catalogs, validate_story_catalogs,
};
pub use world_rules::{WorldBehavior, WorldRuleDefinition, WorldRuleId, WorldRules};

/// What [`catalog_id!`] expands to; not part of the API.
#[doc(hidden)]
pub mod __private {
    pub use bitcode;
    pub use serde;
}
