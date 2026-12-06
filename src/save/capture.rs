use super::*;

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
    encounters: &Query<(
        &EncounterId,
        &Transform,
        &Health,
        &CorpseLoot,
        &ExperienceReward,
        &EncounterClass,
    )>,
    due: &[Area],
) -> BTreeMap<EncounterId, SavedEncounter> {
    encounters
        .iter()
        .filter(|(_, _, _, loot, _, class)| {
            // A due area replaces its disposable bodies, so saving them would
            // resurrect dead populations on load. Individuals always persist.
            !(class.is_disposable() && due.contains(&loot.area))
        })
        .map(|(&id, transform, health, ..)| {
            (
                id,
                SavedEncounter {
                    actor: SavedActor::capture(transform, health),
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
    encounters: &Query<(
        &EncounterId,
        &Transform,
        &Health,
        &CorpseLoot,
        &ExperienceReward,
        &EncounterClass,
    )>,
    captured: &BTreeMap<EncounterId, SavedEncounter>,
) -> BTreeMap<EncounterId, Vec<Pickup>> {
    encounters
        .iter()
        .filter_map(|(&id, _, health, loot, _, class)| {
            if captured.contains_key(&id)
                && health.current() <= 0.0
                && class.is_consequential()
                && !loot.is_empty()
            {
                Some((id, loot.stacks.clone()))
            } else {
                None
            }
        })
        .collect()
}

pub(super) fn capture_experience(
    player: Experience,
    nemi_health: &Health,
    nemi_reward: &ExperienceReward,
    encounters: &Query<(
        &EncounterId,
        &Transform,
        &Health,
        &CorpseLoot,
        &ExperienceReward,
        &EncounterClass,
    )>,
) -> SavedExperience {
    SavedExperience {
        player,
        npc_contributions: (nemi_health.current() > 0.0 && nemi_reward.player_contributed)
            .then_some(NpcId::Nemi)
            .into_iter()
            .collect(),
        encounter_contributions: encounters
            .iter()
            .filter(|(_, _, health, _, reward, class)| {
                class.is_consequential() && health.current() > 0.0 && reward.player_contributed
            })
            .map(|(&id, ..)| id)
            .collect(),
    }
}

pub(super) fn capture_npcs(
    caravan: &Query<(&NpcId, &Transform, &Health, &FleeState), (Without<Nemi>, Without<Player>)>,
    nemi_pose: &Transform,
    nemi_health: &Health,
    nemi_flee: &FleeState,
) -> BTreeMap<NpcId, SavedNpc> {
    caravan
        .iter()
        .map(|(&id, pose, health, flee)| {
            (
                id,
                SavedNpc {
                    actor: SavedActor::capture(pose, health),
                    flee: flee.snapshot(),
                },
            )
        })
        .chain(std::iter::once((
            NpcId::Nemi,
            SavedNpc {
                actor: SavedActor::capture(nemi_pose, nemi_health),
                flee: nemi_flee.snapshot(),
            },
        )))
        .collect()
}
