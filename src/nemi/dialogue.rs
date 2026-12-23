//! Keep `PROFILE`, the quest topic IDs registered in `register_topics`,
//! and the strings inside the `ReplyId` constants in sync with Nemi's profile,
//! topic, and reply IDs in `data/dialogue/catalog.dialogue.ron`.

use crate::{
    dialogue::{DialogueContextMut, DialogueContextRef, DialogueRegistry, ReplyId},
    inventory::ItemKind,
    quest::{
        CONTAIN_THE_HUSHCAPS, FIND_YOUR_FOOTING, GREET_THE_CARAVAN, LAST_LIGHT, OLD_RELAY,
        QuestAction, QuestJournal, QuestStatus,
    },
};

pub(crate) const PROFILE: &str = "nemi";

pub(crate) const RETURN_BEACON_CORE: &str = "return_beacon_core";
pub(crate) const OUT_OF_PRACTICE: &str = "out_of_practice";
pub(crate) const REPORT_ARCHIVE_HUSHCAP: &str = "report_archive_hushcap";
pub(crate) const REPORT_CAVERN_HUSHCAPS: &str = "report_cavern_hushcaps";

pub(crate) const RELAY_SEALED: ReplyId = ReplyId("relay_sealed");
pub(crate) const RELAY_HATCH: ReplyId = ReplyId("relay_hatch");
pub(crate) const RELAY_SWITCH: ReplyId = ReplyId("relay_switch");
pub(crate) const RELAY_SURVEY_LOG: ReplyId = ReplyId("relay_survey_log");
pub(crate) const EARLY_CORE_RETURNED: ReplyId = ReplyId("early_core_returned");
pub(crate) const CORE_RETURNED: ReplyId = ReplyId("core_returned");
pub(crate) const EARLY_CORE_STORED: ReplyId = ReplyId("early_core_stored");
pub(crate) const CORE_MISSING: ReplyId = ReplyId("core_missing");
pub(crate) const BEACON_BRIEFING: ReplyId = ReplyId("beacon_briefing");
pub(crate) const OUT_OF_PRACTICE_ORREN: ReplyId = ReplyId("out_of_practice_orren");
pub(crate) const CORE_DIRECTIONS: ReplyId = ReplyId("core_directions");
pub(crate) const CARAVAN_DIRECTIONS: ReplyId = ReplyId("caravan_directions");
pub(crate) const CAVERN_BRIEFING: ReplyId = ReplyId("cavern_briefing");
pub(crate) const CAVERN_DIRECTIONS: ReplyId = ReplyId("cavern_directions");
pub(crate) const CAVERN_REPORTED: ReplyId = ReplyId("cavern_reported");
pub(crate) const CAVERN_REPORTED_NO_GREETING: ReplyId = ReplyId("cavern_reported_no_greeting");
pub(crate) const ICE_RETURNS: ReplyId = ReplyId("ice_returns");
const RELAY_REPLIES: &[ReplyId] = &[RELAY_SEALED, RELAY_HATCH, RELAY_SWITCH, RELAY_SURVEY_LOG];
const BEACON_REPLIES: &[ReplyId] = &[
    EARLY_CORE_RETURNED,
    CORE_RETURNED,
    EARLY_CORE_STORED,
    CORE_MISSING,
    BEACON_BRIEFING,
    CORE_DIRECTIONS,
];
const CAVERN_REPLIES: &[ReplyId] = &[CAVERN_BRIEFING, CARAVAN_DIRECTIONS, CAVERN_DIRECTIONS];

pub(crate) fn register_topics(handlers: &mut DialogueRegistry) {
    handlers.register(
        PROFILE,
        LAST_LIGHT,
        |context| active(context.journal, LAST_LIGHT) && !can_return_core(context),
        BEACON_REPLIES,
        speak_about_beacon,
    );
    handlers.register(
        PROFILE,
        RETURN_BEACON_CORE,
        can_return_core,
        BEACON_REPLIES,
        speak_about_beacon,
    );
    handlers.register(
        PROFILE,
        OUT_OF_PRACTICE,
        can_offer_footing_drill,
        &[OUT_OF_PRACTICE_ORREN],
        speak_out_of_practice,
    );
    handlers.register(
        PROFILE,
        OLD_RELAY,
        |context| active(context.journal, OLD_RELAY),
        RELAY_REPLIES,
        speak_about_relay,
    );
    handlers.register(
        PROFILE,
        REPORT_ARCHIVE_HUSHCAP,
        |context| context.journal.expects(QuestAction::ReportedArchiveHushcap),
        CAVERN_REPLIES,
        speak_about_cavern,
    );
    handlers.register(
        PROFILE,
        CONTAIN_THE_HUSHCAPS,
        |context| {
            let journal = context.journal;
            active(journal, CONTAIN_THE_HUSHCAPS)
                && !journal.expects(QuestAction::ReportedArchiveHushcap)
        },
        CAVERN_REPLIES,
        speak_about_cavern,
    );
    handlers.register(
        PROFILE,
        REPORT_CAVERN_HUSHCAPS,
        |context| context.journal.expects(QuestAction::ReportedCavernHushcaps),
        &[CAVERN_REPORTED, CAVERN_REPORTED_NO_GREETING],
        speak_about_cavern_report,
    );
    handlers.register(
        PROFILE,
        "footsteps_ahead",
        |context| {
            context
                .journal
                .has_occurred(QuestAction::DiscoveredOverlook)
        },
        &[ICE_RETURNS],
        |_context| ICE_RETURNS,
    );
}

fn active(journal: &QuestJournal, quest: &str) -> bool {
    journal.status(quest) == Some(QuestStatus::Active)
}

fn can_return_core(context: &DialogueContextRef<'_>) -> bool {
    let journal = context.journal;
    context.inventory.count(ItemKind::BeaconCore) > 0
        && (journal.expects(QuestAction::ReturnedCore)
            || (journal.expects(QuestAction::TalkedToNemi)
                && journal.has_occurred(QuestAction::RecoveredCore)))
}

/// Nemi's follow-up to admitting rustiness: the same gates as Orren's own
/// offer, on the sampled guard alarm as well as the journal mirror.
fn can_offer_footing_drill(context: &DialogueContextRef<'_>) -> bool {
    !context.guards_hostile
        && context
            .journal
            .can_start(FIND_YOUR_FOOTING, QuestAction::AcceptedFindYourFooting)
}

fn speak_out_of_practice(context: &mut DialogueContextMut<'_>) -> ReplyId {
    let quest = &mut context.journal;
    if quest.expects(QuestAction::TalkedToNemi) {
        quest.record(QuestAction::TalkedToNemi);
    }
    quest.record(QuestAction::AcceptedFindYourFooting);
    OUT_OF_PRACTICE_ORREN
}

fn speak_about_relay(context: &mut DialogueContextMut<'_>) -> ReplyId {
    let journal = &context.journal;
    if !journal.beacon_powered() {
        RELAY_SEALED
    } else if journal.expects(QuestAction::EnteredRelay) {
        RELAY_HATCH
    } else if journal.expects(QuestAction::OpenedArchiveGate) {
        RELAY_SWITCH
    } else {
        RELAY_SURVEY_LOG
    }
}

fn speak_about_beacon(context: &mut DialogueContextMut<'_>) -> ReplyId {
    let quest = &mut context.journal;
    let first_meeting = quest.expects(QuestAction::TalkedToNemi);
    if first_meeting {
        quest.record(QuestAction::TalkedToNemi);
    }
    if quest.expects(QuestAction::ReturnedCore) {
        if context.inventory.consume_core() {
            quest.record(QuestAction::ReturnedCore);
            if first_meeting {
                return EARLY_CORE_RETURNED;
            }
            return CORE_RETURNED;
        }
        if first_meeting {
            return EARLY_CORE_STORED;
        }
        return CORE_MISSING;
    }
    // The first briefing is plain beacon directions in every case:
    // starting Orren's drill is the separate out-of-practice choice.
    if first_meeting {
        BEACON_BRIEFING
    } else {
        CORE_DIRECTIONS
    }
}

fn speak_about_cavern_report(context: &mut DialogueContextMut<'_>) -> ReplyId {
    let quest = &mut context.journal;
    // A caravan member who died before this report keeps *Greet the
    // Caravan* from ever starting; announcing its start would be false.
    let greet = quest.can_start(GREET_THE_CARAVAN, QuestAction::AcceptedGreetCaravan);
    quest.record(QuestAction::ReportedCavernHushcaps);
    if greet {
        quest.record(QuestAction::AcceptedGreetCaravan);
        CAVERN_REPORTED
    } else {
        CAVERN_REPORTED_NO_GREETING
    }
}

fn speak_about_cavern(context: &mut DialogueContextMut<'_>) -> ReplyId {
    let quest = &mut context.journal;
    let reported = quest.expects(QuestAction::ReportedArchiveHushcap);
    if reported {
        quest.record(QuestAction::ReportedArchiveHushcap);
    }
    if quest.has_occurred(QuestAction::DefeatedFiveCavernHushcaps) {
        CARAVAN_DIRECTIONS
    } else if reported {
        CAVERN_BRIEFING
    } else {
        CAVERN_DIRECTIONS
    }
}
