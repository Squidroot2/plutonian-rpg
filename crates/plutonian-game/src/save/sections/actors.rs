use crate::{
    content::{AreaId, ContentId, NpcId, Npcs, Placements},
    enemy::EncounterClass,
    experience::Experience,
    guard::GuardPost,
    interaction::CorpseLoot,
    inventory::ItemKind,
    level::Level,
    npc_flight::SavedFleeState,
    save::{
        EncounterId, SavedActor, SavedCorpseLoot, SavedEncounter, SavedExperience, SavedNpc,
        content_ids::{parse_item, string_item},
        invalid_save,
    },
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    convert::Infallible,
    io,
};
use strum::VariantArray;

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(in crate::save) struct StoredActors {
    pub(in crate::save) encounters: BTreeMap<String, SavedEncounter>,
    pub(in crate::save) corpse_loot: BTreeMap<String, SavedCorpseLoot<String>>,
    pub(in crate::save) npcs: BTreeMap<String, SavedNpc<String>>,
    pub(in crate::save) experience: SavedExperience<String, String>,
}

/// Typed checkpoint state for encounters, sparse encounter corpse loot,
/// persistent NPCs, and experience contributions.
#[derive(Clone, Default)]
pub(in crate::save) struct ActorCheckpoint {
    pub(in crate::save) encounters: BTreeMap<EncounterId, SavedEncounter>,
    /// Remaining corpse contents, keyed by encounter id. Only dead
    /// consequential corpses with unlooted stacks or scrip are recorded
    /// here; live actors carry no loot and dead disposables save none.
    pub(in crate::save) corpse_loot: BTreeMap<EncounterId, SavedCorpseLoot>,
    pub(in crate::save) npcs: BTreeMap<NpcId, SavedNpc>,
    pub(in crate::save) experience: SavedExperience,
}

/// Borrowed remaining corpse contents from either a live component or a
/// saved absent record.
#[derive(Clone, Copy)]
pub(in crate::save) enum LootRef<'a> {
    Live(&'a CorpseLoot),
    Saved(&'a SavedCorpseLoot),
}

impl LootRef<'_> {
    fn is_empty(self) -> bool {
        match self {
            Self::Live(loot) => loot.is_empty(),
            Self::Saved(loot) => loot.is_empty(),
        }
    }

    fn to_saved(self) -> SavedCorpseLoot {
        match self {
            Self::Live(loot) => SavedCorpseLoot::from_live(loot),
            Self::Saved(loot) => loot.clone(),
        }
    }
}

pub(in crate::save) struct EncounterInput<'a> {
    pub(in crate::save) id: EncounterId,
    pub(in crate::save) actor: SavedActor,
    pub(in crate::save) area: AreaId,
    pub(in crate::save) class: EncounterClass,
    pub(in crate::save) loot: Option<LootRef<'a>>,
    pub(in crate::save) player_contributed: bool,
}

pub(in crate::save) struct NpcInput<'a> {
    pub(in crate::save) id: NpcId,
    pub(in crate::save) actor: SavedActor,
    pub(in crate::save) flee: Cow<'a, SavedFleeState>,
    pub(in crate::save) loot: Option<LootRef<'a>>,
    pub(in crate::save) player_contributed: bool,
}

/// Projects absent and resident actors into one [`ActorCheckpoint`].
///
/// Callers visit absent sources first and resident sources second. Every
/// projection replaces any earlier record for that ID, including clearing
/// stale loot, pending contribution, or an omitted encounter entry.
pub(in crate::save) struct ActorCheckpointBuilder {
    actors: ActorCheckpoint,
}

impl ActorCheckpointBuilder {
    pub(in crate::save) fn project_encounter(&mut self, input: EncounterInput<'_>, due: &[AreaId]) {
        let id = input.id;
        // Clear any prior record for this ID first so a resident result
        // (including an empty or omitted one) supersedes absent state.
        self.actors.encounters.remove(&id);
        self.actors.corpse_loot.remove(&id);
        self.actors.experience.encounter_contributions.remove(&id);

        // A due area replaces its disposable bodies, so saving them would
        // resurrect dead populations on load. Individuals always persist.
        if input.class.is_disposable() && due.contains(&input.area) {
            return;
        }
        let dead = input.actor.dead;
        self.actors
            .encounters
            .insert(id, SavedEncounter { actor: input.actor });
        if dead
            && input.class.is_consequential()
            && let Some(loot) = input.loot.filter(|loot| !loot.is_empty())
        {
            self.actors.corpse_loot.insert(id, loot.to_saved());
        }
        if !dead && input.class.is_consequential() && input.player_contributed {
            self.actors.experience.encounter_contributions.insert(id);
        }
    }

    pub(in crate::save) fn project_npc(&mut self, input: NpcInput<'_>, npcs: &Npcs) {
        let id = input.id;
        self.actors.npcs.remove(&id);
        self.actors.experience.npc_contributions.remove(&id);

        if !npcs.persists_in_checkpoint(id) {
            return;
        }
        let dead = input.actor.dead;
        // Only a dead non-Nemi NPC's remaining contents persist; living
        // NPCs rebuild possessions from their authored loadout and Nemi's
        // reward source carries no corpse loot.
        let corpse_loot = if id != NpcId::Nemi && dead {
            input
                .loot
                .filter(|loot| !loot.is_empty())
                .map_or_else(SavedCorpseLoot::default, LootRef::to_saved)
        } else {
            SavedCorpseLoot::default()
        };
        self.actors.npcs.insert(
            id,
            SavedNpc {
                actor: input.actor,
                flee: input.flee.into_owned(),
                corpse_loot,
            },
        );
        if id == NpcId::Nemi && !dead && input.player_contributed {
            self.actors.experience.npc_contributions.insert(id);
        }
    }

    pub(in crate::save) fn finish(self) -> ActorCheckpoint {
        self.actors
    }
}

fn string_encounter(id: EncounterId) -> String {
    id.key().as_str().to_owned()
}

fn parse_encounter(id: &str) -> io::Result<EncounterId> {
    ContentId::parse(id)
        .map(EncounterId::from_key)
        .map_err(invalid_save)
}

fn wire_corpse_loot(loot: &SavedCorpseLoot) -> SavedCorpseLoot<String> {
    let Ok(mapped) = loot.try_map_items(|&item| Ok::<_, Infallible>(string_item(item)));
    mapped
}

fn parse_corpse_loot(loot: SavedCorpseLoot<String>) -> io::Result<SavedCorpseLoot> {
    loot.try_map_items(|key| parse_item(key))
}

impl ActorCheckpoint {
    pub(in crate::save) fn builder(player_experience: Experience) -> ActorCheckpointBuilder {
        ActorCheckpointBuilder {
            actors: Self {
                experience: SavedExperience {
                    player: player_experience,
                    ..SavedExperience::default()
                },
                ..Self::default()
            },
        }
    }

    pub(in crate::save) fn to_stored(&self) -> StoredActors {
        StoredActors {
            encounters: self
                .encounters
                .iter()
                .map(|(&id, actor)| (string_encounter(id), actor.clone()))
                .collect(),
            corpse_loot: self
                .corpse_loot
                .iter()
                .map(|(&id, loot)| (string_encounter(id), wire_corpse_loot(loot)))
                .collect(),
            npcs: self
                .npcs
                .iter()
                .map(|(&id, npc)| {
                    (
                        id.key().to_owned(),
                        SavedNpc {
                            actor: npc.actor.clone(),
                            flee: npc.flee.clone(),
                            corpse_loot: wire_corpse_loot(&npc.corpse_loot),
                        },
                    )
                })
                .collect(),
            experience: SavedExperience {
                player: self.experience.player,
                npc_contributions: self
                    .experience
                    .npc_contributions
                    .iter()
                    .map(|id| id.key().to_owned())
                    .collect(),
                encounter_contributions: self
                    .experience
                    .encounter_contributions
                    .iter()
                    .copied()
                    .map(string_encounter)
                    .collect(),
            },
        }
    }

    pub(in crate::save) fn from_stored(stored: StoredActors) -> io::Result<Self> {
        let StoredActors {
            encounters,
            corpse_loot,
            npcs,
            experience,
        } = stored;
        Ok(Self {
            encounters: encounters
                .into_iter()
                .map(|(id, actor)| Ok((parse_encounter(&id)?, actor)))
                .collect::<io::Result<_>>()?,
            corpse_loot: corpse_loot
                .into_iter()
                .map(|(id, loot)| Ok((parse_encounter(&id)?, parse_corpse_loot(loot)?)))
                .collect::<io::Result<_>>()?,
            npcs: npcs
                .into_iter()
                .map(|(key, npc)| {
                    let id = NpcId::parse(&key).map_err(invalid_save)?;
                    let corpse_loot = parse_corpse_loot(npc.corpse_loot)?;
                    Ok((
                        id,
                        SavedNpc {
                            actor: npc.actor,
                            flee: npc.flee,
                            corpse_loot,
                        },
                    ))
                })
                .collect::<io::Result<_>>()?,
            experience: SavedExperience {
                player: experience.player,
                npc_contributions: experience
                    .npc_contributions
                    .into_iter()
                    .map(|id| NpcId::parse(&id).map_err(invalid_save))
                    .collect::<io::Result<_>>()?,
                encounter_contributions: experience
                    .encounter_contributions
                    .into_iter()
                    .map(|id| parse_encounter(&id))
                    .collect::<io::Result<_>>()?,
            },
        })
    }

    pub(in crate::save) fn is_valid(&self, player_level: Level, caravan_arrived: bool) -> bool {
        self.npcs.contains_key(&NpcId::Nemi)
            && (self.npcs.keys().all(|id| !NpcId::CARAVAN.contains(id)) || caravan_arrived)
            && self
                .npcs
                .values()
                .all(|actor| actor.actor.is_valid() && actor.flee.is_valid())
            && GuardPost::VARIANTS
                .iter()
                .all(|&post| self.encounters.contains_key(&EncounterId::Guard(post)))
            && self
                .encounters
                .values()
                .all(|encounter| encounter.actor.is_valid())
            && self.experience.player.is_valid(player_level)
            && self
                .experience
                .npc_contributions
                .iter()
                .all(|id| self.npcs.get(id).is_some_and(|npc| !npc.actor.dead))
            && self.experience.encounter_contributions.iter().all(|id| {
                // Structural decoding cannot see the placement catalog, so it
                // accepts any recorded encounter that is present and alive.
                // Catalog-aware loading prunes records for disposable placements.
                self.encounters
                    .get(id)
                    .is_some_and(|encounter| !encounter.actor.dead)
            })
            && self.npcs.iter().all(|(_, npc)| {
                // Living NPCs carry no corpse loot; dead ones may.
                // Which corpse may hold a uniquely transferable
                // item's copy is catalog custody (`apply_catalogs`);
                // the beacon core and lantern never ride corpses.
                (npc.actor.dead || npc.corpse_loot.is_empty())
                    && npc.corpse_loot.stacks.iter().all(|stack| {
                        stack.quantity > 0
                            && stack.item != ItemKind::BeaconCore
                            && stack.item != ItemKind::IlosLantern
                    })
            })
            && self.corpse_loot.iter().all(|(id, loot)| {
                // Structural decoding cannot see the placement catalog, so it
                // accepts any dead recorded encounter with contents. Loading
                // prunes records for disposable placements.
                !loot.is_empty()
                    && loot
                        .stacks
                        .iter()
                        .all(|stack| stack.quantity > 0 && !stack.item.is_unique_quest_item())
                    && self
                        .encounters
                        .get(id)
                        .is_some_and(|encounter| encounter.actor.dead)
            })
    }

    pub(in crate::save) fn validate_npcs(&self, npcs: &Npcs) -> Result<(), String> {
        if let Some(id) = self
            .npcs
            .keys()
            .chain(&self.experience.npc_contributions)
            .find(|&&id| !npcs.persists_in_checkpoint(id))
        {
            return Err(format!("Save references unknown persistent NPC {id}"));
        }
        Ok(())
    }

    pub(in crate::save) fn loot_items(&self) -> impl Iterator<Item = ItemKind> + '_ {
        self.corpse_loot
            .values()
            .flat_map(|loot| loot.stacks.iter())
            .chain(
                self.npcs
                    .values()
                    .flat_map(|npc| npc.corpse_loot.stacks.iter()),
            )
            .map(|stack| stack.item)
    }

    pub(in crate::save) fn validate_placements(&self, placements: &Placements) -> io::Result<()> {
        let classes: BTreeMap<_, _> = placements.encounter_classes().collect();
        for id in self.encounters.keys() {
            if !classes.contains_key(id) {
                return Err(invalid_save(format!("Unknown encounter ID {}", id.key())));
            }
        }
        // Loading prunes these records; the authoring tool rejects them instead of
        // silently dropping state the fixture asked to persist.
        for id in self.corpse_loot.keys() {
            if classes.get(id) != Some(&EncounterClass::Consequential) {
                return Err(invalid_save(format!(
                    "Corpse loot for non-consequential encounter {}",
                    id.key()
                )));
            }
        }
        for id in &self.experience.encounter_contributions {
            if classes.get(id) != Some(&EncounterClass::Consequential) {
                return Err(invalid_save(format!(
                    "XP contribution for non-consequential encounter {}",
                    id.key()
                )));
            }
        }
        Ok(())
    }

    pub(in crate::save) fn prune_placements(&mut self, placements: &Placements) {
        let classes: BTreeMap<_, _> = placements.encounter_classes().collect();
        self.encounters.retain(|id, _| classes.contains_key(id));
        self.corpse_loot.retain(|id, _| {
            classes.get(id) == Some(&EncounterClass::Consequential)
                && self
                    .encounters
                    .get(id)
                    .is_some_and(|encounter| encounter.actor.dead)
        });
        self.experience.encounter_contributions.retain(|id| {
            classes.get(id) == Some(&EncounterClass::Consequential)
                && self.encounters.contains_key(id)
        });
    }

    pub(in crate::save) fn dead_npcs(&self) -> impl Iterator<Item = NpcId> + '_ {
        self.npcs
            .iter()
            .filter(|(_, actor)| actor.actor.dead)
            .map(|(&id, _)| id)
    }

    pub(in crate::save) fn dead_guard_npcs(&self, placements: &Placements) -> Vec<NpcId> {
        let dead_posts: Vec<GuardPost> = self
            .encounters
            .iter()
            .filter(|(_, actor)| actor.actor.dead)
            .filter_map(|(&id, _)| match id {
                EncounterId::Guard(post) => Some(post),
                EncounterId::Added(_) => None,
            })
            .collect();
        placements
            .guard_posts()
            .filter(|entry| dead_posts.contains(&entry.post()))
            .map(|entry| entry.npc())
            .collect()
    }

    pub(in crate::save) fn dead_added_encounters(&self) -> BTreeSet<ContentId> {
        self.encounters
            .iter()
            .filter(|(_, actor)| actor.actor.dead)
            .filter_map(|(id, _)| match id {
                EncounterId::Added(content) => Some(*content),
                EncounterId::Guard(_) => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Dead,
        content::test_npcs,
        experience::ExperienceReward,
        inventory::Pickup,
        nemi::Nemi,
        npc_flight::FleeState,
        player::Player,
        save::{LiveAreaRecords, capture::project_resident_actors, capture_area_records},
    };
    use bevy::{ecs::system::RunSystemOnce, prelude::*};

    fn actor_pose(x: f32, dead: bool) -> SavedActor {
        SavedActor {
            position: [x, 1.0, 2.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            dead,
        }
    }

    fn scrap(quantity: u32, scrip: u64) -> SavedCorpseLoot {
        SavedCorpseLoot {
            stacks: if quantity > 0 {
                vec![Pickup {
                    item: ItemKind::Scrap,
                    quantity,
                }]
            } else {
                Vec::new()
            },
            scrip,
        }
    }

    fn assert_checkpoints_match(left: &ActorCheckpoint, right: &ActorCheckpoint, label: &str) {
        let encounter_view = |cp: &ActorCheckpoint| {
            cp.encounters
                .iter()
                .map(|(&id, e)| (id, e.actor.position, e.actor.rotation, e.actor.dead))
                .collect::<Vec<_>>()
        };
        let npc_view = |cp: &ActorCheckpoint| {
            cp.npcs
                .iter()
                .map(|(&id, n)| {
                    (
                        id,
                        n.actor.position,
                        n.actor.rotation,
                        n.actor.dead,
                        n.flee.clone(),
                        n.corpse_loot.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            encounter_view(left),
            encounter_view(right),
            "{label}: encounters"
        );
        assert_eq!(left.corpse_loot, right.corpse_loot, "{label}: corpse_loot");
        assert_eq!(npc_view(left), npc_view(right), "{label}: npcs");
        assert_eq!(
            left.experience.player, right.experience.player,
            "{label}: xp"
        );
        assert_eq!(
            left.experience.npc_contributions, right.experience.npc_contributions,
            "{label}: npc_contributions"
        );
        assert_eq!(
            left.experience.encounter_contributions, right.experience.encounter_contributions,
            "{label}: encounter_contributions"
        );
    }

    fn run_resident(
        world: &mut World,
        npcs: &Npcs,
        due: &[AreaId],
        xp: Experience,
    ) -> ActorCheckpoint {
        let npcs = npcs.clone();
        let due = due.to_vec();
        world
            .run_system_once(
                move |encounters: Query<crate::save::capture::EncounterToSave>,
                      caravan: Query<
                    crate::save::capture::ResidentNpcToSave,
                    (Without<Nemi>, Without<Player>),
                >,
                      nemi: Query<
                    (&Transform, &FleeState, &ExperienceReward, Has<Dead>),
                    With<Nemi>,
                >| {
                    let mut builder = ActorCheckpoint::builder(xp);
                    project_resident_actors(
                        &mut builder,
                        &npcs,
                        &encounters,
                        &caravan,
                        nemi.single().ok(),
                        &due,
                    );
                    builder.finish()
                },
            )
            .expect("project resident actors")
    }

    #[test]
    fn equivalent_resident_and_absent_inputs_produce_identical_checkpoints() {
        let npcs = test_npcs();
        assert_equivalent_encounters(&npcs);
        assert_equivalent_npcs(&npcs);
    }

    fn test_reward(contributed: bool) -> ExperienceReward {
        let mut reward = ExperienceReward::new(10);
        reward.player_contributed = contributed;
        reward
    }

    fn assert_equivalent_encounters(npcs: &Npcs) {
        let xp = Experience(75);
        let guard = EncounterId::Guard(GuardPost::West);
        let worm = EncounterId::Added(ContentId::new("near_trail_worm"));
        let encounter_cases = [
            (
                "living consequential with contribution",
                guard,
                EncounterClass::Consequential,
                false,
                scrap(2, 5),
                true,
                &[][..],
                true,
                None,
                true,
            ),
            (
                "dead consequential with stacks and scrip",
                guard,
                EncounterClass::Consequential,
                true,
                scrap(2, 15),
                true,
                &[AreaId::NivalisBasin][..],
                true,
                Some(scrap(2, 15)),
                false,
            ),
            (
                "dead consequential scrip-only",
                guard,
                EncounterClass::Consequential,
                true,
                scrap(0, 9),
                false,
                &[][..],
                true,
                Some(scrap(0, 9)),
                false,
            ),
            (
                "dead consequential partially taken",
                guard,
                EncounterClass::Consequential,
                true,
                scrap(1, 3),
                false,
                &[][..],
                true,
                Some(scrap(1, 3)),
                false,
            ),
            (
                "dead consequential empty loot",
                guard,
                EncounterClass::Consequential,
                true,
                scrap(0, 0),
                false,
                &[][..],
                true,
                None,
                false,
            ),
            (
                "not-yet-due disposable dead drops loot and credit",
                worm,
                EncounterClass::Disposable,
                true,
                scrap(2, 4),
                true,
                &[][..],
                true,
                None,
                false,
            ),
            (
                "due disposable is omitted",
                worm,
                EncounterClass::Disposable,
                true,
                scrap(2, 4),
                true,
                &[AreaId::NivalisBasin][..],
                false,
                None,
                false,
            ),
        ];
        for (label, id, class, dead, loot, contributed, due, kept, expect_loot, expect_credit) in
            encounter_cases
        {
            let mut world = World::new();
            world.insert_resource(npcs.clone());
            world.init_resource::<LiveAreaRecords>();
            let mut entity = world.spawn((
                id,
                class,
                Transform::from_xyz(3.0, 1.0, 2.0),
                crate::combat::Health::new(50.0),
                CorpseLoot {
                    stacks: loot.stacks,
                    scrip: loot.scrip,
                    area: AreaId::NivalisBasin,
                },
                test_reward(contributed),
            ));
            if dead {
                entity.insert(Dead);
            }
            let resident = run_resident(&mut world, npcs, due, xp);
            capture_area_records(&mut world, AreaId::NivalisBasin);
            let mut absent_builder = ActorCheckpoint::builder(xp);
            world.resource::<LiveAreaRecords>().project_absent_actors(
                &mut absent_builder,
                npcs,
                due,
            );
            let absent = absent_builder.finish();
            assert_checkpoints_match(&resident, &absent, label);
            assert_eq!(resident.encounters.contains_key(&id), kept, "{label}");
            assert_eq!(
                resident.corpse_loot.get(&id).cloned(),
                expect_loot,
                "{label}"
            );
            assert_eq!(
                resident.experience.encounter_contributions.contains(&id),
                expect_credit,
                "{label}"
            );
        }
    }

    fn assert_equivalent_npcs(npcs: &Npcs) {
        let xp = Experience(75);
        let guard_npc = npcs
            .ids()
            .find(|&id| !npcs.persists_in_checkpoint(id))
            .expect("shipped catalog includes a guard NPC");
        let npc_cases = [
            (
                "living Nemi retains contribution without loot",
                NpcId::Nemi,
                false,
                scrap(1, 2),
                true,
                true,
                SavedCorpseLoot::default(),
                true,
            ),
            (
                "dead Nemi drops contribution and loot",
                NpcId::Nemi,
                true,
                scrap(1, 2),
                true,
                true,
                SavedCorpseLoot::default(),
                false,
            ),
            (
                "dead innkeeper keeps corpse loot without contribution",
                NpcId::Innkeeper,
                true,
                scrap(1, 7),
                true,
                true,
                scrap(1, 7),
                false,
            ),
            (
                "living innkeeper drops stale loot and contribution",
                NpcId::Innkeeper,
                false,
                scrap(1, 7),
                true,
                true,
                SavedCorpseLoot::default(),
                false,
            ),
            (
                "guard NPC is omitted from NPC records",
                guard_npc,
                true,
                scrap(1, 1),
                true,
                false,
                SavedCorpseLoot::default(),
                false,
            ),
        ];
        for (label, id, dead, loot, contributed, kept, expect_loot, expect_credit) in npc_cases {
            let mut world = World::new();
            world.insert_resource(npcs.clone());
            world.init_resource::<LiveAreaRecords>();
            let mut entity = world.spawn((
                id,
                Transform::from_xyz(4.0, 1.0, 2.0),
                crate::combat::Health::new(50.0),
                FleeState::civilian(),
                CorpseLoot {
                    stacks: loot.stacks,
                    scrip: loot.scrip,
                    area: AreaId::NivalisBasin,
                },
                test_reward(contributed),
            ));
            if id == NpcId::Nemi {
                entity.insert(Nemi);
            }
            if dead {
                entity.insert(Dead);
            }
            let resident = run_resident(&mut world, npcs, &[], xp);
            capture_area_records(&mut world, AreaId::NivalisBasin);
            let mut absent_builder = ActorCheckpoint::builder(xp);
            world.resource::<LiveAreaRecords>().project_absent_actors(
                &mut absent_builder,
                npcs,
                &[],
            );
            let absent = absent_builder.finish();
            assert_checkpoints_match(&resident, &absent, label);
            assert_eq!(resident.npcs.contains_key(&id), kept, "{label}");
            if kept {
                assert_eq!(resident.npcs[&id].corpse_loot, expect_loot, "{label}");
            }
            assert_eq!(
                resident.experience.npc_contributions.contains(&id),
                expect_credit,
                "{label}"
            );
        }
    }

    #[test]
    fn resident_projection_completely_replaces_competing_absent_records() {
        let npcs = test_npcs();
        assert_encounter_replacements();
        assert_npc_replacements(&npcs);
    }

    fn assert_encounter_replacements() {
        let guard = EncounterId::Guard(GuardPost::West);
        let worm = EncounterId::Added(ContentId::new("near_trail_worm"));
        let encounter_cases = [
            (
                "living to dead empty clears stale credit",
                (
                    guard,
                    EncounterClass::Consequential,
                    false,
                    scrap(0, 0),
                    true,
                ),
                (
                    guard,
                    EncounterClass::Consequential,
                    true,
                    scrap(0, 0),
                    false,
                ),
                &[][..],
                (true, None, false),
            ),
            (
                "dead with loot to dead empty clears stale loot",
                (
                    guard,
                    EncounterClass::Consequential,
                    true,
                    scrap(2, 10),
                    false,
                ),
                (
                    guard,
                    EncounterClass::Consequential,
                    true,
                    scrap(0, 0),
                    false,
                ),
                &[][..],
                (true, None, false),
            ),
            (
                "dead with loot to living clears stale loot",
                (
                    guard,
                    EncounterClass::Consequential,
                    true,
                    scrap(2, 10),
                    false,
                ),
                (
                    guard,
                    EncounterClass::Consequential,
                    false,
                    scrap(0, 0),
                    false,
                ),
                &[][..],
                (true, None, false),
            ),
            (
                "due disposable resident removes earlier absent record",
                (
                    worm,
                    EncounterClass::Consequential,
                    true,
                    scrap(1, 5),
                    false,
                ),
                (worm, EncounterClass::Disposable, true, scrap(0, 0), false),
                &[AreaId::NivalisBasin][..],
                (false, None, false),
            ),
        ];
        for (label, abs, res, due, (kept, loot, credit)) in encounter_cases {
            let mut builder = ActorCheckpoint::builder(Experience(0));
            builder.project_encounter(
                EncounterInput {
                    id: abs.0,
                    actor: actor_pose(1.0, abs.2),
                    area: AreaId::NivalisBasin,
                    class: abs.1,
                    loot: Some(LootRef::Saved(&abs.3)),
                    player_contributed: abs.4,
                },
                due,
            );
            builder.project_encounter(
                EncounterInput {
                    id: res.0,
                    actor: actor_pose(9.0, res.2),
                    area: AreaId::NivalisBasin,
                    class: res.1,
                    loot: Some(LootRef::Saved(&res.3)),
                    player_contributed: res.4,
                },
                due,
            );
            let result = builder.finish();
            assert_eq!(result.encounters.contains_key(&res.0), kept, "{label}");
            if kept {
                assert_eq!(result.encounters[&res.0].actor.position[0], 9.0, "{label}");
            }
            assert_eq!(result.corpse_loot.get(&res.0).cloned(), loot, "{label}");
            assert_eq!(
                result.experience.encounter_contributions.contains(&res.0),
                credit,
                "{label}"
            );
        }
    }

    fn assert_npc_replacements(npcs: &Npcs) {
        let calm = FleeState::civilian().snapshot();
        let npc_cases = [
            (
                "Nemi alive with credit to dead clears credit",
                (NpcId::Nemi, false, scrap(0, 0), true),
                (NpcId::Nemi, true, scrap(0, 0), true),
                (SavedCorpseLoot::default(), false),
            ),
            (
                "Nemi alive with credit to alive without credit clears credit",
                (NpcId::Nemi, false, scrap(0, 0), true),
                (NpcId::Nemi, false, scrap(0, 0), false),
                (SavedCorpseLoot::default(), false),
            ),
            (
                "dead innkeeper with loot to living clears loot",
                (NpcId::Innkeeper, true, scrap(1, 8), false),
                (NpcId::Innkeeper, false, scrap(0, 0), false),
                (SavedCorpseLoot::default(), false),
            ),
            (
                "dead innkeeper with loot to empty dead clears loot",
                (NpcId::Innkeeper, true, scrap(1, 8), false),
                (NpcId::Innkeeper, true, scrap(0, 0), false),
                (SavedCorpseLoot::default(), false),
            ),
        ];
        for (label, abs, res, (expected_loot, expected_credit)) in npc_cases {
            let mut builder = ActorCheckpoint::builder(Experience(0));
            builder.project_npc(
                NpcInput {
                    id: abs.0,
                    actor: actor_pose(1.0, abs.1),
                    flee: Cow::Borrowed(&calm),
                    loot: Some(LootRef::Saved(&abs.2)),
                    player_contributed: abs.3,
                },
                npcs,
            );
            builder.project_npc(
                NpcInput {
                    id: res.0,
                    actor: actor_pose(9.0, res.1),
                    flee: Cow::Borrowed(&calm),
                    loot: Some(LootRef::Saved(&res.2)),
                    player_contributed: res.3,
                },
                npcs,
            );
            let result = builder.finish();
            assert_eq!(result.npcs[&res.0].actor.position[0], 9.0, "{label}");
            assert_eq!(result.npcs[&res.0].corpse_loot, expected_loot, "{label}");
            assert_eq!(
                result.experience.npc_contributions.contains(&res.0),
                expected_credit,
                "{label}"
            );
        }
    }
}
