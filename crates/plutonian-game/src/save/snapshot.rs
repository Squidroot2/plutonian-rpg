use super::*;

// The runtime snapshot is never encoded directly; `content_ids` converts
// it to the string-ID wire format before bitcode encoding.
#[derive(Clone)]
pub struct Snapshot {
    pub player_name: String,
    /// Stable identity of the bed this checkpoint was saved at.
    pub checkpoint_bed: ContentId,
    /// The profession chosen at creation, if the run started through it.
    pub(crate) background: Option<BackgroundId>,
    pub(crate) appearance: crate::player::PlayerAppearance,
    /// Confirmed standing in The Order of The Creator.
    pub order_rank: crate::order::OrderRank,
    pub journal: SavedJournal,
    pub inventory: Inventory,
    pub(super) equipment: Equipment,
    pub(super) chests: ChestStorage,
    pub(super) weapon_rack: WeaponRackStorage,
    pub(super) dungeons: BTreeMap<ContentId, DungeonProgress>,
    pub(super) waystones: WaystoneRepairs,
    pub pickups: Vec<SavedPickup>,
    pub(super) encounters: BTreeMap<EncounterId, SavedEncounter>,
    /// Remaining corpse contents, keyed by encounter id. Only dead
    /// consequential corpses with unlooted stacks or scrip are recorded
    /// here; live actors carry no loot and dead disposables save none.
    pub(super) corpse_loot: BTreeMap<EncounterId, SavedCorpseLoot>,
    pub progression: SavedProgress,
    pub(super) experience: SavedExperience,
    pub(super) scrip: Scrip,
    pub(super) world: SavedWorld,
    pub(crate) powers: KnownPowers,
    pub(crate) equipped_consumable: Option<ItemKind>,
    pub lantern: crate::lantern::LanternState,
    pub recipes: crate::crafting::KnownRecipes,
    pub(crate) meal: Meal,
    pub discovered_locations: DiscoveredLocations,
    pub visited_areas: VisitedAreas,
    pub collected_pickups: BTreeSet<ContentId>,
    pub(super) npcs: BTreeMap<NpcId, SavedNpc>,
    pub(super) merchants: BTreeMap<ShopId, SavedMerchant>,
}

impl Snapshot {
    pub(crate) fn caravan_speaker(&self, id: NpcId) -> Option<&SavedNpc> {
        self.npcs.get(&id)
    }

    pub fn dead_npcs(&self) -> impl Iterator<Item = NpcId> + '_ {
        self.npcs
            .iter()
            .filter(|(_, actor)| actor.actor.dead)
            .map(|(&id, _)| id)
    }

    /// The outpost guard hostility saved beside the journal, so a
    /// restored journal re-derives its mirror of the alarm from the
    /// same checkpoint that restores the guards themselves.
    pub(crate) fn guards_hostile(&self) -> bool {
        self.world.hostile_groups.is_hostile(OUTPOST_GROUP)
    }

    /// The NPCs behind this checkpoint's defeated guard encounters.
    /// Guards save as encounters rather than NPC records, so their
    /// deaths are recovered through the authored guard posts instead
    /// of [`Self::dead_npcs`].
    pub(crate) fn dead_guard_npcs(&self, placements: &Placements) -> Vec<NpcId> {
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

    /// Every death this checkpoint records: civilian NPC records
    /// plus the guards behind its defeated guard encounters. The
    /// one list load-time death seeding and the live restore sync
    /// share, so a future saved death source cannot drift
    /// between them.
    pub(crate) fn all_dead_npcs(&self, placements: &Placements) -> Vec<NpcId> {
        self.dead_npcs()
            .chain(self.dead_guard_npcs(placements))
            .collect()
    }

    /// The authored IDs of every placed encounter this checkpoint
    /// records dead, for reconciling quest progress with the world a
    /// restore rebuilds.
    pub(crate) fn dead_added_encounters(&self) -> BTreeSet<ContentId> {
        self.encounters
            .iter()
            .filter(|(_, actor)| actor.actor.dead)
            .filter_map(|(id, _)| match id {
                EncounterId::Added(content) => Some(*content),
                EncounterId::Guard(_) => None,
            })
            .collect()
    }

    pub fn player_loadout(&self) -> (Inventory, Equipment) {
        (self.inventory.clone(), self.equipment.clone())
    }

    pub fn player_experience(&self) -> Experience {
        self.experience.player
    }

    pub fn player_scrip(&self) -> Scrip {
        self.scrip
    }

    pub(crate) fn merchant(&self, id: ShopId) -> Option<&SavedMerchant> {
        self.merchants.get(&id)
    }

    pub(crate) fn player_powers(&self) -> KnownPowers {
        self.powers.clone()
    }

    pub(super) fn is_valid(&self) -> bool {
        checkpoint_origin(self.checkpoint_bed).is_some()
            && self.valid_state()
            && self.npcs.contains_key(&NpcId::Nemi)
            && (self.npcs.keys().all(|id| !NpcId::CARAVAN.contains(id))
                || self.journal.has_occurred(QuestAction::CaravanArrived))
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
    }

    /// Custody of every uniquely transferable item's single copy
    /// across the snapshot, checked against the item catalog:
    /// the player's bag and chests versus every corpse or
    /// loose-pickup copy. Issuance is single and journaled, so a
    /// carried copy implies issuance, an issued copy sits with the
    /// player and never on a corpse or the ground, and before
    /// issuance the only possible carrier besides the holder's own
    /// bag (not recorded here) is the holder's corpse. At most one
    /// copy is recorded anywhere. Structural validation cannot see
    /// the catalog, so this runs in `apply_catalogs`, still before
    /// any live state is replaced.
    /// Catalog-aware custody for uniquely transferable items: the
    /// issuance record must name catalogued transferable items,
    /// and each single copy must sit in its one consistent place.
    /// Shared by checkpoint loading (`apply_catalogs`, before live
    /// state is replaced) and the bed-save write path, so a save
    /// that cannot load is refused at write time instead.
    pub(crate) fn validate_unique_custody(&self, items: &Items) -> Result<(), String> {
        for key in &self.journal.issued_unique_items {
            let item = ItemKind::parse(key)
                .map_err(|error| format!("Saved issued unique item {key:?}: {error}"))?;
            items.require(item)?;
            if !items[item].is_unique_transferable() {
                return Err(format!(
                    "Save records {item} as issued, but it has no initial holder"
                ));
            }
        }
        self.unique_custody_is_consistent(items)
    }

    fn unique_custody_is_consistent(&self, items: &Items) -> Result<(), String> {
        for item in items.ids() {
            let Some(holder) = items[item].initial_holder() else {
                continue;
            };
            let in_inventory = |inventory: &Inventory| inventory.count(item);
            let carried = in_inventory(&self.inventory)
                + self.chests.0.values().map(in_inventory).sum::<u32>();
            let in_pickups = self
                .pickups
                .iter()
                .filter(|pickup| pickup.stack.item == item)
                .map(|pickup| pickup.stack.quantity)
                .sum::<u32>();
            let in_encounter_corpses = self
                .corpse_loot
                .values()
                .flat_map(|loot| loot.stacks.iter())
                .filter(|stack| stack.item == item)
                .map(|stack| stack.quantity)
                .sum::<u32>();
            let (mut on_holder_corpse, mut on_other_corpses) = (0, 0);
            for (&id, npc) in &self.npcs {
                for stack in npc
                    .corpse_loot
                    .stacks
                    .iter()
                    .filter(|stack| stack.item == item)
                {
                    if id == holder {
                        on_holder_corpse += stack.quantity;
                    } else {
                        on_other_corpses += stack.quantity;
                    }
                }
            }
            let total =
                carried + in_pickups + in_encounter_corpses + on_holder_corpse + on_other_corpses;
            if total > 1 || in_pickups > 0 || in_encounter_corpses > 0 || on_other_corpses > 0 {
                return Err(format!(
                    "Inconsistent custody for {item}: carried {carried}, pickups {in_pickups}, encounter corpses {in_encounter_corpses}, holder corpse {on_holder_corpse}, other corpses {on_other_corpses}"
                ));
            }
            if self.journal.has_issued_unique_item(item) {
                if carried != 1 || on_holder_corpse != 0 {
                    return Err(format!(
                        "Issued {item} must sit with the player, not on the holder's corpse"
                    ));
                }
            } else {
                if carried != 0 {
                    return Err(format!("Carried {item} was never issued"));
                }
                // A dead unissued holder can no longer hand the copy
                // over, so the corpse must be carrying it: recorded
                // nowhere would strand the only copy in a rebuilt
                // catalog bag no corpse-loot path can reach.
                if on_holder_corpse != 1 && self.npcs.get(&holder).is_some_and(|npc| npc.actor.dead)
                {
                    return Err(format!(
                        "Unissued {item} must wait on its dead holder {holder}'s corpse"
                    ));
                }
            }
        }
        Ok(())
    }

    pub(super) fn valid_state(&self) -> bool {
        crate::player::PlayerName::valid(&self.player_name)
            && self.world.hostile_groups.is_valid()
            && self
                .world
                .last_kill_days
                .values()
                .all(|&day| day <= self.world.day)
            && self
                .world
                .gathered_pickup_days
                .values()
                .all(|&day| day <= self.world.day)
            && self
                .world
                .auditor_meeting_day
                .is_none_or(|day| day <= self.world.day)
            && self.inventory.valid_entries()
            && self.lantern.is_valid()
            // Owned once picked up, wherever the copy is carried:
            // backpack or a chest (storage still counts as carrying).
            && self.lantern.owned
                == (self.inventory.count(ItemKind::IlosLantern)
                    + self
                        .chests
                        .0
                        .values()
                        .map(|chest| chest.count(ItemKind::IlosLantern))
                        .sum::<u32>()
                    > 0)
            && self.journal.tracked_is_valid()
            && self.progression.is_valid()
            && self.meal.is_valid()
            && self.experience.player.is_valid(self.progression.level())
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
            && self.chests.valid_entries()
            && self.dungeons.contains_key(&OLD_RELAY)
            && self.dungeons.values().all(DungeonProgress::is_valid)
            && self.pickups.iter().all(|pickup| {
                pickup.stack.quantity > 0
                    && !pickup.stack.item.is_unique_quest_item()
                    && Vec3::from_array(pickup.position).is_finite()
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
            && self.powers.active.is_none_or(|id| self.powers.knows(id))
            && self
                .merchants
                .values()
                .all(|merchant| merchant.is_valid(self.world.day))
    }

    pub(super) fn apply_catalogs(&mut self, catalogs: SaveCatalogs<'_>) -> Result<(), String> {
        let SaveCatalogs {
            areas,
            items,
            shops,
            npcs,
            placements,
            powers,
            recipes,
            skills,
        } = catalogs;
        // Area keys name catalog Areas, never positions or labels: an
        // unknown key (a retired Area) rejects the checkpoint here,
        // during resolution, instead of seeding records that the next
        // bed save would silently drop.
        for pickup in &self.pickups {
            areas.require(pickup.area, "Saved pickup field area")?;
        }
        for &area in self.world.last_kill_days.keys() {
            areas.require(area, "Saved world field last_kill_days")?;
        }
        for &area in &self.visited_areas.0 {
            areas.require(area, "Saved field visited_areas")?;
        }
        if let Some(id) = self
            .world
            .unlocked_shops
            .iter()
            .chain(self.merchants.keys())
            .find(|&&id| !shops.contains(id))
        {
            return Err(format!("Save references unknown shop {id}"));
        }
        if let Some(id) = self
            .npcs
            .keys()
            .chain(&self.experience.npc_contributions)
            .find(|&&id| !npcs.persists_in_checkpoint(id))
        {
            return Err(format!("Save references unknown persistent NPC {id}"));
        }
        self.progression.validate_skills(skills)?;
        if !self.powers.is_valid(powers) {
            return Err("Save references an unknown or unlearned power".into());
        }
        if let Some(item) = self.equipped_consumable {
            crate::inventory::EquippedConsumable::validate_kind(items, item)?;
        }
        for &id in &self.recipes.0 {
            if recipes.get(id).is_none() {
                return Err(format!("Save references unknown recipe {id}"));
            }
        }
        self.inventory.validate_catalog(items)?;
        for chest in self.chests.0.values() {
            chest.validate_catalog(items)?;
        }
        let saved_items = self
            .equipment
            .slots
            .values()
            .copied()
            .chain(self.pickups.iter().map(|pickup| pickup.stack.item))
            .chain(
                self.corpse_loot
                    .values()
                    .flat_map(|loot| loot.stacks.iter())
                    .map(|stack| stack.item),
            )
            .chain(
                self.npcs
                    .values()
                    .flat_map(|npc| npc.corpse_loot.stacks.iter())
                    .map(|stack| stack.item),
            )
            .chain(self.weapon_rack.slots.iter().flatten().copied())
            .chain(
                self.merchants
                    .values()
                    .flat_map(|merchant| merchant.stock.keys().copied()),
            );
        for item in saved_items {
            items.require(item)?;
        }
        // The journal's issuance record must name catalogued items
        // that are actually transferable, and custody of their
        // single copies must be consistent (see
        // `validate_unique_custody`). Both reject the checkpoint
        // here, before live state is replaced.
        self.validate_unique_custody(items)?;
        for merchant in self.merchants.values() {
            for &item in merchant.stock.keys() {
                if items[item].base_value().is_none() {
                    return Err(format!(
                        "Saved merchant stock contains non-tradable item {item}"
                    ));
                }
            }
        }
        if !self.weapon_rack.valid_weapons(items) {
            return Err("The weapon rack holds a non-weapon item".into());
        }
        for &slot in EquipmentSlot::VARIANTS {
            if self.equipment.is_loaded(slot)
                && self
                    .equipment
                    .get(slot)
                    .is_none_or(|item| items[item].ranged().is_none())
            {
                self.equipment.set_loaded(slot, false);
            }
        }
        let unloaded_rack_slots: Vec<usize> = self
            .weapon_rack
            .slots
            .iter()
            .enumerate()
            .filter(|(index, slot)| {
                self.weapon_rack.loaded[*index]
                    && slot.is_none_or(|item| items[item].ranged().is_none())
            })
            .map(|(index, _)| index)
            .collect();
        for index in unloaded_rack_slots {
            self.weapon_rack.loaded[index] = false;
        }
        let strength = self.progression.ranks().rank(AttributeId::Strength);
        let marksmanship = self.progression.ranks().rank(AttributeId::Marksmanship);
        for &slot in EquipmentSlot::VARIANTS {
            if let Some(item) = self.equipment.get(slot)
                && (!items[item].fits_slot(slot)
                    || !items[item].meets_requirements(strength, marksmanship)
                    || slot == EquipmentSlot::OffHand && self.equipment.off_hand_reserved(items))
            {
                self.equipment
                    .unequip(&mut self.inventory, slot, items)
                    .map_err(|reason| format!("{reason} Could not return {item} to the bag."))?;
            }
        }
        debug_assert!(self.equipment.valid_slots(items));
        // Cooldowns for placements that no longer renew (or no longer
        // exist) cool down nothing: prune them like removed encounter
        // records instead of rejecting the whole checkpoint.
        self.world
            .gathered_pickup_days
            .retain(|id, _| placements.pickup(*id).is_some_and(|entry| entry.renews));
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
        Ok(())
    }
}
