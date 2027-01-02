//! Declared narrative milestones.

use crate::{ModularCatalog, SourcePath};
use serde::Deserialize;
use std::collections::BTreeMap;

crate::catalog_id!(
    /// A declared narrative milestone.
    FactId
);

/// The player has spoken with Nemi about the beacon (or taken his
/// drill referral). A dialogue milestone recorded as a fact:
/// pending (`expects_fact`) and recorded (`has_fact`) stay
/// distinct questions for the Nemi greeting and core notices.
pub const TALKED_TO_NEMI: FactId = FactId::new("talked_to_nemi");
/// The player gave the auditor at the overlook their account.
/// Recorded as a fact; the conversation camera reads its pending
/// expectation to keep the arrival shot scripted.
pub const SPOKE_TO_AUDITOR: FactId = FactId::new("spoke_to_auditor");

/// The Clan no longer holds the methane mine, which opens its bunkhouse bed.
pub const MINE_LIBERATED: FactId = FactId::new("mine_liberated");
/// Foreman Doren rallied the enslaved mining crew to fight alongside the player.
pub const MINE_REVOLT_STARTED: FactId = FactId::new("mine_revolt_started");

/// Require the dialogue-milestone facts the bespoke Rust readers
/// depend on. Authored references can stay internally consistent
/// under a rename while these readers silently stop matching, so
/// catalog validation names the affected hooks instead.
pub(crate) fn validate_milestone_facts(facts: &FactCatalog) -> Result<(), String> {
    facts.require(TALKED_TO_NEMI).map_err(|error| {
        format!(
            "{}: {error} required by the Nemi opening greeting and beacon-core notices",
            FactCatalog::PATH
        )
    })?;
    facts.require(SPOKE_TO_AUDITOR).map_err(|error| {
        format!(
            "{}: {error} required by the auditor arrival camera shot",
            FactCatalog::PATH
        )
    })?;
    facts.require(MINE_LIBERATED).map_err(|error| {
        format!(
            "{}: {error} required by the methane mine's bunkhouse bed",
            FactCatalog::PATH
        )
    })?;
    facts.require(MINE_REVOLT_STARTED).map_err(|error| {
        format!(
            "{}: {error} required by the methane mine slave revolt",
            FactCatalog::PATH
        )
    })?;
    Ok(())
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct FactDefinition {
    id: FactId,
    description: String,
    #[serde(skip)]
    source: SourcePath,
}

#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct FactCatalog(Vec<FactDefinition>);

impl FactCatalog {
    pub fn require(&self, id: FactId) -> Result<(), String> {
        if self.0.iter().any(|fact| fact.id == id) {
            Ok(())
        } else {
            Err(format!("Unknown fact {id}"))
        }
    }
}

impl ModularCatalog for FactCatalog {
    const PATH: &'static str = "facts/catalog.fact.ron";
    const EXTENSION: &'static str = "fact.ron";

    fn set_source(&mut self, source: &SourcePath) {
        for fact in &mut self.0 {
            fact.source = source.clone();
        }
    }

    fn append(&mut self, later: Self) {
        self.0.extend(later.0);
    }

    fn validate_assembled(&self) -> Result<(), String> {
        let mut sources = BTreeMap::new();
        for fact in &self.0 {
            if let Some(first) = sources.insert(fact.id, &fact.source) {
                return Err(format!(
                    "Duplicate fact {} in {first} and {}",
                    fact.id, fact.source
                ));
            }
            if fact.description.trim().is_empty() {
                return Err(format!(
                    "{}: Fact {} has a blank description",
                    fact.source, fact.id
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{compose_from_root, test_support::shipped_data_root};

    /// A consistent rename of either milestone across the authored
    /// catalogs leaves every authored reference valid, but the
    /// Rust readers would silently stop matching: validation must
    /// fail, naming the affected hooks.
    #[test]
    fn milestone_facts_are_required_by_their_readers() {
        let renamed: FactCatalog = ron::from_str(
            r#"[(id: "talked_at_nemi", description: "Renamed."), (id: "spoke_with_auditor", description: "Renamed.")] "#,
        )
        .expect("fixture facts parse");
        let error = validate_milestone_facts(&renamed).expect_err("renamed milestones must fail");
        assert!(
            error.contains("talked_to_nemi") && error.contains("Nemi opening greeting"),
            "{error}"
        );

        let only_nemi: FactCatalog =
            ron::from_str(r#"[(id: "talked_to_nemi", description: "Kept.")] "#)
                .expect("fixture facts parse");
        let error =
            validate_milestone_facts(&only_nemi).expect_err("a missing milestone must fail");
        assert!(
            error.contains("spoke_to_auditor") && error.contains("camera shot"),
            "{error}"
        );

        validate_milestone_facts(&compose_from_root(&shipped_data_root()).expect("facts compose"))
            .expect("shipped facts declare both milestones");
    }
}
