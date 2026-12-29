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
    /// Remaining corpse stacks, keyed by encounter id. Only dead
    /// consequential corpses with unlooted stacks are recorded here;
    /// live actors carry no loot and dead disposables save none.
    pub(super) corpse_loot: BTreeMap<EncounterId, Vec<Pickup>>,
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

    /// The cellar key's custody across the snapshot: the player's bag
    /// and chests versus every corpse or loose-pickup copy. Issuance is
    /// single and journaled, so a carried key implies the issuance
    /// fact, an issued key sits with the player and never on a corpse,
    /// and at most one copy is recorded anywhere.
    fn cellar_key_custody_is_consistent(&self) -> bool {
        let in_inventory = |inventory: &Inventory| inventory.count(ItemKind::CellarKey);
        let carried =
            in_inventory(&self.inventory) + self.chests.0.values().map(in_inventory).sum::<u32>();
        let on_corpses = self
            .pickups
            .iter()
            .filter(|pickup| pickup.stack.item == ItemKind::CellarKey)
            .map(|pickup| pickup.stack.quantity)
            .sum::<u32>()
            + self
                .corpse_loot
                .values()
                .flatten()
                .filter(|stack| stack.item == ItemKind::CellarKey)
                .map(|stack| stack.quantity)
                .sum::<u32>()
            + self
                .npcs
                .values()
                .flat_map(|npc| npc.corpse_loot.iter())
                .filter(|stack| stack.item == ItemKind::CellarKey)
                .map(|stack| stack.quantity)
                .sum::<u32>();
        if carried + on_corpses > 1 {
            return false;
        }
        if self.journal.has_occurred(QuestAction::ReceivedCellarKey) {
            carried == 1 && on_corpses == 0
        } else {
            carried == 0
        }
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
                .auditor_meeting_day
                .is_none_or(|day| day <= self.world.day)
            && self.inventory.valid_entries()
            && self.lantern.is_valid()
            && self.lantern.owned == (self.inventory.count(ItemKind::IlosLantern) > 0)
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
            && self.npcs.iter().all(|(&id, npc)| {
                // Living NPCs carry no corpse loot; dead ones may, and
                // only the innkeeper's corpse may hold the cellar key.
                (npc.actor.dead || npc.corpse_loot.is_empty())
                    && npc.corpse_loot.iter().all(|stack| {
                        stack.quantity > 0
                            && stack.item != ItemKind::BeaconCore
                            && stack.item != ItemKind::IlosLantern
                            && (stack.item != ItemKind::CellarKey
                                || (id == NpcId::Innkeeper && stack.quantity == 1))
                    })
            })
            && self.cellar_key_custody_is_consistent()
            && self.corpse_loot.iter().all(|(id, stacks)| {
                // Structural decoding cannot see the placement catalog, so it
                // accepts any dead recorded encounter with stacks. Loading
                // prunes records for disposable placements.
                !stacks.is_empty()
                    && stacks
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
            .chain(self.corpse_loot.values().flatten().map(|stack| stack.item))
            .chain(
                self.npcs
                    .values()
                    .flat_map(|npc| npc.corpse_loot.iter())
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
