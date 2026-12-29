pub(crate) use super::rules::DialogueReferences;
use super::rules::{self, Condition, Outcome};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, MAX_RANK, PriceMultiplier},
    combat::{ConfirmedHit, Dead},
    content::BackgroundId,
    content::composition::{ModularCatalog, SourcePath, register_modular},
    content::{Items, NpcId},
    controls::{Control, Keybinds},
    crafting::KnownRecipes,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::Inventory,
    order::OrderRank,
    player::Player,
    powers::KnownPowers,
    quest::{QuestJournal, QuestPredicate},
    skills::{HasSkill, SkillRanks},
    trading::{ActiveMerchant, Merchant, Scrip, ShopUnlocks},
    world::AreaId,
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use strum::VariantArray;

pub struct DialoguePlugin;

impl Plugin for DialoguePlugin {
    fn build(&self, app: &mut App) {
        register_modular::<DialogueCatalog>(app)
            .init_resource::<Dialogue>()
            .init_resource::<ShopUnlocks>()
            .init_resource::<ActiveMerchant>()
            .add_message::<ConfirmedHit>()
            .add_systems(
                Update,
                interrupt_on_player_hit
                    .in_set(crate::combat::CombatSystems::React)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

/// Opt-in marker for actors whose open conversation closes when the player lands a confirmed hit.
#[derive(Component, Default)]
pub struct InterruptDialogueOnPlayerHit;

pub(crate) fn interrupt_on_player_hit(
    mut hits: MessageReader<ConfirmedHit>,
    players: Query<(), With<Player>>,
    targets: Query<(), With<InterruptDialogueOnPlayerHit>>,
    mut dialogue: ResMut<Dialogue>,
) {
    for hit in hits.read() {
        if players.contains(hit.source) && targets.contains(hit.target) {
            dialogue.interrupt(hit.target);
        }
    }
}

#[derive(Asset, TypePath, Resource, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueCatalog {
    #[serde(default)]
    profiles: Vec<Profile>,
    #[serde(default)]
    notices: Vec<NoticeLine>,
    #[serde(default)]
    bed_refusals: Vec<BedRefusal>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoticeLine {
    id: NoticeId,
    text: String,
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
struct BedRefusal {
    id: String,
    #[serde(default)]
    when: Option<QuestPredicate>,
    outcome: BedRefusalOutcome,
    #[serde(skip)]
    source: SourcePath,
}

/// Whether a matched inn bed refusal shuts the bed with a notice or
/// leaves it available. A refusal notice's text stays in the notices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
enum BedRefusalOutcome {
    Refuse(NoticeId),
    Available,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, VariantArray)]
#[serde(rename_all = "snake_case")]
pub enum NoticeId {
    AreaFallRecoveryUnavailable,
    BeaconCoreRecoveredSolo,
    BeaconCoreRecoveredBeforeMeeting,
    BeaconCoreRecoveredAfterMeeting,
    BeaconRestored,
    BeaconSocketEmpty,
    OldRelaySurveyLog,
    OldRelayHatchMarkings,
    OldRelaySealedHatch,
    OldRelayArchiveGateOpen,
    OldRelayHatchObstructed,
    WormNestBurrowObstructed,
    InnCellarLockedHatch,
    InnBedTalkToKeeper,
    InnBedStoreroomRemains,
    InnBedCellarRemains,
    InnBedReturnToKeeper,
    InnBedKeeperGone,
    InnCellarHatchObstructed,
    WaystoneHousingEmpty,
    WaystoneScrapFull,
    ClaraPassObstructed,
    TrapperPassObstructed,
    IloCountBook,
    ClanHuntingNote,
    QuestMainThreadBroken,
}

impl NoticeId {
    pub const fn key(self) -> &'static str {
        match self {
            Self::AreaFallRecoveryUnavailable => "area_fall_recovery_unavailable",
            Self::BeaconCoreRecoveredSolo => "beacon_core_recovered_solo",
            Self::BeaconCoreRecoveredBeforeMeeting => "beacon_core_recovered_before_meeting",
            Self::BeaconCoreRecoveredAfterMeeting => "beacon_core_recovered_after_meeting",
            Self::BeaconRestored => "beacon_restored",
            Self::BeaconSocketEmpty => "beacon_socket_empty",
            Self::OldRelaySurveyLog => "old_relay_survey_log",
            Self::OldRelayHatchMarkings => "old_relay_hatch_markings",
            Self::OldRelaySealedHatch => "old_relay_sealed_hatch",
            Self::OldRelayArchiveGateOpen => "old_relay_archive_gate_open",
            Self::OldRelayHatchObstructed => "old_relay_hatch_obstructed",
            Self::WormNestBurrowObstructed => "worm_nest_burrow_obstructed",
            Self::InnCellarLockedHatch => "inn_cellar_locked_hatch",
            Self::InnBedTalkToKeeper => "inn_bed_talk_to_keeper",
            Self::InnBedStoreroomRemains => "inn_bed_storeroom_remains",
            Self::InnBedCellarRemains => "inn_bed_cellar_remains",
            Self::InnBedReturnToKeeper => "inn_bed_return_to_keeper",
            Self::InnBedKeeperGone => "inn_bed_keeper_gone",
            Self::InnCellarHatchObstructed => "inn_cellar_hatch_obstructed",
            Self::WaystoneHousingEmpty => "waystone_housing_empty",
            Self::WaystoneScrapFull => "waystone_scrap_full",
            Self::ClaraPassObstructed => "clara_pass_obstructed",
            Self::TrapperPassObstructed => "trapper_pass_obstructed",
            Self::IloCountBook => "ilo_count_book",
            Self::ClanHuntingNote => "clan_hunting_note",
            Self::QuestMainThreadBroken => "quest_main_thread_broken",
        }
    }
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
        rules::reject_hardcoded_quest_banner(&line.text)
            .map_err(|error| format!("{}: notices/{} {error}", line.source, line.id.key()))?;
    }
    for id in NoticeId::VARIANTS {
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
pub struct Profile {
    id: NpcId,
    pub name: String,
    #[serde(default)]
    refusal: Option<String>,
    topics: Vec<Topic>,
    #[serde(skip)]
    source: SourcePath,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Topic {
    pub id: String,
    pub(crate) label: String,
    #[serde(default)]
    pub opening: String,
    #[serde(default)]
    pub(crate) min_charm: Option<u8>,
    #[serde(default)]
    pub(crate) requires_skill: Option<HasSkill>,
    /// The topic is offered only while every condition holds.
    #[serde(default)]
    when: Vec<Condition>,
    reply: Reply,
}

#[derive(Clone, Deserialize)]
enum Reply {
    Text(String),
    /// The first outcome whose conditions hold applies its effects and replies.
    Outcomes(Vec<Outcome>),
    Trade,
}

impl DialogueCatalog {
    pub(crate) const PATH: &str = "dialogue/catalog.dialogue.ron";

    pub fn profile(&self, id: NpcId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub fn notice_text(&self, id: NoticeId) -> &str {
        self.notices
            .iter()
            .find(|line| line.id == id)
            .map(|line| line.text.as_str())
            .expect("dialogue loading must validate every notice ID")
    }

    /// The refusal notice for the crossing inn bed, or `None` when the
    /// first matching authored refusal leaves the bed available.
    /// Read-only: evaluating a refusal never records journal state,
    /// advances time, or saves. A validated catalog ends with an
    /// unconditional `Available` fallback, so the decision is total;
    /// an unvalidated catalog with no match also decides available.
    pub fn inn_bed_refusal(&self, journal: &QuestJournal) -> Option<NoticeId> {
        for refusal in &self.bed_refusals {
            if refusal.when.as_ref().is_none_or(|when| when.holds(journal)) {
                return match refusal.outcome {
                    BedRefusalOutcome::Refuse(notice) => Some(notice),
                    BedRefusalOutcome::Available => None,
                };
            }
        }
        None
    }

    /// Every topic and outcome in precedence order.
    #[cfg(test)]
    pub(crate) fn authored_order(&self) -> Vec<String> {
        let mut order = Vec::new();
        for profile in &self.profiles {
            for topic in &profile.topics {
                let key = format!("{}/{}", profile.id.key(), topic.id);
                if let Reply::Outcomes(outcomes) = &topic.reply {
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

    pub(crate) fn validate_content(&self) -> Result<(), String> {
        validate_notices(&self.notices)?;
        validate_bed_refusals(&self.bed_refusals)?;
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
    pub(crate) fn validate_references(
        &self,
        references: DialogueReferences<'_>,
    ) -> Result<(), String> {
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

/// Borrows the live game state that dialogue conditions read.
/// `skills` holds confirmed player ranks only: a draft proposal never
/// reaches this context, so it cannot reveal a gated topic.
pub struct DialogueContextRef<'a> {
    pub journal: &'a QuestJournal,
    pub inventory: &'a Inventory,
    pub items: &'a Items,
    pub skills: &'a SkillRanks,
    pub known_powers: &'a KnownPowers,
    pub order_rank: OrderRank,
    pub background: Option<BackgroundId>,
    pub can_trade: bool,
    /// Whether the shared guard alarm stands, sampled directly from
    /// the outpost's [`Hostility`](crate::hostility::Hostility) alongside the journal mirror so a topic can
    /// close on the alarm itself rather than a frame later.
    pub guards_hostile: bool,
}

/// Borrows the live game state that dialogue effects change.
/// `speaker_inventory` is the speaking NPC's own bag when it has
/// one: the `TransferUniqueItem` effect moves the item's single
/// copy out of it, so the handover is atomic with issuance.
/// Every other effect leaves it untouched.
pub struct DialogueContextMut<'a> {
    pub journal: Mut<'a, QuestJournal>,
    pub inventory: Mut<'a, Inventory>,
    pub speaker_inventory: Option<&'a mut Inventory>,
    pub scrip: Mut<'a, Scrip>,
    pub known_recipes: Mut<'a, KnownRecipes>,
    pub items: &'a Items,
    pub skills: &'a SkillRanks,
    pub known_powers: &'a KnownPowers,
    pub order_rank: Mut<'a, OrderRank>,
    pub background: Option<BackgroundId>,
    pub charm: PriceMultiplier,
    pub shop_unlocks: Mut<'a, ShopUnlocks>,
    pub can_trade: bool,
    /// Whether the shared guard alarm stands; see `DialogueContextRef`.
    pub guards_hostile: bool,
    /// Alarms raised by dialogue outcomes during this step, triggered
    /// after the conversation handler finishes so `Hostility` stays
    /// single-writer through `RaiseAlarm`.
    pub pending_alarms: Option<&'a mut Vec<crate::hostility::DefenseGroup>>,
}

impl DialogueContextMut<'_> {
    pub(super) fn as_read_only(&self) -> DialogueContextRef<'_> {
        DialogueContextRef {
            journal: &self.journal,
            inventory: &self.inventory,
            items: self.items,
            skills: self.skills,
            known_powers: self.known_powers,
            order_rank: *self.order_rank,
            background: self.background,
            can_trade: self.can_trade,
            guards_hostile: self.guards_hostile,
        }
    }
}

impl Topic {
    fn validate_content(&self) -> Result<(), String> {
        if self.label.trim().is_empty() {
            return Err("needs a label".into());
        }
        rules::reject_hardcoded_quest_banner(&self.opening)?;
        if self
            .min_charm
            .is_some_and(|rank| !(1..=MAX_RANK).contains(&rank))
        {
            return Err(format!("has invalid min_charm (must be 1..={MAX_RANK})"));
        }
        rules::validate_conditions(&self.when)?;
        match &self.reply {
            Reply::Text(text) if text.trim().is_empty() => Err("needs a reply".into()),
            Reply::Text(text) => rules::reject_hardcoded_quest_banner(text),
            Reply::Trade => Ok(()),
            Reply::Outcomes(outcomes) => rules::validate_outcomes(outcomes, &self.when),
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
        rules::validate_condition_references(&self.when, references)?;
        match &self.reply {
            Reply::Outcomes(outcomes) => {
                rules::validate_outcome_references(outcomes, references, speaker)
            }
            Reply::Text(_) | Reply::Trade => Ok(()),
        }
    }

    /// Whether the topic's own rules offer it, apart from its Charm requirement,
    /// which shows the topic disabled instead of hiding it.
    fn is_offered(&self, context: &DialogueContextRef<'_>) -> bool {
        self.skill_requirement_met(context.skills)
            && rules::all_hold(&self.when, context)
            && (context.can_trade || !matches!(self.reply, Reply::Trade))
    }

    pub fn charm_requirement_met(&self, charm: u8) -> bool {
        self.min_charm.is_none_or(|required| charm >= required)
    }

    /// Whether the confirmed ranks meet this topic's optional skill
    /// requirement. Unlike Charm, an unmet skill requirement hides the
    /// topic entirely instead of showing it disabled.
    pub fn skill_requirement_met(&self, skills: &SkillRanks) -> bool {
        self.requires_skill
            .is_none_or(|required| required.matches(skills))
    }

    pub fn display_label(&self) -> String {
        match self.min_charm {
            Some(required) => format!("[Charm {required}] {}", self.label),
            None => self.label.clone(),
        }
    }
}

impl Profile {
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
            rules::reject_hardcoded_quest_banner(refusal)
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
        let Some(Reply::Outcomes(outcomes)) = self.topic(topic).map(|topic| &topic.reply) else {
            panic!("{} has no topic {topic} with outcomes", self.name);
        };
        outcomes
            .iter()
            .find(|entry| entry.id == outcome)
            .map(|entry| entry.text.as_str())
            .unwrap_or_else(|| panic!("{}/{topic} has no outcome {outcome}", self.name))
    }

    pub(crate) fn topic(&self, id: &str) -> Option<&Topic> {
        self.topics.iter().find(|topic| topic.id == id)
    }

    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    pub fn available_topics<'a>(
        &'a self,
        context: &DialogueContextRef<'_>,
    ) -> impl Iterator<Item = &'a Topic> {
        self.topics
            .iter()
            .filter(move |topic| topic.is_offered(context))
    }

    pub(crate) fn first_eligible_topic<'a>(
        &'a self,
        context: &DialogueContextRef<'_>,
        charm: u8,
    ) -> Option<&'a Topic> {
        self.available_topics(context)
            .find(|topic| topic.charm_requirement_met(charm))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Availability {
    #[default]
    Friendly,
    Unavailable,
    Refuses,
}

#[derive(Component)]
pub struct Speaker {
    pub profile: NpcId,
    pub(crate) area: AreaId,
    height: f32,
    pub(crate) availability: Availability,
}

impl Speaker {
    pub fn new(profile: NpcId, area: AreaId, height: f32) -> Self {
        Self {
            profile,
            area,
            height,
            availability: Availability::Friendly,
        }
    }

    pub fn point(&self, transform: &Transform) -> Vec3 {
        transform.translation + Vec3::Y * self.height
    }

    pub(crate) fn can_interact(&self, profile: &Profile) -> bool {
        match self.availability {
            Availability::Friendly => true,
            Availability::Unavailable => false,
            Availability::Refuses => profile.refusal().is_some(),
        }
    }
}

#[derive(Resource, Default)]
pub struct Dialogue {
    screen: Option<Screen>,
    queued_notices: VecDeque<String>,
    selected_topic: Option<String>,
    closing: bool,
    revision: u64,
}

pub enum Screen {
    Notice(String),
    Conversation {
        speaker: Entity,
        profile: NpcId,
        page: Page,
    },
}

pub enum Page {
    Topics,
    Reply(String),
    Refusal(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Topic(String),
    Continue,
    Goodbye,
}

#[derive(Resource, Default)]
pub struct DialogueClick(pub Option<(u64, Choice)>);

impl Dialogue {
    pub fn is_open(&self) -> bool {
        self.screen.is_some()
    }

    pub fn screen(&self) -> Option<&Screen> {
        self.screen.as_ref()
    }

    pub fn selected_topic(&self) -> Option<&str> {
        self.selected_topic.as_deref()
    }

    pub fn select_topic(&mut self, topic: Option<String>) {
        self.selected_topic = topic;
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn clear(&mut self) {
        self.queued_notices.clear();
        self.replace(None);
        self.closing = false;
        self.selected_topic = None;
    }

    pub fn text(&self) -> Option<&str> {
        match self.screen()? {
            Screen::Notice(text) => Some(text),
            Screen::Conversation {
                page: Page::Reply(text),
                ..
            } => Some(text),
            Screen::Conversation {
                page: Page::Refusal(text),
                ..
            } => Some(text),
            Screen::Conversation {
                page: Page::Topics, ..
            } => None,
        }
    }

    /// Keep input captured through the closing frame so a click cannot start an attack.
    pub fn request_close(&mut self) {
        self.closing = true;
    }

    pub(crate) fn interrupt(&mut self, entity: Entity) {
        if matches!(self.screen(), Some(Screen::Conversation { speaker, .. }) if *speaker == entity)
        {
            self.request_close();
        }
    }

    #[cfg(test)]
    pub(crate) fn is_closing(&self) -> bool {
        self.closing
    }

    pub(crate) fn show_notice(&mut self, catalog: &DialogueCatalog, id: NoticeId) {
        let text = catalog.notice_text(id).to_owned();
        // A notice raised while another notice is showing waits its turn,
        // so back-to-back notices keep their order.
        if matches!(self.screen, Some(Screen::Notice(_))) {
            self.queued_notices.push_back(text);
        } else {
            self.replace(Some(Screen::Notice(text)));
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn show_notice_text(&mut self, text: &str) {
        self.replace(Some(Screen::Notice(text.to_owned())));
    }

    pub fn start(
        &mut self,
        entity: Entity,
        speaker: &Speaker,
        profile: &Profile,
        first_topic: Option<&Topic>,
    ) {
        if !speaker.can_interact(profile) {
            return;
        }
        self.selected_topic = first_topic.map(|topic| topic.id.clone());
        let page = if speaker.availability == Availability::Refuses {
            let Some(text) = profile.refusal.clone() else {
                return;
            };
            Page::Refusal(text)
        } else {
            Page::Topics
        };
        self.replace(Some(Screen::Conversation {
            speaker: entity,
            profile: speaker.profile,
            page,
        }));
    }

    fn replace(&mut self, screen: Option<Screen>) {
        self.screen = screen;
        self.revision = self.revision.wrapping_add(1);
    }

    fn set_page(&mut self, speaker: Entity, profile: NpcId, page: Page) {
        self.replace(Some(Screen::Conversation {
            speaker,
            profile,
            page,
        }));
    }
}

pub fn finish_close(mut dialogue: ResMut<Dialogue>) {
    if dialogue.closing {
        dialogue.closing = false;
        match dialogue.queued_notices.pop_front() {
            Some(text) => dialogue.replace(Some(Screen::Notice(text))),
            None => dialogue.replace(None),
        }
    }
}

pub fn handle_input(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    (catalog, items): (Res<DialogueCatalog>, Res<Items>),
    (mut dialogue, mut click, mut next_state): (
        ResMut<Dialogue>,
        ResMut<DialogueClick>,
        ResMut<NextState<GameState>>,
    ),
    (journal, shop_unlocks, mut active_merchant): (
        ResMut<QuestJournal>,
        ResMut<ShopUnlocks>,
        ResMut<ActiveMerchant>,
    ),
    mut speakers: Query<
        (
            &Speaker,
            &Transform,
            Option<&Merchant>,
            Option<&mut Inventory>,
        ),
        Without<Dead>,
    >,
    mut players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &AttributeRanks,
            &SkillRanks,
            &PriceMultiplier,
            &mut Inventory,
            &mut Scrip,
            &mut KnownRecipes,
            &KnownPowers,
            &mut OrderRank,
            Option<&BackgroundId>,
        ),
        (Without<Dead>, Without<Speaker>),
    >,
    spatial: SpatialQuery,
    hostility: Option<Res<crate::hostility::Hostility>>,
    mut commands: Commands,
) {
    let clicked = click
        .0
        .take()
        .filter(|(revision, _)| *revision == dialogue.revision());
    let clicked = clicked.map(|(_, choice)| choice);
    if dialogue.closing {
        return;
    }
    let advance = bindings.just_pressed(Control::MenuAction, &keys);
    let Some(screen) = dialogue.screen() else {
        return;
    };
    if keys.just_pressed(KeyCode::Escape) {
        dialogue.request_close();
        return;
    }
    let Screen::Conversation {
        speaker,
        profile,
        page,
    } = screen
    else {
        if advance || matches!(clicked, Some(Choice::Continue)) {
            dialogue.request_close();
        }
        return;
    };
    let (speaker, profile) = (*speaker, *profile);
    let Ok((
        player_entity,
        player,
        player_transform,
        ranks,
        skill_ranks,
        &charm,
        inventory,
        scrip,
        known_recipes,
        known_powers,
        order_rank,
        background,
    )) = players.single_mut()
    else {
        dialogue.request_close();
        return;
    };
    let Some((definition, charm_rank, merchant_id)) =
        catalog.profile(profile).and_then(|definition| {
            let Ok((actor, transform, merchant, _)) = speakers.get(speaker) else {
                return None;
            };
            let expected = match page {
                Page::Refusal(_) => Availability::Refuses,
                Page::Reply(_) | Page::Topics => Availability::Friendly,
            };
            if actor.profile != profile
                || actor.availability != expected
                || actor.area != player.area
                || !actor.can_interact(definition)
            {
                return None;
            }
            let origin = player_transform.translation + Vec3::Y * INTERACT_HEIGHT;
            let delta = actor.point(transform) - origin;
            let distance = delta.length();
            (distance < INTERACT_RANGE
                && unobstructed(&spatial, origin, delta, distance, player_entity, speaker))
            .then(|| {
                (
                    definition,
                    ranks.rank(AttributeId::Charm),
                    merchant.map(Merchant::id),
                )
            })
        })
    else {
        dialogue.request_close();
        return;
    };

    let can_trade = merchant_id.is_some_and(|id| shop_unlocks.is_unlocked(id));
    let guards_hostile = journal.guard_hostile()
        || hostility
            .as_deref()
            .is_some_and(|hostility| hostility.is_hostile(crate::guard::OUTPOST_GROUP));
    // The speaker's own bag, for a handover effect to move the
    // item's single copy out of. Fetched after the checks above
    // have settled which speaker this conversation is with, and
    // borrowed mutably only on a frame that actually chooses a
    // topic: idle conversation frames must not deref-mutate the
    // speaker's inventory and bump its change tick every frame.
    // The `Mut` stays in a local so the context can borrow it for
    // the whole conversation step.
    let mut speaker_bag = speakers
        .get_mut(speaker)
        .ok()
        .and_then(|(_, _, _, inventory)| inventory);
    let chooses_topic = matches!(page, Page::Topics) && (clicked.is_some() || advance);
    let speaker_inventory = if chooses_topic {
        speaker_bag.as_deref_mut()
    } else {
        None
    };
    let mut pending_alarms = Vec::new();
    let mut context = DialogueContextMut {
        journal: journal.into(),
        inventory,
        speaker_inventory,
        scrip,
        known_recipes,
        items: &items,
        skills: skill_ranks,
        known_powers,
        order_rank,
        background: background.copied(),
        charm,
        shop_unlocks: shop_unlocks.into(),
        can_trade,
        guards_hostile,
        pending_alarms: Some(&mut pending_alarms),
    };
    match page {
        Page::Refusal(_) if advance || matches!(clicked, Some(Choice::Continue)) => {
            dialogue.request_close()
        }
        Page::Reply(_) if advance || matches!(clicked, Some(Choice::Continue)) => {
            let context = context.as_read_only();
            let first = definition.first_eligible_topic(&context, charm_rank);
            if let Some(id) = dialogue.selected_topic()
                && !definition
                    .available_topics(&context)
                    .any(|topic| topic.id == id && topic.charm_requirement_met(charm_rank))
            {
                dialogue.selected_topic = first.map(|topic| topic.id.clone());
            }
            dialogue.set_page(speaker, profile, Page::Topics);
        }
        Page::Topics => {
            handle_topics(
                dialogue.reborrow(),
                (speaker, profile),
                definition,
                &mut context,
                charm_rank,
                &keys,
                &bindings,
                clicked,
                advance,
                &mut active_merchant,
                &mut next_state,
            );
        }
        _ => (),
    }
    for group in pending_alarms {
        commands.trigger(crate::hostility::RaiseAlarm(group));
    }
}

fn handle_topics(
    mut dialogue: Mut<Dialogue>,
    (speaker, profile_id): (Entity, NpcId),
    profile: &Profile,
    context: &mut DialogueContextMut<'_>,
    charm: u8,
    keys: &ButtonInput<KeyCode>,
    bindings: &Keybinds,
    clicked: Option<Choice>,
    activate: bool,
    active_merchant: &mut ActiveMerchant,
    next_state: &mut NextState<GameState>,
) {
    let topics: Vec<_> = profile.available_topics(&context.as_read_only()).collect();
    let selection = dialogue.selected_topic();
    let selected = selection.map_or(Some(topics.len()), |id| {
        topics.iter().position(|topic| topic.id == id)
    });
    // Menu Action refers to the highlighted topic ID even if the available rows just changed.
    if let Some(choice) = clicked.or_else(|| {
        activate.then(|| selection.map_or(Choice::Goodbye, |id| Choice::Topic(id.into())))
    }) {
        match choice {
            Choice::Goodbye => {
                dialogue.request_close();
                return;
            }
            Choice::Continue => return,
            Choice::Topic(id) => {
                if let Some(topic) = topics
                    .iter()
                    .find(|topic| topic.id == id && topic.charm_requirement_met(charm))
                {
                    let reply = match &topic.reply {
                        Reply::Text(text) => text.clone(),
                        Reply::Outcomes(outcomes) => match rules::resolve(outcomes, context) {
                            Some(outcome) => outcome.text.clone(),
                            // The selection went stale or its effects cannot all
                            // apply: withhold the success reply and refresh the
                            // choices instead of trying another outcome.
                            None => {
                                dialogue.set_page(speaker, profile_id, Page::Topics);
                                return;
                            }
                        },
                        Reply::Trade => {
                            dialogue.selected_topic = Some(id);
                            dialogue.request_close();
                            active_merchant.0 = Some(speaker);
                            next_state.set(GameState::Trading);
                            return;
                        }
                    };
                    dialogue.selected_topic = Some(id);
                    dialogue.set_page(speaker, profile_id, Page::Reply(reply));
                    return;
                }
            }
        }
    }
    let up = bindings.just_pressed(Control::MenuUp, keys);
    let down = bindings.just_pressed(Control::MenuDown, keys);
    let count = topics.len() + 1;
    let is_selectable = |index: usize| {
        index == topics.len()
            || topics
                .get(index)
                .is_some_and(|topic| topic.charm_requirement_met(charm))
    };
    let Some(start) = selected else {
        let first = (0..count)
            .find(|&index| is_selectable(index))
            .unwrap_or(topics.len());
        dialogue.selected_topic = topics.get(first).map(|topic| topic.id.clone());
        return;
    };
    if activate || (!up && !down) {
        return;
    }
    let step = if up { count - 1 } else { 1 };
    let next = (1..=count)
        .map(|offset| (start + offset * step) % count)
        .find(|&index| is_selectable(index))
        .unwrap_or(topics.len());
    dialogue.selected_topic = topics.get(next).map(|topic| topic.id.clone());
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_catalog() -> DialogueCatalog {
    crate::content::composition::shipped()
}

/// Choose a topic in `catalog` as its open conversation would.
/// Returns the ID of the outcome it reached, or `None` when the topic is not
/// offered or its selected outcome's effects cannot all apply (in which case
/// nothing changed).
#[cfg(test)]
pub(crate) fn choose_topic(
    catalog: &DialogueCatalog,
    speaker: NpcId,
    topic: &str,
    context: &mut DialogueContextMut<'_>,
) -> Option<String> {
    let topic = catalog
        .profile(speaker)
        .and_then(|profile| profile.topic(topic))
        .expect("the catalogue must carry the chosen topic");
    if !topic.is_offered(&context.as_read_only()) {
        return None;
    }
    let Reply::Outcomes(outcomes) = &topic.reply else {
        panic!("{} must resolve through outcomes", topic.id);
    };
    rules::resolve(outcomes, context).map(|outcome| outcome.id.clone())
}

/// Choose a shipped topic as its open conversation would.
/// Returns the ID of the outcome it reached, or `None` when the topic is not
/// offered or its selected outcome's effects cannot all apply (in which case
/// nothing changed).
#[cfg(any(test, feature = "test-support"))]
pub fn choose_shipped_topic(
    context: &mut DialogueContextMut<'_>,
    speaker: NpcId,
    topic: &str,
) -> Option<String> {
    let catalog = test_catalog();
    let topic = catalog
        .profile(speaker)
        .and_then(|profile| profile.topic(topic))
        .expect("the shipped catalogue must carry the chosen topic");
    if !topic.is_offered(&context.as_read_only()) {
        return None;
    }
    let Reply::Outcomes(outcomes) = &topic.reply else {
        panic!("{} must resolve through outcomes", topic.id);
    };
    rules::resolve(outcomes, context).map(|outcome| outcome.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::{ContentId, Skills},
        inventory::ItemKind,
        quest::{
            FactCatalog, FactId, INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE,
            INN_INFESTATION_STOREROOM_OBJECTIVE, QuestCatalog, restore_test_journal, test_journal,
        },
    };

    fn shipped_references() -> DialogueReferences<'static> {
        static FACTS: std::sync::OnceLock<FactCatalog> = std::sync::OnceLock::new();
        static QUESTS: std::sync::OnceLock<QuestCatalog> = std::sync::OnceLock::new();
        static NPCS: std::sync::OnceLock<crate::content::Npcs> = std::sync::OnceLock::new();
        DialogueReferences {
            npcs: NPCS.get_or_init(crate::content::test_npcs),
            shops: crate::content::test_shops(),
            items: crate::content::test_items(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
            powers: crate::content::test_powers(),
            quests: QUESTS.get_or_init(crate::content::composition::shipped),
            facts: FACTS.get_or_init(crate::content::composition::shipped),
            locations: crate::content::test_locations(),
            placements: crate::content::test_placements(),
        }
    }

    /// Validate the shipped catalogue with one of Nemi's topics replaced.
    fn validate_with_topic(authored: &str) -> Result<(), String> {
        let topic = ron::from_str(authored)
            .unwrap_or_else(|error| panic!("fixture topic must parse: {error}\n{authored}"));
        let mut catalog = test_catalog();
        profile_mut(&mut catalog, NpcId::Nemi).topics = vec![topic];
        catalog.validate_content()?;
        catalog.validate_references(shipped_references())
    }

    #[test]
    fn shipped_dialogue_rules_validate() {
        let catalog = test_catalog();
        catalog
            .validate_content()
            .expect("shipped topics are well formed");
        catalog
            .validate_references(shipped_references())
            .expect("shipped topics name catalogued content");
    }

    fn inn_accept(journal: &mut QuestJournal) {
        journal.record_fact(FactId::new("asked_about_infestation"));
        journal.record_fact(FactId::new("accepted_inn_infestation"));
    }

    fn inn_defeat(journal: &mut QuestJournal, objective: &str) {
        let placements = journal
            .defeat_requirement(INN_INFESTATION, objective)
            .expect("inn defeat requirement")
            .placements;
        for placement in placements {
            journal.record_defeat(placement);
        }
    }

    fn inn_completed(journal: &mut QuestJournal) {
        journal.complete_inn_infestation();
    }

    /// One row per distinct decision path through the shipped authored
    /// inn bed refusals, including keeper death at every stage and a
    /// restored journal.
    #[test]
    fn inn_bed_refusals_follow_the_authored_order_through_every_stage() {
        let catalog = test_catalog();
        let journal_at = |stage: &str| {
            let mut journal = test_journal();
            match stage {
                "unstarted" => {}
                "unstarted_keeper_dead" => {
                    journal.record_npc_death(NpcId::Innkeeper, "Innkeeper");
                }
                "accepted_storeroom_stands" => inn_accept(&mut journal),
                "accepted_storeroom_clear" => {
                    inn_accept(&mut journal);
                    inn_defeat(&mut journal, INN_INFESTATION_STOREROOM_OBJECTIVE);
                }
                "early_cellar_only" => {
                    inn_defeat(&mut journal, INN_INFESTATION_CELLAR_OBJECTIVE);
                    inn_accept(&mut journal);
                }
                "early_clear_before_accept" => {
                    inn_defeat(&mut journal, INN_INFESTATION_STOREROOM_OBJECTIVE);
                    inn_defeat(&mut journal, INN_INFESTATION_CELLAR_OBJECTIVE);
                    inn_accept(&mut journal);
                }
                "accepted_cellar_clear" => {
                    inn_accept(&mut journal);
                    inn_defeat(&mut journal, INN_INFESTATION_STOREROOM_OBJECTIVE);
                    inn_defeat(&mut journal, INN_INFESTATION_CELLAR_OBJECTIVE);
                }
                "completed" => inn_completed(&mut journal),
                "completed_keeper_dead" => {
                    inn_completed(&mut journal);
                    journal.record_npc_death(NpcId::Innkeeper, "Innkeeper");
                }
                "active_keeper_dead" => {
                    inn_accept(&mut journal);
                    journal.record_npc_death(NpcId::Innkeeper, "Innkeeper");
                }
                "cleared_keeper_dead_before_report" => {
                    inn_accept(&mut journal);
                    inn_defeat(&mut journal, INN_INFESTATION_STOREROOM_OBJECTIVE);
                    inn_defeat(&mut journal, INN_INFESTATION_CELLAR_OBJECTIVE);
                    journal.record_npc_death(NpcId::Innkeeper, "Innkeeper");
                }
                "restored_cellar_clear" => {
                    inn_accept(&mut journal);
                    inn_defeat(&mut journal, INN_INFESTATION_STOREROOM_OBJECTIVE);
                    inn_defeat(&mut journal, INN_INFESTATION_CELLAR_OBJECTIVE);
                    return restore_test_journal(&journal.snapshot());
                }
                "restored_completed_keeper_dead" => {
                    inn_completed(&mut journal);
                    let mut restored = restore_test_journal(&journal.snapshot());
                    restored.record_npc_death(NpcId::Innkeeper, "Innkeeper");
                    return restored;
                }
                other => panic!("unknown inn stage {other}"),
            }
            journal
        };
        for (stage, expected) in [
            ("unstarted", Some(NoticeId::InnBedTalkToKeeper)),
            ("unstarted_keeper_dead", Some(NoticeId::InnBedKeeperGone)),
            (
                "accepted_storeroom_stands",
                Some(NoticeId::InnBedStoreroomRemains),
            ),
            (
                "accepted_storeroom_clear",
                Some(NoticeId::InnBedCellarRemains),
            ),
            ("early_cellar_only", Some(NoticeId::InnBedStoreroomRemains)),
            (
                "early_clear_before_accept",
                Some(NoticeId::InnBedReturnToKeeper),
            ),
            (
                "accepted_cellar_clear",
                Some(NoticeId::InnBedReturnToKeeper),
            ),
            ("completed", None),
            ("completed_keeper_dead", None),
            ("active_keeper_dead", Some(NoticeId::InnBedKeeperGone)),
            (
                "cleared_keeper_dead_before_report",
                Some(NoticeId::InnBedKeeperGone),
            ),
            (
                "restored_cellar_clear",
                Some(NoticeId::InnBedReturnToKeeper),
            ),
            ("restored_completed_keeper_dead", None),
        ] {
            let journal = journal_at(stage);
            let revision = journal.revision();
            assert_eq!(catalog.inn_bed_refusal(&journal), expected, "stage {stage}");
            assert_eq!(
                journal.revision(),
                revision,
                "stage {stage}: evaluating a refusal records nothing"
            );
        }
    }

    #[test]
    fn inn_bed_refusal_order_notices_and_fallback_are_authored_and_validated() {
        // Authors reorder refusals in data: moving keeper death ahead
        // of completion refuses a completed, keeper-dead hunt.
        let mut catalog = test_catalog();
        let keeper_gone = catalog
            .bed_refusals
            .iter()
            .position(|refusal| refusal.id == "keeper_gone")
            .expect("shipped keeper-gone refusal");
        let rule = catalog.bed_refusals.remove(keeper_gone);
        catalog.bed_refusals.insert(0, rule);
        catalog
            .validate_content()
            .expect("reordered refusals still validate");
        let mut journal = test_journal();
        inn_completed(&mut journal);
        journal.record_npc_death(NpcId::Innkeeper, "Innkeeper");
        assert_eq!(
            catalog.inn_bed_refusal(&journal),
            Some(NoticeId::InnBedKeeperGone)
        );

        // Authors also choose which notice a refusal raises.
        let mut catalog = test_catalog();
        let storeroom = catalog
            .bed_refusals
            .iter_mut()
            .find(|refusal| refusal.id == "storeroom_remains")
            .expect("shipped storeroom refusal");
        storeroom.outcome = BedRefusalOutcome::Refuse(NoticeId::InnBedCellarRemains);
        let mut journal = test_journal();
        inn_accept(&mut journal);
        assert_eq!(
            catalog.inn_bed_refusal(&journal),
            Some(NoticeId::InnBedCellarRemains)
        );

        let cases: Vec<(&str, Box<dyn Fn(&mut DialogueCatalog)>, &[&str])> = vec![
            (
                "missing fallback",
                Box::new(|catalog: &mut DialogueCatalog| {
                    catalog.bed_refusals.pop();
                }),
                &["available fallback"],
            ),
            (
                "refusing fallback",
                Box::new(|catalog: &mut DialogueCatalog| {
                    catalog.bed_refusals.last_mut().expect("fallback").outcome =
                        BedRefusalOutcome::Refuse(NoticeId::InnBedTalkToKeeper);
                }),
                &["available fallback"],
            ),
            (
                "unreachable after fallback",
                Box::new(|catalog: &mut DialogueCatalog| {
                    let extra = catalog.bed_refusals[0].clone();
                    catalog.bed_refusals.push(extra);
                }),
                &["unreachable", "available"],
            ),
            (
                "duplicate refusal ID",
                Box::new(|catalog: &mut DialogueCatalog| {
                    catalog.bed_refusals[1].id = catalog.bed_refusals[0].id.clone();
                }),
                &["blank or duplicate"],
            ),
            (
                "unknown keeper",
                Box::new(|catalog: &mut DialogueCatalog| {
                    let refusal = catalog
                        .bed_refusals
                        .iter_mut()
                        .find(|refusal| refusal.id == "keeper_gone")
                        .expect("shipped keeper-gone refusal");
                    refusal.when = Some(QuestPredicate::NpcDead(NpcId::new("missing_keeper")));
                }),
                &["keeper_gone", "missing_keeper"],
            ),
            (
                "unknown quest",
                Box::new(|catalog: &mut DialogueCatalog| {
                    let refusal = catalog
                        .bed_refusals
                        .iter_mut()
                        .find(|refusal| refusal.id == "talk_to_keeper")
                        .expect("shipped talk refusal");
                    refusal.when = Some(QuestPredicate::QuestUnstarted(
                        crate::quest::QuestId::new("missing_quest"),
                    ));
                }),
                &["talk_to_keeper", "missing_quest"],
            ),
            (
                "objective without a defeat requirement",
                Box::new(|catalog: &mut DialogueCatalog| {
                    let refusal = catalog
                        .bed_refusals
                        .iter_mut()
                        .find(|refusal| refusal.id == "return_to_keeper")
                        .expect("shipped return refusal");
                    refusal.when = Some(QuestPredicate::Defeated {
                        quest: INN_INFESTATION,
                        objective: "report_keeper".to_owned(),
                    });
                }),
                &["return_to_keeper", "report_keeper"],
            ),
        ];
        for (label, mutate, needles) in cases {
            let mut catalog = test_catalog();
            mutate(&mut catalog);
            let error = catalog
                .validate_content()
                .and_then(|()| catalog.validate_references(shipped_references()))
                .expect_err("invalid inn bed refusals must be rejected");
            for needle in needles {
                assert!(
                    error.contains(needle),
                    "{label}: expected {needle:?} in {error}"
                );
            }
        }
    }

    #[test]
    fn shared_predicates_validate_shape_and_references_in_dialogue() {
        let empty = ron::from_str("Predicate(Not(Any([])))").expect("predicate parses");
        let error = rules::validate_conditions(&[empty]).expect_err("content rejects empty Any");
        assert!(error.contains("empty Any or All"), "{error}");

        for (condition, expected) in [
            (r#"Predicate(Not(QuestCompleted("last_light")))"#, None),
            (
                r#"Predicate(All([Not(QuestActive("missing_quest"))]))"#,
                Some(
                    "field Predicate.All[0].Not.QuestActive has an invalid quest reference: missing_quest",
                ),
            ),
            (
                r#"Predicate(HasFact("missing_fact"))"#,
                Some("field Predicate.HasFact: Unknown fact missing_fact"),
            ),
        ] {
            let authored =
                format!(r#"(id: "t", label: "Ask", when: [{condition}], reply: Text("Done."))"#);
            let result = validate_with_topic(&authored);
            if let Some(expected) = expected {
                let error = result.expect_err("unknown reference");
                assert!(error.contains(expected), "{error}");
            } else {
                result.expect("known reference");
            }
        }
    }

    #[test]
    fn malformed_rules_fail_validation_and_name_the_topic() {
        let topic = |when: &str, outcomes: &str| {
            format!(r#"(id: "t", label: "Ask", when: [{when}], reply: Outcomes([{outcomes}]))"#)
        };
        let plain = r#"(id: "done", text: "Done.")"#;
        let applying =
            |effects: &str| format!(r#"(id: "done", effects: [{effects}], text: "Done.")"#);
        let core = r#"HasItem(item: "beacon_core", count: 1)"#;
        let take_core = applying(r#"TakeItem(item: "beacon_core", count: 1)"#);
        let give_core = applying(r#"EnsureItem(item: "beacon_core", count: 1)"#);
        let give_battery = applying(r#"GiveItem(item: "battery", count: 1)"#);

        for valid in [
            topic(
                r#"Not(Remembered(Greeted("ilo"))), Not(HasFact("met_ilo"))"#,
                &applying(r#"Emit(Greeted("ilo")), RecordFact("met_ilo")"#),
            ),
            topic("", plain),
            topic(core, &take_core),
            topic(
                &format!("Any([All([CanTrade, {core}]), {core}])"),
                &take_core,
            ),
            topic(r#"CanCarry(item: "beacon_core", count: 1)"#, &give_core),
            topic(r#"CanCarry(item: "battery", count: 1)"#, &give_battery),
        ] {
            assert_eq!(validate_with_topic(&valid), Ok(()), "{valid}");
        }

        let cases = [
            // Shape: a reply is always reachable and always says something.
            (topic("", ""), "at least one outcome"),
            (
                topic("", r#"(id: "a", when: [CanTrade], text: "A.")"#),
                "unconditional final outcome",
            ),
            (
                topic("", &format!(r#"(id: "a", text: "A."), {plain}"#)),
                "unreachable",
            ),
            (
                topic(
                    "",
                    &format!(r#"(id: "done", when: [CanTrade], text: "A."), {plain}"#),
                ),
                "duplicate outcome",
            ),
            (topic("", r#"(id: "done", text: " ")"#), "blank text"),
            (topic("Not(Any([]))", plain), "empty Any or All"),
            // Safety: an effect that moves items is proved possible first.
            (topic("", &take_core), "without a HasItem"),
            (
                topic(&format!("Not({core})"), &take_core),
                "without a HasItem",
            ),
            (
                topic(&format!("Any([CanTrade, {core}])"), &take_core),
                "without a HasItem",
            ),
            (
                topic(r#"CanCarry(item: "beacon_core", count: 1)"#, &take_core),
                "without a HasItem",
            ),
            (topic("", &give_battery), "without a HasItem"),
            (
                topic(r#"HasItem(item: "battery", count: 1)"#, &give_battery),
                "without a HasItem",
            ),
            (
                topic(
                    r#"HasItem(item: "scrap", count: 1)"#,
                    &applying(r#"TakeItem(item: "scrap", count: 2)"#),
                ),
                "without a HasItem",
            ),
            (
                topic(
                    r#"HasItem(item: "scrap", count: 1)"#,
                    &applying(
                        r#"TakeItem(item: "scrap", count: 1), SellItem(item: "scrap", count: 1)"#,
                    ),
                ),
                "more than once",
            ),
            (
                topic(r#"HasItem(item: "beacon_core", count: 2)"#, plain),
                "needs a count",
            ),
            // References: every borrowed ID exists and can matter.
            (
                topic(r#"QuestActive("no_such_quest")"#, plain),
                "no_such_quest",
            ),
            (
                topic(
                    r#"CanStart(quest: "last_light", action: AttackedNemi)"#,
                    plain,
                ),
                "can never hold",
            ),
            (topic("Not(Expects(AttackedNemi))", plain), "can never hold"),
            (
                topic(r#"HasItem(item: "no_such_item", count: 1)"#, plain),
                "no_such_item",
            ),
            (
                topic("", &applying(r#"LearnRecipe("no_such_recipe")"#)),
                "no_such_recipe",
            ),
            (
                topic(
                    core,
                    &applying(r#"SellItem(item: "beacon_core", count: 1)"#),
                ),
                "no trade value",
            ),
            (
                topic(r#"KnowsPower("no_such_power")"#, plain),
                "no_such_power",
            ),
            (
                topic(r#"Remembered(Greeted("missing_npc"))"#, plain),
                "field Remembered: Greeted names unknown NPC missing_npc",
            ),
            (
                topic("", &applying(r#"Emit(Greeted("missing_npc"))"#)),
                "effect Emit: Greeted names unknown NPC missing_npc",
            ),
            (
                topic(r#"HasFact("missing_fact")"#, plain),
                "field HasFact: Unknown fact missing_fact",
            ),
            (
                topic("", &applying(r#"RecordFact("missing_fact")"#)),
                "effect RecordFact: Unknown fact missing_fact",
            ),
            (topic("OrderRankAtLeast(none)", plain), "always holds"),
        ];
        for (authored, expected) in cases {
            let error = validate_with_topic(&authored).expect_err(&authored);
            assert!(
                error.contains("nemi/t") && error.contains(expected),
                "{authored}\nexpected {expected:?}, got: {error}"
            );
        }
    }

    /// Transfer effects validate against the speaking profile:
    /// only the item's initial holder may perform the handover,
    /// and a transferable copy moves through no other effect.
    /// (`validate_with_topic` authors on Nemi's profile.)
    #[test]
    fn transfer_effects_validate_the_speaker_as_holder() {
        for (effect, expected) in [
            (
                r#"TransferUniqueItem(item: "cellar_key")"#,
                "held by innkeeper, not by speaker nemi",
            ),
            (
                r#"GiveItem(item: "cellar_key", count: 1)"#,
                "use TransferUniqueItem",
            ),
        ] {
            let authored = format!(
                r#"(id: "t", label: "Ask", when: [CanCarry(item: "cellar_key", count: 1)], reply: Outcomes([(id: "done", effects: [{effect}], text: "Done.")]))"#
            );
            let error = validate_with_topic(&authored).expect_err(effect);
            assert!(error.contains(expected), "{effect}: {error}");
        }
    }

    /// The vocabulary Order lessons are authored with, resolved live:
    /// early credit for a known Power, rank and background gates,
    /// promotion, and a manual handover that a full backpack refuses.
    #[test]
    fn lesson_rules_read_and_promote_order_standing() {
        let outcomes: Vec<rules::Outcome> = ron::from_str(
            r#"[
                (id: "known", when: [KnowsPower("heal")], text: "Known."),
                (id: "ranked", when: [OrderRankAtLeast(novice)], text: "Ranked."),
                (
                    id: "given",
                    when: [CanCarry(item: "heal_manual", count: 1)],
                    effects: [
                        EnsureItem(item: "heal_manual", count: 1),
                        SetOrderRank(novice),
                    ],
                    text: "Given.",
                ),
                (id: "full", text: "Full."),
            ]"#,
        )
        .expect("lesson outcomes parse");
        rules::validate_outcomes(&outcomes, &[]).expect("lesson outcomes are safe");
        rules::validate_outcome_references(&outcomes, shipped_references(), NpcId::Nemi)
            .expect("lesson outcomes name catalogued content");
        let mystic: Vec<rules::Condition> =
            ron::from_str("[Background(mystic)]").expect("background condition parses");

        let items = crate::content::test_items();
        let manual = ItemKind::HealManual;
        let heal = ContentId::new("heal");
        let mut world = World::new();
        world.init_resource::<QuestJournal>();
        world.init_resource::<ShopUnlocks>();
        let player = world
            .spawn((
                Inventory::<ItemKind>::default(),
                Scrip::default(),
                KnownRecipes::default(),
                OrderRank::None,
            ))
            .id();
        let skills = SkillRanks::default();
        let run = |world: &mut World, known: &KnownPowers, background| {
            world.resource_scope(|world: &mut World, journal: Mut<QuestJournal>| {
                world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
                    let (inventory, scrip, known_recipes, order_rank) = world
                        .query::<(
                            &mut Inventory,
                            &mut Scrip,
                            &mut KnownRecipes,
                            &mut OrderRank,
                        )>()
                        .get_mut(world, player)
                        .expect("the player carries the dialogue state");
                    let mut context = DialogueContextMut {
                        journal,
                        inventory,
                        speaker_inventory: None,
                        scrip,
                        known_recipes,
                        items,
                        skills: &skills,
                        known_powers: known,
                        order_rank,
                        background,
                        charm: PriceMultiplier::default(),
                        shop_unlocks,
                        can_trade: false,
                        guards_hostile: false,
                        pending_alarms: None,
                    };
                    let is_mystic = rules::all_hold(&mystic, &context.as_read_only());
                    let outcome = rules::resolve(&outcomes, &mut context)
                        .expect("the selected outcome applies")
                        .id
                        .clone();
                    (outcome, is_mystic)
                })
            })
        };
        let unlearned = KnownPowers::default();
        let learned = KnownPowers {
            known: [heal].into(),
            active: None,
        };

        world
            .get_mut::<Inventory>(player)
            .expect("backpack")
            .next_key = u32::MAX;
        let refused = run(&mut world, &unlearned, Some(BackgroundId::Mystic));
        assert_eq!(refused, ("full".into(), true));
        assert_eq!(
            world.get::<Inventory>(player).expect("bag").count(manual),
            0
        );
        assert_eq!(world.get::<OrderRank>(player), Some(&OrderRank::None));

        *world.get_mut::<Inventory>(player).expect("backpack") = Inventory::default();
        let known = run(&mut world, &learned, Some(BackgroundId::Guard));
        assert_eq!(known, ("known".into(), false));
        assert_eq!(
            world.get::<Inventory>(player).expect("bag").count(manual),
            0
        );

        assert_eq!(run(&mut world, &unlearned, None), ("given".into(), false));
        assert_eq!(
            world.get::<Inventory>(player).expect("bag").count(manual),
            1
        );
        assert_eq!(world.get::<OrderRank>(player), Some(&OrderRank::Novice));
        assert_eq!(run(&mut world, &unlearned, None).0, "ranked");

        // A higher rank still satisfies a lower gate.
        world.entity_mut(player).insert(OrderRank::Master);
        assert_eq!(run(&mut world, &unlearned, None).0, "ranked");
    }

    /// A transfer followed by a grant in one outcome is checked
    /// against their combined capacity: with a single bag entry
    /// key left, the transfer check reserves its entry in the
    /// projection, the grant then cannot fit, and the whole
    /// outcome is refused with both bags, issuance and quest
    /// state unchanged. Making room lets the retry succeed once.
    #[test]
    fn transfer_and_grant_that_together_overflow_the_bag_apply_nothing() {
        let outcomes: Vec<rules::Outcome> = ron::from_str(
            r#"[(
                id: "handover",
                effects: [
                    TransferUniqueItem(item: "cellar_key"),
                    GiveItem(item: "battery", count: 1),
                    RecordFact("asked_about_infestation"),
                ],
                text: "Done.",
            )]"#,
        )
        .expect("handover outcomes parse");
        let items = crate::content::test_items();
        let mut world = World::new();
        world.insert_resource(crate::quest::test_journal());
        world.init_resource::<ShopUnlocks>();
        let player = world
            .spawn((
                Inventory::<ItemKind>::default(),
                Scrip::default(),
                KnownRecipes::default(),
                OrderRank::None,
            ))
            .id();
        let mut keeper_bag = Inventory::default();
        assert!(keeper_bag.add(ItemKind::CellarKey, 1, items));
        let skills = SkillRanks::default();
        let known = KnownPowers::default();
        let run = |world: &mut World, keeper_bag: &mut Inventory| {
            world.resource_scope(|world: &mut World, journal: Mut<QuestJournal>| {
                world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
                    let (inventory, scrip, known_recipes, order_rank) = world
                        .query::<(
                            &mut Inventory,
                            &mut Scrip,
                            &mut KnownRecipes,
                            &mut OrderRank,
                        )>()
                        .get_mut(world, player)
                        .expect("the player carries the dialogue state");
                    let mut context = DialogueContextMut {
                        journal,
                        inventory,
                        speaker_inventory: Some(keeper_bag),
                        scrip,
                        known_recipes,
                        items,
                        skills: &skills,
                        known_powers: &known,
                        order_rank,
                        background: None,
                        charm: PriceMultiplier::default(),
                        shop_unlocks,
                        can_trade: false,
                        guards_hostile: false,
                        pending_alarms: None,
                    };
                    rules::resolve(&outcomes, &mut context).map(|outcome| outcome.id.clone())
                })
            })
        };

        // One entry key left: the transfer would take it, leaving
        // no entry for the grant.
        world
            .get_mut::<Inventory>(player)
            .expect("backpack")
            .next_key = u32::MAX - 1;
        assert_eq!(
            run(&mut world, &mut keeper_bag),
            None,
            "combined capacity refuses the whole outcome"
        );
        assert_eq!(
            keeper_bag.count(ItemKind::CellarKey),
            1,
            "the holder keeps the key"
        );
        let bag = world.get::<Inventory>(player).expect("backpack");
        assert_eq!(bag.count(ItemKind::CellarKey), 0, "nothing was granted");
        assert_eq!(bag.count(ItemKind::Battery), 0, "nothing was granted");
        let journal = world.resource::<QuestJournal>();
        assert!(
            !journal.is_unique_item_issued(ItemKind::CellarKey),
            "issuance is unchanged"
        );
        assert!(
            !journal.has_fact(FactId::new("asked_about_infestation")),
            "quest state is unchanged"
        );

        world
            .get_mut::<Inventory>(player)
            .expect("backpack")
            .next_key = 1;
        assert_eq!(
            run(&mut world, &mut keeper_bag).as_deref(),
            Some("handover"),
            "making room lets the retry succeed"
        );
        assert_eq!(keeper_bag.count(ItemKind::CellarKey), 0);
        let bag = world.get::<Inventory>(player).expect("backpack");
        assert_eq!(bag.count(ItemKind::CellarKey), 1);
        assert_eq!(bag.count(ItemKind::Battery), 1);
        let journal = world.resource::<QuestJournal>();
        assert!(journal.is_unique_item_issued(ItemKind::CellarKey));
        assert!(journal.has_fact(FactId::new("asked_about_infestation")));
    }

    #[test]
    fn unknown_actions_and_shops_fail_deserialization() {
        for unknown in [
            "when: [Occurred(NoSuchAction)],",
            "when: [NoSuchCondition],",
        ] {
            let authored = format!(r#"(id: "t", label: "Ask", {unknown} reply: Text("Yes."))"#);
            assert!(ron::from_str::<Topic>(&authored).is_err(), "{authored}");
        }
        let shop = r#"(id: "t", label: "Ask", reply: Outcomes([
            (id: "done", effects: [UnlockShop(nemi)], text: "Done."),
        ]))"#;
        assert!(ron::from_str::<Topic>(shop).is_err());
        let unknown_shop = r#"(id: "t", label: "Ask", reply: Outcomes([
            (id: "done", effects: [UnlockShop("nemi")], text: "Done."),
        ]))"#;
        let error = validate_with_topic(unknown_shop)
            .expect_err("an NPC key without a matching shop must fail validation");
        assert!(
            error.contains("UnlockShop") && error.contains("unknown shop nemi"),
            "{error}"
        );
    }

    #[test]
    fn duplicate_and_blank_authored_lines_report_their_ids() {
        let mut catalog = test_catalog();
        let first = catalog.notices[0].clone();
        catalog.notices.push(first.clone());
        let error = catalog
            .validate_content()
            .expect_err("duplicate notice IDs must fail loading");
        assert!(error.contains(first.id.key()));
        catalog.notices.pop();

        catalog.notices[0].text.clear();
        let blank_id = catalog.notices[0].id;
        let error = catalog
            .validate_content()
            .expect_err("blank notice text must fail loading");
        assert!(error.contains(blank_id.key()));
        catalog.notices[0].text = first.text.clone();

        let unknown: Result<DialogueCatalog, _> =
            ron::from_str("(profiles: [], notices: [(id: not_a_notice, text: \"x\")])");
        assert!(
            unknown.is_err(),
            "unknown notice IDs must fail deserialization"
        );

        catalog
            .notices
            .retain(|line| line.id != NoticeId::OldRelaySurveyLog);
        let error = catalog
            .validate_content()
            .expect_err("a missing notice must fail loading");
        assert!(error.contains(NoticeId::OldRelaySurveyLog.key()), "{error}");

        let mut catalog = test_catalog();
        let nemi = profile_mut(&mut catalog, NpcId::Nemi).clone();
        catalog.profiles.push(nemi);
        let error = catalog
            .validate_content()
            .expect_err("duplicate speaker profiles must fail loading");
        assert!(error.contains("Duplicate") && error.contains("nemi"));

        let mut catalog = test_catalog();
        catalog.profiles.retain(|profile| profile.id != NpcId::Vey);
        let error = catalog
            .validate_references(shipped_references())
            .expect_err("a missing speaker profile must fail loading");
        assert!(error.contains("Missing") && error.contains("vey"));
    }

    #[test]
    fn queued_notices_follow_the_showing_one_in_order() {
        use bevy::ecs::system::RunSystemOnce;

        let catalog = test_catalog();
        let mut dialogue = Dialogue::default();
        dialogue.show_notice(&catalog, NoticeId::BeaconCoreRecoveredSolo);
        dialogue.show_notice(&catalog, NoticeId::BeaconRestored);
        assert!(
            dialogue
                .text()
                .is_some_and(|text| text.starts_with("POWER CORE RECOVERED"))
        );
        dialogue.request_close();
        // finish_close advances the queue instead of closing outright.
        let mut world = World::new();
        world.insert_resource(dialogue);
        world.run_system_once(finish_close).expect("finish close");
        let dialogue = world.resource::<Dialogue>();
        assert!(
            dialogue
                .text()
                .is_some_and(|text| text.starts_with("BEACON RESTORED"))
        );
    }

    fn profile_mut(catalog: &mut DialogueCatalog, id: NpcId) -> &mut Profile {
        catalog
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .expect("test dialogue profile must exist")
    }

    #[test]
    fn give_item_adds_even_when_the_player_already_carries_the_item() {
        use crate::inventory::ItemKind;
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let items = crate::content::test_items().clone();
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::Battery, 2, &items));
        world.insert_resource(items);
        world.insert_resource(crate::quest::test_journal());
        world.insert_resource(crate::trading::ShopUnlocks::default());
        world.spawn((
            inventory,
            crate::crafting::KnownRecipes::default(),
            crate::trading::Scrip(0),
            SkillRanks::default(),
            <KnownPowers>::default(),
            OrderRank::None,
        ));
        let topic: Topic = ron::from_str(
            r#"(
                id: "gift",
                label: "Take a battery",
                reply: Outcomes([
                    (
                        id: "given",
                        when: [CanCarry(item: "battery", count: 1)],
                        effects: [GiveItem(item: "battery", count: 1)],
                        text: "Here.",
                    ),
                    (id: "full", text: "No room."),
                ]),
            )"#,
        )
        .expect("fixture topic parses");
        let Reply::Outcomes(outcomes) = topic.reply else {
            panic!("fixture topic uses outcomes");
        };
        let resolved = world
            .run_system_once(
                move |mut journal: ResMut<QuestJournal>,
                      items: Res<Items>,
                      mut shop_unlocks: ResMut<crate::trading::ShopUnlocks>,
                      mut player: Single<(
                    &mut Inventory,
                    &mut crate::crafting::KnownRecipes,
                    &mut crate::trading::Scrip,
                    &SkillRanks,
                    &KnownPowers,
                    &mut OrderRank,
                )>| {
                    let (inventory, known_recipes, scrip, skills, known_powers, order_rank) =
                        &mut *player;
                    let mut context = DialogueContextMut {
                        journal: journal.reborrow(),
                        inventory: inventory.reborrow(),
                        speaker_inventory: None,
                        items: &items,
                        known_recipes: known_recipes.reborrow(),
                        scrip: scrip.reborrow(),
                        shop_unlocks: shop_unlocks.reborrow(),
                        skills,
                        known_powers,
                        order_rank: order_rank.reborrow(),
                        background: None,
                        can_trade: false,
                        guards_hostile: false,
                        charm: PriceMultiplier::default(),
                        pending_alarms: None,
                    };
                    rules::resolve(&outcomes, &mut context)
                        .expect("the selected outcome applies")
                        .id
                        .clone()
                },
            )
            .expect("system runs");
        assert_eq!(resolved, "given");
        let count = world
            .query::<&Inventory>()
            .single(&world)
            .expect("player inventory")
            .count(ItemKind::Battery);
        assert_eq!(count, 3);
    }

    #[test]
    fn stale_topic_cannot_apply_effects_after_inventory_or_skill_changes() {
        use crate::inventory::ItemKind;
        use bevy::ecs::system::RunSystemOnce;

        let profile: Profile = ron::from_str(
            r#"(
                id: "nemi",
                name: "Nemi",
                topics: [(
                    id: "offer",
                    label: "Offer a battery",
                    requires_skill: Some((id: "surveyor", minimum_rank: 1)),
                    when: [
                        HasItem(item: "battery", count: 1),
                        Predicate(Not(QuestCompleted("last_light"))),
                    ],
                    reply: Outcomes([(
                        id: "accepted",
                        effects: [
                            TakeItem(item: "battery", count: 1),
                            RecordFact("talked_to_nemi"),
                        ],
                        text: "Accepted.",
                    )]),
                )],
            )"#,
        )
        .expect("profile parses");
        profile.validate_content().expect("item guard is valid");
        let gate = profile.topics[0].requires_skill.expect("skill gate");
        for lose_item in [true, false] {
            let mut world = World::new();
            let items = crate::content::test_items().clone();
            let mut inventory = Inventory::default();
            assert!(inventory.add(ItemKind::Battery, 1, &items));
            let journal = crate::quest::test_journal();
            let revision = journal.revision();
            world.insert_resource(journal);
            world.insert_resource(items);
            world.init_resource::<Dialogue>();
            world.init_resource::<crate::trading::ShopUnlocks>();
            let player = world
                .spawn((
                    inventory,
                    KnownRecipes::default(),
                    Scrip(0),
                    SkillRanks::default(),
                    <KnownPowers>::default(),
                    OrderRank::None,
                ))
                .id();
            let profile = profile.clone();
            world
                .run_system_once(
                    move |mut dialogue: ResMut<Dialogue>,
                          mut journal: ResMut<QuestJournal>,
                          items: Res<Items>,
                          mut shop_unlocks: ResMut<crate::trading::ShopUnlocks>,
                          mut player: Single<(
                        &mut Inventory,
                        &mut KnownRecipes,
                        &mut Scrip,
                        &mut SkillRanks,
                        &KnownPowers,
                        &mut OrderRank,
                    )>| {
                        let (inventory, recipes, scrip, skills, powers, rank) = &mut *player;
                        assert!(!journal.has_fact(crate::quest::TALKED_TO_NEMI));
                        skills.set_rank(gate.id, gate.minimum_rank);
                        let speaker = Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.0);
                        let offered = profile.first_eligible_topic(
                            &DialogueContextRef {
                                journal: &journal,
                                inventory,
                                items: &items,
                                skills,
                                known_powers: powers,
                                order_rank: **rank,
                                background: None,
                                can_trade: false,
                                guards_hostile: false,
                            },
                            1,
                        );
                        assert!(offered.is_some());
                        dialogue.start(Entity::PLACEHOLDER, &speaker, &profile, offered);
                        assert_eq!(journal.revision(), revision);

                        if lose_item {
                            assert!(inventory.remove(ItemKind::Battery, 1));
                        } else {
                            skills.set_rank(gate.id, 0);
                        }
                        let mut context = DialogueContextMut {
                            journal: journal.reborrow(),
                            inventory: inventory.reborrow(),
                            speaker_inventory: None,
                            items: &items,
                            known_recipes: recipes.reborrow(),
                            scrip: scrip.reborrow(),
                            shop_unlocks: shop_unlocks.reborrow(),
                            skills,
                            known_powers: powers,
                            order_rank: rank.reborrow(),
                            background: None,
                            can_trade: false,
                            guards_hostile: false,
                            charm: PriceMultiplier::default(),
                            pending_alarms: None,
                        };
                        for choice in [Choice::Topic("offer".into()), Choice::Goodbye] {
                            handle_topics(
                                dialogue.reborrow(),
                                (Entity::PLACEHOLDER, NpcId::Nemi),
                                &profile,
                                &mut context,
                                1,
                                &ButtonInput::default(),
                                &Keybinds::default(),
                                Some(choice),
                                false,
                                &mut ActiveMerchant::default(),
                                &mut NextState::default(),
                            );
                            assert_eq!(context.journal.revision(), revision);
                        }
                        assert!(dialogue.closing);
                    },
                )
                .expect("dialogue system runs");
            let inventory = world.get::<Inventory>(player).expect("player inventory");
            assert_eq!(inventory.count(ItemKind::Battery), u32::from(!lose_item));
        }
    }

    /// Build the mutable dialogue context the conversation handler runs on.
    fn topics_context<'a>(
        journal: Mut<'a, QuestJournal>,
        inventory: Mut<'a, Inventory>,
        scrip: Mut<'a, Scrip>,
        known_recipes: Mut<'a, KnownRecipes>,
        items: &'a Items,
        skills: &'a SkillRanks,
        known_powers: &'a KnownPowers,
        order_rank: Mut<'a, OrderRank>,
        shop_unlocks: Mut<'a, ShopUnlocks>,
        charm: PriceMultiplier,
    ) -> DialogueContextMut<'a> {
        DialogueContextMut {
            journal,
            inventory,
            speaker_inventory: None,
            scrip,
            known_recipes,
            items,
            skills,
            known_powers,
            order_rank,
            shop_unlocks,
            background: None,
            can_trade: false,
            guards_hostile: false,
            charm,
            pending_alarms: None,
        }
    }

    /// Accept `topic` in the open conversation at the placeholder speaker.
    fn click_topic(
        dialogue: Mut<'_, Dialogue>,
        profile_id: NpcId,
        profile: &Profile,
        context: &mut DialogueContextMut<'_>,
        charm: u8,
        topic: &str,
    ) {
        handle_topics(
            dialogue,
            (Entity::PLACEHOLDER, profile_id),
            profile,
            context,
            charm,
            &ButtonInput::default(),
            &Keybinds::default(),
            Some(Choice::Topic(topic.into())),
            false,
            &mut ActiveMerchant::default(),
            &mut NextState::default(),
        );
    }

    fn on_topics(dialogue: &Dialogue) -> bool {
        matches!(
            dialogue.screen(),
            Some(Screen::Conversation {
                page: Page::Topics,
                ..
            })
        )
    }

    /// Run `resolve` over `outcomes` against the player entity in `world`.
    fn resolve_in(
        world: &mut World,
        player: Entity,
        outcomes: &[rules::Outcome],
        charm: PriceMultiplier,
    ) -> Option<String> {
        let skills = SkillRanks::default();
        let known_powers = KnownPowers::default();
        let items = crate::content::test_items();
        world.resource_scope(|world: &mut World, journal: Mut<QuestJournal>| {
            world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
                let (inventory, scrip, known_recipes, order_rank) = world
                    .query::<(
                        &mut Inventory,
                        &mut Scrip,
                        &mut KnownRecipes,
                        &mut OrderRank,
                    )>()
                    .get_mut(world, player)
                    .expect("the player carries the dialogue state");
                let mut context = DialogueContextMut {
                    journal,
                    inventory,
                    speaker_inventory: None,
                    scrip,
                    known_recipes,
                    items,
                    skills: &skills,
                    known_powers: &known_powers,
                    order_rank,
                    background: None,
                    charm,
                    shop_unlocks,
                    can_trade: false,
                    guards_hostile: false,
                    pending_alarms: None,
                };
                rules::resolve(outcomes, &mut context).map(|outcome| outcome.id.clone())
            })
        })
    }

    #[derive(Debug, PartialEq)]
    struct DialogueSnapshot {
        journal_revision: u64,
        queued_xp: u64,
        inventory: Inventory,
        scrip: u64,
        recipes: KnownRecipes,
        shops: ShopUnlocks,
        rank: OrderRank,
    }

    fn snapshot(world: &World, player: Entity) -> DialogueSnapshot {
        let journal = world.resource::<QuestJournal>();
        DialogueSnapshot {
            journal_revision: journal.revision(),
            queued_xp: journal.pending_completion_xp(),
            inventory: world
                .get::<Inventory>(player)
                .expect("player inventory")
                .clone(),
            scrip: world.get::<Scrip>(player).expect("player scrip").get(),
            recipes: world
                .get::<KnownRecipes>(player)
                .expect("player recipes")
                .clone(),
            shops: world.resource::<ShopUnlocks>().clone(),
            rank: *world.get::<OrderRank>(player).expect("player rank"),
        }
    }

    fn dialogue_world(inventory: Inventory) -> (World, Entity) {
        let mut world = World::new();
        world.insert_resource(crate::quest::test_journal());
        world.init_resource::<ShopUnlocks>();
        let player = world
            .spawn((
                inventory,
                Scrip::default(),
                KnownRecipes::default(),
                OrderRank::None,
            ))
            .id();
        (world, player)
    }

    fn reset_dialogue_player(world: &mut World, player: Entity, inventory: Inventory) {
        world.insert_resource(crate::quest::test_journal());
        world.insert_resource(ShopUnlocks::default());
        world.entity_mut(player).insert((
            inventory,
            Scrip::default(),
            KnownRecipes::default(),
            OrderRank::None,
        ));
    }

    fn authored_outcomes(authored: &str) -> Vec<rules::Outcome> {
        let outcomes: Vec<rules::Outcome> =
            ron::from_str(authored).expect("fixture outcomes parse");
        rules::validate_outcomes(&outcomes, &[]).expect("fixture outcomes are safe");
        rules::validate_outcome_references(&outcomes, shipped_references(), NpcId::Nemi)
            .expect("fixture outcomes name catalogued content");
        outcomes
    }

    /// A selected outcome commits every effect together in authored order:
    /// taking, topping up with `EnsureItem`, adding with `GiveItem`, selling
    /// at the Charm-adjusted price, and the journal, recipe, shop and rank
    /// changes. Selection is fixed first, so its own effects cannot re-pick it.
    #[test]
    fn selected_outcome_commits_every_effect_together_in_order() {
        use crate::trading::item_prices;

        let items = crate::content::test_items();
        let charm = PriceMultiplier::default();
        let outcomes = authored_outcomes(
            r#"[
                (
                    id: "exchange",
                    when: [
                        HasItem(item: "scrap", count: 1),
                        HasItem(item: "worm_meat", count: 1),
                        CanCarry(item: "battery", count: 3),
                        CanCarry(item: "heal_manual", count: 1),
                    ],
                    effects: [
                        TakeItem(item: "scrap", count: 1),
                        EnsureItem(item: "battery", count: 3),
                        GiveItem(item: "heal_manual", count: 1),
                        SellItem(item: "worm_meat", count: 1),
                        LearnRecipe("healing_potion"),
                        UnlockShop("tovan"),
                        RecordFact("talked_to_nemi"),
                        SetOrderRank(novice),
                    ],
                    text: "Done.",
                ),
                (id: "fallback", text: "No."),
            ]"#,
        );
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::Scrap, 2, items));
        assert!(inventory.add(ItemKind::Battery, 2, items));
        assert!(inventory.add(ItemKind::WormMeat, 1, items));
        let (mut world, player) = dialogue_world(inventory);

        assert_eq!(
            resolve_in(&mut world, player, &outcomes, charm).as_deref(),
            Some("exchange")
        );
        let inventory = world.get::<Inventory>(player).expect("player inventory");
        assert_eq!(inventory.count(ItemKind::Scrap), 1, "the take commits");
        assert_eq!(
            inventory.count(ItemKind::Battery),
            3,
            "EnsureItem tops up rather than adding a full count"
        );
        assert_eq!(
            inventory.count(ItemKind::HealManual),
            1,
            "GiveItem adds its full count"
        );
        assert_eq!(inventory.count(ItemKind::WormMeat), 0, "the sale commits");
        assert_eq!(
            world.get::<Scrip>(player).expect("player scrip").get(),
            item_prices(items, ItemKind::WormMeat, charm)
                .expect("worm meat is tradable")
                .sell
        );
        assert!(
            world
                .get::<KnownRecipes>(player)
                .expect("player recipes")
                .knows(ContentId::new("healing_potion"))
        );
        assert!(
            world
                .resource::<ShopUnlocks>()
                .is_unlocked(crate::content::ShopId::new("tovan"))
        );
        assert_eq!(world.get::<OrderRank>(player), Some(&OrderRank::Novice));
        assert!(
            world
                .resource::<QuestJournal>()
                .has_fact(crate::quest::TALKED_TO_NEMI)
        );

        // Ensuring a count already carried adds nothing, even with no entry
        // key left for a new stack.
        let topped_up = authored_outcomes(
            r#"[
                (
                    id: "topped",
                    when: [CanCarry(item: "battery", count: 3)],
                    effects: [
                        EnsureItem(item: "battery", count: 3),
                        RecordFact("talked_to_nemi"),
                    ],
                    text: "Topped.",
                ),
                (id: "fallback", text: "No."),
            ]"#,
        );
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::Battery, 3, items));
        inventory.next_key = u32::MAX;
        reset_dialogue_player(&mut world, player, inventory);
        assert_eq!(
            resolve_in(&mut world, player, &topped_up, charm).as_deref(),
            Some("topped")
        );
        let inventory = world.get::<Inventory>(player).expect("player inventory");
        assert_eq!(inventory.count(ItemKind::Battery), 3);
        assert_eq!(inventory.next_key, u32::MAX);

        // The choice is made before effects run: taking the last scrap cannot
        // re-pick the fallback outcome for this selection.
        let first_match = authored_outcomes(
            r#"[
                (
                    id: "first",
                    when: [HasItem(item: "scrap", count: 1)],
                    effects: [TakeItem(item: "scrap", count: 1)],
                    text: "First.",
                ),
                (id: "second", text: "Second."),
            ]"#,
        );
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::Scrap, 1, items));
        reset_dialogue_player(&mut world, player, inventory);
        assert_eq!(
            resolve_in(&mut world, player, &first_match, charm).as_deref(),
            Some("first")
        );
        assert_eq!(
            world
                .get::<Inventory>(player)
                .expect("player inventory")
                .count(ItemKind::Scrap),
            0
        );
    }

    /// When a later effect cannot fit after earlier effects in the same
    /// outcome, nothing commits: no partial sale, take, gift, recipe, shop,
    /// rank or journal change, no fallback outcome, and no panic. Restoring
    /// capacity let the same selection succeed exactly once.
    #[test]
    fn un_fittable_later_effect_refuses_the_whole_outcome_without_changes() {
        let items = crate::content::test_items();
        let outcomes = authored_outcomes(
            r#"[
                (
                    id: "exchange",
                    when: [
                        HasItem(item: "worm_meat", count: 1),
                        HasItem(item: "scrap", count: 1),
                        CanCarry(item: "heal_manual", count: 1),
                        CanCarry(item: "crystal_bolt_manual", count: 1),
                    ],
                    effects: [
                        SellItem(item: "worm_meat", count: 1),
                        TakeItem(item: "scrap", count: 1),
                        GiveItem(item: "heal_manual", count: 1),
                        GiveItem(item: "crystal_bolt_manual", count: 1),
                        LearnRecipe("healing_potion"),
                        UnlockShop("tovan"),
                        RecordFact("talked_to_nemi"),
                        SetOrderRank(novice),
                    ],
                    text: "Done.",
                ),
                (
                    id: "fallback",
                    effects: [SetOrderRank(master)],
                    text: "No.",
                ),
            ]"#,
        );
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::WormMeat, 1, items));
        assert!(inventory.add(ItemKind::Scrap, 1, items));
        // Room for one new entry key: each gift can carry alone, never both.
        inventory.next_key = u32::MAX - 1;
        let (mut world, player) = dialogue_world(inventory);
        let before = snapshot(&world, player);

        assert_eq!(
            resolve_in(&mut world, player, &outcomes, PriceMultiplier::default()),
            None,
            "the selected outcome refuses as a whole"
        );
        assert_eq!(
            snapshot(&world, player),
            before,
            "no partial inventory, scrip, recipe, shop, rank, journal or XP changes"
        );
        assert!(
            !world
                .resource::<QuestJournal>()
                .has_fact(crate::quest::TALKED_TO_NEMI)
        );

        let mut inventory = world.get_mut::<Inventory>(player).expect("backpack");
        inventory.next_key = 3;
        assert_eq!(
            resolve_in(&mut world, player, &outcomes, PriceMultiplier::default()).as_deref(),
            Some("exchange")
        );
        let inventory = world.get::<Inventory>(player).expect("player inventory");
        assert_eq!(inventory.count(ItemKind::WormMeat), 0);
        assert_eq!(inventory.count(ItemKind::Scrap), 0);
        assert_eq!(inventory.count(ItemKind::HealManual), 1);
        assert_eq!(inventory.count(ItemKind::CrystalBoltManual), 1);
        assert!(world.get::<Scrip>(player).expect("player scrip").get() > 0);
        assert_eq!(world.get::<OrderRank>(player), Some(&OrderRank::Novice));
    }

    /// Changing inventory after a choice is displayed re-checks eligibility
    /// on acceptance: a stale topic and an un-fittable outcome both refresh
    /// the topic list with no reply and no changes, while an authored
    /// fallback refusal still replies.
    #[test]
    fn stale_selection_refreshes_topics_without_a_success_reply() {
        use bevy::ecs::system::RunSystemOnce;

        let profile: Profile = ron::from_str(
            r#"(
                id: "nemi",
                name: "Nemi",
                topics: [
                    (
                        id: "offer",
                        label: "Offer a battery",
                        when: [HasItem(item: "battery", count: 1)],
                        reply: Outcomes([(
                            id: "accepted",
                            effects: [
                                TakeItem(item: "battery", count: 1),
                                RecordFact("talked_to_nemi"),
                            ],
                            text: "Accepted.",
                        )]),
                    ),
                    (
                        id: "trade_scrap",
                        label: "Trade scrap",
                        reply: Outcomes([
                            (
                                id: "sold",
                                when: [
                                    HasItem(item: "scrap", count: 1),
                                    CanCarry(item: "heal_manual", count: 1),
                                    CanCarry(item: "crystal_bolt_manual", count: 1),
                                ],
                                effects: [
                                    SellItem(item: "scrap", count: 1),
                                    GiveItem(item: "heal_manual", count: 1),
                                    GiveItem(item: "crystal_bolt_manual", count: 1),
                                    RecordFact("talked_to_nemi"),
                                ],
                                text: "Sold.",
                            ),
                            (id: "missing", text: "Bring scrap."),
                        ]),
                    ),
                ],
            )"#,
        )
        .expect("profile parses");
        profile
            .validate_content()
            .expect("fixture guards are valid");

        let mut world = World::new();
        let items = crate::content::test_items().clone();
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::Battery, 1, &items));
        assert!(inventory.add(ItemKind::Scrap, 1, &items));
        world.insert_resource(crate::quest::test_journal());
        world.insert_resource(items);
        world.init_resource::<Dialogue>();
        world.init_resource::<ShopUnlocks>();
        let player = world
            .spawn((
                inventory,
                KnownRecipes::default(),
                Scrip(0),
                SkillRanks::default(),
                <KnownPowers>::default(),
                OrderRank::None,
            ))
            .id();
        world
            .run_system_once(
                move |mut dialogue: ResMut<Dialogue>,
                      mut journal: ResMut<QuestJournal>,
                      items: Res<Items>,
                      mut shop_unlocks: ResMut<ShopUnlocks>,
                      mut player: Single<(
                    &mut Inventory,
                    &mut KnownRecipes,
                    &mut Scrip,
                    &SkillRanks,
                    &KnownPowers,
                    &mut OrderRank,
                )>| {
                    let (inventory, recipes, scrip, skills, powers, rank) = &mut *player;
                    let speaker = Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 0.0);
                    dialogue.start(Entity::PLACEHOLDER, &speaker, &profile, None);
                    let revision = journal.revision();
                    let mut context = topics_context(
                        journal.reborrow(),
                        inventory.reborrow(),
                        scrip.reborrow(),
                        recipes.reborrow(),
                        &items,
                        skills,
                        powers,
                        rank.reborrow(),
                        shop_unlocks.reborrow(),
                        PriceMultiplier::default(),
                    );

                    macro_rules! choose {
                        ($choice:expr) => {
                            click_topic(
                                dialogue.reborrow(),
                                NpcId::Nemi,
                                &profile,
                                &mut context,
                                1,
                                $choice,
                            )
                        };
                    }

                    // The displayed offer went stale: no reply, no effects.
                    assert!(context.inventory.remove(ItemKind::Battery, 1));
                    choose!("offer");
                    assert!(on_topics(&dialogue));
                    assert_eq!(dialogue.text(), None);
                    assert!(!dialogue.closing);
                    assert_eq!(context.journal.revision(), revision);
                    assert!(!context.journal.has_fact(crate::quest::TALKED_TO_NEMI));

                    // The selected outcome cannot fit whole: still topics only.
                    context.inventory.next_key = u32::MAX - 1;
                    choose!("trade_scrap");
                    assert!(on_topics(&dialogue));
                    assert_eq!(dialogue.text(), None);
                    assert_eq!(context.inventory.count(ItemKind::Scrap), 1);
                    assert_eq!(context.inventory.count(ItemKind::HealManual), 0);
                    assert_eq!(context.inventory.next_key, u32::MAX - 1);
                    assert_eq!(context.scrip.get(), 0);
                    assert_eq!(context.journal.revision(), revision);

                    // The authored refusal applies once the scrap is gone.
                    context.inventory.next_key = 3;
                    assert!(context.inventory.remove(ItemKind::Scrap, 1));
                    choose!("trade_scrap");
                    assert_eq!(
                        dialogue.text(),
                        Some(profile.outcome_text("trade_scrap", "missing"))
                    );
                    assert_eq!(context.journal.revision(), revision);
                    assert_eq!(context.scrip.get(), 0);
                },
            )
            .expect("dialogue system runs");
        let inventory = world.get::<Inventory>(player).expect("player inventory");
        assert_eq!(inventory.count(ItemKind::Battery), 0);
        assert_eq!(inventory.count(ItemKind::Scrap), 0);
    }

    /// Tovan's sale runs from selection through the reply page: the fallback
    /// refusal while short of five samples, then goods, Charm-adjusted
    /// payout, shop unlock and journal completion together, and a retry
    /// that cannot pay twice.
    #[test]
    fn tovan_sale_through_the_reply_pays_once() {
        use crate::quest::{
            FactId, MYCELIUM_GOAL, QuestAction, TOVANS_MYCELIUM, test_relay_journal,
        };
        use crate::trading::item_prices;
        use bevy::ecs::system::RunSystemOnce;

        let catalog = test_catalog();
        let profile = catalog
            .profile(NpcId::Tovan)
            .expect("shipped Tovan profile")
            .clone();
        let mut journal = test_relay_journal();
        journal.record(QuestAction::CaravanArrived);
        journal.record_fact(FactId::new("accepted_tovan_mycelium"));
        assert!(journal.expects_fact(FactId::new("showed_tovan_mycelium")));

        let charm = PriceMultiplier::for_rank(50);
        let expected_payout = item_prices(crate::content::test_items(), ItemKind::Mycelium, charm)
            .expect("mycelium is tradable")
            .sell
            * u64::from(MYCELIUM_GOAL);

        let mut world = World::new();
        let items = crate::content::test_items().clone();
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::Mycelium, MYCELIUM_GOAL - 1, &items));
        world.insert_resource(journal);
        world.insert_resource(items);
        world.init_resource::<Dialogue>();
        world.init_resource::<ShopUnlocks>();
        world.spawn((
            inventory,
            KnownRecipes::default(),
            Scrip(0),
            SkillRanks::default(),
            <KnownPowers>::default(),
            OrderRank::None,
        ));
        world
            .run_system_once(
                move |mut dialogue: ResMut<Dialogue>,
                      mut journal: ResMut<QuestJournal>,
                      items: Res<Items>,
                      mut shop_unlocks: ResMut<ShopUnlocks>,
                      mut player: Single<(
                    &mut Inventory,
                    &mut KnownRecipes,
                    &mut Scrip,
                    &SkillRanks,
                    &KnownPowers,
                    &mut OrderRank,
                )>| {
                    let (inventory, recipes, scrip, skills, powers, rank) = &mut *player;
                    let speaker = Speaker::new(NpcId::Tovan, AreaId::NivalisBasin, 0.0);
                    let offered = profile.first_eligible_topic(
                        &DialogueContextRef {
                            journal: &journal,
                            inventory,
                            items: &items,
                            skills,
                            known_powers: powers,
                            order_rank: **rank,
                            background: None,
                            can_trade: false,
                            guards_hostile: false,
                        },
                        50,
                    );
                    assert_eq!(
                        offered.map(|topic| topic.id.as_str()),
                        Some("show_mycelium")
                    );
                    dialogue.start(Entity::PLACEHOLDER, &speaker, &profile, offered);
                    let revision = journal.revision();
                    let mut context = topics_context(
                        journal.reborrow(),
                        inventory.reborrow(),
                        scrip.reborrow(),
                        recipes.reborrow(),
                        &items,
                        skills,
                        powers,
                        rank.reborrow(),
                        shop_unlocks.reborrow(),
                        charm,
                    );

                    click_topic(
                        dialogue.reborrow(),
                        NpcId::Tovan,
                        &profile,
                        &mut context,
                        50,
                        "show_mycelium",
                    );
                    assert_eq!(
                        dialogue.text(),
                        Some(profile.outcome_text("show_mycelium", "samples_needed"))
                    );
                    assert_eq!(
                        context.inventory.count(ItemKind::Mycelium),
                        MYCELIUM_GOAL - 1
                    );
                    assert_eq!(context.scrip.get(), 0);
                    assert!(
                        !context
                            .shop_unlocks
                            .is_unlocked(crate::content::ShopId::new("tovan"))
                    );
                    assert_eq!(context.journal.revision(), revision);
                    dialogue.set_page(Entity::PLACEHOLDER, NpcId::Tovan, Page::Topics);

                    assert!(context.inventory.add(ItemKind::Mycelium, 1, &items));
                    click_topic(
                        dialogue.reborrow(),
                        NpcId::Tovan,
                        &profile,
                        &mut context,
                        50,
                        "show_mycelium",
                    );
                    assert_eq!(
                        dialogue.text(),
                        Some(profile.outcome_text("show_mycelium", "samples_examined"))
                    );
                    assert_eq!(context.inventory.count(ItemKind::Mycelium), 0);
                    assert_eq!(context.scrip.get(), expected_payout);
                    assert!(
                        context
                            .shop_unlocks
                            .is_unlocked(crate::content::ShopId::new("tovan"))
                    );
                    assert!(context.journal.is_complete(TOVANS_MYCELIUM));
                    let reward = context
                        .journal
                        .completion_reward(TOVANS_MYCELIUM)
                        .expect("mycelium quest reward");
                    assert_eq!(context.journal.pending_completion_xp(), reward);
                    dialogue.set_page(Entity::PLACEHOLDER, NpcId::Tovan, Page::Topics);

                    // The topic closes with the quest: no second payment.
                    click_topic(
                        dialogue.reborrow(),
                        NpcId::Tovan,
                        &profile,
                        &mut context,
                        50,
                        "show_mycelium",
                    );
                    assert!(on_topics(&dialogue));
                    assert_eq!(dialogue.text(), None);
                    assert_eq!(context.scrip.get(), expected_payout);
                    assert_eq!(context.journal.pending_completion_xp(), reward);
                },
            )
            .expect("dialogue system runs");
    }

    #[test]
    fn charm_gated_topic_validates_and_formats_requirement() {
        let mut catalog = test_catalog();
        profile_mut(&mut catalog, NpcId::Nemi).topics = vec![
            Topic {
                id: "persuade".to_owned(),
                label: "Tell me the truth".to_owned(),
                opening: String::new(),
                min_charm: Some(10),
                requires_skill: None,
                when: Vec::new(),
                reply: Reply::Text("Fine, here is the truth.".to_owned()),
            },
            Topic {
                id: "route".to_owned(),
                label: "Route".to_owned(),
                opening: String::new(),
                min_charm: None,
                requires_skill: None,
                when: Vec::new(),
                reply: Reply::Text("Follow the blue lamps.".to_owned()),
            },
        ];
        assert!(catalog.validate_content().is_ok());

        let profile = catalog
            .profile(NpcId::Nemi)
            .expect("the profile with min_charm must exist");
        let gated = &profile.topics[0];
        assert_eq!(gated.display_label(), "[Charm 10] Tell me the truth");
        assert!(!gated.charm_requirement_met(9));
        assert!(gated.charm_requirement_met(10));
        assert!(gated.charm_requirement_met(15));

        let journal = QuestJournal::default();
        let inventory = Inventory::default();
        let skills = SkillRanks::default();
        let known_powers = KnownPowers::default();
        let context = DialogueContextRef {
            journal: &journal,
            inventory: &inventory,
            items: crate::content::test_items(),
            skills: &skills,
            known_powers: &known_powers,
            order_rank: OrderRank::None,
            background: None,
            can_trade: false,
            guards_hostile: false,
        };
        assert_eq!(
            profile
                .first_eligible_topic(&context, 9)
                .map(|topic| topic.id.as_str()),
            Some("route")
        );
        assert_eq!(
            profile
                .first_eligible_topic(&context, 10)
                .map(|topic| topic.id.as_str()),
            Some("persuade")
        );

        profile_mut(&mut catalog, NpcId::Nemi).topics[0].min_charm = Some(0);
        assert!(catalog.validate_content().is_err());
        profile_mut(&mut catalog, NpcId::Nemi).topics[0].min_charm = Some(MAX_RANK + 1);
        assert!(catalog.validate_content().is_err());
    }

    fn shortest_path_from_centre(
        catalog: &Skills,
        target: crate::content::ContentId,
    ) -> Vec<crate::content::ContentId> {
        let mut queue = VecDeque::new();
        let mut seen = BTreeSet::new();
        for &entry in &catalog.centre_links {
            if seen.insert(entry) {
                queue.push_back(vec![entry]);
            }
        }
        while let Some(path) = queue.pop_front() {
            let last = *path.last().expect("path is non-empty");
            if last == target {
                return path;
            }
            for neighbour in catalog.neighbours(last) {
                if seen.insert(neighbour) {
                    let mut next = path.clone();
                    next.push(neighbour);
                    queue.push_back(next);
                }
            }
        }
        panic!("catalog skill {target} must be reachable from centre");
    }

    fn attributes_for_skills(catalog: &Skills, ranks: &SkillRanks) -> AttributeRanks {
        let mut attributes = AttributeRanks::default();
        for (id, rank) in ranks.iter() {
            let def = catalog.get(id).expect("skill exists in catalog");
            for rank_def in &def.ranks[..usize::from(rank).min(def.max_rank())] {
                for requirement in &rank_def.requirements {
                    let raised = attributes
                        .rank(requirement.attribute)
                        .max(requirement.minimum);
                    attributes = attributes.with_rank(requirement.attribute, raised);
                }
            }
        }
        attributes
    }

    fn level_for_skill_points(points: u32) -> crate::level::Level {
        for value in 1..=crate::level::MAX_LEVEL {
            let level = crate::level::Level::new(value).expect("valid level in range");
            if crate::skills::earned_skill_points(level) >= points {
                return level;
            }
        }
        panic!("cannot earn {points} skill points within MAX_LEVEL");
    }

    #[test]
    fn shipped_skill_gated_topics_validate_and_require_confirmed_ranks() {
        let catalog = test_catalog();
        let skills_catalog = crate::content::test_skills();
        let journal = QuestJournal::default();
        let inventory = Inventory::default();
        let topic_visible = |speaker: NpcId, topic_id: &str, ranks: &SkillRanks| {
            let context = DialogueContextRef {
                journal: &journal,
                inventory: &inventory,
                items: crate::content::test_items(),
                skills: ranks,
                known_powers: &KnownPowers::default(),
                order_rank: OrderRank::None,
                background: None,
                can_trade: false,
                guards_hostile: false,
            };
            catalog
                .profile(speaker)
                .expect("shipped speaker exists")
                .available_topics(&context)
                .any(|topic| topic.id == topic_id)
        };
        let gate_for = |speaker: NpcId, topic_id: &str| {
            catalog
                .profile(speaker)
                .expect("shipped speaker exists")
                .topic(topic_id)
                .expect("gated topic exists")
                .requires_skill
                .expect("topic is skill-gated")
        };
        let nemi_gate = gate_for(NpcId::Nemi, "survey_records");
        let tovan_gate = gate_for(NpcId::Tovan, "batch_conservation");
        assert!(nemi_gate.minimum_rank >= 1);
        assert!(tovan_gate.minimum_rank >= 1);

        let empty = SkillRanks::default();
        let nemi_below = SkillRanks::default().with_rank(nemi_gate.id, nemi_gate.minimum_rank - 1);
        let nemi_met = SkillRanks::default().with_rank(nemi_gate.id, nemi_gate.minimum_rank);
        let tovan_below =
            SkillRanks::default().with_rank(tovan_gate.id, tovan_gate.minimum_rank - 1);
        let tovan_met = SkillRanks::default().with_rank(tovan_gate.id, tovan_gate.minimum_rank);

        // Nemi's optional survey topic: hidden below its required rank,
        // visible at the required rank, and hidden again on rollback while
        // default topics stay available.
        assert!(!topic_visible(NpcId::Nemi, "survey_records", &empty));
        assert!(!topic_visible(NpcId::Nemi, "survey_records", &nemi_below));
        assert!(topic_visible(NpcId::Nemi, "about_nemi", &empty));
        assert!(topic_visible(NpcId::Nemi, "survey_records", &nemi_met));
        assert!(!topic_visible(NpcId::Nemi, "survey_records", &nemi_below));

        // Tovan's optional batch-conservation topic: hidden below its required
        // rank, visible at the required rank, and hidden again on rollback.
        assert!(!topic_visible(NpcId::Tovan, "batch_conservation", &empty));
        assert!(!topic_visible(
            NpcId::Tovan,
            "batch_conservation",
            &tovan_below
        ));
        assert!(topic_visible(NpcId::Tovan, "craft", &empty));
        assert!(topic_visible(
            NpcId::Tovan,
            "batch_conservation",
            &tovan_met
        ));
        assert!(!topic_visible(
            NpcId::Tovan,
            "batch_conservation",
            &tovan_below
        ));

        // Staged draft ranks never satisfy a dialogue check before committing.
        let mut starting_skills = SkillRanks::default();
        for gate in [nemi_gate, tovan_gate] {
            let path = shortest_path_from_centre(skills_catalog, gate.id);
            for &prereq in &path[..path.len() - 1] {
                if starting_skills.rank(prereq) == 0 {
                    starting_skills.set_rank(prereq, 1);
                }
            }
            let below = gate.minimum_rank - 1;
            if starting_skills.rank(gate.id) < below {
                starting_skills.set_rank(gate.id, below);
            }
        }
        assert!(!topic_visible(
            NpcId::Nemi,
            "survey_records",
            &starting_skills
        ));
        assert!(!topic_visible(
            NpcId::Tovan,
            "batch_conservation",
            &starting_skills
        ));

        let mut target_skills = starting_skills.clone();
        for gate in [nemi_gate, tovan_gate] {
            let needed = target_skills.rank(gate.id).max(gate.minimum_rank);
            target_skills.set_rank(gate.id, needed);
        }
        let attributes = attributes_for_skills(skills_catalog, &target_skills);
        let draft_level = level_for_skill_points(target_skills.spent_points());
        // The pool at that level banks what the starting ranks did not spend:
        // exactly the raises the draft is about to propose.
        let skill_pool = crate::skills::earned_skill_points(draft_level)
            .saturating_sub(starting_skills.spent_points());
        let mut draft = crate::attributes::AttributeAllocationDraft::new_with_skills(
            attributes,
            0,
            starting_skills,
            draft_level,
            skill_pool,
            0,
            skills_catalog,
        )
        .expect("valid draft");
        draft
            .buy_skill(skills_catalog, nemi_gate.id)
            .expect("propose nemi gated skill");
        draft
            .buy_skill(skills_catalog, tovan_gate.id)
            .expect("propose tovan gated skill");
        assert!(!topic_visible(
            NpcId::Nemi,
            "survey_records",
            draft.starting_skills()
        ));
        assert!(!topic_visible(
            NpcId::Tovan,
            "batch_conservation",
            draft.starting_skills()
        ));
        assert!(topic_visible(
            NpcId::Nemi,
            "survey_records",
            &draft.proposed_skills()
        ));
        assert!(topic_visible(
            NpcId::Tovan,
            "batch_conservation",
            &draft.proposed_skills()
        ));

        // Both gated topics author non-empty text replies.
        for (speaker, id) in [
            (NpcId::Nemi, "survey_records"),
            (NpcId::Tovan, "batch_conservation"),
        ] {
            let topic = catalog
                .profile(speaker)
                .expect("speaker exists")
                .topic(id)
                .expect("gated topic exists");
            assert!(
                matches!(&topic.reply, Reply::Text(text) if !text.trim().is_empty()),
                "{}/{} must carry a non-empty authored text reply",
                speaker.key(),
                id
            );
        }
    }

    #[test]
    fn rejects_hardcoded_quest_banners_in_dialogue_text() {
        for (slot, sample, should_pass) in [
            ("outcome", "Good work.\n\nQUEST STARTED / TEST", false),
            ("outcome", "Well done.\n\nQUEST COMPLETE / TEST", false),
            ("outcome", "Too late.\n\nquest failed / test", false),
            ("outcome", "Notes saved.\n\nRECIPE LEARNED / BATTERY", false),
            ("reply", "Keep moving.\n\nQUEST STARTED / TEST", false),
            ("reply", "Done.\n\nQUEST COMPLETE / TEST", false),
            ("reply", "Saved.\n\nrecipe learned / battery", false),
            ("opening", "Listen.\n\nQUEST STARTED / TEST", false),
            ("opening", "Listen.\n\nRECIPE LEARNED / TEST", false),
            ("refusal", "Not now.\n\nQUEST FAILED / TEST", false),
            ("refusal", "Not now.\n\nRECIPE LEARNED / TEST", false),
            ("notice", "Alert.\n\nQUEST COMPLETE / TEST", false),
            ("notice", "Alert.\n\nRECIPE LEARNED / TEST", false),
            ("notice", "Clean text with no suffix.", true),
        ] {
            let mut catalog = test_catalog();
            match slot {
                "outcome" => {
                    let topic = profile_mut(&mut catalog, NpcId::Nemi)
                        .topics
                        .iter_mut()
                        .find(|topic| matches!(topic.reply, Reply::Outcomes(_)))
                        .expect("outcome topic");
                    if let Reply::Outcomes(outcomes) = &mut topic.reply {
                        outcomes[0].text = sample.into();
                    }
                }
                "reply" => {
                    let topic = profile_mut(&mut catalog, NpcId::Nemi)
                        .topics
                        .iter_mut()
                        .find(|topic| matches!(topic.reply, Reply::Text(_)))
                        .expect("text reply topic");
                    topic.reply = Reply::Text(sample.into());
                }
                "opening" => {
                    profile_mut(&mut catalog, NpcId::Nemi).topics[0].opening = sample.into();
                }
                "refusal" => {
                    profile_mut(&mut catalog, NpcId::Nemi).refusal = Some(sample.into());
                }
                "notice" => {
                    catalog.notices[0].text = sample.into();
                }
                _ => unreachable!("unexpected slot {slot}"),
            }
            let result = catalog.validate_content();
            assert_eq!(
                result.is_ok(),
                should_pass,
                "slot={slot} sample={sample:?} result={result:?}"
            );
            if !should_pass {
                let error = result.expect_err("expected banner rejection");
                let expected = if sample.to_ascii_uppercase().contains("RECIPE LEARNED /") {
                    "hardcodes recipe banner"
                } else {
                    "hardcodes quest banner"
                };
                assert!(
                    error.contains(expected),
                    "unexpected error for slot={slot} sample={sample:?}: {error}"
                );
            }
        }
    }
}
