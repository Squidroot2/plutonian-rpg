use super::capture::EncounterToSave;
use super::*;
use crate::dialogue::DialogueCatalog;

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
    let mut experience = *experience;
    let mut progress = *progress;
    let mut xp_earned = 0;
    let mut points_earned = 0;
    let mut skill_points_earned = 0;
    if Experience::required(progress.level).is_some() {
        let previous_skill_pool = progress.skill_unspent;
        xp_earned = journal.pending_completion_xp();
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
struct ConfirmedRest {
    ranks: AttributeRanks,
    progress: CharacterProgress,
    skills: SkillRanks,
    modifiers: SkillModifiers,
}

/// Resolve the morning outcome for a rest. A confirmed joint allocation
/// must revalidate budgets, requirements, connectivity, and projected
/// level against the live confirmed state and this fresh projection;
/// without one both balances bank in full at the starting ranks, which
/// must themselves still form a valid learned build at commit.
fn confirmed_outcome(
    allocation: &Option<ValidatedAllocation>,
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

/// Commit a projected rest live: record it, drain the queued XP so the
/// experience system never awards it a second time, and install the
/// projected XP and level with both confirmed rank sets, their derived
/// effects, and the banked remainders together. A level gained this way
/// celebrates exactly once.
fn apply_projected_rest(
    journal: &mut QuestJournal,
    ranks: &mut AttributeRanks,
    skill_ranks: &mut SkillRanks,
    modifiers: &mut SkillModifiers,
    experience: &mut Experience,
    progress: &mut CharacterProgress,
    confirmed: &ConfirmedRest,
    projected: &ProjectedRest,
    experience_notice: &mut ExperienceNotice,
    player: Entity,
    commands: &mut Commands,
) {
    journal.record(QuestAction::RestedAtBed);
    let _ = journal.take_completion_xp();
    let previous_level = progress.level;
    *ranks = confirmed.ranks.clone();
    *skill_ranks = confirmed.skills.clone();
    *modifiers = confirmed.modifiers.clone();
    *experience = projected.experience;
    *progress = confirmed.progress;
    if projected.xp_earned > 0 {
        experience_notice.show_award(projected.xp_earned);
    }
    if projected.points_earned > 0 && projected.progress.level > previous_level {
        commands.trigger(LevelGained {
            player,
            level: projected.progress.level,
            points: projected.points_earned,
            skill_points: projected.skill_points_earned,
            from_rest: true,
        });
    }
}

/// The first requested bed whose stable identity resolves to the
/// player's Area, with its confirmed allocation. Mismatched and unknown
/// beds never match, so they never apply sleep effects.
fn select_checkpoint_bed(
    requested: &[(Entity, Option<ValidatedAllocation>)],
    beds: &Query<&CheckpointBed>,
    area: AreaId,
) -> Option<(ContentId, Option<ValidatedAllocation>)> {
    requested.iter().find_map(|(entity, allocation)| {
        beds.get(*entity)
            .ok()
            .map(|bed| bed.0)
            .filter(|id| checkpoint_origin(*id).is_some_and(|origin| origin.area == area))
            .map(|id| (id, allocation.clone()))
    })
}

/// Capture and validate morning progression for a bed snapshot.
///
/// Every checkpoint validates confirmed perk ranks against the skill
/// catalog before touching disk or live state.
fn capture_bed_progression(
    confirmed_ranks: &AttributeRanks,
    saved_progress: CharacterProgress,
    confirmed_skills: &SkillRanks,
    skills: &Skills,
) -> Result<SavedProgress, String> {
    let progression = SavedProgress::capture(confirmed_ranks, saved_progress, confirmed_skills);
    progression.validate_skills(skills)?;
    Ok(progression)
}

fn assemble_bed_snapshot(
    player_name: &crate::player::PlayerName,
    checkpoint_bed: ContentId,
    background: Option<&BackgroundId>,
    appearance: &crate::player::PlayerAppearance,
    order_rank: OrderRank,
    projected: &ProjectedRest,
    inventory: &Inventory,
    equipment: &Equipment,
    chests: &ChestStorage,
    weapon_rack: &WeaponRackStorage,
    dungeon: &DungeonProgress,
    waystones: &WaystoneRepairs,
    known_powers: &KnownPowers,
    (equipped_consumable, lantern): (
        &crate::inventory::EquippedConsumable,
        &crate::lantern::LanternState,
    ),
    known_recipes: &crate::crafting::KnownRecipes,
    (discovered_locations, visited_areas): (&DiscoveredLocations, &VisitedAreas),
    progression: SavedProgress,
    scrip: Scrip,
    (hostility, shop_unlocks, next_clock, due, due_pickups, collected, npcs, live): (
        &Hostility,
        &ShopUnlocks,
        &RespawnClock,
        &[AreaId],
        &[ContentId],
        &CollectedPickups,
        &Npcs,
        &LiveAreaRecords,
    ),
    (encounters, pickups, caravan, resident_nemi, merchants): (
        &Query<EncounterToSave>,
        &Query<(&Pickup, &Transform, &PickupArea), Without<PlacedPickup>>,
        &Query<
            (
                &NpcId,
                &Transform,
                &FleeState,
                Has<Dead>,
                Option<&CorpseLoot>,
            ),
            (Without<Nemi>, Without<Player>),
        >,
        Option<(&Transform, &FleeState, &ExperienceReward, bool)>,
        &Query<&mut Merchant>,
    ),
    experience: Experience,
) -> Snapshot {
    let saved_encounters = capture_encounters(encounters, due);
    let saved_corpse_loot = capture_corpse_loot(encounters, &saved_encounters);
    // Absent Areas contribute their checkpoint view from the live records;
    // resident capture above always wins for entities that are present.
    let (absent_encounters, absent_loot, absent_contributions) = live.absent_encounters(due);
    let mut merged_encounters = absent_encounters;
    merged_encounters.extend(saved_encounters);
    let mut merged_loot = absent_loot;
    merged_loot.extend(saved_corpse_loot);
    let mut merged_npcs = live.absent_npcs(npcs);
    merged_npcs.extend(capture_npcs(
        npcs,
        caravan,
        resident_nemi.map(|(pose, flee, _, dead)| (pose, flee, dead)),
    ));
    let mut merged_experience = capture_experience(
        experience,
        resident_nemi.map(|(_, _, reward, dead)| (dead, reward)),
        encounters,
    );
    merged_experience
        .encounter_contributions
        .extend(absent_contributions);
    merged_experience.player = projected.experience;
    retain_live_contributions(
        &mut merged_experience,
        &merged_encounters,
        &merged_npcs,
        live,
    );
    let merged_pickups = merge_loose_pickups(live, pickups);
    let merged_merchants = merged_merchants(live, merchants, next_clock.day);
    Snapshot {
        player_name: player_name.0.clone(),
        checkpoint_bed,
        background: background.copied(),
        appearance: appearance.clone(),
        order_rank,
        journal: projected.journal.snapshot(),
        inventory: inventory.clone(),
        equipment: equipment.clone(),
        chests: chests.clone(),
        weapon_rack: weapon_rack.clone(),
        dungeons: BTreeMap::from([(OLD_RELAY, *dungeon)]),
        waystones: waystones.clone(),
        powers: known_powers.clone(),
        equipped_consumable: equipped_consumable.kind(),
        lantern: *lantern,
        recipes: known_recipes.clone(),
        // Bed checkpoints describe the morning after sleep.
        meal: Meal::default(),
        discovered_locations: discovered_locations.clone(),
        visited_areas: visited_areas.clone(),
        pickups: merged_pickups,
        encounters: merged_encounters,
        corpse_loot: merged_loot,
        progression,
        experience: merged_experience,
        scrip,
        world: SavedWorld {
            hostile_groups: {
                let mut rested = hostility.clone();
                rested.renew(|area| due.contains(&area));
                rested
            },
            unlocked_shops: shop_unlocks.unlocked().collect(),
            day: next_clock.day,
            last_kill_days: next_clock.last_kill_days.clone(),
            gathered_pickup_days: next_clock.gathered_pickup_days.clone(),
            auditor_meeting_day: next_clock.auditor_meeting_day,
        },
        collected_pickups: collected_pickups_after_renewal(collected, due_pickups),
        npcs: merged_npcs,
        merchants: merged_merchants,
    }
}

pub(crate) fn save_at_bed(
    (mut requests, combat): (
        MessageReader<SaveAtBed>,
        Option<Res<crate::combat::CombatState>>,
    ),
    beds: Query<&CheckpointBed>,
    mut player: Query<
        (
            Entity,
            &Player,
            &crate::player::PlayerName,
            (
                Option<&BackgroundId>,
                &crate::player::PlayerAppearance,
                &OrderRank,
            ),
            DerivedPools,
            (
                &mut AttributeRanks,
                &mut CharacterProgress,
                &mut Experience,
                &mut SkillRanks,
                &mut SkillModifiers,
            ),
            &Scrip,
            &Inventory,
            &Equipment,
            (
                &KnownPowers,
                &crate::inventory::EquippedConsumable,
                &crate::lantern::LanternState,
            ),
            &crate::crafting::KnownRecipes,
            &mut Meal,
            (&DiscoveredLocations, &VisitedAreas),
            &mut LastDiscovery,
        ),
        (Without<Dead>, Without<Nemi>, Without<EncounterId>),
    >,
    nemi: Query<(&Transform, &FleeState, &ExperienceReward, Has<Dead>), With<Nemi>>,
    encounters: Query<EncounterToSave>,
    pickups: Query<(&Pickup, &Transform, &PickupArea), Without<PlacedPickup>>,
    caravan: Query<
        (
            &NpcId,
            &Transform,
            &FleeState,
            Has<Dead>,
            Option<&CorpseLoot>,
        ),
        (Without<Nemi>, Without<Player>),
    >,
    (next, mut collected, placements, npcs, skills, items): (
        Res<NextState<GameState>>,
        ResMut<CollectedPickups>,
        Res<Placements>,
        Res<Npcs>,
        Res<Skills>,
        Res<Items>,
    ),
    (mut journal, chests, weapon_rack, dungeon, waystones, mut hostility, shop_unlocks, catalog): (
        ResMut<QuestJournal>,
        Res<ChestStorage>,
        Res<WeaponRackStorage>,
        Res<DungeonProgress>,
        Res<WaystoneRepairs>,
        ResMut<Hostility>,
        Res<ShopUnlocks>,
        Option<Res<DialogueCatalog>>,
    ),
    mut slot: ResMut<SaveSlot>,
    mut run: ResMut<RunSave>,
    mut notice: ResMut<SaveNotice>,
    (
        mut clock,
        mut renewals,
        mut pickup_renewals,
        mut merchants,
        mut live,
        mut experience_notice,
        mut statuses,
        mut event_log,
    ): (
        ResMut<RespawnClock>,
        MessageWriter<RenewArea>,
        MessageWriter<RenewPickup>,
        Query<&mut Merchant>,
        ResMut<LiveAreaRecords>,
        ResMut<ExperienceNotice>,
        Query<&mut ActorStatuses>,
        Option<ResMut<StatusEventLog>>,
    ),
    mut commands: Commands,
    corpses: Query<(Entity, &CorpseLoot, &EncounterClass), With<Dead>>,
    mut living_npcs: Query<&mut Health, (Without<Dead>, Without<Player>)>,
) {
    if combat.as_deref() == Some(&crate::combat::CombatState::Engaged) {
        requests.clear();
        return;
    }
    let requested: Vec<(Entity, Option<ValidatedAllocation>)> = requests
        .read()
        .map(|request| (request.bed, request.allocation.clone()))
        .collect();
    if !matches!(*next, NextState::Unchanged) {
        return;
    }
    let Ok((
        player_entity,
        player,
        name,
        (background, appearance, &order_rank),
        player_pools,
        (mut ranks, mut progress, mut experience, mut skill_ranks, mut modifiers),
        scrip,
        inventory,
        equipment,
        (known_powers, equipped_consumable, lantern),
        known_recipes,
        player_meal,
        exploration,
        mut last_discovery,
    )) = player.single_mut()
    else {
        return;
    };
    let Some((checkpoint_bed, allocation)) = select_checkpoint_bed(&requested, &beds, player.area)
    else {
        return;
    };
    if inn_bed_refuses_sleep(checkpoint_bed, &journal, catalog.as_deref()) {
        return;
    }
    // Project the rest on copies so the checkpoint includes its outcome
    // without mutating live state: if validation or the write below fails,
    // the projection is dropped and the live journal, XP, and progression
    // still show the night unfinished. Revalidate the confirmed allocation
    // against this fresh projection before anything is captured.
    let projected = project_rest(&journal, &experience, &progress);
    let Some(confirmed) = confirmed_outcome(&allocation, &ranks, &skill_ranks, &projected, &skills)
    else {
        warn!("Confirmed sleep allocation rejected at the bed save");
        *notice = SaveNotice {
            text: Some("Could not save."),
            remaining: SAVE_NOTICE_DURATION_SECONDS,
        };
        return;
    };
    let saved_progress = confirmed.progress;
    let progression =
        match capture_bed_progression(&confirmed.ranks, saved_progress, &confirmed.skills, &skills)
        {
            Ok(progression) => progression,
            Err(error) => {
                warn!("Could not save game: {error}");
                *notice = SaveNotice {
                    text: Some("Could not save."),
                    remaining: SAVE_NOTICE_DURATION_SECONDS,
                };
                return;
            }
        };
    let (next_clock, due, due_pickups) = next_sleep_clock(&clock);
    // Nemi may be absent with her Area; her checkpoint state then comes
    // from the absent records inside `assemble_bed_snapshot` instead of a
    // resident capture. When neither source has her, snapshot validation
    // rejects the save and the player gets the normal "Could not save."
    // notice below.
    let snapshot = assemble_bed_snapshot(
        name,
        checkpoint_bed,
        background,
        appearance,
        order_rank,
        &projected,
        inventory,
        equipment,
        &chests,
        &weapon_rack,
        &dungeon,
        &waystones,
        known_powers,
        (equipped_consumable, lantern),
        known_recipes,
        exploration,
        progression,
        *scrip,
        (
            &hostility,
            &shop_unlocks,
            &next_clock,
            &due,
            &due_pickups,
            &collected,
            &npcs,
            &live,
        ),
        (
            &encounters,
            &pickups,
            &caravan,
            nemi.single().ok(),
            &merchants,
        ),
        *experience,
    );
    // Custody of uniquely transferable copies is catalog-aware, so
    // the write path validates it here: a checkpoint that loading
    // would reject must fail the save now, not replace the rollback
    // checkpoint with an unloadable file.
    let saved = snapshot
        .validate_unique_custody(&items)
        .map_err(std::io::Error::other)
        .and_then(|()| slot.save(snapshot, &mut run));
    let text = match saved {
        Ok(()) => {
            commit_sleep_effects(
                &mut clock,
                next_clock,
                due,
                due_pickups,
                &mut renewals,
                &mut pickup_renewals,
                (player_pools, &confirmed.ranks, player_meal),
                &mut last_discovery,
                &mut merchants,
                &mut commands,
                &corpses,
                &mut living_npcs,
                &mut live,
                &placements,
                &mut collected,
                &mut hostility,
                &mut statuses,
                &mut event_log,
            );
            // The write succeeded, so commit the same projected rest and
            // confirmed joint allocation live that the checkpoint captured.
            apply_projected_rest(
                &mut journal,
                &mut ranks,
                &mut skill_ranks,
                &mut modifiers,
                &mut experience,
                &mut progress,
                &confirmed,
                &projected,
                &mut experience_notice,
                player_entity,
                &mut commands,
            );
            "Game saved."
        }
        Err(error) => {
            warn!("Could not save game: {error}");
            "Could not save."
        }
    };
    *notice = SaveNotice {
        text: Some(text),
        remaining: SAVE_NOTICE_DURATION_SECONDS,
    };
}

/// Merge resident loose pickups into the absent Areas' live records.
/// Stacks carry no key, so each resident stack supersedes at most one equal
/// absent entry. Residents never match each other, so two identical stacks
/// at one pose stay two stacks.
fn merge_loose_pickups(
    live: &LiveAreaRecords,
    pickups: &Query<(&Pickup, &Transform, &PickupArea), Without<PlacedPickup>>,
) -> Vec<SavedPickup> {
    let mut merged = live.absent_pickups();
    let mut residents = Vec::new();
    for (&stack, transform, owner) in pickups.iter() {
        let resident = SavedPickup {
            stack,
            area: owner.0,
            position: transform.translation.to_array(),
        };
        if let Some(index) = merged.iter().position(|saved| saved == &resident) {
            merged.remove(index);
        }
        residents.push(resident);
    }
    merged.append(&mut residents);
    merged
}

/// Keep only contribution credit the merged checkpoint view still shows
/// alive: resident capture supersedes absent records, so credit for an
/// actor the merged view shows defeated must not leak into the checkpoint.
fn retain_live_contributions(
    experience: &mut SavedExperience,
    encounters: &BTreeMap<EncounterId, SavedEncounter>,
    npcs: &BTreeMap<NpcId, SavedNpc>,
    live: &LiveAreaRecords,
) {
    experience.encounter_contributions.retain(|id| {
        encounters
            .get(id)
            .is_some_and(|encounter| !encounter.actor.dead)
    });
    if live.absent_nemi_contributed() && npcs.get(&NpcId::Nemi).is_some_and(|nemi| !nemi.actor.dead)
    {
        experience.npc_contributions.insert(NpcId::Nemi);
    }
}

/// Absent Areas contribute their saved merchant state from the live
/// records; resident merchants save their post-sleep state on top.
fn merged_merchants(
    live: &LiveAreaRecords,
    merchants: &Query<&mut Merchant>,
    day: u32,
) -> BTreeMap<ShopId, SavedMerchant> {
    let mut merged = live.absent_merchants(day);
    merged.extend(
        merchants
            .iter()
            .map(|merchant| (merchant.id(), merchant.saved_after_sleep(day))),
    );
    merged
}

/// Shared sleep turnover used by both Sleep and Sleep and Save, alongside
/// area renewal and the respawn clock: every disposable corpse is cleared
/// (its unlooted loot is lost) and hidden, while consequential corpses
/// persist until looted, with their remaining stacks saved by the bed-save
/// snapshot. Cleared corpses stay on their entity so a later bed save still
/// records the kill; area renewal replaces them when due. The turnover
/// also expires the meal and clears every resident actor's temporary
/// statuses, reservations, and cooldowns for the morning.
fn commit_sleep_effects(
    clock: &mut RespawnClock,
    next: RespawnClock,
    due: Vec<AreaId>,
    due_pickups: Vec<ContentId>,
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
    *clock = next;
    commands.trigger(SleepCommitted(PlutonianDate::from_day(clock.day)));
    for &area in &due {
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
    live.apply_sleep(clock.day, &due, &due_pickups, placements, collected);
    hostility.renew(|area| due.contains(&area));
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
    beds: &Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: &Query<&AreaInstance>,
) -> Option<AreaId> {
    let (checkpoint, member) = beds.get(entity).ok()?;
    if let Some(checkpoint) = checkpoint {
        return checkpoint_origin(checkpoint.0).map(|origin| origin.area);
    }
    member
        .and_then(|member| instances.get(member.0).ok())
        .map(|instance| instance.area)
}

pub(super) fn sleep_without_saving(
    (mut requests, combat): (
        MessageReader<SleepWithoutSaving>,
        Option<Res<crate::combat::CombatState>>,
    ),
    beds: Query<(Option<&CheckpointBed>, Option<&AreaMember>), With<Bed>>,
    instances: Query<&AreaInstance>,
    mut player: Query<
        (
            Entity,
            &Player,
            DerivedPools,
            &mut AttributeRanks,
            &mut CharacterProgress,
            &mut Experience,
            &mut SkillRanks,
            &mut SkillModifiers,
            &mut Meal,
            &mut LastDiscovery,
        ),
        (Without<Dead>, Without<Nemi>, Without<EncounterId>),
    >,
    skills: Res<Skills>,
    mut clock: ResMut<RespawnClock>,
    mut renewals: MessageWriter<RenewArea>,
    mut merchants: Query<&mut Merchant>,
    mut notice: ResMut<SaveNotice>,
    mut experience_notice: ResMut<ExperienceNotice>,
    mut commands: Commands,
    corpses: Query<(Entity, &CorpseLoot, &EncounterClass), With<Dead>>,
    mut living_npcs: Query<&mut Health, (Without<Dead>, Without<Player>)>,
    (
        placements,
        mut collected,
        mut live,
        mut statuses,
        mut event_log,
        mut hostility,
        mut pickup_renewals,
    ): (
        Res<Placements>,
        ResMut<CollectedPickups>,
        ResMut<LiveAreaRecords>,
        Query<&mut ActorStatuses>,
        Option<ResMut<StatusEventLog>>,
        ResMut<Hostility>,
        MessageWriter<RenewPickup>,
    ),
    mut journal: ResMut<QuestJournal>,
    catalog: Option<Res<DialogueCatalog>>,
) {
    if combat.as_deref() == Some(&crate::combat::CombatState::Engaged) {
        requests.clear();
        return;
    }
    let requested: Vec<(Entity, Option<ValidatedAllocation>)> = requests
        .read()
        .map(|request| (request.bed, request.allocation.clone()))
        .collect();
    let Ok((
        player_entity,
        player,
        pools,
        mut ranks,
        mut progress,
        mut experience,
        mut skill_ranks,
        mut modifiers,
        meal,
        mut last_discovery,
    )) = player.single_mut()
    else {
        return;
    };
    // Only a bed in the player's current Area may apply sleep effects.
    let Some((request, allocation)) = requested
        .iter()
        .find(|(entity, _)| bed_area(*entity, &beds, &instances) == Some(player.area))
    else {
        return;
    };
    let gated = beds
        .get(*request)
        .ok()
        .and_then(|(checkpoint, _)| checkpoint)
        .is_some_and(|checkpoint| {
            inn_bed_refuses_sleep(checkpoint.0, &journal, catalog.as_deref())
        });
    if gated {
        return;
    }
    // Project this rest and revalidate any confirmed joint allocation
    // against the fresh projection before committing anything live.
    let projected = project_rest(&journal, &experience, &progress);
    let Some(confirmed) = confirmed_outcome(allocation, &ranks, &skill_ranks, &projected, &skills)
    else {
        warn!("Confirmed sleep allocation rejected for plain sleep");
        return;
    };
    let (next, due, due_pickups) = next_sleep_clock(&clock);
    commit_sleep_effects(
        &mut clock,
        next,
        due,
        due_pickups,
        &mut renewals,
        &mut pickup_renewals,
        (pools, &confirmed.ranks, meal),
        &mut last_discovery,
        &mut merchants,
        &mut commands,
        &corpses,
        &mut living_npcs,
        &mut live,
        &placements,
        &mut collected,
        &mut hostility,
        &mut statuses,
        &mut event_log,
    );
    apply_projected_rest(
        &mut journal,
        &mut ranks,
        &mut skill_ranks,
        &mut modifiers,
        &mut experience,
        &mut progress,
        &confirmed,
        &projected,
        &mut experience_notice,
        player_entity,
        &mut commands,
    );
    *notice = SaveNotice {
        text: Some("A new day dawns."),
        remaining: SAVE_NOTICE_DURATION_SECONDS,
    };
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
            RespawnClock::from_world(&save.world)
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
        let mut collected = save.collected_pickups.clone();
        for id in &due_pickups {
            collected.remove(id);
        }
        world.insert_resource(CollectedPickups(collected));
        world.insert_resource(save.chests.clone());
        world.insert_resource(save.weapon_rack.clone());
        world.insert_resource(save.waystones.clone());
        world.insert_resource(
            *save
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
        checkpoint_origin(save.checkpoint_bed)
            .expect("validated checkpoint bed resolves to an origin")
            .area
    });
    let area_ids: Vec<AreaId> = world.resource::<crate::content::Areas>().ids().collect();
    world.insert_resource(LiveAreaRecords::for_new_session(
        checkpoint.as_deref(),
        world.resource::<Npcs>(),
        world.resource::<Placements>(),
        world.get_resource::<crate::content::WorldRules>(),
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

pub(super) fn restore_actors(
    run: Res<RunSave>,
    (journal, npcs, placements): (Res<QuestJournal>, Res<Npcs>, Res<Placements>),
    rules: Option<Res<crate::content::WorldRules>>,
    mut hostility: ResMut<Hostility>,
    mut nemi: Query<
        (
            Entity,
            &mut Transform,
            &mut Health,
            &mut FleeState,
            &mut ExperienceReward,
        ),
        (With<Nemi>, Without<EncounterId>),
    >,
    mut encounters: Query<
        (
            Entity,
            &EncounterId,
            &mut Transform,
            &mut Health,
            &mut CorpseLoot,
            &mut ExperienceReward,
            &EncounterClass,
            Has<crate::sawjaw::Sawjaw>,
        ),
        Without<Nemi>,
    >,
    mut stationed_speakers: Query<
        (
            Entity,
            &NpcId,
            &mut Transform,
            &mut Health,
            &mut FleeState,
            Option<&mut CorpseLoot>,
            Option<&mut Inventory>,
        ),
        (With<NpcId>, Without<Nemi>, Without<EncounterId>),
    >,
    quest_targets: Query<(Entity, &Target)>,
    mut merchants: Query<&mut Merchant>,
    mut shop_unlocks: ResMut<ShopUnlocks>,
    mut commands: Commands,
    mut statuses: Query<&mut ActorStatuses>,
    mut relevances: Query<&mut crate::simulation_level::ActorRelevance>,
    mut event_log: Option<ResMut<StatusEventLog>>,
) {
    for mut relevance in &mut relevances {
        *relevance = crate::simulation_level::ActorRelevance::active();
    }
    // Restoration starts clean even when actors are reused: checkpoints
    // omit temporary statuses, so every resident actor's instances,
    // reservations, and cooldowns clear and learned triggers are ready,
    // whatever state the reused entities carried into the load.
    for mut actor_statuses in &mut statuses {
        if !actor_statuses.is_empty() {
            actor_statuses.clear();
        }
    }
    if let Some(log) = event_log.as_deref_mut() {
        log.clear();
    }
    commands.trigger(crate::consumables::ClearTransientBombs);
    let Some(save) = run.checkpoint() else {
        return;
    };
    shop_unlocks.replace(save.world.unlocked_shops.clone());
    if let Ok((entity, mut transform, mut health, mut nemi, mut reward)) = nemi.single_mut() {
        if let Some(saved) = save.npcs.get(&NpcId::Nemi) {
            saved.restore(
                &mut transform,
                &mut health,
                &mut nemi,
                &mut commands.entity(entity),
            );
        }
        reward.player_contributed = save.experience.npc_contributions.contains(&NpcId::Nemi);
    }
    for (entity, &id, mut transform, mut health, mut flee, mut loot, mut bag) in
        &mut stationed_speakers
    {
        if npcs.persists_in_checkpoint(id)
            && !NpcId::CARAVAN.contains(&id)
            && let Some(saved) = save.npcs.get(&id)
            && saved
                .authored_post(id, &placements, rules.as_deref())
                .is_none()
        {
            saved.restore(
                &mut transform,
                &mut health,
                &mut flee,
                &mut commands.entity(entity),
            );
            if let Some(loot) = &mut loot {
                if saved.actor.dead {
                    loot.stacks.clone_from(&saved.corpse_loot.stacks);
                    loot.scrip = saved.corpse_loot.scrip;
                    // The fresh catalog loadout still carries the
                    // holder's unique item; the saved corpse stacks
                    // are now authoritative, so no second copy may
                    // ride in the dead holder's bag. The bag copy
                    // goes whenever the item was already issued to
                    // the player or the corpse stacks carry it.
                    if let Some(bag) = &mut bag {
                        let duplicates: Vec<ItemKind> = bag
                            .entries()
                            .map(|entry| entry.item)
                            .filter(|&item| {
                                journal.is_unique_item_issued(item)
                                    || saved
                                        .corpse_loot
                                        .stacks
                                        .iter()
                                        .any(|stack| stack.item == item)
                            })
                            .collect::<std::collections::BTreeSet<_>>()
                            .into_iter()
                            .collect();
                        for item in duplicates {
                            // The whole rebuilt bag quantity goes:
                            // the saved corpse stacks are
                            // authoritative for every copy.
                            let quantity = bag.count(item);
                            assert!(
                                bag.remove(item, quantity),
                                "the catalogued holder carries {item} until it is issued"
                            );
                        }
                    }
                } else {
                    loot.stacks.clear();
                    loot.scrip = 0;
                }
            }
        }
    }
    let clock = RespawnClock::from_world(&save.world);
    hostility.clone_from(&save.world.hostile_groups);
    hostility.renew(|area| clock.due(area));
    for (entity, id, mut transform, mut health, mut loot, mut reward, class, sawjaw) in
        &mut encounters
    {
        // A due area rebuilds its disposable population from freshly spawned
        // actors. Consequential individuals keep their saved state regardless.
        if class.is_disposable() && clock.due(loot.area) {
            continue;
        }
        if let Some(encounter) = save.encounters.get(id) {
            // Keep guards at their posts and living Sawjaws at the current holds.
            // A saved roost may belong to a chamber that has since moved.
            if (sawjaw || matches!(id, EncounterId::Guard(_))) && !encounter.actor.dead {
                health.restore();
            } else {
                encounter
                    .actor
                    .restore(&mut transform, &mut health, &mut commands.entity(entity));
            }
            reward.player_contributed =
                class.is_consequential() && save.experience.encounter_contributions.contains(id);
            if encounter.actor.dead {
                match save.corpse_loot.get(id) {
                    Some(saved_loot) if !saved_loot.is_empty() => {
                        loot.stacks.clone_from(&saved_loot.stacks);
                        loot.scrip = saved_loot.scrip;
                    }
                    // No un-hide here: reset_session despawns every
                    // SessionEntity root on entering Loading, so restore
                    // always runs against freshly spawned visible actors.
                    _ => {
                        loot.stacks.clear();
                        loot.scrip = 0;
                        commands.entity(entity).insert(Visibility::Hidden);
                    }
                }
            }
        }
    }
    for mut merchant in &mut merchants {
        if let Some(saved) = save.merchants.get(&merchant.id()) {
            merchant.apply_saved(saved);
        }
    }
    if journal.has_occurred(QuestAction::RecoveredCore) {
        for (entity, &target) in &quest_targets {
            if target == Target::Core {
                commands.entity(entity).despawn();
            }
        }
    }
}
