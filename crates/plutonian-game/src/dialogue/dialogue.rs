use super::rules;
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, PriceMultiplier},
    combat::{ConfirmedHit, Dead},
    content::BackgroundId,
    content::composition::register_modular,
    content::{CROSSING_INN_BED, ContentId, Items, METHANE_MINE_BED, MINE_LIBERATED, NpcId},
    controls::{Control, Keybinds},
    crafting::KnownRecipes,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::Inventory,
    order::OrderRank,
    player::Player,
    powers::KnownPowers,
    quest::QuestJournal,
    skills::SkillRanks,
    trading::{ActiveMerchant, Merchant, Scrip, ShopUnlocks},
    world::AreaId,
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;
use std::collections::VecDeque;

pub(crate) use plutonian_content::DialogueReferences;
use plutonian_content::{BedRefusalOutcome, DialogueReply};
pub use plutonian_content::{
    DialogueCatalog, DialogueProfile as Profile, DialogueTopic as Topic, NoticeId,
};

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

/// Why `bed` cannot be slept in right now, or `None` when it is open.
/// The one decision behind the prompt, the preview, and the night itself,
/// so all three agree. Each refusing bed answers by its own rule.
/// A world without a dialogue catalog has no inn rules, so its inn bed is open.
pub fn bed_refusal(
    bed: ContentId,
    catalog: Option<&DialogueCatalog>,
    journal: &QuestJournal,
) -> Option<NoticeId> {
    if bed == CROSSING_INN_BED {
        inn_bed_refusal(catalog?, journal)
    } else if bed == METHANE_MINE_BED && !journal.has_fact(MINE_LIBERATED) {
        Some(NoticeId::MethaneMineBedOccupied)
    } else {
        None
    }
}

/// The refusal notice for the crossing inn bed, or `None` when the
/// first matching authored refusal leaves the bed available.
/// Read-only: evaluating a refusal never records journal state,
/// advances time, or saves. A validated catalog ends with an
/// unconditional `Available` fallback, so the decision is total;
/// an unvalidated catalog with no match also decides available.
fn inn_bed_refusal(catalog: &DialogueCatalog, journal: &QuestJournal) -> Option<NoticeId> {
    for refusal in &catalog.bed_refusals {
        if refusal
            .when
            .as_ref()
            .is_none_or(|when| crate::quest::predicate::holds(when, journal))
        {
            return match refusal.outcome {
                BedRefusalOutcome::Refuse(notice) => Some(notice),
                BedRefusalOutcome::Available => None,
            };
        }
    }
    None
}

/// Whether the topic's own rules offer it, apart from its Charm requirement,
/// which shows the topic disabled instead of hiding it.
/// Unlike Charm, an unmet skill requirement hides the topic entirely.
fn is_offered(topic: &Topic, context: &DialogueContextRef<'_>) -> bool {
    topic
        .requires_skill
        .is_none_or(|required| context.skills.satisfies(required))
        && rules::all_hold(&topic.when, context)
        && (context.can_trade || !matches!(topic.reply, DialogueReply::Trade))
}

pub fn available_topics<'a>(
    profile: &'a Profile,
    context: &DialogueContextRef<'_>,
) -> impl Iterator<Item = &'a Topic> {
    profile
        .topics
        .iter()
        .filter(move |topic| is_offered(topic, context))
}

pub(crate) fn first_eligible_topic<'a>(
    profile: &'a Profile,
    context: &DialogueContextRef<'_>,
    charm: u8,
) -> Option<&'a Topic> {
    available_topics(profile, context).find(|topic| topic.charm_requirement_met(charm))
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
            let Some(text) = profile.refusal().map(str::to_owned) else {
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
            let first = first_eligible_topic(definition, &context, charm_rank);
            if let Some(id) = dialogue.selected_topic()
                && !available_topics(definition, &context)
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
    let topics: Vec<_> = available_topics(profile, &context.as_read_only()).collect();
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
                        DialogueReply::Text(text) => text.clone(),
                        DialogueReply::Outcomes(outcomes) => {
                            match rules::resolve(outcomes, context) {
                                Some(outcome) => outcome.text.clone(),
                                // The selection went stale or its effects cannot all
                                // apply: withhold the success reply and refresh the
                                // choices instead of trying another outcome.
                                None => {
                                    dialogue.set_page(speaker, profile_id, Page::Topics);
                                    return;
                                }
                            }
                        }
                        DialogueReply::Trade => {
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
    if !is_offered(topic, &context.as_read_only()) {
        return None;
    }
    let DialogueReply::Outcomes(outcomes) = &topic.reply else {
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
    if !is_offered(topic, &context.as_read_only()) {
        return None;
    }
    let DialogueReply::Outcomes(outcomes) = &topic.reply else {
        panic!("{} must resolve through outcomes", topic.id);
    };
    rules::resolve(outcomes, context).map(|outcome| outcome.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_app::{STEP, base_app, finish_app};
    use crate::{
        content::{ContentId, WorldRules, composition},
        crossing::{AuditorDoor, sync_auditor_door},
        inventory::ItemKind,
        quest::{
            FactCatalog, FactId, INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE,
            INN_INFESTATION_STOREROOM_OBJECTIVE, QuestCatalog, test_journal,
        },
    };
    use plutonian_content::{
        DialogueCondition, DialogueOutcome, test_support::defeat_fixture_quest,
        validate_outcome_references, validate_outcomes,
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
    /// inn bed refusals.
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
        ] {
            let journal = journal_at(stage);
            let revision = journal.revision();
            assert_eq!(
                inn_bed_refusal(&catalog, &journal),
                expected,
                "stage {stage}"
            );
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
            inn_bed_refusal(&catalog, &journal),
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
            inn_bed_refusal(&catalog, &journal),
            Some(NoticeId::InnBedCellarRemains)
        );
    }

    /// The vocabulary Order lessons are authored with, resolved live:
    /// early credit for a known Power, rank and background gates,
    /// promotion, and a manual handover that a full backpack refuses.
    #[test]
    fn lesson_rules_read_and_promote_order_standing() {
        let outcomes: Vec<DialogueOutcome> = ron::from_str(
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
        validate_outcomes(&outcomes, &[]).expect("lesson outcomes are safe");
        validate_outcome_references(&outcomes, shipped_references(), NpcId::Nemi)
            .expect("lesson outcomes name catalogued content");
        let mystic: Vec<DialogueCondition> =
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
        let outcomes: Vec<DialogueOutcome> = ron::from_str(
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
    fn queued_notices_follow_the_showing_one_in_order() {
        use bevy::ecs::system::RunSystemOnce;

        let catalog = test_catalog();
        let mut dialogue = Dialogue::default();
        dialogue.show_notice(&catalog, NoticeId::BeaconCoreRecoveredSolo);
        dialogue.show_notice(&catalog, NoticeId::BeaconRestored);
        assert_eq!(
            dialogue.text(),
            Some(catalog.notice_text(NoticeId::BeaconCoreRecoveredSolo))
        );
        dialogue.request_close();
        // finish_close advances the queue instead of closing outright.
        let mut world = World::new();
        world.insert_resource(dialogue);
        world.run_system_once(finish_close).expect("finish close");
        let dialogue = world.resource::<Dialogue>();
        assert_eq!(
            dialogue.text(),
            Some(catalog.notice_text(NoticeId::BeaconRestored))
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
        let DialogueReply::Outcomes(outcomes) = topic.reply else {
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
    fn stale_topic_cannot_apply_effects_after_skill_changes() {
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
        DialogueCatalog {
            profiles: vec![profile.clone()],
            ..test_catalog()
        }
        .validate_content()
        .expect("item guard is valid");
        let gate = profile.topics[0].requires_skill.expect("skill gate");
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
                    let offered = first_eligible_topic(
                        &profile,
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

                    skills.set_rank(gate.id, 0);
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
        assert_eq!(inventory.count(ItemKind::Battery), 1);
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
        outcomes: &[DialogueOutcome],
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

    fn authored_outcomes(authored: &str) -> Vec<DialogueOutcome> {
        let outcomes: Vec<DialogueOutcome> =
            ron::from_str(authored).expect("fixture outcomes parse");
        validate_outcomes(&outcomes, &[]).expect("fixture outcomes are safe");
        validate_outcome_references(&outcomes, shipped_references(), NpcId::Nemi)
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
        let charm = PriceMultiplier::for_rank(50);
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
        DialogueCatalog {
            profiles: vec![profile.clone()],
            ..test_catalog()
        }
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

                    // Retrying the refused selection once it can apply commits it.
                    assert!(context.inventory.add(ItemKind::Scrap, 1, &items));
                    choose!("trade_scrap");
                    assert!(context.journal.has_fact(crate::quest::TALKED_TO_NEMI));
                    assert!(context.journal.revision() > revision);
                    assert_eq!(context.inventory.count(ItemKind::HealManual), 1);
                },
            )
            .expect("dialogue system runs");
        let inventory = world.get::<Inventory>(player).expect("player inventory");
        assert_eq!(inventory.count(ItemKind::Battery), 0);
        assert_eq!(inventory.count(ItemKind::Scrap), 0);
    }

    #[test]
    fn charm_gated_topic_formats_its_requirement_and_is_skipped_when_unmet() {
        let mut catalog = test_catalog();
        profile_mut(&mut catalog, NpcId::Nemi).topics = vec![
            Topic {
                id: "persuade".to_owned(),
                label: "Tell me the truth".to_owned(),
                opening: String::new(),
                min_charm: Some(10),
                requires_skill: None,
                when: Vec::new(),
                reply: DialogueReply::Text("Fine, here is the truth.".to_owned()),
            },
            Topic {
                id: "route".to_owned(),
                label: "Route".to_owned(),
                opening: String::new(),
                min_charm: None,
                requires_skill: None,
                when: Vec::new(),
                reply: DialogueReply::Text("Follow the blue lamps.".to_owned()),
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
            first_eligible_topic(profile, &context, 9).map(|topic| topic.id.as_str()),
            Some("route")
        );
        assert_eq!(
            first_eligible_topic(profile, &context, 10).map(|topic| topic.id.as_str()),
            Some("persuade")
        );
    }

    #[test]
    fn quest_dialogue_bed_and_world_rules_agree_on_one_predicate() {
        let authored = r#"All([HasFact("accepted_waystone_repair"), Not(Occurred(AuditorAtInn))])"#;
        let predicate: crate::quest::QuestPredicate =
            ron::from_str(authored).expect("predicate parses");

        let mut quests = composition::shipped::<QuestCatalog>();
        let quest = defeat_fixture_quest(
            "predicate_consumer",
            "SessionStart",
            &format!(
                r#"(id: "prep", title: "Wait", directions: "Wait.",
                    transitions: [(when: Predicate({authored}), to: Complete)])"#
            ),
        );
        let id = quest.id;
        quests.quests_mut().push(quest);
        let journal =
            QuestJournal::new_with_auto_track(quests, crate::world::WorldLayout::Campaign, true);

        let conditions = [DialogueCondition::Predicate(predicate.clone())];
        // One refusal ahead of the unconditional fallback.
        let notice = NoticeId::InnBedTalkToKeeper;
        let mut bed = test_catalog();
        let last = bed.bed_refusals.len() - 1;
        bed.bed_refusals.drain(1..last);
        bed.bed_refusals[0].when = Some(predicate);
        bed.bed_refusals[0].outcome = BedRefusalOutcome::Refuse(notice);

        let rules: WorldRules = ron::from_str(&format!(
            r#"[(id: "door", when: {authored}, applies: AuditorDoorOpen)]"#
        ))
        .expect("world rule parses");
        let mut app = base_app(STEP);
        app.insert_resource(rules)
            .insert_resource(journal)
            .add_systems(Update, sync_auditor_door);
        let door = app
            .world_mut()
            .spawn((
                AuditorDoor::new(&crate::content::test_areas()),
                Transform::from_translation(
                    AuditorDoor::new(&crate::content::test_areas()).closed_position(),
                ),
            ))
            .id();
        finish_app(&mut app, 1);

        for expected in [false, true] {
            if expected {
                app.world_mut()
                    .resource_mut::<QuestJournal>()
                    .record_fact(crate::quest::FactId::new("accepted_waystone_repair"));
                app.update();
            }
            let journal = app.world().resource::<QuestJournal>();
            let context = DialogueContextRef {
                journal,
                inventory: &Inventory::default(),
                items: crate::content::test_items(),
                skills: &SkillRanks::default(),
                known_powers: &KnownPowers::default(),
                order_rank: OrderRank::None,
                background: None,
                can_trade: false,
                guards_hostile: false,
            };
            assert_eq!(journal.is_complete(id), expected, "quest");
            assert_eq!(
                super::super::rules::all_hold(&conditions, &context),
                expected,
                "dialogue"
            );
            assert_eq!(
                inn_bed_refusal(&bed, journal),
                expected.then_some(notice),
                "inn bed"
            );
            let position = app
                .world()
                .get::<Transform>(door)
                .expect("door transform")
                .translation;
            assert_eq!(
                position == AuditorDoor::new(&crate::content::test_areas()).open_position(),
                expected,
                "world rule"
            );
        }
    }
}
