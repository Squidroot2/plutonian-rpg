//! The two wagon parties share a route and carry their own pose and animation state.
use std::collections::BTreeMap;

use super::{CrossingGate, GATE_CENTER, village};
use crate::{
    combat::{ActorDefeated, Dead, Health, HitReaction, LootedCorpseFade, RemoveColliderOnDeath},
    content::{ActorCapability, ActorKind, ContentId, Items, LocationId, NpcId, Npcs, Placements},
    crafting::{BRAISED_WORM_RECIPE, HEALING_POTION_RECIPE},
    dialogue::{Dialogue, DialogueContextMut, DialogueContextRef, DialogueRegistry, ReplyId},
    enemy::GroundMovement,
    equipment::bind_equipment_attachments,
    experience::DiscoveredLocations,
    interaction::CorpseLoot,
    inventory::{Inventory, ItemKind, Pickup},
    loading::GameAssets,
    nemi::FleeState,
    player::{ActorVisual, NpcGait, Player, bind_actor_animation},
    quest::{
        AUDITOR_MEETING, GREET_THE_CARAVAN, INN_INFESTATION, LEARN_TO_COOK, MYCELIUM_GOAL,
        QuestAction, QuestJournal, QuestStatus, SECOND_LIGHT, TOVANS_CRAFTING, TOVANS_MYCELIUM,
    },
    save::{EncounterId, LiveAreaRecords, RespawnClock, RunSave},
    statuses::{ActorStatuses, StatusProfile},
    terrain::{ground_heading, walkable_height},
    trading::{Merchant, item_prices},
    weapon::{WeaponAttack, WeaponStance},
    world::{Area, SessionEntity, SpawnAreaContent, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{
    gltf::{Gltf, GltfMaterialName},
    prelude::*,
    world_serialization::WorldInstanceReady,
};

/// The two alternating leg groups use opposite gait phases.
pub(crate) const VELLIK_LEGS: [[&str; 3]; 2] = [
    ["Vellik Leg L0", "Vellik Leg R1", "Vellik Leg L2"],
    ["Vellik Leg R0", "Vellik Leg L1", "Vellik Leg R2"],
];
/// Parked Vellik static collider extents (width, height, length) in Vellik-local Bevy meters.
pub(crate) const VELLIK_COLLIDER_SIZE: Vec3 = Vec3::new(1.95, 2.2, 3.1);
/// Forward crown tilt (radians) when leaning into the player's hand during petting.
pub(crate) const PET_CROWN_LEAN_RAD: f32 = 0.26;
/// Ease-in duration (seconds) after stroke contact before the crown reaches full lean.
const PET_CROWN_EASE_IN_S: f32 = 0.25;
pub(crate) const WAGON_WHEEL_PREFIX: &str = "Wagon Wheel ";

/// Explicit petting capability placed only on the tame caravan Vellik rigs.
/// Wagons, villagers, and any future feral Velliks omit this component even if
/// they share the model or name.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct TameVellik;

/// Deterministic crown lean blend weight `[0.0, 1.0]` driven by the shared
/// `PET_VELLIK` action timeline. Strictly zero before contact so an aborted
/// reach produces no delayed reaction.
pub(crate) fn pet_crown_lean_weight(elapsed_s: f32) -> f32 {
    let pet = crate::player::PET_VELLIK;
    if elapsed_s <= pet.stroke_start_s || elapsed_s >= pet.recovery_end_s {
        return 0.0;
    }
    let smoothstep = |t: f32| {
        let clamped = t.clamp(0.0, 1.0);
        clamped * clamped * (3.0 - 2.0 * clamped)
    };
    let ease_in_end = (pet.stroke_start_s + PET_CROWN_EASE_IN_S).min(pet.stroke_end_s);
    if elapsed_s < ease_in_end {
        let span = (ease_in_end - pet.stroke_start_s).max(f32::EPSILON);
        smoothstep((elapsed_s - pet.stroke_start_s) / span)
    } else if elapsed_s <= pet.stroke_end_s {
        1.0
    } else {
        let span = (pet.recovery_end_s - pet.stroke_end_s).max(f32::EPSILON);
        1.0 - smoothstep((elapsed_s - pet.stroke_end_s) / span)
    }
}

const TOVAN: &str = NpcId::Tovan.key();
const ORLA: &str = NpcId::Orla.key();
const ISERA: &str = NpcId::Isera.key();
const VEY: &str = NpcId::Vey.key();
const AUDITOR: &str = NpcId::Auditor.key();
const INNKEEPER: &str = NpcId::Innkeeper.key();
pub(crate) const OVERLOOK_LOCATION_ID: LocationId = LocationId::new("overlook");
pub(crate) const INN_LOCATION_ID: LocationId = LocationId::new("inn");
// Keep a saveable actor outside the playable surface until the light moves first.
pub(super) const OFFSTAGE: Vec3 = Vec3::new(-145.0, 0.0, 70.0);
/// The auditor's standing post in Nivalis on the meeting day, facing Nemi
/// at conversational distance (feet origin, grounded by probe).
pub(crate) const COURTYARD_AUDITOR_POST: Vec3 = Vec3::new(3.86, 0.0, 0.58);
pub(crate) const COURTYARD_AUDITOR_FACING: Vec3 = Vec3::new(-0.86, 0.0, -1.58);
const TOVAN_PURSE: u64 = 300;
const GREETINGS: &str = "greetings";
const TOVAN_GREETED: ReplyId = ReplyId("tovan_greeted");
const ISERA_GREETED: ReplyId = ReplyId("isera_greeted");
const VEY_GREETED: ReplyId = ReplyId("vey_greeted");
const ORLA_GREETED: ReplyId = ReplyId("orla_greeted");
const MYCELIUM_OFFERED: ReplyId = ReplyId("mycelium_offered");
const SHOW_MYCELIUM: &str = "show_mycelium";
const SAMPLES_NEEDED: ReplyId = ReplyId("samples_needed");
const SAMPLES_EXAMINED: ReplyId = ReplyId("samples_examined");
const LEARN_CRAFTING: &str = "learn_crafting";
const REPORT_CRAFTING: &str = "report_crafting";
const CRAFTING_TAUGHT: ReplyId = ReplyId("crafting_taught");
const CRAFTING_REPORTED: ReplyId = ReplyId("crafting_reported");

const COOKING_TAUGHT: ReplyId = ReplyId("cooking_taught");
const COOKING_REPORTED: ReplyId = ReplyId("cooking_reported");
const SECOND_LIGHT_OFFERED: ReplyId = ReplyId("second_light_offered");
const SECOND_LIGHT_REPORTED: ReplyId = ReplyId("second_light_reported");
const AUDITOR_MET: ReplyId = ReplyId("auditor_met");
const AUDITOR_DEBRIEFED: ReplyId = ReplyId("auditor_debriefed");
const ASK_INFESTATION: &str = "ask_infestation";
const ACCEPT_INFESTATION: &str = "accept_infestation";
const REPORT_INFESTATION: &str = "report_infestation";
const INFESTATION_BRIEFED: ReplyId = ReplyId("infestation_briefed");
const INFESTATION_ACCEPTED: ReplyId = ReplyId("infestation_accepted");
const INFESTATION_KEY_BAG_FULL: ReplyId = ReplyId("infestation_key_bag_full");
const INFESTATION_STILL_STOREROOM: ReplyId = ReplyId("infestation_still_storeroom");
const INFESTATION_STILL_CELLAR: ReplyId = ReplyId("infestation_still_cellar");
const INFESTATION_REPORTED: ReplyId = ReplyId("infestation_reported");
/// Shared caravan-villager body size for colliders and settled poses.
const VILLAGER_BODY_SIZE: Vec3 = Vec3::new(0.67, 1.66, 0.6);

/// Build Tovan's baseline workshop stock and purse (never stocking Mycelium).
pub(crate) fn tovan_merchant() -> Merchant {
    Merchant::new(
        ContentId::new(TOVAN),
        BTreeMap::from([
            (ItemKind::MethanePouch, 4),
            (ItemKind::Scrap, 8),
            (ItemKind::MethaneIce, 6),
        ]),
        TOVAN_PURSE,
    )
}

const ARRIVAL_DISTANCE_M: f32 = 20.0;
const CARAVAN_SPEED_MPS: f32 = 2.1;
/// Writes smaller than this rotation (radians) would only dirty the parked part.
const PART_ROTATION_EPSILON_RAD: f32 = 1e-5;
/// Writes smaller than this lift (meters) would only dirty the parked part.
const PART_LIFT_EPSILON_M: f32 = 1e-5;
const VELLIK_LEAD_M: f32 = 4.20;
const STAGING_Y: f32 = -1.46;
const SUPPORT_PROBE_Y: f32 = 2.0;
const SUPPORT_PROBE_RANGE_M: f32 = 5.0;

pub(crate) fn register_topics(handlers: &mut DialogueRegistry) {
    handlers.register(
        TOVAN,
        GREETINGS,
        |context| {
            let journal = context.journal;
            (journal.has_occurred(QuestAction::CaravanArrived)
                && journal.can_start(TOVANS_MYCELIUM, QuestAction::AcceptedTovanMycelium))
                || can_greet(journal, QuestAction::GreetedTovan)
        },
        &[MYCELIUM_OFFERED, TOVAN_GREETED],
        greet_tovan,
    );
    handlers.register(
        ISERA,
        GREETINGS,
        |context| can_greet(context.journal, QuestAction::GreetedIsera),
        &[ISERA_GREETED],
        |context| {
            context.journal.record(QuestAction::GreetedIsera);
            ISERA_GREETED
        },
    );
    handlers.register(
        VEY,
        GREETINGS,
        |context| can_greet(context.journal, QuestAction::GreetedVey),
        &[VEY_GREETED],
        |context| {
            context.journal.record(QuestAction::GreetedVey);
            VEY_GREETED
        },
    );
    handlers.register(
        ORLA,
        GREETINGS,
        |context| can_greet(context.journal, QuestAction::GreetedOrla),
        &[ORLA_GREETED],
        |context| {
            context.journal.record(QuestAction::GreetedOrla);
            ORLA_GREETED
        },
    );
    handlers.register(
        TOVAN,
        SHOW_MYCELIUM,
        |context| context.journal.expects(QuestAction::ShowedTovanMycelium),
        &[SAMPLES_NEEDED, SAMPLES_EXAMINED],
        examine_samples,
    );
    handlers.register(
        TOVAN,
        LEARN_CRAFTING,
        |context| {
            context.can_trade
                && context.journal.is_complete(TOVANS_MYCELIUM)
                && context
                    .journal
                    .can_start(TOVANS_CRAFTING, QuestAction::AcceptedTovanCrafting)
        },
        &[CRAFTING_TAUGHT],
        |context| {
            context.journal.record(QuestAction::AcceptedTovanCrafting);
            context.known_recipes.learn(HEALING_POTION_RECIPE);
            CRAFTING_TAUGHT
        },
    );
    handlers.register(
        TOVAN,
        REPORT_CRAFTING,
        |context| context.journal.expects(QuestAction::ReportedTovanCrafting),
        &[CRAFTING_REPORTED],
        |context| {
            context.journal.record(QuestAction::ReportedTovanCrafting);
            CRAFTING_REPORTED
        },
    );
    handlers.register(
        ORLA,
        "learn_cooking",
        |context| {
            context.journal.is_complete(TOVANS_CRAFTING)
                && context
                    .journal
                    .can_start(LEARN_TO_COOK, QuestAction::AcceptedOrlaCooking)
        },
        &[COOKING_TAUGHT],
        |context| {
            context.journal.record(QuestAction::AcceptedOrlaCooking);
            context.known_recipes.learn(BRAISED_WORM_RECIPE);
            COOKING_TAUGHT
        },
    );
    handlers.register(
        ORLA,
        "report_cooking",
        |context| context.journal.expects(QuestAction::ReportedOrlaCooking),
        &[COOKING_REPORTED],
        |context| {
            context.journal.record(QuestAction::ReportedOrlaCooking);
            COOKING_REPORTED
        },
    );
    handlers.register(
        ISERA,
        "second_light",
        |context| {
            context.journal.has_occurred(QuestAction::CaravanArrived)
                && context
                    .journal
                    .can_start(SECOND_LIGHT, QuestAction::AcceptedIseraWalk)
        },
        &[SECOND_LIGHT_OFFERED],
        |context| {
            context.journal.record(QuestAction::AcceptedIseraWalk);
            SECOND_LIGHT_OFFERED
        },
    );
    handlers.register(
        ISERA,
        "report_second_light",
        |context| context.journal.expects(QuestAction::ReportedIseraWalk),
        &[SECOND_LIGHT_REPORTED],
        |context| {
            context.journal.record(QuestAction::ReportedIseraWalk);
            SECOND_LIGHT_REPORTED
        },
    );
    handlers.register(
        AUDITOR,
        "auditor_meeting",
        |context| context.journal.expects(QuestAction::SpokeToAuditor),
        &[AUDITOR_MET],
        |context| {
            context.journal.record(QuestAction::SpokeToAuditor);
            AUDITOR_MET
        },
    );
    handlers.register(
        AUDITOR,
        "inn_debrief",
        |context| context.journal.expects(QuestAction::DebriefedAuditor),
        &[AUDITOR_DEBRIEFED],
        |context| {
            context.journal.record(QuestAction::DebriefedAuditor);
            AUDITOR_DEBRIEFED
        },
    );
    register_innkeeper_topics(handlers);
}

fn register_innkeeper_topics(handlers: &mut DialogueRegistry) {
    handlers.register(
        INNKEEPER,
        ASK_INFESTATION,
        can_ask_infestation,
        &[INFESTATION_BRIEFED],
        ask_about_infestation,
    );
    handlers.register(
        INNKEEPER,
        ACCEPT_INFESTATION,
        can_accept_infestation,
        &[INFESTATION_ACCEPTED, INFESTATION_KEY_BAG_FULL],
        accept_infestation,
    );
    handlers.register(
        INNKEEPER,
        REPORT_INFESTATION,
        can_report_infestation,
        &[
            INFESTATION_STILL_STOREROOM,
            INFESTATION_STILL_CELLAR,
            INFESTATION_REPORTED,
        ],
        report_infestation,
    );
}

/// The keeper's briefing is offered once, while the job can still be
/// taken. Hearing it starts nothing: the player may decline by leaving
/// the conversation and accept on a later visit.
fn can_ask_infestation(context: &DialogueContextRef<'_>) -> bool {
    context
        .journal
        .can_start(INN_INFESTATION, QuestAction::AcceptedInnInfestation)
        && !context
            .journal
            .has_occurred(QuestAction::AskedAboutInfestation)
}

pub(crate) fn ask_about_infestation(context: &mut DialogueContextMut<'_>) -> ReplyId {
    context.journal.record(QuestAction::AskedAboutInfestation);
    INFESTATION_BRIEFED
}

/// Acceptance follows the briefing, and only once the quest has not
/// started yet. A keeper who cannot hand over the key (a full pack)
/// keeps the offer open instead of starting a job the player cannot
/// enter the cellar for.
fn can_accept_infestation(context: &DialogueContextRef<'_>) -> bool {
    context
        .journal
        .has_occurred(QuestAction::AskedAboutInfestation)
        && context
            .journal
            .can_start(INN_INFESTATION, QuestAction::AcceptedInnInfestation)
}

pub(crate) fn accept_infestation(context: &mut DialogueContextMut<'_>) -> ReplyId {
    let handed_over =
        handover_cellar_key(context) || context.inventory.count(ItemKind::CellarKey) > 0;
    if !handed_over {
        return INFESTATION_KEY_BAG_FULL;
    }
    context.journal.record(QuestAction::AcceptedInnInfestation);
    INFESTATION_ACCEPTED
}

/// The report choice stays while the job is active. Before the last
/// kill it answers with the keeper's directions instead of completing
/// anything; only the final objective turns it into the hand-in.
fn can_report_infestation(context: &DialogueContextRef<'_>) -> bool {
    context.journal.status(INN_INFESTATION) == Some(QuestStatus::Active)
}

pub(crate) fn report_infestation(context: &mut DialogueContextMut<'_>) -> ReplyId {
    if context.journal.expects(QuestAction::ReportedInnInfestation) {
        context.journal.record(QuestAction::ReportedInnInfestation);
        INFESTATION_REPORTED
    } else if !context
        .journal
        .has_occurred(QuestAction::DefeatedInnStoreroomRoach)
    {
        INFESTATION_STILL_STOREROOM
    } else {
        INFESTATION_STILL_CELLAR
    }
}

/// Credit each defeated roster encounter to the infestation quest,
/// whichever Area the player is standing in. The journal keeps the
/// credited set, so defeats in the Surface storeroom and the cellar
/// accumulate across trips between Areas.
pub(super) fn record_inn_defeats(
    mut defeats: MessageReader<ActorDefeated>,
    encounters: Query<&EncounterId>,
    placements: Res<Placements>,
    mut journal: ResMut<QuestJournal>,
) {
    // Build the roster only when a placed encounter actually falls,
    // and credit only new roster defeats: idle frames and unrelated
    // kills must not scan the placements or take mutable journal
    // access (which would wake change-detection consumers).
    let mut roster = None;
    for ActorDefeated(entity) in defeats.read() {
        let Ok(EncounterId::Added(id)) = encounters.get(*entity) else {
            continue;
        };
        if roster.is_none() {
            roster = placements.inn_infestation_roster();
        }
        let Some(roster) = &roster else {
            return;
        };
        if roster.contains(*id) && !journal.has_credited_inn_defeat(*id) {
            journal.credit_inn_defeat(*id, roster);
        }
    }
}

/// At session start, rebuild the credited inn defeats from the
/// persistent encounter facts: the corpses restored into the resident
/// Area, the records kept for absent Areas, and the checkpoint's own
/// encounter records. This keeps a restored or rolled-back journal in
/// step with the defeated roaches the world actually rebuilds.
pub(super) fn sync_inn_defeats(
    encounters: Query<(&EncounterId, Has<Dead>)>,
    placements: Option<Res<Placements>>,
    records: Res<LiveAreaRecords>,
    run: Option<Res<RunSave>>,
    mut journal: ResMut<QuestJournal>,
) {
    let Some(placements) = placements else {
        return;
    };
    let Some(roster) = placements.inn_infestation_roster() else {
        return;
    };
    let mut defeated = records.defeated_encounters();
    for (id, dead) in &encounters {
        if dead && let EncounterId::Added(content) = id {
            defeated.insert(*content);
        }
    }
    if let Some(checkpoint) = run.as_deref().and_then(RunSave::checkpoint) {
        defeated.extend(checkpoint.dead_added_encounters());
    }
    journal.sync_inn_defeats(&defeated, &roster);
}

fn can_greet(journal: &QuestJournal, action: QuestAction) -> bool {
    journal.status(GREET_THE_CARAVAN) == Some(QuestStatus::Active) && !journal.has_occurred(action)
}

fn greet_tovan(context: &mut DialogueContextMut<'_>) -> ReplyId {
    let journal = &mut context.journal;
    let mycelium_offered = journal.has_occurred(QuestAction::CaravanArrived)
        && journal.can_start(TOVANS_MYCELIUM, QuestAction::AcceptedTovanMycelium);
    journal.record(QuestAction::GreetedTovan);
    journal.record(QuestAction::AcceptedTovanMycelium);
    if mycelium_offered {
        MYCELIUM_OFFERED
    } else {
        TOVAN_GREETED
    }
}

/// Where the auditor stands: offstage before the meeting, in front of
/// Nemi in Nivalis on the meeting day, and at the inn station point
/// from the next day on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuditorPost {
    Offstage,
    Courtyard,
    Inn,
}

impl AuditorPost {
    fn pose(self) -> (Vec3, Vec3) {
        match self {
            Self::Offstage => (OFFSTAGE, Vec3::Z),
            Self::Courtyard => (COURTYARD_AUDITOR_POST, COURTYARD_AUDITOR_FACING),
            Self::Inn => (super::INN_AUDITOR_POST, Vec3::NEG_Z),
        }
    }
}

/// The post [`place_auditor`] last applied to the auditor. Spawning leaves
/// it unset so checkpoint and live-area restore, which may overwrite the
/// freshly spawned pose afterwards, cannot leave a stale post in place.
#[derive(Component)]
pub(super) struct AuditorPlacement {
    applied: Option<AuditorPost>,
}

/// Pure residency rule: the meeting day gates on days slept, so any sleep
/// after the meeting day moves the auditor to the inn.
fn auditor_post_for(meeting_complete: bool, meeting_day: Option<u32>, day: u32) -> AuditorPost {
    if !meeting_complete {
        AuditorPost::Offstage
    } else if meeting_day.is_some_and(|meeting| day > meeting) {
        AuditorPost::Inn
    } else {
        AuditorPost::Courtyard
    }
}

const AUDITOR_PROBE_LIFT_M: f32 = 1.0;
const AUDITOR_PROBE_RANGE_M: f32 = 5.0;
const COURTYARD_ARRIVAL_TOLERANCE_M: f32 = 0.5;

/// Stamp the meeting day once the meeting completes, then walk the
/// auditor to the courtyard on the meeting day or stand them at the inn
/// from the next day on. Dead or fleeing auditors are left where they
/// are; a deferred move retries once they are calm.
pub(super) fn place_auditor(
    dialogue: Res<Dialogue>,
    mut clock: ResMut<RespawnClock>,
    mut journal: ResMut<QuestJournal>,
    layout: Res<WorldLayout>,
    mut auditors: Query<(
        Entity,
        &mut Transform,
        &mut Visibility,
        &mut FleeState,
        &mut NpcGait,
        &mut AuditorPlacement,
        Option<&mut GroundMovement>,
        Has<village::Homebound>,
        Has<Dead>,
    )>,
    players: Query<Entity, With<Player>>,
    spatial: SpatialQuery,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let meeting_complete = journal.is_complete(AUDITOR_MEETING);
    if meeting_complete {
        clock.record_auditor_meeting();
        // Keep the speaker in reach until the last page closes.
        if dialogue.is_open() {
            return;
        }
    }
    let desired = auditor_post_for(meeting_complete, clock.auditor_meeting_day(), clock.day());
    let (post, facing) = desired.pose();
    let player = players.iter().next();
    for (
        entity,
        mut transform,
        mut visible,
        mut flee,
        mut gait,
        mut placement,
        movement,
        has_homebound,
        dead,
    ) in &mut auditors
    {
        if placement.applied == Some(desired) || dead || !flee.can_talk() {
            continue;
        }
        if desired == AuditorPost::Offstage {
            transform.translation = OFFSTAGE;
            placement.applied = Some(desired);
            continue;
        }
        if desired == AuditorPost::Courtyard {
            if has_homebound {
                placement.applied = Some(desired);
                continue;
            }
            if transform.translation.xz().distance(post.xz()) > COURTYARD_ARRIVAL_TOLERANCE_M {
                visible.set_if_neq(Visibility::Inherited);
                if let Some(mut walk) = movement {
                    walk.destination = None;
                } else {
                    commands.entity(entity).insert(village::travel());
                }
                commands
                    .entity(entity)
                    .insert(village::auditor_homebound(transform.translation));
                placement.applied = Some(desired);
                continue;
            }
        }
        // Exclude the auditor too: after a restore it may already stand at
        // this post, and the ray would otherwise land on its own capsule.
        let origin = Vec3::new(post.x, post.y.max(0.0) + AUDITOR_PROBE_LIFT_M, post.z);
        let filter = SpatialQueryFilter::from_excluded_entities(player.into_iter().chain([entity]));
        let y = walkable_height(&spatial, &filter, origin, AUDITOR_PROBE_RANGE_M, 0.0)
            .unwrap_or(transform.translation.y);
        transform.translation = Vec3::new(post.x, y, post.z);
        transform.rotation = ground_heading(facing);
        visible.set_if_neq(Visibility::Inherited);
        flee.set_residence(transform.translation, None);
        if let Some(mut walk) = movement {
            walk.destination = None;
        }
        if has_homebound {
            commands
                .entity(entity)
                .remove::<(village::Homebound, GroundMovement)>();
        }
        gait.set_if_neq(NpcGait::Idle);
        placement.applied = Some(desired);
        if desired == AuditorPost::Inn {
            journal.record(QuestAction::AuditorAtInn);
        }
    }
}

/// Spawn stationary Surface speakers as settled villagers so they share
/// the normal grounding, dialogue, and flee behavior.
pub(super) fn spawn_stationed_speakers(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    npcs: Res<Npcs>,
    items: Res<Items>,
    journal: Res<QuestJournal>,
    clock: Res<RespawnClock>,
    mut commands: Commands,
) {
    if event.area != Area::Surface || *layout != WorldLayout::Campaign {
        return;
    }
    let character = models
        .get(&assets.character)
        .expect("the validated character rig must remain loaded")
        .scenes[0]
        .clone();
    let (auditor_post, auditor_facing) = auditor_post_for(
        journal.is_complete(AUDITOR_MEETING),
        clock.auditor_meeting_day(),
        clock.day(),
    )
    .pose();
    let key_issued = cellar_key_issued(&journal);
    for (id, post, facing) in [
        (NpcId::Auditor, auditor_post, auditor_facing),
        (NpcId::Innkeeper, super::INNKEEPER_POST, Vec3::NEG_Z),
    ] {
        spawn_stationed_speaker(
            &mut commands,
            &npcs,
            &items,
            &character,
            id,
            post,
            facing,
            key_issued,
        );
    }
}

fn spawn_stationed_speaker(
    commands: &mut Commands,
    npcs: &Npcs,
    items: &Items,
    character: &Handle<WorldAsset>,
    id: NpcId,
    post: Vec3,
    facing: Vec3,
    key_issued: bool,
) {
    let (ranks, mut inventory, equipment) = npcs.loadout(id, items);
    // An issued key lives with the player; a fresh spawn must not
    // duplicate the catalog copy the keeper already handed over.
    if id == NpcId::Innkeeper && key_issued && inventory.count(ItemKind::CellarKey) > 0 {
        assert!(
            inventory.remove(ItemKind::CellarKey, 1),
            "the catalogued keeper carries the cellar key until it is issued"
        );
    }
    let mut speaker = commands.spawn((
        id,
        Name::new(id.display_name()),
        ranks.actor_components(),
        inventory,
        equipment,
        WeaponStance::Holstered,
        WeaponAttack::default(),
        FleeState::civilian(),
        StatusProfile::new(ActorKind::Npc, [ActorCapability::Movement]),
        ActorStatuses::default(),
        village::travel(),
        settled_components(VILLAGER_BODY_SIZE),
        Transform::from_translation(post).with_rotation(ground_heading(facing)),
        Visibility::default(),
    ));
    if post != OFFSTAGE {
        speaker.insert(village::speaker(id));
    }
    if id == NpcId::Innkeeper {
        // Empty until death moves the keeper's possessions (the cellar
        // key unless already issued) into lootable stacks.
        speaker.insert(CorpseLoot {
            stacks: Vec::new(),
            area: Area::Surface,
        });
    }
    if id == NpcId::Auditor {
        speaker.insert(AuditorPlacement { applied: None });
        if post == OFFSTAGE {
            speaker.insert(Visibility::Hidden);
        }
    }
    speaker.with_children(|parent| {
        parent
            .spawn((
                ActorVisual::Npc,
                crate::loading::PendingScene,
                WorldAssetRoot(character.clone()),
                Transform::default(),
            ))
            .observe(crate::loading::scene_ready)
            .observe(bind_actor_animation)
            .observe(bind_equipment_attachments);
    });
}

/// Whether the single cellar key has left the keeper by handover or by
/// corpse loot. This journal fact is the one issuance record shared by
/// both acquisition paths: once set, neither path can issue a second key.
/// Rolling back to a checkpoint restores the fact together with the
/// player's inventory and the keeper's state, so the counts still agree.
pub(crate) fn cellar_key_issued(journal: &QuestJournal) -> bool {
    journal.has_occurred(QuestAction::ReceivedCellarKey)
}

/// Hand the keeper's cellar key to the player for the acceptance dialogue.
/// The caller speaks with the living keeper; this operation only moves
/// the player's side and records issuance, and the keeper's own copy is
/// withdrawn by [`withdraw_issued_cellar_key`] (or never reaches corpse
/// loot once issued). Returns false without changing anything when the
/// key was already issued, the player already carries it, or the bag
/// cannot hold it, so an unsuccessful handover can never cost the
/// player (or the keeper) the key. Owning the key records no quest
/// progress by itself.
pub(crate) fn handover_cellar_key(context: &mut DialogueContextMut<'_>) -> bool {
    if cellar_key_issued(&context.journal)
        || context.inventory.count(ItemKind::CellarKey) > 0
        || !context
            .inventory
            .can_add(ItemKind::CellarKey, 1, context.items)
    {
        return false;
    }
    assert!(
        context.inventory.add(ItemKind::CellarKey, 1, context.items),
        "can_add just proved the bag accepts the single cellar key"
    );
    context.journal.record(QuestAction::ReceivedCellarKey);
    true
}

/// Withdraw the cellar key from a living keeper once it has been issued,
/// keeping exactly one copy in play between keeper, corpse, and player.
pub(super) fn withdraw_issued_cellar_key(
    journal: Res<QuestJournal>,
    mut keepers: Query<(&NpcId, &mut Inventory)>,
) {
    if !cellar_key_issued(&journal) {
        return;
    }
    for (&id, mut inventory) in &mut keepers {
        if id == NpcId::Innkeeper && inventory.count(ItemKind::CellarKey) > 0 {
            assert!(
                inventory.remove(ItemKind::CellarKey, 1),
                "the keeper carries the cellar key until it is issued"
            );
        }
    }
}

/// Move a dead keeper's possessions into lootable corpse stacks: every
/// carried stack survives, except the cellar key when it was already
/// issued by handover, which can never be duplicated from the corpse.
pub(super) fn resolve_innkeeper_corpse_loot(
    mut defeats: MessageReader<ActorDefeated>,
    journal: Res<QuestJournal>,
    mut keepers: Query<(&NpcId, &mut Inventory, &mut CorpseLoot)>,
    mut commands: Commands,
) {
    let issued = cellar_key_issued(&journal);
    for ActorDefeated(entity) in defeats.read() {
        let Ok((&id, mut inventory, mut loot)) = keepers.get_mut(*entity) else {
            continue;
        };
        if id != NpcId::Innkeeper {
            continue;
        }
        let carried = std::mem::take(&mut inventory.entries);
        loot.stacks = carried
            .into_iter()
            .filter(|entry| !(issued && entry.item == ItemKind::CellarKey))
            .map(|entry| Pickup {
                item: entry.item,
                quantity: entry.quantity(),
            })
            .collect();
        if loot.is_empty() {
            commands.entity(*entity).insert(LootedCorpseFade(0.0));
        }
    }
}

/// Record inn and overlook discoveries during Campaign runs.
pub(crate) fn sync_crossing_discoveries(
    journal: &mut QuestJournal,
    discovered: &DiscoveredLocations,
    layout: WorldLayout,
) {
    if layout != WorldLayout::Campaign {
        return;
    }
    if discovered.0.contains(&INN_LOCATION_ID) && !journal.has_occurred(QuestAction::DiscoveredInn)
    {
        journal.record(QuestAction::DiscoveredInn);
    }
    if discovered.0.contains(&OVERLOOK_LOCATION_ID)
        && !journal.has_occurred(QuestAction::DiscoveredOverlook)
    {
        journal.record(QuestAction::DiscoveredOverlook);
    }
}

fn examine_samples(context: &mut DialogueContextMut<'_>) -> ReplyId {
    if verify_samples(context) {
        SAMPLES_EXAMINED
    } else {
        SAMPLES_NEEDED
    }
}

fn verify_samples(context: &mut DialogueContextMut<'_>) -> bool {
    if !context.journal.expects(QuestAction::ShowedTovanMycelium)
        || context.inventory.count(ItemKind::Mycelium) < MYCELIUM_GOAL
    {
        return false;
    }
    let unit_sell = item_prices(context.items, ItemKind::Mycelium, context.charm)
        .expect("Mycelium is tradable")
        .sell;
    let payout = unit_sell
        .checked_mul(u64::from(MYCELIUM_GOAL))
        .expect("five sell prices fit in u64");
    assert!(
        context.inventory.remove(ItemKind::Mycelium, MYCELIUM_GOAL),
        "precondition checked Mycelium count >= MYCELIUM_GOAL"
    );
    context.scrip.0 = context.scrip.0.saturating_add(payout);
    context.shop_unlocks.tovan = true;
    context.journal.record(QuestAction::ShowedTovanMycelium);
    true
}

struct Villager {
    id: NpcId,
    name: &'static str,
    color: Color,
    scale: f32,
    side: f32,
    kit: Vec3,
}

const VILLAGERS: [Villager; 4] = [
    Villager {
        id: NpcId::Isera,
        name: "Isera",
        color: Color::srgb(0.42, 0.27, 0.18),
        scale: 1.09,
        side: 1.0,
        kit: Vec3::new(0.40, 0.18, 0.12),
    },
    Villager {
        id: NpcId::Vey,
        name: "Vey",
        color: Color::srgb(0.22, 0.37, 0.37),
        scale: 0.97,
        side: -1.0,
        kit: Vec3::new(0.25, 0.31, 0.14),
    },
    Villager {
        id: NpcId::Tovan,
        name: "Tovan",
        color: Color::srgb(0.37, 0.30, 0.23),
        scale: 1.03,
        side: -1.0,
        kit: Vec3::new(0.46, 0.20, 0.16),
    },
    Villager {
        id: NpcId::Orla,
        name: "Orla",
        color: Color::srgb(0.35, 0.24, 0.37),
        scale: 0.90,
        side: 1.0,
        kit: Vec3::new(0.26, 0.24, 0.12),
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrival {
    Waiting,
    Moving,
    Parked,
}

/// Route progress captured while the Surface is absent, so a convoy that
/// was waiting or moving resumes where it paused instead of restarting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SavedCaravan {
    pub(crate) arrival: Arrival,
    pub(crate) distance: f32,
}

#[derive(Component)]
pub(crate) struct Caravan {
    arrival: Arrival,
    distance: f32,
}

impl Caravan {
    pub(crate) fn new(arrival: Arrival, distance: f32) -> Self {
        Self { arrival, distance }
    }

    pub(crate) fn snapshot(&self) -> SavedCaravan {
        SavedCaravan {
            arrival: self.arrival,
            distance: self.distance,
        }
    }

    pub(crate) fn restore(&mut self, saved: &SavedCaravan) {
        self.arrival = saved.arrival;
        self.distance = saved.distance;
    }

    pub(crate) fn is_parked(&self) -> bool {
        self.arrival == Arrival::Parked
    }
}

#[derive(Component)]
pub(crate) struct WagonUnit {
    index: usize,
    distance: f32,
    walking: bool,
}

#[allow(
    dead_code,
    reason = "distance and walking getters are asserted by live-record tests in #534"
)]
impl WagonUnit {
    pub(crate) fn new(index: usize, distance: f32, walking: bool) -> Self {
        Self {
            index,
            distance,
            walking,
        }
    }

    pub(crate) fn distance(&self) -> f32 {
        self.distance
    }

    pub(crate) fn walking(&self) -> bool {
        self.walking
    }
}

#[derive(Component)]
pub(crate) struct CaravanBody {
    pub(crate) size: Vec3,
    pub(crate) npc: Option<NpcId>,
}

/// The components a villager gains when released from its wagon at its
/// parked pose, shared by caravan settling and live restoration.
pub(crate) fn settled_components(size: Vec3) -> impl Bundle {
    (
        SessionEntity,
        RigidBody::Kinematic,
        CustomPositionIntegration,
        villager_collider(size),
        RemoveColliderOnDeath,
        HitReaction::new(crate::enemy::HIT_REACTION_SECONDS),
        NpcGait::Idle,
    )
}

/// Restore the convoy counter and pose each wagon on its route at the
/// captured distance, keeping the freshly grounded height at each unit.
/// The next movement tick re-probes the ground height along the route.
pub(crate) fn apply_saved_pose(world: &mut World, saved: &SavedCaravan) {
    if let Ok(mut caravan) = world.query::<&mut Caravan>().single_mut(world) {
        caravan.restore(saved);
    }
    let units: Vec<(Entity, usize)> = {
        let mut query = world.query::<(Entity, &WagonUnit)>();
        query
            .iter(world)
            .map(|(entity, unit)| (entity, unit.index))
            .collect()
    };
    for (entity, index) in units {
        let Some(route) = PATHS.get(index) else {
            continue;
        };
        let (point, direction, distance, parked) = route_pose(route, saved.distance);
        if let Some(mut unit) = world.get_mut::<WagonUnit>(entity) {
            unit.distance = distance;
            unit.walking = !parked && saved.arrival == Arrival::Moving;
        }
        if let Some(mut transform) = world.get_mut::<Transform>(entity) {
            transform.translation.x = point.x;
            transform.translation.z = point.y;
            transform.rotation = ground_heading(direction);
        }
    }
}

#[derive(Component)]
struct ConvoyVisual;

#[derive(Component)]
struct VillagerVisual {
    coat: Handle<StandardMaterial>,
}

#[derive(Component)]
pub(super) struct MovingPart {
    wagon: Entity,
    rig: Entity,
    rest_y: f32,
    kind: Mechanism,
}

enum Mechanism {
    Leg(f32),
    Crown,
    Wheel,
}

const PATHS: [[Vec2; 4]; 2] = [
    [
        Vec2::new(-30.0, 34.2),
        Vec2::new(-30.0, 24.1),
        Vec2::new(-31.3, 21.9),
        Vec2::new(-35.0, 19.1),
    ],
    [
        Vec2::new(-30.0, 42.8),
        Vec2::new(-30.0, 24.1),
        Vec2::new(-28.7, 21.9),
        Vec2::new(-25.0, 19.1),
    ],
];

fn route_pose(route: &[Vec2; 4], mut distance: f32) -> (Vec2, Vec3, f32, bool) {
    let traveled = distance;
    let mut total = 0.0;
    for [a, b] in route.array_windows::<2>().copied() {
        let edge = b - a;
        let length = edge.length();
        if distance < length {
            return (
                a + edge * (distance / length),
                Vec3::new(edge.x, 0.0, edge.y),
                traveled,
                false,
            );
        }
        distance -= length;
        total += length;
    }
    let delta = route[3] - route[2];
    (route[3], Vec3::new(delta.x, 0.0, delta.y), total, true)
}

pub(super) fn stage_caravan(
    assets: Res<GameAssets>,
    (npcs, items): (Res<Npcs>, Res<Items>),
    models: Res<Assets<Gltf>>,
    gates: Query<&CrossingGate>,
    existing: Query<(), With<Caravan>>,
    journal: Res<QuestJournal>,
    spatial: SpatialQuery,
    players: Query<Entity, With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let Some(assets_crossing) = &assets.crossing else {
        return;
    };
    if !existing.is_empty() || !gates.single().is_ok_and(CrossingGate::open) {
        return;
    }
    let resolve = |handle| {
        models
            .get(handle)
            .expect("validated caravan models must remain loaded")
    };
    let wagon = resolve(&assets_crossing.wagon).scenes[0].clone();
    let vellik = resolve(&assets_crossing.vellik).scenes[0].clone();
    let character = resolve(&assets.character);
    let parked = journal.has_occurred(QuestAction::CaravanArrived);
    let filter = SpatialQueryFilter::from_excluded_entities(players.iter());
    let entity = commands
        .spawn((
            SessionEntity,
            Name::new("Crossing caravan"),
            Transform::default(),
            Visibility::default(),
            Caravan::new(
                if parked {
                    Arrival::Parked
                } else {
                    Arrival::Waiting
                },
                0.0,
            ),
        ))
        .with_children(|caravan| {
            for (index, route) in PATHS.iter().enumerate() {
                let (point, direction, distance, _) =
                    route_pose(route, if parked { f32::INFINITY } else { 0.0 });
                let unit =
                    Transform::from_translation(ground_pose(&spatial, &filter, point, STAGING_Y))
                        .with_rotation(ground_heading(direction));
                caravan
                    .spawn((
                        WagonUnit::new(index, distance, false),
                        unit,
                        Visibility::default(),
                    ))
                    .with_children(|unit| {
                        spawn_rig(
                            unit,
                            "Crossing wagon",
                            wagon.clone(),
                            Vec3::ZERO,
                            Vec3::new(3.16, 2.9, 3.8),
                            parked,
                            false,
                        );
                        spawn_rig(
                            unit,
                            "Vellik",
                            vellik.clone(),
                            Vec3::Z * VELLIK_LEAD_M,
                            VELLIK_COLLIDER_SIZE,
                            parked,
                            true,
                        );
                        unit.spawn((
                            Name::new("Crossing wagon lantern"),
                            Transform::from_xyz(0.0, 2.55, -2.1),
                            PointLight {
                                color: Color::srgb(1.0, 0.57, 0.27),
                                intensity: 11_000.0,
                                range: 9.0,
                                ..default()
                            },
                        ));
                        for villager in &VILLAGERS[index * 2..index * 2 + 2] {
                            spawn_villager(
                                (&npcs, &items),
                                unit,
                                villager,
                                character.scenes[0].clone(),
                                &mut meshes,
                                &mut materials,
                            );
                        }
                    });
            }
        })
        .id();
    crate::world::own_in_area(&mut commands, entity, Area::Surface);
}

fn spawn_rig(
    unit: &mut ChildSpawnerCommands,
    name: &'static str,
    model: Handle<WorldAsset>,
    at: Vec3,
    size: Vec3,
    parked: bool,
    tame_vellik: bool,
) {
    let body = CaravanBody { size, npc: None };
    let mut entity = unit.spawn((
        Name::new(name),
        Transform::from_translation(at),
        Visibility::default(),
        ConvoyVisual,
        WorldAssetRoot(model),
        crate::loading::PendingScene,
    ));
    if parked {
        enable_parked(&mut entity, &body);
    }
    if tame_vellik {
        entity.insert(TameVellik);
    }
    entity
        .insert(body)
        .observe(crate::loading::scene_ready)
        .observe(bind_moving_parts);
}

fn spawn_villager(
    (npcs, items): (&Npcs, &Items),
    unit: &mut ChildSpawnerCommands,
    villager: &Villager,
    model: Handle<WorldAsset>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let coat = materials.add(StandardMaterial {
        base_color: villager.color,
        perceptual_roughness: 0.91,
        ..default()
    });
    let kit_color = materials.add(StandardMaterial {
        base_color: Color::srgb(0.34, 0.24, 0.16),
        perceptual_roughness: 0.84,
        ..default()
    });
    let body = CaravanBody {
        size: VILLAGER_BODY_SIZE,
        npc: Some(villager.id),
    };
    let (ranks, inventory, equipment) = npcs.loadout(villager.id, items);
    let mut entity = unit.spawn((
        villager.id,
        ranks.actor_components(),
        inventory,
        equipment,
        WeaponStance::Holstered,
        WeaponAttack::default(),
        NpcGait::default(),
        StatusProfile::new(ActorKind::Npc, [ActorCapability::Movement]),
        ActorStatuses::default(),
        Name::new(villager.name),
        Transform::from_xyz(villager.side * 2.38, 0.0, -0.2)
            .with_scale(Vec3::splat(villager.scale)),
        Visibility::default(),
    ));
    entity.insert(body).with_children(|villager_root| {
        villager_root
            .spawn((
                Transform::default(),
                WorldAssetRoot(model),
                crate::loading::PendingScene,
                ActorVisual::Npc,
                VillagerVisual { coat },
            ))
            .observe(crate::loading::scene_ready)
            .observe(bind_villager)
            .observe(bind_actor_animation)
            .observe(bind_equipment_attachments);
        villager_root.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(villager.kit))),
            MeshMaterial3d(kit_color),
            Transform::from_xyz(0.0, 0.92, -0.22),
        ));
    });
}

fn enable_parked(entity: &mut EntityCommands, body: &CaravanBody) {
    entity.insert((RigidBody::Static, parked_collider(body.size)));
}

fn parked_collider(size: Vec3) -> Collider {
    Collider::compound(vec![(
        Vec3::Y * size.y * 0.5,
        Quat::IDENTITY,
        Collider::cuboid(size.x, size.y, size.z),
    )])
}

fn villager_collider(size: Vec3) -> Collider {
    const SOLE_CLEARANCE_M: f32 = 0.035;
    let radius = size.z * 0.5;
    // The rounded foot clears threshold ramps while the model stays grounded.
    Collider::compound(vec![(
        Vec3::Y * (size.y * 0.5 + SOLE_CLEARANCE_M),
        Quat::IDENTITY,
        Collider::capsule(radius, size.y - 2.0 * radius),
    )])
}

pub(super) fn move_caravan(
    mut caravan: Query<&mut Caravan>,
    mut wagons: Query<(&mut WagonUnit, &mut Transform)>,
    bodies: Query<(Entity, &CaravanBody)>,
    players: Query<(Entity, &Player, &Transform), Without<WagonUnit>>,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    mut journal: ResMut<QuestJournal>,
    mut commands: Commands,
) {
    let Ok(mut caravan) = caravan.single_mut() else {
        return;
    };
    let Ok((player_entity, player, player_at)) = players.single() else {
        return;
    };
    if caravan.is_parked() {
        return;
    }
    if caravan.arrival == Arrival::Waiting {
        if player.area != Area::Surface
            || player_at.translation.xz().distance(GATE_CENTER.xz()) > ARRIVAL_DISTANCE_M
        {
            return;
        }
        caravan.arrival = Arrival::Moving;
    }
    caravan.distance += CARAVAN_SPEED_MPS * time.delta_secs();
    let mut all_parked = true;
    let filter = SpatialQueryFilter::from_excluded_entities([player_entity]);
    for (mut unit, mut transform) in &mut wagons {
        let (point, direction, distance, parked) = route_pose(&PATHS[unit.index], caravan.distance);
        if unit.distance == distance && !unit.walking {
            continue;
        }
        unit.distance = distance;
        unit.walking = !parked;
        transform.translation = ground_pose(&spatial, &filter, point, transform.translation.y);
        transform.rotation = transform.rotation.slerp(
            ground_heading(direction),
            (time.delta_secs() * 5.0).min(1.0),
        );
        if parked {
            transform.rotation = ground_heading(direction);
        }
        all_parked &= parked;
    }
    if all_parked {
        for (entity, body) in &bodies {
            if body.npc.is_none() {
                enable_parked(&mut commands.entity(entity), body);
            }
        }
        caravan.arrival = Arrival::Parked;
        journal.record(QuestAction::CaravanArrived);
    }
}

/// Release each actor in its current world pose when the wagon party parks.
pub(super) fn settle_villagers(
    caravan: Query<&Caravan>,
    wagons: Query<&Transform, With<WagonUnit>>,
    mut members: Query<(
        Entity,
        &NpcId,
        &CaravanBody,
        &ChildOf,
        &Transform,
        &mut Health,
    )>,
    players: Query<Entity, With<Player>>,
    spatial: SpatialQuery,
    run: Res<RunSave>,
    mut commands: Commands,
) {
    if !caravan.single().is_ok_and(Caravan::is_parked) {
        return;
    }
    let checkpoint = run
        .checkpoint()
        .filter(|save| save.journal.has_occurred(QuestAction::CaravanArrived));
    let player = players.single().ok();
    for (entity, &id, body, parent, local, mut health) in &mut members {
        let Ok(wagon) = wagons.get(parent.parent()) else {
            continue;
        };
        let mut pose = wagon.mul_transform(*local);
        let residence = village::residence(id);
        let mut flee = FleeState::civilian();
        let mut entity = commands.entity(entity);
        entity
            .remove::<ChildOf>()
            .insert(settled_components(body.size));
        if let Some(checkpoint) = checkpoint {
            if let Some(saved) = checkpoint.caravan_speaker(id) {
                saved.restore(&mut pose, &mut health, &mut flee, &mut entity);
            }
            let home = residence.pose(pose, &spatial, player);
            if health.current() > 0.0 {
                if flee.can_talk() {
                    pose = home;
                }
                flee.set_residence(home.translation, residence.entrance);
            }
            entity.insert(village::speaker(id));
        } else {
            entity.insert((village::Homebound::new(residence), village::travel()));
        }
        if id == NpcId::Tovan {
            let mut merchant = tovan_merchant();
            if let Some(saved) = checkpoint.and_then(|save| save.merchant(merchant.id())) {
                merchant.apply_saved(saved);
            }
            entity.insert(merchant);
        }
        entity.insert((pose, flee));
    }
}

fn ground_pose(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    point: Vec2,
    fallback: f32,
) -> Vec3 {
    let probe = Vec3::new(point.x, SUPPORT_PROBE_Y, point.y);
    probe.with_y(
        walkable_height(spatial, filter, probe, SUPPORT_PROBE_RANGE_M, 0.0).unwrap_or(fallback),
    )
}

fn bind_moving_parts(
    ready: On<WorldInstanceReady>,
    visuals: Query<(), With<ConvoyVisual>>,
    parts: Query<(&Name, &Transform)>,
    parents: Query<&ChildOf>,
    wagons: Query<(), With<WagonUnit>>,
    hierarchy: Query<&Children>,
    mut commands: Commands,
) {
    if visuals.get(ready.entity).is_err() {
        return;
    }
    let Some(wagon) = parents
        .iter_ancestors(ready.entity)
        .find(|entity| wagons.contains(*entity))
    else {
        return;
    };
    for child in hierarchy.iter_descendants(ready.entity) {
        let Ok((name, transform)) = parts.get(child) else {
            continue;
        };
        let part = match name.as_str() {
            "Vellik Crown" => Mechanism::Crown,
            name if VELLIK_LEGS[0].contains(&name) => Mechanism::Leg(0.0),
            name if VELLIK_LEGS[1].contains(&name) => Mechanism::Leg(std::f32::consts::PI),
            name if name.starts_with(WAGON_WHEEL_PREFIX) => Mechanism::Wheel,
            _ => continue,
        };
        commands.entity(child).insert(MovingPart {
            wagon,
            rig: ready.entity,
            rest_y: transform.translation.y,
            kind: part,
        });
    }
}

fn bind_villager(
    ready: On<WorldInstanceReady>,
    costumes: Query<&VillagerVisual>,
    hierarchy: Query<&Children>,
    mut coats: Query<(&GltfMaterialName, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Ok(costume) = costumes.get(ready.entity) else {
        return;
    };
    for child in hierarchy.iter_descendants(ready.entity) {
        if let Ok((name, mut mat)) = coats.get_mut(child)
            && name.0 == "Woven basalt cloak"
        {
            mat.0 = costume.coat.clone();
        }
    }
}

pub(super) fn animate(
    wagons: Query<&WagonUnit>,
    players: Query<(&Player, Option<&crate::player::Petting>), Without<Dead>>,
    time: Res<Time>,
    mut parts: Query<(&MovingPart, &mut Transform)>,
    mut villagers: Query<(&ChildOf, &mut NpcGait), With<NpcId>>,
) {
    let player_state = players.single().ok();
    let on_surface = player_state.is_none_or(|(player, _)| player.area == Area::Surface);
    let active_pet = player_state
        .filter(|(player, _)| player.area == Area::Surface)
        .and_then(|(_, petting)| petting.and_then(crate::player::Petting::active_target_elapsed));
    for (part, mut transform) in &mut parts {
        let Ok(wagon) = wagons.get(part.wagon) else {
            continue;
        };
        if matches!(part.kind, Mechanism::Crown) && !on_surface {
            continue;
        }
        let (rotation, lift) = match part.kind {
            Mechanism::Leg(phase) if wagon.walking => {
                let stride = wagon.distance * 4.4 + phase;
                (stride.sin() * 0.27, stride.cos().max(0.0) * 0.12)
            }
            Mechanism::Leg(_) => (0.0, 0.0),
            Mechanism::Crown => {
                let sway =
                    (time.elapsed_secs() * 1.55).sin() * if wagon.walking { 0.135 } else { 0.052 };
                let lean = match active_pet {
                    Some((target, elapsed)) if target == part.rig => {
                        let weight = pet_crown_lean_weight(elapsed);
                        sway * (1.0 - weight) + PET_CROWN_LEAN_RAD * weight
                    }
                    _ => sway,
                };
                (lean, 0.0)
            }
            Mechanism::Wheel => (wagon.distance / 0.63, 0.0),
        };
        let next_rotation = Quat::from_rotation_x(rotation);
        if transform.rotation.angle_between(next_rotation) > PART_ROTATION_EPSILON_RAD {
            transform.rotation = next_rotation;
        }
        let next_y = part.rest_y + lift;
        if (transform.translation.y - next_y).abs() > PART_LIFT_EPSILON_M {
            transform.translation.y = next_y;
        }
    }
    for (parent, mut gait) in &mut villagers {
        if let Ok(wagon) = wagons.get(parent.parent()) {
            gait.set_if_neq(if wagon.walking {
                NpcGait::Walk(CARAVAN_SPEED_MPS)
            } else {
                NpcGait::Idle
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::PriceMultiplier,
        content::test_items,
        crafting::KnownRecipes,
        inventory::Inventory,
        quest::{CONTAIN_THE_HUSHCAPS, test_relay_journal},
        skills::SkillRanks,
        trading::{Scrip, ShopUnlocks},
    };

    #[test]
    fn auditor_post_gates_on_the_meeting_day() {
        assert_eq!(auditor_post_for(false, None, 0), AuditorPost::Offstage);
        assert_eq!(auditor_post_for(false, None, 9), AuditorPost::Offstage);
        assert_eq!(auditor_post_for(true, Some(3), 3), AuditorPost::Courtyard);
        assert_eq!(auditor_post_for(true, Some(3), 4), AuditorPost::Inn);
        assert_eq!(auditor_post_for(true, Some(3), 9), AuditorPost::Inn);
        assert_eq!(auditor_post_for(true, None, 9), AuditorPost::Courtyard);
    }

    #[test]
    fn tovan_buys_five_samples_unlocks_his_shop_and_never_stocks_mycelium() {
        let merchant = tovan_merchant();
        assert_eq!(merchant.stock_of(ItemKind::Mycelium), 0);
        assert!(merchant.stock_of(ItemKind::MethanePouch) > 0);
        assert!(merchant.stock_of(ItemKind::Scrap) > 0);
        assert!(merchant.stock_of(ItemKind::MethaneIce) > 0);

        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record(QuestAction::ReportedArchiveHushcap);
        journal.record(QuestAction::DefeatedFiveCavernHushcaps);
        assert!(!journal.is_complete(CONTAIN_THE_HUSHCAPS));
        assert!(journal.expects(QuestAction::ReportedCavernHushcaps));
        assert_eq!(journal.take_completion_xp(), 0);
        journal.record(QuestAction::ReportedCavernHushcaps);
        assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
        let contain_reward = journal
            .completion_reward(CONTAIN_THE_HUSHCAPS)
            .expect("contain reward");
        assert_eq!(journal.take_completion_xp(), contain_reward);
        assert_eq!(journal.status(TOVANS_MYCELIUM), None);

        journal.record(QuestAction::CaravanArrived);
        assert_eq!(journal.status(TOVANS_MYCELIUM), None);
        journal.record(QuestAction::AcceptedTovanMycelium);
        assert!(journal.expects(QuestAction::ShowedTovanMycelium));

        let items = test_items();
        let charm = PriceMultiplier::for_rank(50);
        let expected_payout = item_prices(items, ItemKind::Mycelium, charm)
            .expect("Mycelium is tradable")
            .sell
            * u64::from(MYCELIUM_GOAL);

        let mut world = World::new();
        world.insert_resource(journal);
        world.init_resource::<ShopUnlocks>();
        world.spawn(Player::default());
        world.resource_scope(|world: &mut World, journal: Mut<QuestJournal>| {
            world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
                let mut query =
                    world.query::<(&mut Inventory, &mut Scrip, &mut KnownRecipes, &SkillRanks)>();
                let (inventory, scrip, known_recipes, skills) = query
                    .single_mut(world)
                    .expect("the player must have inventory and scrip");
                let mut context = DialogueContextMut {
                    journal,
                    inventory,
                    scrip,
                    known_recipes,
                    items,
                    skills,
                    charm,
                    shop_unlocks,
                    can_trade: false,
                    guards_hostile: false,
                };

                assert!(
                    context
                        .inventory
                        .add(ItemKind::Mycelium, 4, crate::content::test_items())
                );
                assert_eq!(examine_samples(&mut context), SAMPLES_NEEDED);
                assert!(!context.journal.is_complete(TOVANS_MYCELIUM));
                assert!(!context.shop_unlocks.tovan);
                assert_eq!(context.scrip.get(), 0);

                assert!(
                    context
                        .inventory
                        .add(ItemKind::Mycelium, 1, crate::content::test_items())
                );
                assert_eq!(examine_samples(&mut context), SAMPLES_EXAMINED);
                assert_eq!(context.inventory.count(ItemKind::Mycelium), 0);
                assert_eq!(context.scrip.get(), expected_payout);
                assert!(context.shop_unlocks.tovan);
                assert!(context.journal.is_complete(TOVANS_MYCELIUM));
                assert_eq!(context.journal.take_completion_xp(), 60);

                assert_eq!(examine_samples(&mut context), SAMPLES_NEEDED);
                assert_eq!(context.journal.take_completion_xp(), 0);
                assert_eq!(context.scrip.get(), expected_payout);
            });
        });
    }

    fn with_handover_context(world: &mut World, run: impl FnOnce(&mut DialogueContextMut<'_>)) {
        world.resource_scope(|world: &mut World, journal: Mut<QuestJournal>| {
            world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
                world.resource_scope(|world: &mut World, items: Mut<Items>| {
                    let mut query =
                        world
                            .query::<(&mut Inventory, &mut Scrip, &mut KnownRecipes, &SkillRanks)>(
                            );
                    let (inventory, scrip, known_recipes, skills) = query
                        .single_mut(world)
                        .expect("the player carries the handover state");
                    let mut context = DialogueContextMut {
                        journal,
                        inventory,
                        scrip,
                        known_recipes,
                        items: &items,
                        skills,
                        charm: PriceMultiplier::default(),
                        shop_unlocks,
                        can_trade: false,
                        guards_hostile: false,
                    };
                    run(&mut context);
                });
            });
        });
    }

    #[test]
    fn handover_issues_the_cellar_key_once_without_completing_anything() {
        let mut world = World::new();
        world.insert_resource(crate::content::test_items().clone());
        world.insert_resource(crate::quest::test_journal());
        world.init_resource::<ShopUnlocks>();
        world.spawn(Player::default());
        with_handover_context(&mut world, |context| {
            // A bag that cannot accept the key refuses the handover
            // without issuing it or recording anything.
            context.inventory.next_key = u32::MAX;
            assert!(!handover_cellar_key(context));
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 0);
            assert!(!cellar_key_issued(&context.journal));
            context.inventory.next_key = 1;

            assert!(handover_cellar_key(context));
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 1);
            assert!(cellar_key_issued(&context.journal));
            assert_eq!(
                context.journal.take_completion_xp(),
                0,
                "key ownership alone completes no quest"
            );

            assert!(!handover_cellar_key(context), "repeated requests refuse");
            assert_eq!(
                context.inventory.count(ItemKind::CellarKey),
                1,
                "a repeated request retains the issued key"
            );
        });
    }

    #[test]
    fn unsuccessful_handover_cannot_cost_a_carried_cellar_key() {
        let mut world = World::new();
        world.insert_resource(crate::content::test_items().clone());
        world.insert_resource(crate::quest::test_journal());
        world.init_resource::<ShopUnlocks>();
        world.spawn(Player::default());
        with_handover_context(&mut world, |context| {
            assert!(
                context
                    .inventory
                    .add(ItemKind::CellarKey, 1, crate::content::test_items())
            );
            assert!(!handover_cellar_key(context));
            assert_eq!(
                context.inventory.count(ItemKind::CellarKey),
                1,
                "the refused handover leaves the carried key in the bag"
            );
        });
    }

    fn keeper_death_loot(issued: bool, keep_scrap: bool) -> (Vec<Pickup>, bool) {
        let mut journal = crate::quest::test_journal();
        if issued {
            journal.record(QuestAction::ReceivedCellarKey);
        }
        let mut app = crate::enemy::tests::test_app_builder();
        app.insert_resource(journal)
            .add_message::<ActorDefeated>()
            .add_systems(Update, resolve_innkeeper_corpse_loot);
        app.finish();
        app.cleanup();
        let items = crate::content::test_items();
        let (_, mut inventory, _) = crate::content::test_npcs().loadout(NpcId::Innkeeper, items);
        if keep_scrap {
            assert!(inventory.add(ItemKind::Scrap, 2, items));
        }
        let keeper = app
            .world_mut()
            .spawn((
                NpcId::Innkeeper,
                inventory,
                CorpseLoot {
                    stacks: Vec::new(),
                    area: Area::Surface,
                },
            ))
            .id();
        app.world_mut().write_message(ActorDefeated(keeper));
        app.update();
        let loot = app
            .world()
            .get::<CorpseLoot>(keeper)
            .expect("keeper corpse")
            .stacks
            .clone();
        let faded = app.world().get::<LootedCorpseFade>(keeper).is_some();
        (loot, faded)
    }

    #[test]
    fn keeper_corpse_carries_the_key_until_it_is_issued() {
        let key = Pickup {
            item: ItemKind::CellarKey,
            quantity: 1,
        };
        let scrap = Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        };
        let (loot, faded) = keeper_death_loot(false, true);
        assert_eq!(
            loot,
            [key, scrap],
            "the unissued key and every other possession reach the corpse"
        );
        assert!(!faded, "a corpse with loot does not start fading");

        let (loot, faded) = keeper_death_loot(true, true);
        assert_eq!(
            loot,
            [scrap],
            "an issued key never duplicates into the corpse, others remain"
        );
        assert!(!faded);

        let (loot, faded) = keeper_death_loot(true, false);
        assert!(loot.is_empty(), "nothing remains to loot");
        assert!(faded, "an empty corpse starts the looted fade");
    }

    fn inn_context_ref<'a>(context: &'a DialogueContextMut<'a>) -> DialogueContextRef<'a> {
        DialogueContextRef {
            journal: &context.journal,
            inventory: &context.inventory,
            skills: context.skills,
            can_trade: false,
            guards_hostile: context.guards_hostile,
        }
    }

    #[test]
    fn keeper_briefing_can_be_refused_then_acceptance_hands_over_the_key_once() {
        let mut world = World::new();
        world.insert_resource(crate::content::test_items().clone());
        world.insert_resource(crate::quest::test_journal());
        world.init_resource::<ShopUnlocks>();
        world.spawn(Player::default());
        with_handover_context(&mut world, |context| {
            assert!(can_ask_infestation(&inn_context_ref(context)));
            assert!(!can_accept_infestation(&inn_context_ref(context)));
            assert!(!can_report_infestation(&inn_context_ref(context)));

            // Hearing the briefing starts nothing: leaving here is the
            // refusal, and the offer stays open for a later visit.
            assert_eq!(ask_about_infestation(context), INFESTATION_BRIEFED);
            assert_eq!(context.journal.status(INN_INFESTATION), None);
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 0);
            assert!(!can_ask_infestation(&inn_context_ref(context)));
            assert!(can_accept_infestation(&inn_context_ref(context)));
            assert_eq!(context.journal.take_completion_xp(), 0);

            // A full pack cannot take the key, so acceptance waits
            // rather than starting a job with no way below.
            context.inventory.next_key = u32::MAX;
            assert_eq!(accept_infestation(context), INFESTATION_KEY_BAG_FULL);
            assert_eq!(context.journal.status(INN_INFESTATION), None);
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 0);
            assert!(can_accept_infestation(&inn_context_ref(context)));
            context.inventory.next_key = 1;

            assert_eq!(accept_infestation(context), INFESTATION_ACCEPTED);
            assert_eq!(
                context.journal.status(INN_INFESTATION),
                Some(QuestStatus::Active)
            );
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 1);
            assert!(cellar_key_issued(&context.journal));
            assert!(!can_accept_infestation(&inn_context_ref(context)));
            assert!(can_report_infestation(&inn_context_ref(context)));
            assert_eq!(context.journal.take_completion_xp(), 0);

            // Repeated dialogue issues no second key and pays nothing.
            assert_eq!(accept_infestation(context), INFESTATION_ACCEPTED);
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 1);
            assert_eq!(context.journal.take_completion_xp(), 0);
            assert!(!handover_cellar_key(context));
            assert_eq!(context.inventory.count(ItemKind::CellarKey), 1);
        });
    }

    #[test]
    fn keeper_report_stays_directions_until_the_clear_then_completes_once() {
        let mut world = World::new();
        world.insert_resource(crate::content::test_items().clone());
        world.insert_resource(crate::quest::test_journal());
        world.init_resource::<ShopUnlocks>();
        world.spawn(Player::default());
        let roster = crate::content::test_placements()
            .inn_infestation_roster()
            .expect("shipped inn infestation roster");
        with_handover_context(&mut world, |context| {
            context.journal.record(QuestAction::AcceptedInnInfestation);
            assert!(can_report_infestation(&inn_context_ref(context)));

            // An incomplete report only redirects the player; the
            // storeroom comes first, then the rest of the cellar.
            assert_eq!(report_infestation(context), INFESTATION_STILL_STOREROOM);
            assert!(!context.journal.is_complete(INN_INFESTATION));
            context
                .journal
                .credit_inn_defeat(roster.storeroom(), &roster);
            assert_eq!(report_infestation(context), INFESTATION_STILL_CELLAR);
            assert!(!context.journal.is_complete(INN_INFESTATION));
            assert_eq!(context.journal.take_completion_xp(), 0);

            for id in roster.cellar().iter().copied() {
                context.journal.credit_inn_defeat(id, &roster);
            }
            assert_eq!(report_infestation(context), INFESTATION_REPORTED);
            assert!(context.journal.is_complete(INN_INFESTATION));
            let reward = context
                .journal
                .completion_reward(INN_INFESTATION)
                .expect("inn infestation reward");
            assert_eq!(context.journal.take_completion_xp(), reward);

            // The report choice closes with the quest; a repeated
            // conversation grants no second reward.
            assert!(!can_report_infestation(&inn_context_ref(context)));
            assert_ne!(report_infestation(context), INFESTATION_REPORTED);
            assert_eq!(context.journal.take_completion_xp(), 0);
        });
    }

    #[test]
    fn inn_defeat_system_credits_only_new_distinct_roster_encounters() {
        use bevy::ecs::system::RunSystemOnce;

        let roster = crate::content::test_placements()
            .inn_infestation_roster()
            .expect("shipped inn infestation roster");
        let mut world = World::new();
        world.init_resource::<Messages<ActorDefeated>>();
        world.insert_resource(crate::quest::test_journal());
        world.insert_resource(crate::content::test_placements().clone());
        for id in [
            roster.storeroom(),
            ContentId::new("near_trail_worm"),
            roster.storeroom(),
            *roster.cellar().first().expect("cellar roster"),
        ] {
            let entity = world.spawn(EncounterId::Added(id)).id();
            world.write_message(ActorDefeated(entity));
        }
        world
            .run_system_once(record_inn_defeats)
            .expect("read inn defeats");
        let journal = world.resource::<QuestJournal>();
        assert_eq!(journal.inn_defeat_count(), 2);
        assert!(journal.has_occurred(QuestAction::DefeatedInnStoreroomRoach));
        assert!(!journal.has_occurred(QuestAction::ClearedInnCellarRoaches));
    }

    #[test]
    fn pet_crown_lean_weight_stays_zero_before_contact_and_returns_to_idle() {
        let pet = crate::player::PET_VELLIK;
        assert_eq!(pet_crown_lean_weight(0.0), 0.0);
        assert_eq!(pet_crown_lean_weight(pet.stroke_start_s - 0.001), 0.0);
        assert_eq!(pet_crown_lean_weight(pet.stroke_start_s), 0.0);

        let ease_mid = pet.stroke_start_s + PET_CROWN_EASE_IN_S * 0.5;
        let ease_weight = pet_crown_lean_weight(ease_mid);
        assert!(ease_weight > 0.0 && ease_weight < 1.0);

        let stroke_mid = (pet.stroke_start_s + PET_CROWN_EASE_IN_S).min(pet.stroke_end_s);
        assert_eq!(pet_crown_lean_weight(stroke_mid), 1.0);
        assert_eq!(pet_crown_lean_weight(pet.stroke_end_s), 1.0);

        let withdraw_mid = (pet.stroke_end_s + pet.recovery_end_s) * 0.5;
        let withdraw_weight = pet_crown_lean_weight(withdraw_mid);
        assert!(withdraw_weight > 0.0 && withdraw_weight < 1.0);

        assert_eq!(pet_crown_lean_weight(pet.recovery_end_s), 0.0);
        assert_eq!(pet_crown_lean_weight(pet.recovery_end_s + 1.0), 0.0);
    }
}
