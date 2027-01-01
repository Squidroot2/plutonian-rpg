//! Authored speaker profiles, world notices and inn bed refusals, with their static checks.
//! Gameplay owns the open conversation and decides what a speaker offers.

use crate::{
    DialogueCondition, DialogueOutcome, DialogueReferences, HasSkill, MAX_RANK, ModularCatalog,
    NpcId, QuestPredicate, SourcePath,
    dialogue_rules::{
        reject_hardcoded_quest_banner, validate_condition_references, validate_conditions,
        validate_outcome_references, validate_outcomes,
    },
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueCatalog {
    #[serde(default)]
    pub profiles: Vec<DialogueProfile>,
    #[serde(default)]
    pub notices: Vec<NoticeLine>,
    #[serde(default)]
    pub bed_refusals: Vec<BedRefusal>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoticeLine {
    pub id: NoticeId,
    pub text: String,
    #[serde(skip)]
    source: SourcePath,
}

/// One ordered outcome for the crossing inn bed: the first refusal whose
/// conditions hold decides, so authors order the list deliberately.
/// Omitting `when` makes the entry unconditional; validation requires
/// the shipped fallback to be an unconditional `Available` last entry
/// and rejects anything after an unconditional entry.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BedRefusal {
    pub id: String,
    #[serde(default)]
    pub when: Option<QuestPredicate>,
    pub outcome: BedRefusalOutcome,
    #[serde(skip)]
    source: SourcePath,
}

/// Whether a matched inn bed refusal shuts the bed with a notice or
/// leaves it available. A refusal notice's text stays in the notices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum BedRefusalOutcome {
    Refuse(NoticeId),
    Available,
}

crate::catalog_id!(
    /// A world notice's identity. Membership comes from the dialogue catalog;
    /// the constants here are only the notices Rust mechanics or tests name.
    NoticeId
);

#[expect(
    non_upper_case_globals,
    reason = "Mechanical hooks are written as PascalCase constants matching the catalog keys."
)]
impl NoticeId {
    #[cfg(any(test, feature = "test-support"))]
    pub const AreaFallRecoveryUnavailable: Self = Self::new("area_fall_recovery_unavailable");
    pub const BeaconCoreRecoveredSolo: Self = Self::new("beacon_core_recovered_solo");
    pub const BeaconCoreRecoveredBeforeMeeting: Self =
        Self::new("beacon_core_recovered_before_meeting");
    pub const BeaconCoreRecoveredAfterMeeting: Self =
        Self::new("beacon_core_recovered_after_meeting");
    pub const BeaconRestored: Self = Self::new("beacon_restored");
    pub const BeaconSocketEmpty: Self = Self::new("beacon_socket_empty");
    pub const OldRelaySurveyLog: Self = Self::new("old_relay_survey_log");
    pub const OldRelayAirlockSlate: Self = Self::new("old_relay_airlock_slate");
    pub const OldRelayWatchLedger: Self = Self::new("old_relay_watch_ledger");
    pub const OldRelayMaintenanceLog: Self = Self::new("old_relay_maintenance_log");
    pub const OldRelayCalibrationNote: Self = Self::new("old_relay_calibration_note");
    pub const OldRelayHatchMarkings: Self = Self::new("old_relay_hatch_markings");
    pub const OldRelaySealedHatch: Self = Self::new("old_relay_sealed_hatch");
    pub const OldRelayArchiveGateOpen: Self = Self::new("old_relay_archive_gate_open");
    pub const PassageObstructed: Self = Self::new("passage_obstructed");
    pub const OldRelayHatchObstructed: Self = Self::new("old_relay_hatch_obstructed");
    pub const WormNestBurrowObstructed: Self = Self::new("worm_nest_burrow_obstructed");
    pub const InnCellarLockedHatch: Self = Self::new("inn_cellar_locked_hatch");
    #[cfg(any(test, feature = "test-support"))]
    pub const InnBedTalkToKeeper: Self = Self::new("inn_bed_talk_to_keeper");
    #[cfg(any(test, feature = "test-support"))]
    pub const InnBedStoreroomRemains: Self = Self::new("inn_bed_storeroom_remains");
    #[cfg(any(test, feature = "test-support"))]
    pub const InnBedCellarRemains: Self = Self::new("inn_bed_cellar_remains");
    #[cfg(any(test, feature = "test-support"))]
    pub const InnBedReturnToKeeper: Self = Self::new("inn_bed_return_to_keeper");
    #[cfg(any(test, feature = "test-support"))]
    pub const InnBedKeeperGone: Self = Self::new("inn_bed_keeper_gone");
    pub const InnCellarHatchObstructed: Self = Self::new("inn_cellar_hatch_obstructed");
    pub const WaystoneHousingEmpty: Self = Self::new("waystone_housing_empty");
    pub const WaystoneScrapFull: Self = Self::new("waystone_scrap_full");
    pub const ClaraPassObstructed: Self = Self::new("clara_pass_obstructed");
    pub const TrapperPassObstructed: Self = Self::new("trapper_pass_obstructed");
    pub const IloCountBook: Self = Self::new("ilo_count_book");
    pub const FellowFirstNote: Self = Self::new("fellow_first_note");
    pub const FellowShelfNote: Self = Self::new("fellow_shelf_note");
    pub const FellowLastNote: Self = Self::new("fellow_last_note");
    pub const ClanHuntingNote: Self = Self::new("clan_hunting_note");
    pub const QuestMainThreadBroken: Self = Self::new("quest_main_thread_broken");

    /// The notices Rust raises, which the catalog must supply.
    const REQUIRED: &[Self] = &[
        Self::BeaconCoreRecoveredSolo,
        Self::BeaconCoreRecoveredBeforeMeeting,
        Self::BeaconCoreRecoveredAfterMeeting,
        Self::BeaconRestored,
        Self::BeaconSocketEmpty,
        Self::OldRelaySurveyLog,
        Self::OldRelayAirlockSlate,
        Self::OldRelayWatchLedger,
        Self::OldRelayMaintenanceLog,
        Self::OldRelayCalibrationNote,
        Self::OldRelayHatchMarkings,
        Self::OldRelaySealedHatch,
        Self::OldRelayArchiveGateOpen,
        Self::PassageObstructed,
        Self::OldRelayHatchObstructed,
        Self::WormNestBurrowObstructed,
        Self::InnCellarLockedHatch,
        Self::InnCellarHatchObstructed,
        Self::WaystoneHousingEmpty,
        Self::WaystoneScrapFull,
        Self::ClaraPassObstructed,
        Self::TrapperPassObstructed,
        Self::IloCountBook,
        Self::FellowFirstNote,
        Self::FellowShelfNote,
        Self::FellowLastNote,
        Self::ClanHuntingNote,
        Self::QuestMainThreadBroken,
    ];
}

fn validate_notices(lines: &[NoticeLine]) -> Result<(), String> {
    let mut sources = BTreeMap::new();
    for line in lines {
        if let Some(first) = sources.insert(line.id, &line.source) {
            return Err(format!(
                "Duplicate notice ID {} in {first} and {}",
                line.id.key(),
                line.source
            ));
        }
        if line.text.trim().is_empty() {
            return Err(format!(
                "{}: Blank text for notices/{}",
                line.source,
                line.id.key()
            ));
        }
        reject_hardcoded_quest_banner(&line.text)
            .map_err(|error| format!("{}: notices/{} {error}", line.source, line.id.key()))?;
    }
    for id in NoticeId::REQUIRED {
        if !sources.contains_key(id) {
            return Err(format!(
                "{}: Missing notice {}",
                DialogueCatalog::PATH,
                id.key()
            ));
        }
    }
    Ok(())
}

fn validate_refusal_notices(catalog: &DialogueCatalog) -> Result<(), String> {
    for refusal in &catalog.bed_refusals {
        if let BedRefusalOutcome::Refuse(notice) = refusal.outcome
            && !catalog.contains_notice(notice)
        {
            return Err(format!(
                "{}: Inn bed refusal {} outcome Refuse names unknown notice {notice}",
                refusal.source, refusal.id
            ));
        }
    }
    Ok(())
}

fn validate_bed_refusals(refusals: &[BedRefusal]) -> Result<(), String> {
    if refusals.is_empty() {
        return Err(format!(
            "{}: Missing inn bed refusals",
            DialogueCatalog::PATH
        ));
    }
    let mut ids = BTreeSet::new();
    let mut unconditional: Option<&str> = None;
    for refusal in refusals {
        if let Some(first) = unconditional {
            return Err(format!(
                "{}: Inn bed refusal {} is unreachable after unconditional {first}",
                refusal.source, refusal.id
            ));
        }
        if refusal.id.trim().is_empty() || !ids.insert(refusal.id.as_str()) {
            return Err(format!(
                "{}: Inn bed refusal has a blank or duplicate ID {:?}",
                refusal.source, refusal.id
            ));
        }
        if let Some(when) = &refusal.when {
            when.validate_shape().map_err(|error| {
                format!(
                    "{}: Inn bed refusal {} field when: {error}",
                    refusal.source, refusal.id
                )
            })?;
        } else {
            unconditional = Some(&refusal.id);
        }
    }
    let last = refusals.last().expect("non-empty refusal list");
    if last.when.is_some() || last.outcome != BedRefusalOutcome::Available {
        return Err(format!(
            "{}: Inn bed refusals need an unconditional available fallback last, but {} refuses or has conditions",
            last.source, last.id
        ));
    }
    Ok(())
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueProfile {
    pub id: NpcId,
    pub name: String,
    #[serde(default)]
    refusal: Option<String>,
    pub topics: Vec<DialogueTopic>,
    #[serde(skip)]
    source: SourcePath,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueTopic {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub opening: String,
    #[serde(default)]
    pub min_charm: Option<u8>,
    #[serde(default)]
    pub requires_skill: Option<HasSkill>,
    /// The topic is offered only while every condition holds.
    #[serde(default)]
    pub when: Vec<DialogueCondition>,
    pub reply: DialogueReply,
}

#[derive(Clone, Deserialize)]
pub enum DialogueReply {
    Text(String),
    /// The first outcome whose conditions hold applies its effects and replies.
    Outcomes(Vec<DialogueOutcome>),
    Trade,
}
impl DialogueCatalog {
    pub const PATH: &str = "dialogue/catalog.dialogue.ron";

    pub fn profile(&self, id: NpcId) -> Option<&DialogueProfile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    /// Panics on an unknown ID; check [`Self::contains_notice`] first for
    /// keys that loading has not validated.
    pub fn notice_text(&self, id: NoticeId) -> &str {
        self.notice(id)
            .map(|line| line.text.as_str())
            .expect("dialogue loading must validate every notice reference")
    }

    pub fn contains_notice(&self, id: NoticeId) -> bool {
        self.notice(id).is_some()
    }

    fn notice(&self, id: NoticeId) -> Option<&NoticeLine> {
        self.notices.iter().find(|line| line.id == id)
    }

    /// Every topic and outcome in precedence order.
    #[cfg(any(test, feature = "test-support"))]
    pub fn authored_order(&self) -> Vec<String> {
        let mut order = Vec::new();
        for profile in &self.profiles {
            for topic in &profile.topics {
                let key = format!("{}/{}", profile.id.key(), topic.id);
                if let DialogueReply::Outcomes(outcomes) = &topic.reply {
                    order.extend(outcomes.iter().map(|entry| format!("{key}/{}", entry.id)));
                } else {
                    order.push(key);
                }
            }
        }
        order
    }

    /// The data-root-relative file that authored the speaker's profile.
    pub fn source_of(&self, id: NpcId) -> Option<&str> {
        self.profile(id).map(|profile| profile.source.as_str())
    }

    pub fn validate_content(&self) -> Result<(), String> {
        validate_notices(&self.notices)?;
        validate_bed_refusals(&self.bed_refusals)?;
        validate_refusal_notices(self)?;
        let mut profiles = BTreeMap::new();
        for profile in &self.profiles {
            if let Some(first) = profiles.insert(profile.id, &profile.source) {
                return Err(format!(
                    "Duplicate speaker ID {} in {first} and {}",
                    profile.id.key(),
                    profile.source
                ));
            }
            profile
                .validate_content()
                .map_err(|error| format!("{}: {error}", profile.source))?;
        }
        Ok(())
    }

    /// Check every ID that topics borrow from another catalog.
    pub fn validate_references(&self, references: DialogueReferences<'_>) -> Result<(), String> {
        let npcs = references.npcs;
        let encounter_speakers: BTreeSet<_> = references.placements.encounter_speakers().collect();
        if let Some(profile) = self
            .profiles
            .iter()
            .find(|p| !npcs.contains(p.id) && !encounter_speakers.contains(&p.id))
        {
            return Err(format!(
                "{}: Speaker {} field id names unknown NPC or encounter speaker {}",
                profile.source, profile.name, profile.id
            ));
        }
        if let Some(id) = npcs
            .ids()
            .chain(encounter_speakers.iter().copied())
            .find(|&id| self.profile(id).is_none())
        {
            return Err(format!("{}: Missing speaker profile for {id}", Self::PATH));
        }
        for refusal in &self.bed_refusals {
            if let Some(when) = &refusal.when {
                when.validate(
                    references.quests,
                    npcs,
                    references.facts,
                    references.locations,
                )
                .map_err(|error| {
                    format!(
                        "{}: Inn bed refusal {} field when: {error}",
                        refusal.source, refusal.id
                    )
                })?;
            }
        }
        for profile in &self.profiles {
            for topic in &profile.topics {
                topic
                    .validate_references(references, profile.id)
                    .map_err(|error| {
                        format!(
                            "{}: Topic {}/{} {error}",
                            profile.source,
                            profile.id.key(),
                            topic.id
                        )
                    })?;
            }
        }
        Ok(())
    }
}

impl ModularCatalog for DialogueCatalog {
    const PATH: &'static str = Self::PATH;
    const EXTENSION: &'static str = "dialogue.ron";

    fn set_source(&mut self, source: &SourcePath) {
        for profile in &mut self.profiles {
            profile.source = source.clone();
        }
        for notice in &mut self.notices {
            notice.source = source.clone();
        }
        for refusal in &mut self.bed_refusals {
            refusal.source = source.clone();
        }
    }

    fn append(&mut self, later: Self) {
        self.profiles.extend(later.profiles);
        self.notices.extend(later.notices);
        self.bed_refusals.extend(later.bed_refusals);
    }

    fn validate_assembled(&self) -> Result<(), String> {
        self.validate_content()
    }
}

impl DialogueTopic {
    fn validate_content(&self) -> Result<(), String> {
        if self.label.trim().is_empty() {
            return Err("needs a label".into());
        }
        reject_hardcoded_quest_banner(&self.opening)?;
        if self
            .min_charm
            .is_some_and(|rank| !(1..=MAX_RANK).contains(&rank))
        {
            return Err(format!("has invalid min_charm (must be 1..={MAX_RANK})"));
        }
        validate_conditions(&self.when)?;
        match &self.reply {
            DialogueReply::Text(text) if text.trim().is_empty() => Err("needs a reply".into()),
            DialogueReply::Text(text) => reject_hardcoded_quest_banner(text),
            DialogueReply::Trade => Ok(()),
            DialogueReply::Outcomes(outcomes) => validate_outcomes(outcomes, &self.when),
        }
    }

    fn validate_references(
        &self,
        references: DialogueReferences<'_>,
        speaker: NpcId,
    ) -> Result<(), String> {
        if let Some(requirement) = self.requires_skill {
            requirement
                .validate(references.skills)
                .map_err(|error| format!("requires skill: {error}"))?;
        }
        validate_condition_references(&self.when, references)?;
        match &self.reply {
            DialogueReply::Outcomes(outcomes) => {
                validate_outcome_references(outcomes, references, speaker)
            }
            DialogueReply::Text(_) | DialogueReply::Trade => Ok(()),
        }
    }

    pub fn charm_requirement_met(&self, charm: u8) -> bool {
        self.min_charm.is_none_or(|required| charm >= required)
    }

    pub fn display_label(&self) -> String {
        match self.min_charm {
            Some(required) => format!("[Charm {required}] {}", self.label),
            None => self.label.clone(),
        }
    }
}

impl DialogueProfile {
    fn validate_content(&self) -> Result<(), String> {
        if self.name.trim().is_empty()
            || self.topics.is_empty()
            || self
                .refusal
                .as_ref()
                .is_some_and(|text| text.trim().is_empty())
        {
            return Err(format!(
                "Speaker {} needs a name and topics, and any refusal must have text",
                self.id.key()
            ));
        }
        if let Some(refusal) = &self.refusal {
            reject_hardcoded_quest_banner(refusal)
                .map_err(|error| format!("Speaker {} refusal {error}", self.id.key()))?;
        }
        let mut topics = BTreeSet::new();
        for topic in &self.topics {
            if topic.id.trim().is_empty() || !topics.insert(&topic.id) {
                return Err(format!(
                    "Blank or duplicate topic ID {:?} for {}",
                    topic.id,
                    self.id.key()
                ));
            }
            topic
                .validate_content()
                .map_err(|error| format!("Topic {}/{} {error}", self.id.key(), topic.id))?;
        }
        Ok(())
    }

    /// The authored text of one outcome, for checking which one a conversation reached.
    pub fn outcome_text(&self, topic: &str, outcome: &str) -> &str {
        let Some(DialogueReply::Outcomes(outcomes)) = self.topic(topic).map(|topic| &topic.reply)
        else {
            panic!("{} has no topic {topic} with outcomes", self.name);
        };
        outcomes
            .iter()
            .find(|entry| entry.id == outcome)
            .map(|entry| entry.text.as_str())
            .unwrap_or_else(|| panic!("{}/{topic} has no outcome {outcome}", self.name))
    }

    pub fn topic(&self, id: &str) -> Option<&DialogueTopic> {
        self.topics.iter().find(|topic| topic.id == id)
    }

    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }
}

#[cfg(test)]
#[path = "dialogue_tests.rs"]
mod tests;
