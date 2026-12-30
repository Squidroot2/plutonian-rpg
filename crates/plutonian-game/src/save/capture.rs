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
