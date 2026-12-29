use super::*;

pub(super) type EncounterToSave = (
    &'static EncounterId,
    &'static Transform,
    &'static CorpseLoot,
    &'static ExperienceReward,
    &'static EncounterClass,
    Has<Dead>,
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

pub(super) fn capture_encounters(
    encounters: &Query<EncounterToSave>,
    due: &[AreaId],
) -> BTreeMap<EncounterId, SavedEncounter> {
    encounters
        .iter()
        .filter(|(_, _, loot, _, class, _)| {
            // A due area replaces its disposable bodies, so saving them would
            // resurrect dead populations on load. Individuals always persist.
            !(class.is_disposable() && due.contains(&loot.area))
        })
        .map(|(&id, transform, _, _, _, dead)| {
            (
                id,
                SavedEncounter {
                    actor: SavedActor::capture(transform, dead),
                },
            )
        })
        .collect()
}

/// Record remaining corpse contents for dead consequential corpses only;
/// live actors carry no loot and dead disposables save none. Keys are
/// intersected with the already-captured encounters so a corpse in an
/// area due for renewal can never outlive its encounter entry.
pub(super) fn capture_corpse_loot(
    encounters: &Query<EncounterToSave>,
    captured: &BTreeMap<EncounterId, SavedEncounter>,
) -> BTreeMap<EncounterId, SavedCorpseLoot> {
    encounters
        .iter()
        .filter_map(|(&id, _, loot, _, class, dead)| {
            if captured.contains_key(&id) && dead && class.is_consequential() && !loot.is_empty() {
                Some((
                    id,
                    SavedCorpseLoot {
                        stacks: loot.stacks.clone(),
                        scrip: loot.scrip,
                    },
                ))
            } else {
                None
            }
        })
        .collect()
}

pub(super) fn capture_experience(
    player: Experience,
    nemi: Option<(bool, &ExperienceReward)>,
    encounters: &Query<EncounterToSave>,
) -> SavedExperience {
    SavedExperience {
        player,
        npc_contributions: nemi
            .is_some_and(|(dead, reward)| !dead && reward.player_contributed)
            .then_some(NpcId::Nemi)
            .into_iter()
            .collect(),
        encounter_contributions: encounters
            .iter()
            .filter(|(_, _, _, reward, class, dead)| {
                class.is_consequential() && !dead && reward.player_contributed
            })
            .map(|(&id, ..)| id)
            .collect(),
    }
}

pub(super) fn capture_npcs(
    npcs: &Npcs,
    caravan: &Query<
        (
            &NpcId,
            &Transform,
            &FleeState,
            Has<Dead>,
            Option<&CorpseLoot>,
        ),
        (Without<Nemi>, Without<Player>),
    >,
    nemi: Option<(&Transform, &FleeState, bool)>,
) -> BTreeMap<NpcId, SavedNpc> {
    caravan
        .iter()
        .filter(|(id, ..)| npcs.persists_in_checkpoint(**id))
        .map(|(&id, pose, flee, dead, loot)| {
            (
                id,
                SavedNpc {
                    actor: SavedActor::capture(pose, dead),
                    flee: flee.snapshot(),
                    // Only a dead NPC's remaining contents persist; a living
                    // NPC's possessions rebuild from its authored loadout.
                    corpse_loot: match loot {
                        Some(loot) if dead && !loot.is_empty() => SavedCorpseLoot {
                            stacks: loot.stacks.clone(),
                            scrip: loot.scrip,
                        },
                        _ => SavedCorpseLoot::default(),
                    },
                },
            )
        })
        .chain(nemi.map(|(pose, flee, dead)| {
            (
                NpcId::Nemi,
                SavedNpc {
                    actor: SavedActor::capture(pose, dead),
                    flee: flee.snapshot(),
                    corpse_loot: SavedCorpseLoot::default(),
                },
            )
        }))
        .collect()
}
