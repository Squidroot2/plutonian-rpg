use super::capture::EncounterToSave;
use super::*;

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
            *clock.last_kill_mut(loot.area) = Some(day);
        }
    }
}

pub(crate) fn save_at_bed(
    mut requests: MessageReader<SaveAtBed>,
    beds: Query<(), With<Bed>>,
    mut player: Query<
        (
            &Player,
            &crate::player::PlayerName,
            Option<&BackgroundId>,
            DerivedPools,
            &AttributeRanks,
            &CharacterProgress,
            &Experience,
            &Scrip,
            &Inventory,
            &Equipment,
            &KnownPowers,
            &crate::crafting::KnownRecipes,
            &mut Meal,
            &DiscoveredLocations,
            &mut LastDiscovery,
        ),
        (Without<Dead>, Without<Nemi>, Without<EncounterId>),
    >,
    nemi: Query<
        (
            &Transform,
            &Health,
            &FleeState,
            &ExperienceReward,
            Has<Dead>,
        ),
        With<Nemi>,
    >,
    encounters: Query<EncounterToSave>,
    pickups: Query<(&Pickup, &Transform), Without<PlacedPickup>>,
    caravan: Query<
        (&NpcId, &Transform, &Health, &FleeState, Has<Dead>),
        (Without<Nemi>, Without<Player>),
    >,
    (next, collected, placements): (
        Res<NextState<GameState>>,
        Res<CollectedPickups>,
        Res<Placements>,
    ),
    (journal, chests, weapon_rack, dungeon, security, shop_unlocks): (
        Res<QuestJournal>,
        Res<ChestStorage>,
        Res<WeaponRackStorage>,
        Res<DungeonProgress>,
        Res<OutpostSecurity>,
        Res<ShopUnlocks>,
    ),
    mut slot: ResMut<SaveSlot>,
    mut run: ResMut<RunSave>,
    mut notice: ResMut<SaveNotice>,
    (mut clock, mut renewals, mut merchants): (
        ResMut<RespawnClock>,
        MessageWriter<RenewArea>,
        Query<&mut Merchant>,
    ),
    mut commands: Commands,
    corpses: Query<(Entity, &CorpseLoot, &EncounterClass), With<Dead>>,
) {
    if !requests.read().any(|request| beds.contains(request.0))
        || !matches!(*next, NextState::Unchanged)
    {
        return;
    }
    let Ok((
        player,
        name,
        background,
        player_pools,
        ranks,
        progress,
        experience,
        scrip,
        inventory,
        equipment,
        known_powers,
        known_recipes,
        player_meal,
        discovered_locations,
        mut last_discovery,
    )) = player.single_mut()
    else {
        return;
    };
    let Ok((pose, health, nemi, nemi_reward, nemi_dead)) = nemi.single() else {
        return;
    };
    if player.area != Area::Surface {
        return;
    }
    let (next_clock, due) = next_sleep_clock(&clock);
    let saved_encounters = capture_encounters(&encounters, &due);
    let saved_corpse_loot = capture_corpse_loot(&encounters, &saved_encounters);
    let snapshot = Snapshot {
        player_name: name.0.clone(),
        background: background.copied(),
        journal: journal.snapshot(),
        inventory: inventory.clone(),
        equipment: equipment.clone(),
        chests: chests.clone(),
        weapon_rack: weapon_rack.clone(),
        dungeons: BTreeMap::from([(OLD_RELAY, *dungeon)]),
        powers: known_powers.clone(),
        recipes: known_recipes.clone(),
        // Bed checkpoints describe the morning after sleep.
        meal: Meal::default(),
        discovered_locations: discovered_locations.clone(),
        pickups: pickups
            .iter()
            .map(|(&stack, transform)| SavedPickup {
                stack,
                position: transform.translation.to_array(),
            })
            .collect(),
        encounters: saved_encounters,
        corpse_loot: saved_corpse_loot,
        progression: SavedProgress::capture(ranks, *progress),
        experience: capture_experience(*experience, nemi_dead, nemi_reward, &encounters),
        scrip: *scrip,
        world: SavedWorld {
            guards_hostile: security.hostile,
            tovan_shop_unlocked: shop_unlocks.tovan,
            day: next_clock.day,
            surface_last_kill: next_clock.surface_last_kill,
            relay_last_kill: next_clock.relay_last_kill,
        },
        collected_pickups: collected_pickups_after_renewal(&collected, &placements, &due),
        npcs: capture_npcs(&caravan, (pose, health, nemi, nemi_dead)),
        merchants: merchants
            .iter()
            .map(|merchant| (merchant.id(), merchant.saved_after_sleep(next_clock.day)))
            .collect(),
    };
    let text = match slot.save(snapshot, &mut run) {
        Ok(()) => {
            commit_sleep_effects(
                &mut clock,
                next_clock,
                due,
                &mut renewals,
                (player_pools, ranks, player_meal),
                &mut last_discovery,
                &mut merchants,
                &mut commands,
                &corpses,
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
        remaining: 2.0,
    };
}

/// Shared sleep turnover used by both Sleep and Sleep and Save, alongside
/// area renewal and the respawn clock: every disposable corpse is cleared
/// (its unlooted loot is lost) and hidden, while consequential corpses
/// persist until looted, with their remaining stacks saved by the bed-save
/// snapshot. Cleared corpses stay on their entity so a later bed save still
/// records the kill; area renewal replaces them when due.
fn commit_sleep_effects(
    clock: &mut RespawnClock,
    next: RespawnClock,
    due: Vec<Area>,
    renewals: &mut MessageWriter<RenewArea>,
    (mut pools, ranks, mut meal): (DerivedPoolsItem, &AttributeRanks, Mut<Meal>),
    last_discovery: &mut LastDiscovery,
    merchants: &mut Query<&mut Merchant>,
    commands: &mut Commands,
    corpses: &Query<(Entity, &CorpseLoot, &EncounterClass), With<Dead>>,
) {
    *clock = next;
    for area in due {
        renewals.write(RenewArea(area));
    }
    for mut merchant in merchants {
        merchant.restock_if_due(clock.day);
    }
    if meal.set_if_neq(Meal::default()) {
        pools.apply(&ranks.effects());
    }
    pools.health.restore();
    // Defer non-player healing so the bed save can read health before committing sleep.
    commands.queue(|world: &mut World| {
        let mut actors = world.query_filtered::<&mut Health, (Without<Dead>, Without<Player>)>();
        for mut health in actors.iter_mut(world) {
            if !health.is_full() {
                health.restore();
            }
        }
    });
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

pub(super) fn sleep_without_saving(
    mut requests: MessageReader<SleepWithoutSaving>,
    beds: Query<(), With<Bed>>,
    mut player: Query<
        (
            &Player,
            DerivedPools,
            &AttributeRanks,
            &mut Meal,
            &mut LastDiscovery,
        ),
        (Without<Dead>, Without<Nemi>, Without<EncounterId>),
    >,
    mut clock: ResMut<RespawnClock>,
    mut renewals: MessageWriter<RenewArea>,
    mut merchants: Query<&mut Merchant>,
    mut notice: ResMut<SaveNotice>,
    mut commands: Commands,
    corpses: Query<(Entity, &CorpseLoot, &EncounterClass), With<Dead>>,
) {
    let Some(_request) = requests.read().find(|request| beds.contains(request.0)) else {
        return;
    };
    let Ok((player, pools, ranks, meal, mut last_discovery)) = player.single_mut() else {
        return;
    };
    if player.area != Area::Surface {
        return;
    }
    let (next, due) = next_sleep_clock(&clock);
    commit_sleep_effects(
        &mut clock,
        next,
        due,
        &mut renewals,
        (pools, ranks, meal),
        &mut last_discovery,
        &mut merchants,
        &mut commands,
        &corpses,
    );
    *notice = SaveNotice {
        text: Some("A new day dawns."),
        remaining: 2.0,
    };
}

pub(crate) fn reset_session(world: &mut World) {
    let mut query = world.query_filtered::<Entity, With<SessionEntity>>();
    let roots: Vec<_> = query.iter(world).collect();
    for root in roots {
        world.despawn(root);
    }
    let checkpoint = world.resource::<RunSave>().0.clone();
    let mut clock = checkpoint
        .as_ref()
        .map_or_else(RespawnClock::default, |save| RespawnClock {
            day: save.world.day,
            surface_last_kill: save.world.surface_last_kill,
            relay_last_kill: save.world.relay_last_kill,
        });
    let due: Vec<Area> = [Area::Surface, Area::OldRelay]
        .into_iter()
        .filter(|&area| clock.due(area))
        .collect();
    for &area in &due {
        *clock.last_kill_mut(area) = None;
    }
    world.insert_resource(clock);
    if let Some(save) = checkpoint {
        // Collected pickups come straight from the checkpoint: a bed save
        // already drops renewing pickups in areas that renewed, and no
        // checkpoint written by save_at_bed is due on load.
        world.insert_resource(CollectedPickups(save.collected_pickups.clone()));
        world.insert_resource(save.chests.clone());
        world.insert_resource(save.weapon_rack.clone());
        world.insert_resource(
            *save
                .dungeons
                .get(&OLD_RELAY)
                .expect("validated save contains Old Relay progress"),
        );
    } else {
        let stock = world.resource::<Placements>().stock();
        world.insert_resource(stock);
        world.insert_resource(WeaponRackStorage::<ItemKind>::default());
        world.insert_resource(CollectedPickups::default());
        world.insert_resource(DungeonProgress::default());
    }
    world.insert_resource(OutpostSecurity::default());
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
    world.insert_resource(InventoryUiState::default());
    world.insert_resource(QuestSelection::default());
    world.insert_resource(QuestSubtab::default());
    world.insert_resource(MovementInput::default());
    world.insert_resource(Orbit::default());
    world.resource_mut::<Messages<Hit>>().clear();
    world.resource_mut::<Messages<ConfirmedHit>>().clear();
    world.resource_mut::<Messages<ActorDefeated>>().clear();
}

pub(super) fn restore_actors(
    run: Res<RunSave>,
    journal: Res<QuestJournal>,
    mut security: ResMut<OutpostSecurity>,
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
        ),
        Without<Nemi>,
    >,
    quest_targets: Query<(Entity, &Target)>,
    mut merchants: Query<&mut Merchant>,
    mut shop_unlocks: ResMut<ShopUnlocks>,
    mut commands: Commands,
) {
    let Some(save) = run.checkpoint() else {
        return;
    };
    security.hostile = save.world.guards_hostile;
    shop_unlocks.tovan = save.world.tovan_shop_unlocked;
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
    let clock = RespawnClock {
        day: save.world.day,
        surface_last_kill: save.world.surface_last_kill,
        relay_last_kill: save.world.relay_last_kill,
    };
    for (entity, id, mut transform, mut health, mut loot, mut reward, class) in &mut encounters {
        // A due area rebuilds its disposable population from freshly spawned
        // actors. Consequential individuals keep their saved state regardless.
        if class.is_disposable() && clock.due(loot.area) {
            continue;
        }
        if let Some(encounter) = save.encounters.get(id) {
            // Keep the freshly spawned (authored) pose of living guards so the
            // player can leave the cot without guards regrouping around it.
            if matches!(id, EncounterId::Guard(_)) && encounter.actor.health > 0.0 {
                health.set_current(encounter.actor.health);
            } else {
                encounter
                    .actor
                    .restore(&mut transform, &mut health, &mut commands.entity(entity));
            }
            reward.player_contributed =
                class.is_consequential() && save.experience.encounter_contributions.contains(id);
            if encounter.actor.health <= 0.0 {
                match save.corpse_loot.get(id) {
                    Some(stacks) if !stacks.is_empty() => loot.stacks.clone_from(stacks),
                    // No un-hide here: reset_session despawns every
                    // SessionEntity root on entering Loading, so restore
                    // always runs against freshly spawned visible actors.
                    _ => {
                        loot.stacks.clear();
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
