use crate::content::{
    NpcId, Npcs, catalog_id,
    composition::{ModularCatalog, SourcePath},
};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;

catalog_id!(
    /// A declared narrative milestone.
    FactId
);

/// A confirmed gameplay action with an authored subject.
/// Checkpoints use the same event kinds with stable string keys as subjects.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Deserialize,
    serde::Serialize,
    bitcode::Encode,
    bitcode::Decode,
    schemars::JsonSchema,
)]
pub enum QuestEvent<Npc = NpcId> {
    Greeted(Npc),
}

impl QuestEvent {
    pub(crate) fn validate(self, npcs: &Npcs) -> Result<(), String> {
        match self {
            Self::Greeted(npc) if !npcs.contains(npc) => {
                Err(format!("Greeted names unknown NPC {npc}"))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn to_saved(self) -> QuestEvent<String> {
        match self {
            Self::Greeted(npc) => QuestEvent::Greeted(npc.key().to_owned()),
        }
    }
}

impl QuestEvent<String> {
    pub(super) fn resolve(&self, npcs: &Npcs) -> Result<QuestEvent, String> {
        let event = match self {
            Self::Greeted(key) => QuestEvent::Greeted(
                NpcId::parse(key).map_err(|error| format!("Greeted NPC {key:?}: {error}"))?,
            ),
        };
        event.validate(npcs)?;
        Ok(event)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct FactDefinition {
    id: FactId,
    description: String,
    #[serde(skip)]
    source: SourcePath,
}

#[derive(Asset, TypePath, Resource, Clone, Deserialize)]
#[serde(transparent)]
pub struct FactCatalog(Vec<FactDefinition>);

impl FactCatalog {
    pub(crate) fn require(&self, id: FactId) -> Result<(), String> {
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
