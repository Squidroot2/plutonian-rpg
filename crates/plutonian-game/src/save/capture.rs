use super::*;
use std::borrow::Cow;

pub(super) type EncounterToSave = (
    &'static EncounterId,
    &'static Transform,
    &'static CorpseLoot,
    &'static ExperienceReward,
    &'static EncounterClass,
    Has<Dead>,
);

pub(super) type ResidentNpcToSave = (
    &'static NpcId,
    &'static Transform,
    &'static FleeState,
    Has<Dead>,
    Option<&'static CorpseLoot>,
);

/// The collected pickup IDs the checkpoint keeps: renewing pickups whose
/// own cooldown ends after this sleep return in the live world right
/// after this snapshot, so the checkpoint must not remember them as
/// gathered. Encounter renewal plays no part here.
pub(super) fn collected_pickups_after_renewal(
    collected: &CollectedPickups,
    due_pickups: &[ContentId],
) -> BTreeSet<ContentId> {
    let mut ids = collected.0.clone();
    for id in due_pickups {
        ids.remove(id);
    }
    ids
}

/// Project every resident encounter, persistent NPC, and Nemi into the
/// actor builder. Call after projecting absent Areas so resident state
/// supersedes any earlier record for the same ID.
pub(super) fn project_resident_actors(
    builder: &mut ActorCheckpointBuilder,
    npcs: &Npcs,
    encounters: &Query<EncounterToSave>,
    caravan: &Query<ResidentNpcToSave, (Without<Nemi>, Without<Player>)>,
    nemi: Option<(&Transform, &FleeState, &ExperienceReward, bool)>,
    due: &[AreaId],
) {
    for (&id, transform, loot, reward, class, dead) in encounters.iter() {
        builder.project_encounter(
            EncounterInput {
                id,
                actor: SavedActor::capture(transform, dead),
                area: loot.area,
                class: *class,
                loot: Some(LootRef::Live(loot)),
                player_contributed: reward.player_contributed,
            },
            due,
        );
    }
    for (&id, pose, flee, dead, loot) in caravan.iter() {
        builder.project_npc(
            NpcInput {
                id,
                actor: SavedActor::capture(pose, dead),
                flee: Cow::Owned(flee.snapshot()),
                loot: loot.map(LootRef::Live),
                player_contributed: false,
            },
            npcs,
        );
    }
    if let Some((pose, flee, reward, dead)) = nemi {
        builder.project_npc(
            NpcInput {
                id: NpcId::Nemi,
                actor: SavedActor::capture(pose, dead),
                flee: Cow::Owned(flee.snapshot()),
                loot: None,
                player_contributed: reward.player_contributed,
            },
            npcs,
        );
    }
}
