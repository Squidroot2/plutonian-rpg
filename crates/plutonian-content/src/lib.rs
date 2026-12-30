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

mod areas;
mod catalog;
mod composition;
mod diagnostic;
mod id;
mod locations;
mod mechanics;
mod powers;
mod skills;
mod statuses;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub use areas::{
    AreaDefinition, AreaId, AreaKind, AreaScene, AreaTransition, Areas, BedDefinition,
    CROSSING_INN_BED, LightingProfileId, ResolvedBed, ResolvedTransition, STARTING_TENT_BED,
    SheetBorder, ShippedMouth, TransitionEnd, validate_transition_portals,
};
pub use catalog::{
    Catalog, catalog_relative_path, is_model_path, parse_ron, positive, read_catalog, read_ron,
};
pub use composition::{
    Entry, ModularCatalog, SourcePath, assemble, compose_from_root, listed_in, parse_entry,
    parse_module,
};
pub use diagnostic::{CatalogDiagnostic, DiagnosticSeverity};
pub use id::ContentId;
pub use locations::{
    Landmark, LandmarkKind, LocationDefinition, LocationId, LocationKind, Locations, RegionBounds,
    RegionDefinition,
};
pub use mechanics::{AttributeId, EquipmentSlot, Handedness, MAX_RANK, MIN_RANK, WeaponKind};
pub use powers::{PowerDefinition, PowerTargeting, Powers};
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

/// What [`catalog_id!`] expands to; not part of the API.
#[doc(hidden)]
pub mod __private {
    pub use bitcode;
    pub use serde;
}
