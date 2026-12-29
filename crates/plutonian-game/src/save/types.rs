use super::*;

#[derive(Component, Default)]
pub struct Bed;

#[derive(Component)]
#[require(Bed)]
pub struct CheckpointBed(pub ContentId);

/// The stable authored identity of the starting tent's checkpoint bed.
pub const STARTING_TENT_BED: ContentId = ContentId::new("starting_tent_bed");

/// The stable authored identity of the crossing inn's bed, a checkpoint
/// bed whose saves resolve to the guest room.
pub const CROSSING_INN_BED: ContentId = ContentId::new("crossing_inn_bed");

/// The stable authored identity of Clara Abbey's travelers' guest bed,
/// which is open from arrival and asks for no quest or favor.
pub const CLARA_ABBEY_BED: ContentId = ContentId::new("clara_abbey_bed");
/// The stable authored identity of the cot in the Trapper's camp,
/// open from arrival whether or not anyone is left alive there.
pub const TRAPPER_CAMP_BED: ContentId = ContentId::new("trapper_camp_bed");
/// The stable authored identity of the travelers' cot in Ilo's camp,
/// open from the start without any quest.
pub const ILO_CAMP_BED: ContentId = ContentId::new("ilo_camp_bed");

/// Test-only bed inside the Worm Nest, for checkpoint loading coverage
/// without exposing a new save point in the shipped world.
#[cfg(any(test, feature = "test-support"))]
pub const TEST_WORM_NEST_BED: ContentId = ContentId::new("test_worm_nest_bed");

/// Where a checkpoint bed returns the player: its Area and a safe,
/// grounded arrival pose near the bed, resolved from the bed's stable
/// identity rather than any position captured at save time.
#[derive(Clone, Copy)]
pub struct CheckpointOrigin {
    pub area: AreaId,
    pub arrival: Vec3,
}

/// Resolve a bed identity to its checkpoint origin.
/// Unknown identities have no origin, so saves naming one are unreadable.
pub fn checkpoint_origin(bed: ContentId) -> Option<CheckpointOrigin> {
    if bed == STARTING_TENT_BED {
        return Some(CheckpointOrigin {
            area: AreaId::NivalisBasin,
            arrival: crate::world::WorldLayout::Campaign.initial_spawn(),
        });
    }
    if bed == CROSSING_INN_BED {
        // Derive the arrival from the authored inn bed so the two move
        // together: the safe pose is just east of the bed.
        return Some(CheckpointOrigin {
            area: AreaId::NivalisBasin,
            arrival: crate::crossing::INN_BED + Vec3::new(0.9, 0.63, 0.0),
        });
    }
    if bed == CLARA_ABBEY_BED {
        return Some(CheckpointOrigin {
            area: AreaId::ClaraAbbey,
            arrival: crate::clara_abbey::guest_bed_arrival(),
        });
    }
    if bed == TRAPPER_CAMP_BED {
        return Some(CheckpointOrigin {
            area: AreaId::TrapperRidge,
            arrival: crate::trapper_ridge::camp_cot_arrival(),
        });
    }
    if bed == ILO_CAMP_BED {
        // Derive the arrival from the authored cot so the two move together:
        // the safe pose sits in the tent aisle just east of the cot.
        return Some(CheckpointOrigin {
            area: AreaId::NivalisBasin,
            arrival: crate::crossing::ILO_CAMP_BED_POS + Vec3::new(0.75, 0.58, 0.0),
        });
    }
    #[cfg(any(test, feature = "test-support"))]
    if bed == TEST_WORM_NEST_BED {
        return Some(CheckpointOrigin {
            area: AreaId::WormNest,
            arrival: crate::worm_nest::interior_landing_probe(),
        });
    }
    None
}

#[derive(Resource, Default)]
pub struct ActiveBed(pub Option<Entity>);

#[derive(Message)]
/// Request saving the current run at the bed identified by this entity.
///
/// The entity is the bed's runtime Bevy entity, not the player or save-slot
/// entity; the save system checks that it has the [`CheckpointBed`] component.
/// `allocation` is the confirmed outcome of the night's allocation step,
/// when the projected balance offered one; `None` is the direct no-points
/// path, which banks the whole projected balance. The save system
/// revalidates any allocation against its own fresh projection at commit.
pub struct SaveAtBed {
    pub bed: Entity,
    pub allocation: Option<ValidatedAllocation>,
}

#[allow(
    dead_code,
    reason = "constructed by tests and the headless harness; the game attaches an allocation"
)]
impl SaveAtBed {
    pub fn new(bed: Entity) -> Self {
        Self {
            bed,
            allocation: None,
        }
    }
}

#[derive(Message)]
/// Request plain Sleep at the identified bed, with the same optional
/// confirmed allocation as [`SaveAtBed`].
pub struct SleepWithoutSaving {
    pub bed: Entity,
    pub allocation: Option<ValidatedAllocation>,
}

#[allow(
    dead_code,
    reason = "constructed by tests and the headless harness; the game attaches an allocation"
)]
impl SleepWithoutSaving {
    pub fn new(bed: Entity) -> Self {
        Self {
            bed,
            allocation: None,
        }
    }
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BedSaveSet;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SleepEffectsSet;

/// The sleep fade, which sends the sleep and save requests
/// that [`BedSaveSet`] and [`SleepEffectsSet`] commit.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SleepFadeSet;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EncounterId {
    Guard(GuardPost),
    Added(ContentId),
}

impl EncounterId {
    pub fn key(self) -> ContentId {
        match self {
            Self::Guard(post) => post.key(),
            Self::Added(id) => id,
        }
    }

    pub(super) fn from_key(id: ContentId) -> Self {
        GuardPost::from_key(id).map_or(Self::Added(id), Self::Guard)
    }
}

#[derive(
    Clone,
    Debug,
    PartialEq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub struct SavedPickup<K = ItemKind> {
    pub stack: Pickup<K>,
    pub area: AreaId,
    pub(crate) position: [f32; 3],
}

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(super) struct SavedActor {
    pub(super) position: [f32; 3],
    pub(super) rotation: [f32; 4],
    pub(super) dead: bool,
}

impl SavedActor {
    pub(super) fn capture(transform: &Transform, dead: bool) -> Self {
        Self {
            position: transform.translation.to_array(),
            rotation: transform.rotation.to_array(),
            dead,
        }
    }

    pub(super) fn is_valid(&self) -> bool {
        Vec3::from_array(self.position).is_finite()
            && Quat::from_array(self.rotation).is_normalized()
    }

    pub(super) fn restore(
        &self,
        transform: &mut Transform,
        health: &mut Health,
        entity: &mut EntityCommands,
    ) {
        transform.translation = self.position.into();
        transform.rotation = Quat::from_array(self.rotation);
        if self.dead {
            health.set_current(0.0);
            entity.insert(Dead).remove::<Collider>();
        } else {
            health.restore();
        }
    }
}

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(super) struct SavedEncounter {
    pub(super) actor: SavedActor,
}

/// Remaining contents of one corpse: item stacks plus uncollected
/// scrip. Empty only when both are gone, mirroring `CorpseLoot`.
#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct SavedCorpseLoot<I = ItemKind> {
    pub(super) stacks: Vec<Pickup<I>>,
    pub(super) scrip: u64,
}

impl<I> Default for SavedCorpseLoot<I> {
    fn default() -> Self {
        Self {
            stacks: Vec::new(),
            scrip: 0,
        }
    }
}

impl<I> SavedCorpseLoot<I> {
    pub(super) fn is_empty(&self) -> bool {
        self.stacks.is_empty() && self.scrip == 0
    }

    pub(super) fn clear(&mut self) {
        self.stacks.clear();
        self.scrip = 0;
    }

    pub(super) fn try_map_items<T, E>(
        &self,
        mut map: impl FnMut(&I) -> Result<T, E>,
    ) -> Result<SavedCorpseLoot<T>, E> {
        Ok(SavedCorpseLoot {
            stacks: self
                .stacks
                .iter()
                .map(|stack| {
                    Ok(Pickup {
                        item: map(&stack.item)?,
                        quantity: stack.quantity,
                    })
                })
                .collect::<Result<_, E>>()?,
            scrip: self.scrip,
        })
    }
}

impl SavedCorpseLoot {
    pub(super) fn from_live(loot: &CorpseLoot) -> Self {
        Self {
            stacks: loot.stacks.clone(),
            scrip: loot.scrip,
        }
    }

    pub(super) fn apply_to(&self, loot: &mut CorpseLoot) {
        loot.stacks.clone_from(&self.stacks);
        loot.scrip = self.scrip;
    }
}

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct SavedNpc<I = ItemKind> {
    pub(super) actor: SavedActor,
    pub(super) flee: SavedFleeState,
    /// Remaining corpse contents for a dead NPC whose body still carries
    /// loot (the innkeeper's cellar key until it is taken). Empty for
    /// living NPCs and for NPCs whose corpses carry nothing.
    pub(super) corpse_loot: SavedCorpseLoot<I>,
}

impl<I> SavedNpc<I> {
    /// Authored post to keep calm living keepers at on load: an undisturbed
    /// innkeeper stays at the counter even if the inn moves, and any NPC a
    /// world rule assigns a patrol route restarts at their placement post
    /// (the route's home stop) since route progress is not saved. Preserve
    /// explicit poses for corpses and mid-flight states, and leave everyone
    /// else's saved pose alone.
    pub(super) fn authored_post(
        &self,
        id: NpcId,
        placements: &crate::content::Placements,
        rules: Option<&crate::content::WorldRules>,
    ) -> Option<Vec3> {
        if self.actor.dead {
            return None;
        }
        match id {
            NpcId::Innkeeper if self.flee == FleeState::civilian().snapshot() => {
                placements.npc_post(id)
            }
            _ if self.flee.is_calm() && rules.is_some_and(|rules| rules.assigns_route_to(id)) => {
                placements.npc_post(id)
            }
            _ => None,
        }
    }

    pub(crate) fn restore(
        &self,
        pose: &mut Transform,
        health: &mut Health,
        flee: &mut FleeState,
        entity: &mut EntityCommands,
    ) {
        self.actor.restore(pose, health, entity);
        flee.restore(&self.flee);
    }
}

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(super) struct SavedWorld<S: Ord = ShopId, P: Ord = ContentId> {
    pub(super) hostile_groups: Hostility,
    pub(super) unlocked_shops: BTreeSet<S>,
    pub(super) day: u32,
    /// Last counted kill day by Area; absent Areas have none.
    pub(super) last_kill_days: BTreeMap<crate::content::AreaId, u32>,
    /// Day each renewing pickup was last gathered, by pickup ID;
    /// pickups with no entry are not cooling down.
    pub(super) gathered_pickup_days: BTreeMap<P, u32>,
    pub(super) auditor_meeting_day: Option<u32>,
}

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct SavedExperience<I: Ord = EncounterId, N: Ord = NpcId> {
    pub(super) player: Experience,
    pub(super) npc_contributions: BTreeSet<N>,
    // Use stable encounter IDs because checkpoint loading recreates the actors.
    pub(super) encounter_contributions: BTreeSet<I>,
}

impl<I: Ord, N: Ord> Default for SavedExperience<I, N> {
    fn default() -> Self {
        Self {
            player: Experience::default(),
            npc_contributions: BTreeSet::new(),
            encounter_contributions: BTreeSet::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{WorldRules, composition, test_placements};

    fn saved_npc(flee: SavedFleeState, dead: bool) -> SavedNpc {
        SavedNpc {
            actor: SavedActor {
                position: [7.0, 8.0, 9.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                dead,
            },
            flee,
            corpse_loot: SavedCorpseLoot::default(),
        }
    }

    fn fleeing() -> SavedFleeState {
        let mut state = FleeState::civilian();
        state.flee();
        state.snapshot()
    }

    #[test]
    fn calm_patrollers_restart_at_their_post_and_everyone_else_keeps_the_saved_pose() {
        let placements = test_placements();
        let shipped: WorldRules = composition::shipped();
        let calm = FleeState::civilian().snapshot();

        // A calm patroller (Ilo under the shipped rules) restarts at
        // the placement post, whatever pose was saved.
        assert_eq!(
            saved_npc(calm.clone(), false).authored_post(NpcId::Ilo, placements, Some(&shipped)),
            placements.npc_post(NpcId::Ilo)
        );
        // Death and mid-flight preserve the explicit pose.
        assert_eq!(
            saved_npc(calm.clone(), true).authored_post(NpcId::Ilo, placements, Some(&shipped)),
            None,
            "a corpse never resumes a patrol"
        );
        assert_eq!(
            saved_npc(fleeing(), false).authored_post(NpcId::Ilo, placements, Some(&shipped)),
            None,
            "a mid-flight pose is preserved"
        );
        // Without the rule catalog assigning the patrol, no restart.
        assert_eq!(
            saved_npc(calm.clone(), false).authored_post(NpcId::Ilo, placements, None),
            None
        );
        // An NPC no rule assigns is left alone however calm.
        assert_eq!(
            saved_npc(calm.clone(), false).authored_post(NpcId::Sella, placements, Some(&shipped)),
            None
        );

        // The policy follows the assignment, not the person: data that
        // patrols the innkeeper restarts a calm innkeeper at their post.
        let innkeeper_patrol: WorldRules = ron::from_str(
            r#"[
                (id: "innkeeper_rounds", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: "innkeeper", route: "ilo_waystone_rounds")),
                (id: "auditor_door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen),
            ]"#,
        )
        .expect("fixture world rules parse");
        assert_eq!(
            saved_npc(calm.clone(), false).authored_post(
                NpcId::Innkeeper,
                placements,
                Some(&innkeeper_patrol),
            ),
            placements.npc_post(NpcId::Innkeeper)
        );
        // The undisturbed innkeeper keeps the counter post as before.
        assert_eq!(
            saved_npc(FleeState::civilian().snapshot(), false).authored_post(
                NpcId::Innkeeper,
                placements,
                Some(&shipped)
            ),
            placements.npc_post(NpcId::Innkeeper)
        );
        assert_eq!(
            saved_npc(fleeing(), false).authored_post(NpcId::Innkeeper, placements, Some(&shipped)),
            None,
            "a fleeing innkeeper keeps the saved pose"
        );
    }
}
