use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, MAX_RANK, PriceMultiplier},
    combat::Dead,
    content::{Items, NpcId, Skills},
    controls::{Control, Keybinds},
    crafting::KnownRecipes,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::Inventory,
    player::Player,
    quest::QuestJournal,
    skills::{HasSkill, SkillRanks},
    trading::{ActiveMerchant, Merchant, Scrip, ShopUnlocks},
    world::Area,
};
use avian3d::prelude::SpatialQuery;
use bevy::{
    asset::{AssetLoader, LoadContext, io::Reader},
    prelude::*,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use strum::VariantArray;

pub(crate) struct DialoguePlugin;

impl Plugin for DialoguePlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<DialogueCatalog>()
            .init_asset_loader::<DialogueLoader>()
            .init_resource::<ShopUnlocks>()
            .init_resource::<ActiveMerchant>();
    }
}

#[derive(Asset, TypePath, Resource, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DialogueCatalog {
    profiles: Vec<Profile>,
    #[serde(default)]
    notices: Vec<NoticeLine>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthoredLine {
    id: String,
    text: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoticeLine {
    id: NoticeId,
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReplyId(pub(crate) &'static str);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, VariantArray)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NoticeId {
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
    QuestMainThreadBroken,
}

impl NoticeId {
    pub(crate) const fn key(self) -> &'static str {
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
            Self::QuestMainThreadBroken => "quest_main_thread_broken",
        }
    }
}

fn line_text<'a>(lines: &'a [AuthoredLine], id: &str) -> Option<&'a str> {
    lines
        .iter()
        .find(|line| line.id == id)
        .map(|line| line.text.as_str())
}

fn validate_lines(lines: &[AuthoredLine], context: &str) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for line in lines {
        if line.id.trim().is_empty() || !ids.insert(line.id.as_str()) {
            return Err(format!("Blank or duplicate ID {:?} in {context}", line.id));
        }
        if line.text.trim().is_empty() {
            return Err(format!("Blank text for {context}/{}", line.id));
        }
    }
    Ok(())
}

fn validate_notices(lines: &[NoticeLine]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for line in lines {
        if !ids.insert(line.id) {
            return Err(format!("Duplicate notice ID {}", line.id.key()));
        }
        if line.text.trim().is_empty() {
            return Err(format!("Blank text for notices/{}", line.id.key()));
        }
    }
    for id in NoticeId::VARIANTS {
        if !ids.contains(id) {
            return Err(format!("Missing notice {}", id.key()));
        }
    }
    Ok(())
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    id: NpcId,
    pub(crate) name: String,
    #[serde(default)]
    refusal: Option<String>,
    topics: Vec<Topic>,
    #[serde(default)]
    replies: Vec<AuthoredLine>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Topic {
    pub(crate) id: String,
    pub(crate) label: String,
    #[serde(default)]
    pub(crate) opening: String,
    #[serde(default)]
    pub(crate) min_charm: Option<u8>,
    #[serde(default)]
    pub(crate) requires_skill: Option<HasSkill>,
    reply: Reply,
}

#[derive(Clone, Deserialize)]
enum Reply {
    Text(String),
    Quest,
    Trade,
}

impl DialogueCatalog {
    pub(crate) const PATH: &str = "dialogue/catalog.dialogue.ron";

    pub(crate) fn profile(&self, id: NpcId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub(crate) fn notice_text(&self, id: NoticeId) -> &str {
        self.notices
            .iter()
            .find(|line| line.id == id)
            .map(|line| line.text.as_str())
            .expect("dialogue loading must validate every notice ID")
    }

    pub(crate) fn validate_content(&self) -> Result<(), String> {
        validate_notices(&self.notices)?;
        let mut profiles = BTreeSet::new();
        for profile in &self.profiles {
            if !profiles.insert(profile.id) {
                return Err(format!("Duplicate speaker ID: {}", profile.id.key()));
            }
            if profile.name.trim().is_empty()
                || profile.topics.is_empty()
                || profile
                    .refusal
                    .as_ref()
                    .is_some_and(|text| text.trim().is_empty())
            {
                return Err(format!(
                    "Speaker {} needs a name and topics, and any refusal must have text",
                    profile.id.key()
                ));
            }
            validate_lines(
                &profile.replies,
                &format!("speaker {} replies", profile.id.key()),
            )?;
            let mut topics = BTreeSet::new();
            for topic in &profile.topics {
                if topic.id.trim().is_empty() || !topics.insert(&topic.id) {
                    return Err(format!(
                        "Blank or duplicate topic ID {:?} for {}",
                        topic.id,
                        profile.id.key()
                    ));
                }
                if topic.label.trim().is_empty()
                    || matches!(&topic.reply, Reply::Text(text) if text.trim().is_empty())
                {
                    return Err(format!(
                        "Topic {}/{} needs a label and reply",
                        profile.id.key(),
                        topic.id
                    ));
                }
                if topic
                    .min_charm
                    .is_some_and(|rank| !(1..=MAX_RANK).contains(&rank))
                {
                    return Err(format!(
                        "Topic {}/{} has invalid min_charm (must be 1..={MAX_RANK})",
                        profile.id.key(),
                        topic.id
                    ));
                }
            }
        }
        for id in NpcId::VARIANTS {
            if !profiles.contains(id) {
                return Err(format!("Missing speaker profile for {}", id.key()));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_registry(&self, registry: &DialogueRegistry) -> Result<(), String> {
        for profile in &self.profiles {
            for topic in &profile.topics {
                if matches!(topic.reply, Reply::Quest)
                    && registry.get(profile.id, &topic.id).is_none()
                {
                    return Err(format!(
                        "Missing dialogue handler for {}/{}",
                        profile.id.key(),
                        topic.id
                    ));
                }
            }
        }
        for (&profile, topics) in &registry.topics {
            for (&topic, handler) in topics {
                let Some(definition) = self.profile(profile).filter(|definition| {
                    definition
                        .topic(topic)
                        .is_some_and(|entry| matches!(entry.reply, Reply::Quest))
                }) else {
                    return Err(format!("Missing quest topic {}/{topic}", profile.key()));
                };
                for id in handler.replies {
                    if line_text(&definition.replies, id.0).is_none() {
                        return Err(format!(
                            "Missing reply {}/{} for topic {topic}",
                            profile.key(),
                            id.0
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Cross-catalog check: every `requires_skill` must name a skill in
    /// the Orbit catalog at a rank the perk can actually reach.
    pub(crate) fn validate_skill_requirements(&self, skills: &Skills) -> Result<(), String> {
        for profile in &self.profiles {
            for topic in &profile.topics {
                if let Some(requirement) = topic.requires_skill
                    && let Err(error) = requirement.validate(skills)
                {
                    return Err(format!(
                        "Topic {}/{} requires skill: {error}",
                        profile.id.key(),
                        topic.id
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Default, TypePath)]
struct DialogueLoader;

impl AssetLoader for DialogueLoader {
    type Asset = DialogueCatalog;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<DialogueCatalog, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let catalog: DialogueCatalog =
            ron::de::from_bytes(&bytes).map_err(std::io::Error::other)?;
        catalog.validate_content().map_err(std::io::Error::other)?;
        Ok(catalog)
    }

    fn extensions(&self) -> &[&str] {
        &["dialogue.ron"]
    }
}

/// Borrows the live game state used to check topic availability.
/// `skills` holds confirmed player ranks only: a draft proposal never
/// reaches this context, so it cannot reveal a gated topic.
pub(crate) struct DialogueContextRef<'a> {
    pub(crate) journal: &'a QuestJournal,
    pub(crate) inventory: &'a Inventory,
    pub(crate) skills: &'a SkillRanks,
    pub(crate) can_trade: bool,
    /// Whether the shared guard alarm stands, sampled directly from
    /// `OutpostSecurity` alongside the journal mirror so a topic can
    /// close on the alarm itself rather than a frame later.
    pub(crate) guards_hostile: bool,
}

/// Borrows the live game state used to resolve quest dialogue replies.
pub(crate) struct DialogueContextMut<'a> {
    pub(crate) journal: Mut<'a, QuestJournal>,
    pub(crate) inventory: Mut<'a, Inventory>,
    pub(crate) scrip: Mut<'a, Scrip>,
    pub(crate) known_recipes: Mut<'a, KnownRecipes>,
    pub(crate) items: &'a Items,
    pub(crate) skills: &'a SkillRanks,
    pub(crate) charm: PriceMultiplier,
    pub(crate) shop_unlocks: Mut<'a, ShopUnlocks>,
    pub(crate) can_trade: bool,
    /// Whether the shared guard alarm stands; see `DialogueContextRef`.
    pub(crate) guards_hostile: bool,
}

impl DialogueContextMut<'_> {
    fn as_read_only(&self) -> DialogueContextRef<'_> {
        DialogueContextRef {
            journal: &self.journal,
            inventory: &self.inventory,
            skills: self.skills,
            can_trade: self.can_trade,
            guards_hostile: self.guards_hostile,
        }
    }
}

type TopicAvailable = fn(&DialogueContextRef<'_>) -> bool;
type TopicReply = fn(&mut DialogueContextMut<'_>) -> ReplyId;

/// Registers the Rust IDs that must match `data/dialogue/catalog.dialogue.ron` exactly.
/// Each registered profile and quest topic needs a matching entry.
/// Each `ReplyId` matches an entry in that profile's `replies` list.
/// Loading rejects missing IDs.
#[derive(Resource, Default)]
pub(crate) struct DialogueRegistry {
    topics: BTreeMap<NpcId, BTreeMap<&'static str, QuestTopic>>,
}

struct QuestTopic {
    available: TopicAvailable,
    replies: &'static [ReplyId],
    reply: TopicReply,
}

impl DialogueRegistry {
    pub(crate) fn register(
        &mut self,
        profile: NpcId,
        topic: &'static str,
        available: TopicAvailable,
        replies: &'static [ReplyId],
        reply: TopicReply,
    ) {
        assert!(
            self.topics
                .entry(profile)
                .or_default()
                .insert(
                    topic,
                    QuestTopic {
                        available,
                        replies,
                        reply
                    }
                )
                .is_none(),
            "duplicate dialogue handler for {}/{topic}",
            profile.key()
        );
    }

    fn get(&self, profile: NpcId, topic: &str) -> Option<&QuestTopic> {
        self.topics.get(&profile)?.get(topic)
    }
}

impl Topic {
    pub(crate) fn charm_requirement_met(&self, charm: u8) -> bool {
        self.min_charm.is_none_or(|required| charm >= required)
    }

    /// Whether the confirmed ranks meet this topic's optional skill
    /// requirement. Unlike Charm, an unmet skill requirement hides the
    /// topic entirely instead of showing it disabled.
    pub(crate) fn skill_requirement_met(&self, skills: &SkillRanks) -> bool {
        self.requires_skill
            .is_none_or(|required| required.matches(skills))
    }

    pub(crate) fn display_label(&self) -> String {
        match self.min_charm {
            Some(required) => format!("[Charm {required}] {}", self.label),
            None => self.label.clone(),
        }
    }
}

impl Profile {
    pub(crate) fn reply_text(&self, id: ReplyId) -> &str {
        line_text(&self.replies, id.0)
            .expect("a quest dialogue handler must return a registered reply ID")
    }

    pub(crate) fn topic(&self, id: &str) -> Option<&Topic> {
        self.topics.iter().find(|topic| topic.id == id)
    }

    pub(crate) fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    pub(crate) fn available_topics<'a>(
        &'a self,
        handlers: &DialogueRegistry,
        context: &DialogueContextRef<'_>,
    ) -> impl Iterator<Item = &'a Topic> {
        self.topics
            .iter()
            .filter(move |topic| topic.skill_requirement_met(context.skills))
            .filter(move |topic| match topic.reply {
                Reply::Text(_) => true,
                Reply::Quest => handlers
                    .get(self.id, &topic.id)
                    .is_some_and(|handler| (handler.available)(context)),
                Reply::Trade => context.can_trade,
            })
    }

    pub(crate) fn first_eligible_topic<'a>(
        &'a self,
        handlers: &DialogueRegistry,
        context: &DialogueContextRef<'_>,
        charm: u8,
    ) -> Option<&'a Topic> {
        self.available_topics(handlers, context)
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
pub(crate) struct Speaker {
    pub(crate) profile: NpcId,
    pub(crate) area: Area,
    height: f32,
    pub(crate) availability: Availability,
}

impl Speaker {
    pub(crate) fn new(profile: NpcId, area: Area, height: f32) -> Self {
        Self {
            profile,
            area,
            height,
            availability: Availability::Friendly,
        }
    }

    pub(crate) fn point(&self, transform: &Transform) -> Vec3 {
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
pub(crate) struct Dialogue {
    screen: Option<Screen>,
    queued_notices: VecDeque<String>,
    selected_topic: Option<String>,
    closing: bool,
    revision: u64,
}

pub(crate) enum Screen {
    Notice(String),
    Conversation {
        speaker: Entity,
        profile: NpcId,
        page: Page,
    },
}

pub(crate) enum Page {
    Topics,
    Reply(String),
    Refusal(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Topic(String),
    Continue,
    Goodbye,
}

#[derive(Resource, Default)]
pub(crate) struct DialogueClick(pub(crate) Option<(u64, Choice)>);

impl Dialogue {
    pub(crate) fn is_open(&self) -> bool {
        self.screen.is_some()
    }

    pub(crate) fn screen(&self) -> Option<&Screen> {
        self.screen.as_ref()
    }

    pub(crate) fn selected_topic(&self) -> Option<&str> {
        self.selected_topic.as_deref()
    }

    pub(crate) fn select_topic(&mut self, topic: Option<String>) {
        self.selected_topic = topic;
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn clear(&mut self) {
        self.queued_notices.clear();
        self.replace(None);
        self.closing = false;
        self.selected_topic = None;
    }

    pub(crate) fn text(&self) -> Option<&str> {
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
    pub(crate) fn request_close(&mut self) {
        self.closing = true;
    }

    pub(crate) fn interrupt(&mut self, entity: Entity) {
        if matches!(self.screen(), Some(Screen::Conversation { speaker, .. }) if *speaker == entity)
        {
            self.request_close();
        }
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

    #[cfg(test)]
    pub(crate) fn show_notice_text(&mut self, text: &str) {
        self.replace(Some(Screen::Notice(text.to_owned())));
    }

    pub(crate) fn start(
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

pub(crate) fn finish_close(mut dialogue: ResMut<Dialogue>) {
    if dialogue.closing {
        dialogue.closing = false;
        match dialogue.queued_notices.pop_front() {
            Some(text) => dialogue.replace(Some(Screen::Notice(text))),
            None => dialogue.replace(None),
        }
    }
}

pub(crate) fn handle_input(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    (catalog, handlers, items): (Res<DialogueCatalog>, Res<DialogueRegistry>, Res<Items>),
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
    speakers: Query<(&Speaker, &Transform, Option<&Merchant>), Without<Dead>>,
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
        ),
        Without<Dead>,
    >,
    spatial: SpatialQuery,
    security: Option<Res<crate::guard::OutpostSecurity>>,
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
    )) = players.single_mut()
    else {
        dialogue.request_close();
        return;
    };
    let Some((definition, charm_rank, merchant_id)) =
        catalog.profile(profile).and_then(|definition| {
            let Ok((actor, transform, merchant)) = speakers.get(speaker) else {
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
    let guards_hostile =
        journal.guard_hostile() || security.as_deref().is_some_and(|alarm| alarm.hostile);
    let mut context = DialogueContextMut {
        journal: journal.into(),
        inventory,
        scrip,
        known_recipes,
        items: &items,
        skills: skill_ranks,
        charm,
        shop_unlocks: shop_unlocks.into(),
        can_trade,
        guards_hostile,
    };
    match page {
        Page::Refusal(_) if advance || matches!(clicked, Some(Choice::Continue)) => {
            dialogue.request_close()
        }
        Page::Reply(_) if advance || matches!(clicked, Some(Choice::Continue)) => {
            let context = context.as_read_only();
            let first = definition.first_eligible_topic(&handlers, &context, charm_rank);
            if let Some(id) = dialogue.selected_topic()
                && !definition
                    .available_topics(&handlers, &context)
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
                &handlers,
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
}

fn handle_topics(
    mut dialogue: Mut<Dialogue>,
    (speaker, profile_id): (Entity, NpcId),
    profile: &Profile,
    handlers: &DialogueRegistry,
    context: &mut DialogueContextMut<'_>,
    charm: u8,
    keys: &ButtonInput<KeyCode>,
    bindings: &Keybinds,
    clicked: Option<Choice>,
    activate: bool,
    active_merchant: &mut ActiveMerchant,
    next_state: &mut NextState<GameState>,
) {
    let topics: Vec<_> = profile
        .available_topics(handlers, &context.as_read_only())
        .collect();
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
                if let Some(topic) = topics.iter().find(|topic| {
                    topic.id == id
                        && topic.charm_requirement_met(charm)
                        && topic.skill_requirement_met(context.skills)
                }) {
                    if matches!(topic.reply, Reply::Trade) {
                        dialogue.selected_topic = Some(id);
                        dialogue.request_close();
                        active_merchant.0 = Some(speaker);
                        next_state.set(GameState::Trading);
                        return;
                    }
                    let reply = match &topic.reply {
                        Reply::Text(text) => text.clone(),
                        Reply::Quest => {
                            let Some(handler) = handlers.get(profile.id, &id) else {
                                return;
                            };
                            let id = (handler.reply)(context);
                            assert!(
                                handler.replies.contains(&id),
                                "dialogue handler {}/{id:?} must register every reply it can return",
                                profile_id.key()
                            );
                            profile.reply_text(id).to_owned()
                        }
                        Reply::Trade => unreachable!("trade topic returns early above"),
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

#[cfg(test)]
pub(crate) fn test_catalog() -> DialogueCatalog {
    ron::from_str(include_str!("../data/dialogue/catalog.dialogue.ron"))
        .expect("the shipped dialogue catalogue must parse")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_catalogue_matches_registered_quest_topics() {
        let mut catalog = test_catalog();
        let handlers = shipped_registry();
        assert!(catalog.validate_content().is_ok());
        assert!(catalog.validate_registry(&handlers).is_ok());
        assert!(
            catalog
                .validate_registry(&DialogueRegistry::default())
                .is_err()
        );
        profile_mut(&mut catalog, NpcId::Nemi).topics.remove(0);
        assert!(catalog.validate_registry(&handlers).is_err());
    }

    fn shipped_registry() -> DialogueRegistry {
        let mut registry = DialogueRegistry::default();
        crate::nemi::dialogue::register_topics(&mut registry);
        crate::crossing::register_topics(&mut registry);
        crate::footing_drill::register_topics(&mut registry);
        registry
    }

    #[test]
    fn missing_lines_report_their_reply_or_notice_id() {
        let mut catalog = test_catalog();
        let registry = shipped_registry();
        catalog
            .notices
            .retain(|line| line.id != NoticeId::OldRelaySurveyLog);
        assert_eq!(
            catalog.validate_content(),
            Err("Missing notice old_relay_survey_log".into())
        );

        let nemi = profile_mut(&mut catalog, NpcId::Nemi);
        nemi.replies.retain(|line| line.id != "early_core_returned");
        let error = catalog
            .validate_registry(&registry)
            .expect_err("a missing reply must fail loading");
        assert!(error.contains("nemi/early_core_returned"));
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

        let reply = &mut profile_mut(&mut catalog, NpcId::Nemi).replies[0];
        reply.text.clear();
        let id = reply.id.clone();
        let error = catalog
            .validate_content()
            .expect_err("blank reply text must fail loading");
        assert!(error.contains("nemi") && error.contains(&id));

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
            .validate_content()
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
    fn charm_gated_topic_validates_and_formats_requirement() {
        let mut catalog = test_catalog();
        profile_mut(&mut catalog, NpcId::Nemi).topics = vec![
            Topic {
                id: "persuade".to_owned(),
                label: "Tell me the truth".to_owned(),
                opening: String::new(),
                min_charm: Some(10),
                requires_skill: None,
                reply: Reply::Text("Fine, here is the truth.".to_owned()),
            },
            Topic {
                id: "route".to_owned(),
                label: "Route".to_owned(),
                opening: String::new(),
                min_charm: None,
                requires_skill: None,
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

        let registry = DialogueRegistry::default();
        let journal = QuestJournal::default();
        let inventory = Inventory::default();
        let skills = SkillRanks::default();
        let context = DialogueContextRef {
            journal: &journal,
            inventory: &inventory,
            skills: &skills,
            can_trade: false,
            guards_hostile: false,
        };
        assert_eq!(
            profile
                .first_eligible_topic(&registry, &context, 9)
                .map(|topic| topic.id.as_str()),
            Some("route")
        );
        assert_eq!(
            profile
                .first_eligible_topic(&registry, &context, 10)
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
        catalog
            .validate_skill_requirements(skills_catalog)
            .expect("shipped dialogue skill gates match the shipped Orbit catalog");

        let registry = shipped_registry();
        let journal = QuestJournal::default();
        let inventory = Inventory::default();
        let topic_visible = |speaker: NpcId, topic_id: &str, ranks: &SkillRanks| {
            let context = DialogueContextRef {
                journal: &journal,
                inventory: &inventory,
                skills: ranks,
                can_trade: false,
                guards_hostile: false,
            };
            catalog
                .profile(speaker)
                .expect("shipped speaker exists")
                .available_topics(&registry, &context)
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
}
