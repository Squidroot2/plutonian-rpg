use super::*;

#[derive(Component, Default)]
pub(crate) struct Bed;

#[derive(Component)]
#[require(Bed)]
pub(crate) struct CheckpointBed;

#[derive(Resource, Default)]
pub(crate) struct ActiveBed(pub(crate) Option<Entity>);

#[derive(Message)]
/// Request saving the current run at the bed identified by this entity.
///
/// The entity is the bed's runtime Bevy entity, not the player or save-slot
/// entity; the save system checks that it has the [`CheckpointBed`] component.
pub(crate) struct SaveAtBed(pub(crate) Entity);

#[derive(Message)]
pub(crate) struct SleepWithoutSaving(pub(crate) Entity);

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct BedSaveSet;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SleepEffectsSet;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EncounterId {
    Guard(GuardPost),
    Added(ContentId),
}

impl EncounterId {
    pub(crate) fn key(self) -> ContentId {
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
pub(crate) struct SavedPickup<K = ItemKind> {
    pub(crate) stack: Pickup<K>,
    pub(crate) area: Area,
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

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct SavedNpc {
    pub(super) actor: SavedActor,
    pub(super) flee: SavedFleeState,
}

impl SavedNpc {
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
pub(super) struct SavedWorld {
    pub(super) guards_hostile: bool,
    pub(super) tovan_shop_unlocked: bool,
    pub(super) day: u32,
    pub(super) surface_last_kill: Option<u32>,
    pub(super) relay_last_kill: Option<u32>,
    pub(super) worm_nest_last_kill: Option<u32>,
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
