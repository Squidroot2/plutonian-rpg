use super::{
    sections::{
        ActorCheckpoint, Checkpoint, GearCheckpoint, PlayerCheckpoint, StoredCheckpoint,
        WorldCheckpoint,
    },
    *,
};

/// The runtime checkpoint, sharing its four-section layout with
/// [`StoredCheckpoint`].
pub type Snapshot = Checkpoint<PlayerCheckpoint, GearCheckpoint, ActorCheckpoint, WorldCheckpoint>;

impl Snapshot {
    pub(in crate::save) fn to_stored(&self) -> StoredCheckpoint {
        Checkpoint {
            player: self.player.to_stored(),
            gear: self.gear.to_stored(),
            actors: self.actors.to_stored(),
            world: self.world.to_stored(),
        }
    }

    pub(in crate::save) fn from_stored(stored: StoredCheckpoint) -> io::Result<Self> {
        let Checkpoint {
            player,
            gear,
            actors,
            world,
        } = stored;
        Ok(Checkpoint {
            player: PlayerCheckpoint::from_stored(player)?,
            gear: GearCheckpoint::from_stored(gear)?,
            actors: ActorCheckpoint::from_stored(actors)?,
            world: WorldCheckpoint::from_stored(world)?,
        })
    }

    pub(crate) fn caravan_speaker(&self, id: NpcId) -> Option<&SavedNpc> {
        self.actors.npcs.get(&id)
    }

    pub fn dead_npcs(&self) -> impl Iterator<Item = NpcId> + '_ {
        self.actors.dead_npcs()
    }

    /// The outpost guard hostility saved beside the journal, so a
    /// restored journal re-derives its mirror of the alarm from the
    /// same checkpoint that restores the guards themselves.
    pub(crate) fn guards_hostile(&self) -> bool {
        self.world.world.hostile_groups.is_hostile(OUTPOST_GROUP)
    }

    /// The NPCs behind this checkpoint's defeated guard encounters.
    /// Guards save as encounters rather than NPC records, so their
    /// deaths are recovered through the authored guard posts instead
    /// of [`Self::dead_npcs`].
    pub(crate) fn dead_guard_npcs(&self, placements: &Placements) -> Vec<NpcId> {
        self.actors.dead_guard_npcs(placements)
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
        self.actors.dead_added_encounters()
    }

    pub fn player_name(&self) -> &str {
        &self.player.player_name
    }

    pub fn checkpoint_bed(&self) -> ContentId {
        self.player.checkpoint_bed
    }

    pub fn journal(&self) -> &SavedJournal {
        &self.player.journal
    }

    pub fn progression(&self) -> &SavedProgress {
        &self.player.progression
    }

    pub fn recipes(&self) -> &crate::crafting::KnownRecipes {
        &self.player.recipes
    }

    pub fn discovered_locations(&self) -> &DiscoveredLocations {
        &self.player.discovered_locations
    }

    pub fn inventory(&self) -> &Inventory {
        &self.gear.inventory
    }

    pub fn player_loadout(&self) -> (Inventory, Equipment) {
        (self.gear.inventory.clone(), self.gear.equipment.clone())
    }

    pub fn player_experience(&self) -> Experience {
        self.actors.experience.player
    }

    pub fn player_scrip(&self) -> Scrip {
        self.gear.scrip
    }

    pub fn pickups(&self) -> &[SavedPickup] {
        &self.world.pickups
    }

    pub fn collected_pickups(&self) -> &BTreeSet<ContentId> {
        &self.world.collected_pickups
    }

    pub(crate) fn merchant(&self, id: ShopId) -> Option<&SavedMerchant> {
        self.world.merchants.get(&id)
    }

    pub(crate) fn player_powers(&self) -> KnownPowers {
        self.player.powers.clone()
    }

    pub(super) fn is_valid(&self) -> bool {
        self.player.is_valid()
            && self.gear.is_valid()
            && self.world.is_valid()
            && self.actors.is_valid(
                self.player.progression.level(),
                self.player
                    .journal
                    .has_occurred(QuestAction::CaravanArrived),
            )
    }

    /// Catalog-aware custody for uniquely transferable items: the
    /// issuance record must name catalogued transferable items,
    /// and each single copy must sit in its one consistent place
    /// across player journal, gear, corpses, and loose pickups.
    pub(crate) fn validate_unique_custody(&self, items: &Items) -> Result<(), String> {
        for key in &self.player.journal.issued_unique_items {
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
            let carried = self.gear.carried(item);
            let in_pickups = self
                .world
                .pickups
                .iter()
                .filter(|pickup| pickup.stack.item == item)
                .map(|pickup| pickup.stack.quantity)
                .sum::<u32>();
            let in_encounter_corpses = self
                .actors
                .corpse_loot
                .values()
                .flat_map(|loot| loot.stacks.iter())
                .filter(|stack| stack.item == item)
                .map(|stack| stack.quantity)
                .sum::<u32>();
            let (mut on_holder_corpse, mut on_other_corpses) = (0, 0);
            for (&id, npc) in &self.actors.npcs {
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
            if self.player.journal.has_issued_unique_item(item) {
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
                if on_holder_corpse != 1
                    && self
                        .actors
                        .npcs
                        .get(&holder)
                        .is_some_and(|npc| npc.actor.dead)
                {
                    return Err(format!(
                        "Unissued {item} must wait on its dead holder {holder}'s corpse"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Runtime selection: the checkpoint to run, with the permitted
    /// gear repairs and record pruning applied.
    pub(super) fn resolve_for_load(mut self, catalogs: SaveCatalogs<'_>) -> Result<Self, String> {
        self.apply_catalogs(catalogs)?;
        Ok(self)
    }

    /// Fixture creation: strict placement checks, then the load checks
    /// on a copy, so the written save still describes the fixture.
    pub(super) fn check_fixture(&self, catalogs: SaveCatalogs<'_>) -> Result<(), String> {
        self.actors
            .validate_placements(catalogs.placements)
            .and_then(|()| self.world.validate_placements(catalogs.placements))
            .map_err(|error| error.to_string())?;
        self.check_bed_write(catalogs)
    }

    /// Bed writes: reject a checkpoint that could not be loaded again.
    /// Load repairs run on a copy, so the prepared morning is what is written.
    pub(super) fn check_bed_write(&self, catalogs: SaveCatalogs<'_>) -> Result<(), String> {
        self.clone().apply_catalogs(catalogs).map(|_| ())
    }

    /// Resolve every saved reference: section-local checks, then the
    /// cross-section invariants, repairs and pruning.
    /// A failure leaves `self` partly adjusted, so callers discard it.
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
            quests,
            facts,
        } = catalogs;
        self.world.check_catalog(areas, items, shops)?;
        self.actors.validate_npcs(npcs)?;
        self.player.check_catalog(areas, skills, powers, recipes)?;
        self.player.journal.check_references(quests, npcs, facts)?;
        self.gear.check_catalog(items)?;
        for item in self.actors.loot_items() {
            items.require(item)?;
        }
        // Cross-section custody rule spanning journal, gear, corpses, and
        // loose pickups. Rejects the checkpoint before live state is replaced.
        self.validate_unique_custody(items)?;
        self.gear
            .apply_item_rules(items, &self.player.progression.ranks())?;
        self.world.prune_placements(placements);
        self.actors.prune_placements(placements);
        Ok(())
    }
}
