use super::capture::{EncounterToSave, ResidentNpcToSave};
use super::systems::{
    ProjectedRest, assemble_bed_snapshot, commit_sleep_effects, confirmed_outcome, save_failed,
};
use super::*;
use crate::{
    attributes::{AllocationError, AttributeAllocationDraft},
    content::Areas,
    dialogue::{DialogueCatalog, bed_refusal},
    player::PlayerName,
};
use bevy::ecs::system::SystemParam;

/// Which bed action a player requested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestMode {
    /// Rest at any valid bed in the current Area without touching disk or
    /// replacing the rollback checkpoint.
    Sleep,
    /// Rest at a known checkpoint bed in the current Area and atomically
    /// publish the prepared morning as the rollback checkpoint.
    SleepAndSave,
}

/// Unified gameplay request to spend a night at `bed`.
#[derive(Message, Clone, Debug)]
pub struct RestRequest {
    pub bed: Entity,
    pub mode: RestMode,
    pub allocation: Option<ValidatedAllocation>,
}

impl RestRequest {
    pub fn sleep(bed: Entity) -> Self {
        Self {
            bed,
            mode: RestMode::Sleep,
            allocation: None,
        }
    }

    pub fn sleep_and_save(bed: Entity) -> Self {
        Self {
            bed,
            mode: RestMode::SleepAndSave,
            allocation: None,
        }
    }
}

/// A bed validated for one [`RestMode`] in the player's current Area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EligibleBed {
    pub area: AreaId,
    /// Present for every [`CheckpointBed`]; required for [`RestMode::SleepAndSave`].
    pub checkpoint_bed: Option<ContentId>,
}

/// Resolve one bed only when its owning Area instance is alive and ready.
///
/// A checkpoint identity must resolve to a catalog definition owned by that
/// same instance. Ordinary beds keep their separate AreaMember-based path.
pub(crate) fn bed_area_from_parts(
    checkpoint: Option<&CheckpointBed>,
    member: Option<&AreaMember>,
    areas: &Areas,
    instances: &Query<&AreaInstance>,
) -> Option<AreaId> {
    let instance = instances.get(member?.0).ok()?;
    if !instance.ready() {
        return None;
    }
    let area = instance.area;
    if checkpoint.is_some_and(|checkpoint| {
        areas
            .bed(checkpoint.0)
            .is_none_or(|definition| definition.area != area)
    }) {
        return None;
    }
    Some(area)
}

/// Read-only eligibility check for a bed request.
///
/// Plain sleep accepts ordinary Area-owned beds and known checkpoint beds.
/// Saving requires a known checkpoint identity. Both reject missing beds,
/// unknown checkpoint IDs, stale owners, wrong-Area beds, and authored bed
/// refusals.
pub fn check_bed_eligibility(
    bed: Entity,
    mode: RestMode,
    player_area: AreaId,
    journal: &QuestJournal,
    areas: &Areas,
    beds: &Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: &Query<&AreaInstance>,
    dialogue: Option<&DialogueCatalog>,
) -> Option<EligibleBed> {
    let (checkpoint, member) = beds.get(bed).ok()?;
    let area = bed_area_from_parts(checkpoint, member, areas, instances)?;
    if area != player_area {
        return None;
    }
    let checkpoint_bed = checkpoint.map(|checkpoint| checkpoint.0);
    if mode == RestMode::SleepAndSave && checkpoint_bed.is_none() {
        return None;
    }
    if checkpoint_bed.is_some_and(|id| bed_refusal(id, dialogue, journal).is_some()) {
        return None;
    }
    Some(EligibleBed {
        area,
        checkpoint_bed,
    })
}

/// Disposable, read-only preview of one night at `bed`.
///
/// Checks eligibility through [`check_bed_eligibility`] and projects quest,
/// XP, and progression changes through [`project_rest`] without mutating any
/// live state.
pub fn preview_rest(
    bed: Entity,
    mode: RestMode,
    player_area: AreaId,
    journal: &QuestJournal,
    experience: &Experience,
    progress: &CharacterProgress,
    areas: &Areas,
    beds: &Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: &Query<&AreaInstance>,
    dialogue: Option<&DialogueCatalog>,
) -> Option<ProjectedRest> {
    check_bed_eligibility(
        bed,
        mode,
        player_area,
        journal,
        areas,
        beds,
        instances,
        dialogue,
    )?;
    Some(project_rest(journal, experience, progress))
}

/// Everything a joint allocation draft needs for one previewed night.
///
/// The ranks and skills are the player's live confirmed build; the progress
/// is the projected morning, including a level the rest itself earns.
#[derive(Clone, Debug)]
pub struct RestAllocationInputs {
    pub ranks: AttributeRanks,
    pub skills: SkillRanks,
    pub progress: CharacterProgress,
}

impl RestAllocationInputs {
    /// The editable draft over the projected balances.
    pub fn draft(&self, catalog: &Skills) -> Result<AttributeAllocationDraft, AllocationError> {
        AttributeAllocationDraft::new_with_skills(
            self.ranks.clone(),
            self.progress.unspent,
            self.skills.clone(),
            self.progress.level,
            self.progress.skill_unspent,
            self.progress.granted_skill_points,
            catalog,
        )
    }
}

/// What one bed action would do tonight, decided without changing anything.
///
/// A preview never authorizes a later commit: execution revalidates the bed
/// and any confirmed allocation against live state.
#[derive(Clone, Debug)]
pub enum RestPreview {
    /// The night cannot happen: combat, an ineligible bed, or no living
    /// player. Send no request.
    Refused,
    /// The night is eligible and both projected point pools are empty.
    NoSpendablePoints,
    /// The night is eligible and at least one projected pool can be spent.
    Allocation(RestAllocationInputs),
}

impl RestPreview {
    pub fn is_refused(&self) -> bool {
        matches!(self, Self::Refused)
    }
}

/// Read-only gameplay entry point for previewing a night at a bed.
///
/// Applies the same combat, bed, and inn rules as the rest coordinator and
/// projects the morning from the live journal and progression.
#[derive(SystemParam)]
pub struct RestPreviews<'w, 's> {
    beds: Query<'w, 's, (Option<&'static CheckpointBed>, Option<&'static AreaMember>), With<Bed>>,
    instances: Query<'w, 's, &'static AreaInstance>,
    player: Query<
        'w,
        's,
        (
            &'static Player,
            &'static AttributeRanks,
            &'static CharacterProgress,
            &'static Experience,
            &'static SkillRanks,
        ),
        (Without<Dead>, Without<Nemi>, Without<EncounterId>),
    >,
    areas: Res<'w, Areas>,
    journal: Res<'w, QuestJournal>,
    dialogue: Option<Res<'w, DialogueCatalog>>,
    combat: Option<Res<'w, crate::combat::CombatState>>,
}

impl RestPreviews<'_, '_> {
    /// Preview `mode` at `bed` for the living player.
    pub fn preview(&self, bed: Entity, mode: RestMode) -> RestPreview {
        if combat_blocks_rest(self.combat.as_deref()) {
            return RestPreview::Refused;
        }
        let Ok((player, ranks, progress, experience, skills)) = self.player.single() else {
            return RestPreview::Refused;
        };
        let Some(projected) = preview_rest(
            bed,
            mode,
            player.area,
            &self.journal,
            experience,
            progress,
            &self.areas,
            &self.beds,
            &self.instances,
            self.dialogue.as_deref(),
        ) else {
            return RestPreview::Refused;
        };
        // The projected pools already include points this rest earns.
        if projected.progress.unspent == 0 && projected.progress.skill_unspent == 0 {
            return RestPreview::NoSpendablePoints;
        }
        RestPreview::Allocation(RestAllocationInputs {
            ranks: ranks.clone(),
            skills: skills.clone(),
            progress: projected.progress,
        })
    }
}

/// Whether an engaged fight forbids resting, for preview and execution alike.
fn combat_blocks_rest(combat: Option<&crate::combat::CombatState>) -> bool {
    combat == Some(&crate::combat::CombatState::Engaged)
}

/// Owned, non-`Clone` morning outcome prepared for a single bed action.
///
/// Captures the projected journal (with `RestedAtBed` recorded once and
/// completion XP drained once), confirmed ranks, skills, derived modifiers,
/// balances, award deltas, and shared [`Turnover`] decision. Dropping it
/// without committing leaves live state untouched.
pub struct PreparedNight {
    player: Entity,
    mode: RestMode,
    checkpoint_bed: Option<ContentId>,
    journal: QuestJournal,
    experience: Experience,
    ranks: AttributeRanks,
    skills: SkillRanks,
    modifiers: SkillModifiers,
    progress: CharacterProgress,
    xp_earned: u64,
    level_gained: Option<LevelGained>,
    turnover: Turnover,
}

impl PreparedNight {
    fn prepare(
        player: Entity,
        mode: RestMode,
        eligible: EligibleBed,
        allocation: Option<&ValidatedAllocation>,
        journal: &QuestJournal,
        experience: &Experience,
        progress: &CharacterProgress,
        starting_ranks: &AttributeRanks,
        starting_skills: &SkillRanks,
        skills: &Skills,
        clock: &RespawnClock,
        hostility: &Hostility,
    ) -> Option<Self> {
        let projected = project_rest(journal, experience, progress);
        let confirmed = confirmed_outcome(
            allocation,
            starting_ranks,
            starting_skills,
            &projected,
            skills,
        )?;
        let level_gained = (projected.points_earned > 0
            && confirmed.progress.level > progress.level)
            .then_some(LevelGained {
                player,
                level: confirmed.progress.level,
                points: projected.points_earned,
                skill_points: projected.skill_points_earned,
                from_rest: true,
            });
        let turnover = Turnover::for_sleep(clock, hostility);
        Some(Self {
            player,
            mode,
            checkpoint_bed: eligible.checkpoint_bed,
            journal: projected.journal,
            experience: projected.experience,
            ranks: confirmed.ranks,
            skills: confirmed.skills,
            modifiers: confirmed.modifiers,
            progress: confirmed.progress,
            xp_earned: projected.xp_earned,
            level_gained,
            turnover,
        })
    }

    fn commit(
        self,
        journal: &mut QuestJournal,
        experience_notice: &mut ExperienceNotice,
        pools: DerivedPoolsItem,
        ranks: &mut AttributeRanks,
        skill_ranks: &mut SkillRanks,
        modifiers: &mut SkillModifiers,
        experience: &mut Experience,
        progress: &mut CharacterProgress,
        meal: Mut<Meal>,
        last_discovery: &mut LastDiscovery,
        turnover_params: &mut TurnoverParams,
        notice: &mut SaveNotice,
        commands: &mut Commands,
    ) {
        let Self {
            player: _,
            mode,
            checkpoint_bed: _,
            journal: next_journal,
            experience: next_experience,
            ranks: next_ranks,
            skills: next_skills,
            modifiers: next_modifiers,
            progress: next_progress,
            xp_earned,
            level_gained,
            turnover,
        } = self;
        commit_sleep_effects(
            turnover,
            &mut turnover_params.clock,
            &mut turnover_params.renewals,
            &mut turnover_params.pickup_renewals,
            (pools, &next_ranks, meal),
            last_discovery,
            &mut turnover_params.merchants,
            commands,
            &turnover_params.corpses,
            &mut turnover_params.living_npcs,
            &mut turnover_params.live,
            &turnover_params.placements,
            &mut turnover_params.collected,
            &mut turnover_params.hostility,
            &mut turnover_params.statuses,
            &mut turnover_params.event_log,
        );
        // Install the prepared journal directly rather than replaying
        // `RestedAtBed` or draining completion XP a second time.
        *journal = next_journal;
        *ranks = next_ranks;
        *skill_ranks = next_skills;
        *modifiers = next_modifiers;
        *experience = next_experience;
        *progress = next_progress;
        if xp_earned > 0 {
            experience_notice.show_award(xp_earned);
        }
        if let Some(event) = level_gained {
            commands.trigger(event);
        }
        let text = match mode {
            RestMode::SleepAndSave => "Game saved.",
            RestMode::Sleep => "A new day dawns.",
        };
        *notice = SaveNotice {
            text: Some(text),
            remaining: SAVE_NOTICE_DURATION_SECONDS,
        };
    }
}

#[derive(SystemParam)]
pub(crate) struct RestRequests<'w, 's> {
    unified: MessageReader<'w, 's, RestRequest>,
    saves: MessageReader<'w, 's, SaveAtBed>,
    plains: MessageReader<'w, 's, SleepWithoutSaving>,
}

impl RestRequests<'_, '_> {
    fn drain(&mut self) -> Vec<RestRequest> {
        let mut drained = Vec::new();
        drained.extend(self.unified.read().cloned());
        drained.extend(self.saves.read().map(|request| RestRequest {
            bed: request.bed,
            mode: RestMode::SleepAndSave,
            allocation: request.allocation.clone(),
        }));
        drained.extend(self.plains.read().map(|request| RestRequest {
            bed: request.bed,
            mode: RestMode::Sleep,
            allocation: request.allocation.clone(),
        }));
        drained
    }
}

#[derive(SystemParam)]
pub(crate) struct RestBeds<'w, 's> {
    beds: Query<'w, 's, (Option<&'static CheckpointBed>, Option<&'static AreaMember>), With<Bed>>,
    instances: Query<'w, 's, &'static AreaInstance>,
    areas: Res<'w, Areas>,
    dialogue: Option<Res<'w, DialogueCatalog>>,
}

#[derive(SystemParam)]
pub(crate) struct PlayerRestParams<'w, 's> {
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static Player,
            DerivedPools,
            (
                &'static mut AttributeRanks,
                &'static mut CharacterProgress,
                &'static mut Experience,
                &'static mut SkillRanks,
                &'static mut SkillModifiers,
            ),
            &'static mut Meal,
            &'static mut LastDiscovery,
        ),
        (Without<Dead>, Without<Nemi>, Without<EncounterId>),
    >,
    skills: Res<'w, Skills>,
    journal: ResMut<'w, QuestJournal>,
    experience_notice: ResMut<'w, ExperienceNotice>,
}

#[derive(SystemParam)]
pub(crate) struct TurnoverParams<'w, 's> {
    clock: ResMut<'w, RespawnClock>,
    hostility: ResMut<'w, Hostility>,
    collected: ResMut<'w, CollectedPickups>,
    live: ResMut<'w, LiveAreaRecords>,
    placements: Res<'w, Placements>,
    renewals: MessageWriter<'w, RenewArea>,
    pickup_renewals: MessageWriter<'w, RenewPickup>,
    merchants: Query<'w, 's, &'static mut Merchant>,
    corpses: Query<'w, 's, (Entity, &'static CorpseLoot, &'static EncounterClass), With<Dead>>,
    living_npcs: Query<'w, 's, &'static mut Health, (Without<Dead>, Without<Player>)>,
    statuses: Query<'w, 's, &'static mut ActorStatuses>,
    event_log: Option<ResMut<'w, StatusEventLog>>,
}

/// Checkpoint-only inputs, all optional where save-only assets or storage may
/// be absent so plain sleep runs without them or a valid save directory.
#[derive(SystemParam)]
pub(crate) struct CheckpointParams<'w, 's> {
    player_data: Query<
        'w,
        's,
        (
            &'static PlayerName,
            Option<&'static BackgroundId>,
            &'static crate::player::PlayerAppearance,
            &'static OrderRank,
            &'static Scrip,
            &'static Inventory,
            &'static Equipment,
            (
                &'static KnownPowers,
                &'static crate::inventory::EquippedConsumable,
                &'static crate::lantern::LanternState,
            ),
            &'static crate::crafting::KnownRecipes,
            (&'static DiscoveredLocations, &'static VisitedAreas),
        ),
        (
            With<Player>,
            Without<Dead>,
            Without<Nemi>,
            Without<EncounterId>,
        ),
    >,
    nemi: Query<
        'w,
        's,
        (
            &'static Transform,
            &'static FleeState,
            &'static ExperienceReward,
            Has<Dead>,
        ),
        With<Nemi>,
    >,
    encounters: Query<'w, 's, EncounterToSave>,
    pickups: Query<
        'w,
        's,
        (&'static Pickup, &'static Transform, &'static PickupArea),
        Without<PlacedPickup>,
    >,
    caravan: Query<'w, 's, ResidentNpcToSave, (Without<Nemi>, Without<Player>)>,
    chests: Option<Res<'w, ChestStorage>>,
    weapon_rack: Option<Res<'w, WeaponRackStorage>>,
    dungeon: Option<Res<'w, DungeonProgress>>,
    waystones: Option<Res<'w, WaystoneRepairs>>,
    shop_unlocks: Option<Res<'w, ShopUnlocks>>,
    items: Option<Res<'w, crate::content::Items>>,
    shops: Option<Res<'w, crate::content::Shops>>,
    npcs: Option<Res<'w, Npcs>>,
    powers: Option<Res<'w, crate::content::Powers>>,
    recipes: Option<Res<'w, crate::content::Recipes>>,
    quests: Option<Res<'w, crate::quest::QuestCatalog>>,
    facts: Option<Res<'w, crate::quest::FactCatalog>>,
    slot: Option<ResMut<'w, SaveSlot>>,
    run: Option<ResMut<'w, RunSave>>,
}

/// Select the first eligible save request, otherwise (when allowed by the
/// current game state) the first eligible plain request.
fn select_request(
    requests: &[RestRequest],
    allow_plain: bool,
    player_area: AreaId,
    journal: &QuestJournal,
    beds: &RestBeds,
) -> Option<(RestRequest, EligibleBed)> {
    let eligible = |request: &RestRequest| {
        check_bed_eligibility(
            request.bed,
            request.mode,
            player_area,
            journal,
            &beds.areas,
            &beds.beds,
            &beds.instances,
            beds.dialogue.as_deref(),
        )
        .map(|bed| (request.clone(), bed))
    };
    requests
        .iter()
        .filter(|request| request.mode == RestMode::SleepAndSave)
        .find_map(eligible)
        .or_else(|| {
            allow_plain.then(|| {
                requests
                    .iter()
                    .filter(|request| request.mode == RestMode::Sleep)
                    .find_map(eligible)
            })?
        })
}

fn save_prepared_night(
    prepared: &PreparedNight,
    checkpoint: &mut CheckpointParams,
    areas: &Areas,
    placements: &Placements,
    skills: &Skills,
    live: &LiveAreaRecords,
    collected: &CollectedPickups,
    merchants: &Query<&mut Merchant>,
) -> Result<(), String> {
    let checkpoint_bed = prepared
        .checkpoint_bed
        .ok_or_else(|| "Missing checkpoint bed identity".to_owned())?;
    let catalogs = SaveCatalogs {
        areas,
        items: checkpoint
            .items
            .as_deref()
            .ok_or_else(|| "Missing item catalog".to_owned())?,
        shops: checkpoint
            .shops
            .as_deref()
            .ok_or_else(|| "Missing shop catalog".to_owned())?,
        npcs: checkpoint
            .npcs
            .as_deref()
            .ok_or_else(|| "Missing NPC catalog".to_owned())?,
        placements,
        powers: checkpoint
            .powers
            .as_deref()
            .ok_or_else(|| "Missing power catalog".to_owned())?,
        recipes: checkpoint
            .recipes
            .as_deref()
            .ok_or_else(|| "Missing recipe catalog".to_owned())?,
        skills,
        quests: checkpoint
            .quests
            .as_deref()
            .ok_or_else(|| "Missing quest catalog".to_owned())?,
        facts: checkpoint
            .facts
            .as_deref()
            .ok_or_else(|| "Missing fact catalog".to_owned())?,
    };
    let chests = checkpoint
        .chests
        .as_deref()
        .ok_or_else(|| "Missing chest storage".to_owned())?;
    let weapon_rack = checkpoint
        .weapon_rack
        .as_deref()
        .ok_or_else(|| "Missing weapon rack storage".to_owned())?;
    let dungeon = checkpoint
        .dungeon
        .as_deref()
        .ok_or_else(|| "Missing dungeon progress".to_owned())?;
    let waystones = checkpoint
        .waystones
        .as_deref()
        .ok_or_else(|| "Missing waystone repairs".to_owned())?;
    let shop_unlocks = checkpoint
        .shop_unlocks
        .as_deref()
        .ok_or_else(|| "Missing shop unlocks".to_owned())?;
    let (
        name,
        background,
        appearance,
        &order_rank,
        scrip,
        inventory,
        equipment,
        (known_powers, equipped_consumable, lantern),
        known_recipes,
        exploration,
    ) = checkpoint
        .player_data
        .get(prepared.player)
        .map_err(|_| "Missing player checkpoint data".to_owned())?;
    let progression = SavedProgress::capture(&prepared.ranks, prepared.progress, &prepared.skills);
    let player_section = PlayerCheckpoint::capture(
        name,
        checkpoint_bed,
        background,
        appearance,
        order_rank,
        prepared.journal.snapshot(),
        progression,
        known_powers,
        known_recipes,
        exploration,
        skills,
    )?;
    let gear = GearCheckpoint::capture(
        inventory,
        equipment,
        chests,
        weapon_rack,
        *scrip,
        equipped_consumable,
        *lantern,
    );
    // Nemi may be absent with her Area; her checkpoint state then comes from
    // the absent records inside `assemble_bed_snapshot` instead of a resident
    // capture. When neither source has her, snapshot validation rejects the
    // save and the player gets the normal "Could not save." notice.
    let snapshot = assemble_bed_snapshot(
        player_section,
        gear,
        prepared.experience,
        &prepared.turnover,
        (
            dungeon,
            waystones,
            shop_unlocks,
            collected,
            catalogs.npcs,
            live,
        ),
        (
            &checkpoint.encounters,
            &checkpoint.pickups,
            &checkpoint.caravan,
            checkpoint.nemi.single().ok(),
            merchants.iter(),
        ),
    );
    let slot = checkpoint
        .slot
        .as_deref_mut()
        .ok_or_else(|| "Missing save slot".to_owned())?;
    let run = checkpoint
        .run
        .as_deref_mut()
        .ok_or_else(|| "Missing run save".to_owned())?;
    slot.save(snapshot, run, catalogs)
        .map_err(|error| error.to_string())
}

/// Single coordinator draining all bed requests once per update.
///
/// Direct bed saves are accepted in `Playing` and `Sleeping`; plain sleep is
/// accepted in `Sleeping` (and in direct unit tests with no `State<GameState>`
/// resource). Selects at most one request per update, prepares an owned
/// [`PreparedNight`] without mutating live state, saves and validates first
/// when saving, and commits the exact prepared outcome once. Never falls
/// through to plain sleep after an allocation or write failure.
pub(crate) fn coordinate_rest(
    mut requests: RestRequests,
    state: Option<Res<State<GameState>>>,
    next: Res<NextState<GameState>>,
    combat: Option<Res<crate::combat::CombatState>>,
    beds: RestBeds,
    mut player: PlayerRestParams,
    mut turnover: TurnoverParams,
    mut checkpoint: CheckpointParams,
    mut notice: ResMut<SaveNotice>,
    mut commands: Commands,
) {
    let drained = requests.drain();
    if drained.is_empty() {
        return;
    }
    let allow_plain = match state.as_deref().map(State::get) {
        Some(GameState::Sleeping) => true,
        Some(GameState::Playing) => false,
        Some(_) => return,
        None => true,
    };
    if combat_blocks_rest(combat.as_deref()) {
        return;
    }
    if !matches!(*next, NextState::Unchanged) {
        return;
    }
    let Ok((
        player_entity,
        living_player,
        player_pools,
        (mut ranks, mut progress, mut experience, mut skill_ranks, mut modifiers),
        player_meal,
        mut last_discovery,
    )) = player.player.single_mut()
    else {
        return;
    };
    let Some((selected, eligible)) = select_request(
        &drained,
        allow_plain,
        living_player.area,
        &player.journal,
        &beds,
    ) else {
        return;
    };
    let Some(prepared) = PreparedNight::prepare(
        player_entity,
        selected.mode,
        eligible,
        selected.allocation.as_ref(),
        &player.journal,
        &experience,
        &progress,
        &ranks,
        &skill_ranks,
        &player.skills,
        &turnover.clock,
        &turnover.hostility,
    ) else {
        match selected.mode {
            RestMode::SleepAndSave => {
                warn!("Confirmed sleep allocation rejected at the bed save");
                *notice = save_failed();
            }
            RestMode::Sleep => {
                warn!("Confirmed sleep allocation rejected for plain sleep");
            }
        }
        return;
    };
    if prepared.mode == RestMode::SleepAndSave {
        if let Err(error) = save_prepared_night(
            &prepared,
            &mut checkpoint,
            &beds.areas,
            &turnover.placements,
            &player.skills,
            &turnover.live,
            &turnover.collected,
            &turnover.merchants,
        ) {
            warn!("Could not save game: {error}");
            *notice = save_failed();
            return;
        }
    }
    prepared.commit(
        &mut player.journal,
        &mut player.experience_notice,
        player_pools,
        &mut ranks,
        &mut skill_ranks,
        &mut modifiers,
        &mut experience,
        &mut progress,
        player_meal,
        &mut last_discovery,
        &mut turnover,
        &mut notice,
        &mut commands,
    );
}
