use super::capture::{EncounterToSave, ResidentNpcToSave};
use super::*;
use crate::{content::Areas, dialogue::DialogueCatalog};

#[derive(Event)]
pub struct SleepCommitted(pub PlutonianDate);

/// A session is being replaced by [`reset_session`].
///
/// `reset_session` triggers this with exclusive world access,
/// and `World::trigger` runs observers immediately,
/// so each plugin resets the per-session resources it owns
/// before `reset_session` returns
/// and no frame shows the previous session's state.
/// An app without a given plugin simply has no observer for it.
#[derive(Event)]
pub struct SessionReset;

pub(super) fn record_disposable_deaths(
    mut defeats: MessageReader<ActorDefeated>,
    encounters: Query<(&EncounterId, &CorpseLoot, &EncounterClass)>,
    mut clock: ResMut<RespawnClock>,
) {
    for defeat in defeats.read() {
        if let Ok((EncounterId::Added(_), loot, class)) = encounters.get(defeat.0)
            && class.is_disposable()
        {
            let day = clock.day;
            clock.record_kill(loot.area, day);
        }
    }
}

/// Whether the inn bed's sleep choices are refused, by the dialogue
/// catalog's authored decision: both stay shut until the
/// *Something in the Stores* hand-in completes the quest, and stay
/// open forever after, including after the keeper's death.
/// Interaction explains the refusal; this check is the enforcement,
/// so a request that reaches execution changes nothing at all. A
/// world without a dialogue catalog authors no refusals, so it
/// refuses nothing; fixture worlds seed the shipped catalog.
pub fn inn_bed_refuses_sleep(
    bed: ContentId,
    journal: &QuestJournal,
    catalog: Option<&DialogueCatalog>,
) -> bool {
    bed == CROSSING_INN_BED
        && catalog.is_some_and(|catalog| catalog.inn_bed_refusal(journal).is_some())
}

/// One rest projected on copies of the live journal, XP, and progression.
///
/// Recording the rest on the journal clone yields the projected quest
/// outcome; applying its pending completion XP to copies of the player's
/// XP and progression yields the projected level, surplus XP, and point
/// balance for the morning, including points for a level earned by
/// resting. Nothing live changes and no celebration fires here.
pub struct ProjectedRest {
    pub(crate) journal: QuestJournal,
    pub(crate) experience: Experience,
    pub progress: CharacterProgress,
    /// XP applied by the projection, for the award notice at commit.
    pub(crate) xp_earned: u64,
    /// Points newly granted by the projected gain, for the one celebration
    /// a rest-earned level gets at commit.
    pub(crate) points_earned: u32,
    /// Skill points newly granted by the projected gain, reported
    /// separately from the attribute points in that one celebration.
    pub(crate) skill_points_earned: u32,
}

pub fn project_rest(
    journal: &QuestJournal,
    experience: &Experience,
    progress: &CharacterProgress,
) -> ProjectedRest {
    let mut journal = journal.clone();
    journal.record(QuestAction::RestedAtBed);
    // Drain queued completion XP once even at max level so it cannot linger
    // into the morning journal or be awarded again later.
    let pending_xp = journal.take_completion_xp();
    let mut experience = *experience;
    let mut progress = *progress;
    let mut xp_earned = 0;
    let mut points_earned = 0;
    let mut skill_points_earned = 0;
    if Experience::required(progress.level).is_some() {
        let previous_skill_pool = progress.skill_unspent;
        xp_earned = pending_xp;
        points_earned = experience.gain(xp_earned, &mut progress);
        // `advance_to` granted this rest's skill points into the projected
        // pool, so the pool delta is exactly what the rest earned.
        skill_points_earned = progress.skill_unspent.saturating_sub(previous_skill_pool);
    }
    ProjectedRest {
        journal,
        experience,
        progress,
        xp_earned,
        points_earned,
        skill_points_earned,
    }
}

/// Morning outcome confirmed for one rest: both confirmed rank sets, the
/// resulting progression (projected level with both banked remainders in
/// the stored pools), and the skill modifiers derived from the confirmed
/// ranks.
pub(super) struct ConfirmedRest {
    pub(super) ranks: AttributeRanks,
    pub(super) progress: CharacterProgress,
    pub(super) skills: SkillRanks,
    pub(super) modifiers: SkillModifiers,
}

/// Resolve the morning outcome for a rest. A confirmed joint allocation
/// must revalidate budgets, requirements, connectivity, and projected
/// level against the live confirmed state and this fresh projection;
/// without one both balances bank in full at the starting ranks, which
/// must themselves still form a valid learned build at commit.
pub(super) fn confirmed_outcome(
    allocation: Option<&ValidatedAllocation>,
    starting_ranks: &AttributeRanks,
    starting_skills: &SkillRanks,
    projected: &ProjectedRest,
    catalog: &Skills,
) -> Option<ConfirmedRest> {
    let (ranks, remaining_points, remaining_skill_points, skills) = match allocation {
        Some(validated) => {
            validated
                .validate_against_with_skills(
                    catalog,
                    starting_ranks,
                    projected.progress.unspent,
                    starting_skills,
                    projected.progress.level,
                    projected.progress.skill_unspent,
                    projected.progress.granted_skill_points,
                )
                .ok()?;
            (
                validated.ranks().clone(),
                validated.remaining_points(),
                validated.remaining_skill_points(),
                validated.skills().clone(),
            )
        }
        None => {
            validate_learned_build(
                catalog,
                starting_skills,
                projected.progress.level,
                projected.progress.skill_unspent,
                projected.progress.granted_skill_points,
            )
            .ok()?;
            (
                starting_ranks.clone(),
                projected.progress.unspent,
                projected.progress.skill_unspent,
                starting_skills.clone(),
            )
        }
    };
    let modifiers = SkillModifiers::derive(catalog, &skills).ok()?;
    Some(ConfirmedRest {
        ranks,
        progress: CharacterProgress {
            level: projected.progress.level,
            unspent: remaining_points,
            skill_unspent: remaining_skill_points,
            granted_skill_points: projected.progress.granted_skill_points,
        },
        skills,
        modifiers,
    })
}

pub(super) fn save_failed() -> SaveNotice {
    SaveNotice {
        text: Some("Could not save."),
        remaining: SAVE_NOTICE_DURATION_SECONDS,
    }
}

pub(super) fn assemble_bed_snapshot<'a>(
    player: PlayerCheckpoint,
    gear: GearCheckpoint,
    experience: Experience,
    turnover: &Turnover,
    (dungeon, waystones, shop_unlocks, collected, npcs, live): (
        &DungeonProgress,
        &WaystoneRepairs,
        &ShopUnlocks,
        &CollectedPickups,
        &Npcs,
        &LiveAreaRecords,
    ),
    (encounters, pickups, caravan, resident_nemi, merchants): (
        &Query<EncounterToSave>,
        &Query<(&Pickup, &Transform, &PickupArea), Without<PlacedPickup>>,
        &Query<ResidentNpcToSave, (Without<Nemi>, Without<Player>)>,
        Option<(&Transform, &FleeState, &ExperienceReward, bool)>,
        impl IntoIterator<Item = &'a Merchant>,
    ),
) -> Snapshot {
    // Visit absent sources first so resident queries supersede any
    // overlapping ID, including clearing stale loot or credit.
    let mut actors = ActorCheckpoint::builder(experience);
    live.project_absent_actors(&mut actors, npcs, &turnover.due_areas);
    project_resident_actors(
        &mut actors,
        npcs,
        encounters,
        caravan,
        resident_nemi,
        &turnover.due_areas,
    );
    let actors = actors.finish();
    let world = WorldCheckpoint::capture(
        dungeon,
        waystones,
        shop_unlocks,
        collected,
        turnover,
        live,
        pickups,
        merchants,
    );
    Checkpoint {
        player,
        gear,
        actors,
        world,
    }
}

/// Shared sleep turnover used by both Sleep and Sleep and Save, alongside
/// area renewal and the respawn clock: every disposable corpse is cleared
/// (its unlooted loot is lost) and hidden, while consequential corpses
/// persist until looted, with their remaining stacks saved by the bed-save
/// snapshot. Cleared corpses stay on their entity so a later bed save still
/// records the kill; area renewal replaces them when due. The turnover
/// also expires the meal and clears every resident actor's temporary
/// statuses, reservations, and cooldowns for the morning.
pub(super) fn commit_sleep_effects(
    turnover: Turnover,
    clock: &mut RespawnClock,
    renewals: &mut MessageWriter<RenewArea>,
    pickup_renewals: &mut MessageWriter<RenewPickup>,
    (mut pools, ranks, mut meal): (DerivedPoolsItem, &AttributeRanks, Mut<Meal>),
    last_discovery: &mut LastDiscovery,
    merchants: &mut Query<&mut Merchant>,
    commands: &mut Commands,
    corpses: &Query<(Entity, &CorpseLoot, &EncounterClass), With<Dead>>,
    living_npcs: &mut Query<&mut Health, (Without<Dead>, Without<Player>)>,
    live: &mut LiveAreaRecords,
    placements: &Placements,
    collected: &mut CollectedPickups,
    hostility: &mut Hostility,
    statuses: &mut Query<&mut ActorStatuses>,
    event_log: &mut Option<ResMut<StatusEventLog>>,
) {
    let Turnover {
        next_clock,
        due_areas,
        due_pickups,
        hostility: next_hostility,
    } = turnover;
    *clock = next_clock;
    commands.trigger(SleepCommitted(PlutonianDate::from_day(clock.day)));
    for &area in &due_areas {
        if !live.is_absent(area) {
            renewals.write(RenewArea(area));
        }
    }
    // Regrowing pickups never renew their Area's encounters: resident
    // areas regrow through the pickup message now, and absent areas
    // forget the gathered IDs in `apply_sleep` so the next visit spawns
    // them again.
    for &id in &due_pickups {
        if let Some(placement) = placements.pickup(id)
            && !live.is_absent(placement.area)
        {
            pickup_renewals.write(RenewPickup(id));
        }
    }
    live.apply_sleep(clock.day, &due_areas, &due_pickups, placements, collected);
    *hostility = next_hostility;
    for mut merchant in merchants {
        merchant.restock_if_due(clock.day);
    }
    // Morning pools derive from the ranks confirmed for this night (which
    // may have just changed) with the meal expired, whether or not either
    // changed the values: applying unchanged effects is a no-op.
    let _ = meal.set_if_neq(Meal::default());
    // A committed night ends every temporary effect: instances,
    // reservations, and cooldowns clear on all resident actors, and the
    // event log resets so learned triggers are ready in the morning.
    // Callers reach this only after validation (plain Sleep) or a
    // successful write (Sleep and Save), so failed and cancelled nights
    // leave live status state untouched.
    for mut actor_statuses in statuses.iter_mut() {
        if !actor_statuses.is_empty() {
            actor_statuses.clear();
        }
    }
    if let Some(log) = event_log.as_deref_mut() {
        log.clear();
    }
    commands.trigger(crate::consumables::ClearTransientBombs);
    pools.apply(&ranks.effects());
    pools.health.restore();
    for mut health in living_npcs {
        if !health.is_full() {
            health.restore();
        }
    }
    last_discovery.0 = None;
    for (corpse, loot, class) in corpses {
        if class.is_disposable() {
            commands
                .entity(corpse)
                .insert(Visibility::Hidden)
                .insert(CorpseLoot::empty(loot.area));
        }
    }
}

/// The Area a bed belongs to: from its stable checkpoint identity when
/// it has one, otherwise from the Area instance that owns it. Unknown
/// checkpoint identities belong nowhere, so they never match.
pub fn bed_area(
    entity: Entity,
    areas: &Areas,
    beds: &Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: &Query<&AreaInstance>,
) -> Option<AreaId> {
    let (checkpoint, member) = beds.get(entity).ok()?;
    if let Some(checkpoint) = checkpoint {
        return areas.bed(checkpoint.0).map(|bed| bed.area);
    }
    member
        .and_then(|member| instances.get(member.0).ok())
        .map(|instance| instance.area)
}

pub fn reset_session(world: &mut World) {
    let mut query =
        world.query_filtered::<Entity, Or<(With<SessionEntity>, With<crate::world::AreaMember>)>>();
    let roots: Vec<_> = query.iter(world).collect();
    for root in roots {
        let _ = world.try_despawn(root);
    }
    // Any actor that survives the despawn still starts the new session
    // clean: checkpoints omit temporary statuses, so no instance,
    // reservation, or cooldown may ride a reused entity into the load.
    let mut surviving = world.query::<&mut ActorStatuses>();
    for mut statuses in surviving.iter_mut(world) {
        if !statuses.is_empty() {
            statuses.clear();
        }
    }
    if let Some(mut event_log) = world.get_resource_mut::<StatusEventLog>() {
        event_log.clear();
    }
    if let Some(mut events) = world.get_resource_mut::<Messages<ConfirmedStatusEvent>>() {
        events.clear();
    }
    let checkpoint = world.resource::<RunSave>().0.clone();
    let mut clock = checkpoint
        .as_ref()
        .map_or_else(RespawnClock::default, |save| {
            RespawnClock::from_world(&save.world.world)
        });
    let due: Vec<AreaId> = clock
        .last_kill_days
        .keys()
        .copied()
        .filter(|&area| clock.due(area))
        .collect();
    for &area in &due {
        clock.clear_kill(area);
    }
    let due_pickups: Vec<ContentId> = clock
        .gathered_pickup_days
        .keys()
        .copied()
        .filter(|&id| clock.pickup_due(id))
        .collect();
    for &id in &due_pickups {
        clock.clear_gathered_pickup(id);
    }
    world.insert_resource(clock);
    if let Some(save) = &checkpoint {
        // Collected pickups come from the checkpoint, minus any renewing
        // pickups already due on load: a bed save normally strips those
        // before writing, but clearing them here (with their clock
        // entries above, before any Area spawns) restores each due
        // source exactly once, in the startup Area and — through the
        // same collected set — in absent Areas on their next visit. The
        // checkpoint snapshot itself is untouched, so reloading an
        // earlier checkpoint still restores its original progress.
        let mut collected = save.world.collected_pickups.clone();
        for id in &due_pickups {
            collected.remove(id);
        }
        world.insert_resource(CollectedPickups(collected));
        world.insert_resource(save.gear.chests.clone());
        world.insert_resource(save.gear.weapon_rack.clone());
        world.insert_resource(save.world.waystones.clone());
        world.insert_resource(
            *save
                .world
                .dungeons
                .get(&OLD_RELAY)
                .expect("validated save contains Old Relay progress"),
        );
    } else {
        let stock = world
            .resource::<Placements>()
            .stock(world.resource::<Items>())
            .expect("starter chest stock was validated during loading");
        world.insert_resource(stock);
        world.insert_resource(WeaponRackStorage::<ItemKind>::default());
        world.insert_resource(CollectedPickups::default());
        world.insert_resource(DungeonProgress::default());
        world.insert_resource(WaystoneRepairs::default());
    }
    let startup = checkpoint.as_deref().map_or_else(AreaId::default, |save| {
        world
            .resource::<Areas>()
            .bed(save.player.checkpoint_bed)
            .expect("validated checkpoint bed is in the Area catalog")
            .area
    });
    let area_ids: Vec<AreaId> = world.resource::<Areas>().ids().collect();
    world.insert_resource(LiveAreaRecords::for_new_session(
        checkpoint.as_deref(),
        world.resource::<Npcs>(),
        world.resource::<Placements>(),
        &area_ids,
        &due,
        startup,
    ));
    world.insert_resource(Hostility::default());
    world.insert_resource(ShopUnlocks::default());
    world.insert_resource(ActiveMerchant::default());
    world.insert_resource(Dialogue::default());
    world.insert_resource(DialogueClick::default());
    world.insert_resource(Nearby::default());
    world.insert_resource(LootTarget::default());
    world.insert_resource(ActiveChest::default());
    world.insert_resource(ActiveRack::default());
    world.insert_resource(InventoryNotice::default());
    world.insert_resource(SaveNotice::default());
    world.insert_resource(ExperienceNotice::default());
    world.insert_resource(PlayerMenu::default());
    // Per-session UI state resets through SessionReset: the trigger runs
    // observers synchronously, so the reset completes before this returns.
    world.trigger(SessionReset);
    world.insert_resource(MovementInput::default());
    world.insert_resource(Orbit::default());
    world.insert_resource(crate::camera::ConversationFraming::default());
    world.resource_mut::<Messages<Hit>>().clear();
    world.resource_mut::<Messages<PowerHit>>().clear();
    world.resource_mut::<Messages<ConsumableHit>>().clear();
    world.resource_mut::<Messages<ConfirmedHit>>().clear();
    world.resource_mut::<Messages<ActorDefeated>>().clear();
    if let Some(mut transitions) =
        world.get_resource_mut::<Messages<crate::quest::QuestTransition>>()
    {
        transitions.clear();
    }
    if let Some(mut learned) = world.get_resource_mut::<Messages<crate::crafting::RecipeLearned>>()
    {
        learned.clear();
    }
}

pub(super) fn restore_actors(world: &mut World) {
    for mut relevance in world
        .query::<&mut crate::simulation_level::ActorRelevance>()
        .iter_mut(world)
    {
        *relevance = crate::simulation_level::ActorRelevance::active();
    }
    // Restoration starts clean even when actors are reused: checkpoints
    // omit temporary statuses, so every resident actor's instances,
    // reservations, and cooldowns clear and learned triggers are ready,
    // whatever state the reused entities carried into the load.
    for mut actor_statuses in world.query::<&mut ActorStatuses>().iter_mut(world) {
        if !actor_statuses.is_empty() {
            actor_statuses.clear();
        }
    }
    if let Some(mut log) = world.get_resource_mut::<StatusEventLog>() {
        log.clear();
    }
    world.trigger(crate::consumables::ClearTransientBombs);
    world.resource_scope(|world, run: Mut<RunSave>| {
        if let Some(save) = run.checkpoint() {
            restore_checkpoint(world, save);
        }
    });
    world.flush();
}

fn restore_checkpoint(world: &mut World, save: &Snapshot) {
    world
        .resource_mut::<ShopUnlocks>()
        .replace(save.world.world.unlocked_shops.clone());
    restore_checkpoint_actors(world, save);
    let clock = RespawnClock::from_world(&save.world.world);
    let mut hostility = world.resource_mut::<Hostility>();
    hostility.clone_from(&save.world.world.hostile_groups);
    hostility.renew(|area| clock.due(area));
    for mut merchant in world.query::<&mut Merchant>().iter_mut(world) {
        if let Some(saved) = save.world.merchants.get(&merchant.id()) {
            merchant.apply_saved(saved);
        }
    }
    if world
        .resource::<QuestJournal>()
        .has_occurred(QuestAction::RecoveredCore)
    {
        let cores: Vec<Entity> = world
            .query::<(Entity, &Target)>()
            .iter(world)
            .filter_map(|(entity, &target)| (target == Target::Core).then_some(entity))
            .collect();
        for entity in cores {
            world.despawn(entity);
        }
    }
}
