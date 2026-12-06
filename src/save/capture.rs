use super::*;

pub(super) type EncounterToSave = (
    &'static EncounterId,
    &'static Transform,
    &'static Health,
    &'static CorpseLoot,
    &'static ExperienceReward,
    &'static EncounterClass,
    Has<Dead>,
);

/// The collected pickup IDs the checkpoint keeps: pickups that renew with an
/// area due for renewal return in the live world right after this snapshot,
/// so the checkpoint must not remember them as gathered.
pub(super) fn collected_pickups_after_renewal(
    collected: &CollectedPickups,
    placements: &Placements,
    due: &[Area],
) -> BTreeSet<ContentId> {
    let mut ids = collected.0.clone();
    for area in due {
        for entry in placements.renewing_pickups(*area) {
            ids.remove(&entry.id);
        }
    }
    ids
}

pub(super) fn capture_encounters(
    encounters: &Query<EncounterToSave>,
    due: &[Area],
) -> BTreeMap<EncounterId, SavedEncounter> {
    encounters
        .iter()
        .filter(|(_, _, _, loot, _, class, _)| {
            // A due area replaces its disposable bodies, so saving them would
            // resurrect dead populations on load. Individuals always persist.
            !(class.is_disposable() && due.contains(&loot.area))
        })
        .map(|(&id, transform, health, _, _, _, dead)| {
            (
                id,
                SavedEncounter {
                    actor: SavedActor::capture_after_sleep(transform, health, dead),
                },
            )
        })
        .collect()
}

/// Record remaining corpse stacks for dead consequential corpses only;
/// live actors carry no loot and dead disposables save none. Keys are
/// intersected with the already-captured encounters so a corpse in an
/// area due for renewal can never outlive its encounter entry.
pub(super) fn capture_corpse_loot(
    encounters: &Query<EncounterToSave>,
    captured: &BTreeMap<EncounterId, SavedEncounter>,
) -> BTreeMap<EncounterId, Vec<Pickup>> {
    encounters
        .iter()
        .filter_map(|(&id, _, _, loot, _, class, dead)| {
            if captured.contains_key(&id) && dead && class.is_consequential() && !loot.is_empty() {
                Some((id, loot.stacks.clone()))
            } else {
                None
            }
        })
        .collect()
}

pub(super) fn capture_experience(
    player: Experience,
    nemi_dead: bool,
    nemi_reward: &ExperienceReward,
    encounters: &Query<EncounterToSave>,
) -> SavedExperience {
    SavedExperience {
        player,
        npc_contributions: (!nemi_dead && nemi_reward.player_contributed)
            .then_some(NpcId::Nemi)
            .into_iter()
            .collect(),
        encounter_contributions: encounters
            .iter()
            .filter(|(_, _, _, _, reward, class, dead)| {
                class.is_consequential() && !dead && reward.player_contributed
            })
            .map(|(&id, ..)| id)
            .collect(),
    }
}

pub(super) fn capture_npcs(
    caravan: &Query<
        (&NpcId, &Transform, &Health, &FleeState, Has<Dead>),
        (Without<Nemi>, Without<Player>),
    >,
    (nemi_pose, nemi_health, nemi_flee, nemi_dead): (&Transform, &Health, &FleeState, bool),
) -> BTreeMap<NpcId, SavedNpc> {
    caravan
        .iter()
        .chain(std::iter::once((
            &NpcId::Nemi,
            nemi_pose,
            nemi_health,
            nemi_flee,
            nemi_dead,
        )))
        .map(|(&id, pose, health, flee, dead)| {
            (
                id,
                SavedNpc {
                    actor: SavedActor::capture_after_sleep(pose, health, dead),
                    flee: flee.snapshot(),
                },
            )
        })
        .collect()
}
