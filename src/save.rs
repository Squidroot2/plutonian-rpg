#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use strum::VariantArray;
mod content_ids;

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, DerivedPools, DerivedPoolsItem},
    camera::Orbit,
    combat::{ActorDefeated, CombatSystems, ConfirmedHit, Dead, Health, Hit},
    content::{
        BackgroundId, CollectedPickups, ContentId, Items, NpcId, PlacedPickup, Placements, Powers,
        Recipes,
    },
    dialogue::{Dialogue, DialogueClick},
    dungeon::{Area, DungeonProgress},
    enemy::EncounterClass,
    equipment::{Equipment, EquipmentSlot},
    experience::{
        DiscoveredLocations, Experience, ExperienceNotice, ExperienceReward, ExperienceUpdates,
        LastDiscovery,
    },
    food::Meal,
    guard::{self, GuardPost, OutpostSecurity},
    interaction::{
        ActiveChest, ActiveRack, CorpseLoot, InteractionSystems, LootTarget, Nearby, Target,
    },
    inventory::{Inventory, InventoryNotice, ItemKind, Pickup},
    nemi::{self, FleeState, Nemi, SavedFleeState},
    player::{CharacterProgress, MovementInput, Player, SavedProgress},
    powers::KnownPowers,
    quest::{QuestAction, QuestJournal, SavedJournal},
    storage::{ChestStorage, WeaponRackStorage},
    trading::{ActiveMerchant, Merchant, RESTOCK_DAYS, SavedMerchant, Scrip, ShopUnlocks},
    ui::death_screen::request_game_over,
    ui::inventory_ui::InventoryUiState,
    ui::menu_ui::PlayerMenu,
    ui::quest_ui::{QuestSelection, QuestSubtab},
    world::SessionEntity,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

// Four magic bytes followed by the little-endian save schema version.
const HEADER: &[u8; 6] = b"PLUT\x1c\x00";
pub(crate) const SAVE_FORMAT_VERSION: u16 = u16::from_le_bytes([HEADER[4], HEADER[5]]);
const MAX_SAVE_BYTES: usize = 1024 * 1024;

#[derive(Component)]
pub(crate) struct Bed;

#[derive(Message)]
/// Request saving the current run at the bed identified by this entity.
///
/// The entity is the bed's runtime Bevy entity, not the player or save-slot
/// entity; the save system checks that it has the [`Bed`] component.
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

    fn from_key(id: ContentId) -> Self {
        GuardPost::from_key(id).map_or(Self::Added(id), Self::Guard)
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
pub(crate) struct SavedPickup<K = ItemKind> {
    pub(crate) stack: Pickup<K>,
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
struct SavedActor {
    position: [f32; 3],
    rotation: [f32; 4],
    health: f64,
}

impl SavedActor {
    fn capture(transform: &Transform, health: &Health) -> Self {
        Self {
            position: transform.translation.to_array(),
            rotation: transform.rotation.to_array(),
            health: health.current(),
        }
    }

    fn is_valid(&self, max_health: f64) -> bool {
        Vec3::from_array(self.position).is_finite()
            && Quat::from_array(self.rotation).is_normalized()
            && self.health <= max_health
    }

    fn restore(&self, transform: &mut Transform, health: &mut Health, entity: &mut EntityCommands) {
        transform.translation = self.position.into();
        transform.rotation = Quat::from_array(self.rotation);
        health.set_current(self.health);
        if self.health <= 0.0 {
            entity.insert(Dead).remove::<Collider>();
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
struct SavedEncounter {
    actor: SavedActor,
}

impl SavedEncounter {
    fn is_valid(&self, max_health: f64) -> bool {
        self.actor.is_valid(max_health)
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
pub(crate) struct SavedNpc {
    actor: SavedActor,
    flee: SavedFleeState,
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

// The runtime snapshot is never encoded directly; `content_ids` converts
// it to the string-ID wire format before bitcode encoding.
#[derive(Clone)]
pub(crate) struct Snapshot {
    pub(crate) player_name: String,
    /// The profession chosen at creation, if the run started through it.
    pub(crate) background: Option<BackgroundId>,
    pub(crate) journal: SavedJournal,
    inventory: Inventory,
    equipment: Equipment,
    chests: ChestStorage,
    weapon_rack: WeaponRackStorage,
    dungeons: BTreeMap<ContentId, DungeonProgress>,
    pub(crate) pickups: Vec<SavedPickup>,
    encounters: BTreeMap<EncounterId, SavedEncounter>,
    /// Remaining corpse stacks, keyed by encounter id. Only dead
    /// consequential corpses with unlooted stacks are recorded here;
    /// live actors carry no loot and dead disposables save none.
    corpse_loot: BTreeMap<EncounterId, Vec<Pickup>>,
    pub(crate) progression: SavedProgress,
    experience: SavedExperience,
    scrip: Scrip,
    world: SavedWorld,
    pub(crate) powers: KnownPowers,
    pub(crate) recipes: crate::crafting::KnownRecipes,
    pub(crate) meal: Meal,
    pub(crate) discovered_locations: DiscoveredLocations,
    pub(crate) collected_pickups: BTreeSet<ContentId>,
    npcs: BTreeMap<NpcId, SavedNpc>,
    merchants: BTreeMap<ContentId, SavedMerchant>,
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
struct SavedWorld {
    guards_hostile: bool,
    tovan_shop_unlocked: bool,
    day: u32,
    surface_last_kill: Option<u32>,
    relay_last_kill: Option<u32>,
}

const RESPAWN_DAYS: u32 = RESTOCK_DAYS;

/// The active run's clock, distinct from the checkpoint until the next save.
#[derive(Resource, Clone, Default)]
pub(crate) struct RespawnClock {
    day: u32,
    surface_last_kill: Option<u32>,
    relay_last_kill: Option<u32>,
}

impl RespawnClock {
    pub(crate) fn day(&self) -> u32 {
        self.day
    }

    fn last_kill_mut(&mut self, area: Area) -> &mut Option<u32> {
        match area {
            Area::Surface => &mut self.surface_last_kill,
            Area::OldRelay => &mut self.relay_last_kill,
        }
    }

    fn due(&self, area: Area) -> bool {
        let last = match area {
            Area::Surface => self.surface_last_kill,
            Area::OldRelay => self.relay_last_kill,
        };
        last.is_some_and(|day| self.day.saturating_sub(day) >= RESPAWN_DAYS)
    }
}

#[derive(Message)]
pub(crate) struct RenewArea(pub(crate) Area);

const OLD_RELAY: ContentId = ContentId::new("old_relay");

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
    player: Experience,
    npc_contributions: BTreeSet<N>,
    // Use stable encounter IDs because checkpoint loading recreates the actors.
    encounter_contributions: BTreeSet<I>,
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

impl Snapshot {
    pub(crate) fn caravan_speaker(&self, id: NpcId) -> Option<&SavedNpc> {
        self.npcs.get(&id)
    }

    pub(crate) fn dead_npcs(&self) -> impl Iterator<Item = NpcId> + '_ {
        self.npcs
            .iter()
            .filter(|(_, actor)| actor.actor.health <= 0.0)
            .map(|(&id, _)| id)
    }

    pub(crate) fn player_loadout(&self) -> (Inventory, Equipment) {
        (self.inventory.clone(), self.equipment.clone())
    }

    pub(crate) fn player_experience(&self) -> Experience {
        self.experience.player
    }

    pub(crate) fn player_scrip(&self) -> Scrip {
        self.scrip
    }

    pub(crate) fn merchant(&self, id: ContentId) -> Option<&SavedMerchant> {
        self.merchants.get(&id)
    }

    pub(crate) fn player_powers(&self) -> KnownPowers {
        self.powers.clone()
    }

    fn is_valid(&self) -> bool {
        self.valid_state()
            && self.npcs.contains_key(&NpcId::Nemi)
            && (self.npcs.keys().all(|id| !NpcId::CARAVAN.contains(id))
                || self.journal.has_occurred(QuestAction::CaravanArrived))
            && self.npcs.iter().all(|(&id, actor)| {
                (id == NpcId::Nemi || NpcId::CARAVAN.contains(&id))
                    && actor.actor.is_valid(f64::from(u16::MAX))
                    && actor.flee.is_valid()
            })
            && GuardPost::VARIANTS
                .iter()
                .all(|&post| self.encounters.contains_key(&EncounterId::Guard(post)))
            && self
                .encounters
                .values()
                .all(|encounter| encounter.is_valid(f64::from(u16::MAX)))
    }

    fn valid_state(&self) -> bool {
        crate::player::PlayerName::valid(&self.player_name)
            && self
                .world
                .surface_last_kill
                .is_none_or(|day| day <= self.world.day)
            && self
                .world
                .relay_last_kill
                .is_none_or(|day| day <= self.world.day)
            && self.inventory.valid_stacks()
            && self.progression.is_valid()
            && self.meal.is_valid()
            && self.experience.player.is_valid(self.progression.level())
            && self
                .experience
                .npc_contributions
                .iter()
                .all(|id| self.npcs.get(id).is_some_and(|npc| npc.actor.health > 0.0))
            && self.experience.encounter_contributions.iter().all(|id| {
                // Structural decoding cannot see the placement catalog, so it
                // accepts any recorded encounter that is present and alive.
                // Catalog-aware loading prunes records for disposable placements.
                self.encounters
                    .get(id)
                    .is_some_and(|encounter| encounter.actor.health > 0.0)
            })
            && self.chests.valid_stacks()
            && self.dungeons.contains_key(&OLD_RELAY)
            && self.dungeons.values().all(DungeonProgress::is_valid)
            && self.pickups.iter().all(|pickup| {
                pickup.stack.quantity > 0
                    && pickup.stack.item != ItemKind::BeaconCore
                    && Vec3::from_array(pickup.position).is_finite()
            })
            && self.corpse_loot.iter().all(|(id, stacks)| {
                // Structural decoding cannot see the placement catalog, so it
                // accepts any dead recorded encounter with stacks. Loading
                // prunes records for disposable placements.
                !stacks.is_empty()
                    && stacks
                        .iter()
                        .all(|stack| stack.quantity > 0 && stack.item != ItemKind::BeaconCore)
                    && self
                        .encounters
                        .get(id)
                        .is_some_and(|encounter| encounter.actor.health <= 0.0)
            })
            && self.powers.active.is_none_or(|id| self.powers.knows(id))
            && self
                .merchants
                .values()
                .all(|merchant| merchant.is_valid(self.world.day))
    }

    fn apply_catalogs(
        &mut self,
        items: &Items,
        placements: &Placements,
        powers: &Powers,
        recipes: &Recipes,
    ) -> Result<(), String> {
        if !self.powers.is_valid(powers) {
            return Err("Save references an unknown or unlearned power".into());
        }
        for &id in &self.recipes.0 {
            if recipes.get(id).is_none() {
                return Err(format!("Save references unknown recipe {id}"));
            }
        }
        let saved_items = self
            .inventory
            .stacks
            .keys()
            .copied()
            .chain(self.equipment.slots.values().copied())
            .chain(
                self.chests
                    .0
                    .values()
                    .flat_map(|chest| chest.stacks.keys().copied()),
            )
            .chain(self.pickups.iter().map(|pickup| pickup.stack.item))
            .chain(self.corpse_loot.values().flatten().map(|stack| stack.item))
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
        // Loaded counts travel with their stacks; an empty slot or a stack
        // with no record is unloaded.
        for (&item, &loaded) in &self.inventory.loaded {
            if loaded > self.inventory.count(item) {
                return Err(format!("{item} records more loaded weapons than owned"));
            }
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
                    .unequip(&mut self.inventory, slot)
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
                    .is_some_and(|encounter| encounter.actor.health <= 0.0)
        });
        self.experience.encounter_contributions.retain(|id| {
            classes.get(id) == Some(&EncounterClass::Consequential)
                && self.encounters.contains_key(id)
        });
        Ok(())
    }
}

#[derive(Resource, Default)]
pub(crate) struct RunSave(Option<Arc<Snapshot>>);

impl RunSave {
    pub(crate) fn start_fresh(&mut self) {
        self.0 = None;
    }

    pub(crate) fn checkpoint(&self) -> Option<&Snapshot> {
        self.0.as_deref()
    }
}

#[derive(Clone)]
pub(crate) struct SaveEntry {
    pub(crate) path: PathBuf,
    pub(crate) name: Option<String>,
    pub(crate) modified: Option<SystemTime>,
}

#[derive(Resource, Default)]
pub(crate) struct SaveSlot {
    directory: Option<PathBuf>,
    pub(crate) entries: Vec<SaveEntry>,
    active: Option<PathBuf>,
    error: Option<String>,
}

impl SaveSlot {
    fn new(directory: Option<PathBuf>) -> Self {
        Self {
            directory,
            ..default()
        }
    }

    #[cfg(feature = "smoke")]
    pub(crate) fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn open(directory: Option<PathBuf>) -> Self {
        let mut slot = Self::new(directory);
        slot.refresh();
        slot
    }

    pub(crate) fn refresh(&mut self) {
        self.entries.clear();
        let Some(directory) = &self.directory else {
            return;
        };
        let files = match fs::read_dir(directory) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(error) => {
                self.error = Some(format!("Could not list saves: {error}"));
                return;
            }
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().is_none_or(|ext| ext != "save") || !path.is_file() {
                continue;
            }
            self.entries.push(SaveEntry {
                modified: file
                    .metadata()
                    .ok()
                    .and_then(|metadata| metadata.modified().ok()),
                name: read_save(&path).ok().map(|save| save.player_name),
                path,
            });
        }
        self.entries.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| b.path.cmp(&a.path))
        });
    }

    pub(crate) fn available(&self) -> bool {
        !self.entries.is_empty()
    }
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn load_into(
        &mut self,
        index: usize,
        run: &mut RunSave,
        items: &Items,
        placements: &Placements,
        powers: &Powers,
        recipes: &Recipes,
    ) -> bool {
        let Some(entry) = self.entries.get(index) else {
            return false;
        };
        if entry.name.is_none() {
            return false;
        }
        let path = entry.path.clone();
        let result = read_save(&path).and_then(|mut save| {
            save.apply_catalogs(items, placements, powers, recipes)
                .map_err(invalid_save)?;
            Ok(save)
        });
        match result {
            Ok(save) => {
                self.active = Some(path);
                self.error = None;
                run.0 = Some(Arc::new(save));
                true
            }
            Err(error) => {
                self.reject(error);
                false
            }
        }
    }

    pub(crate) fn delete(&mut self, index: usize) -> io::Result<()> {
        let entry = self
            .entries
            .get(index)
            .ok_or_else(|| io::Error::other("Save no longer exists"))?;
        fs::remove_file(&entry.path)?;
        if self.active.as_ref() == Some(&entry.path) {
            self.active = None;
        }
        self.entries.remove(index);
        Ok(())
    }

    pub(crate) fn start_fresh(&mut self) {
        self.active = None;
        self.error = None;
    }

    pub(crate) fn reject(&mut self, error: impl std::fmt::Display) {
        warn!("Could not load save: {error}");
        self.active = None;
        self.error = Some(format!("Could not load the save file. {error}"));
    }

    fn save(&mut self, snapshot: Snapshot, run: &mut RunSave) -> io::Result<()> {
        let directory = self
            .directory
            .as_deref()
            .ok_or_else(|| io::Error::other("No save directory"))?;
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let path = next_save_path(directory, &snapshot.player_name, seconds);
        write_save(&path, &snapshot)?;
        let snapshot = Arc::new(snapshot);
        self.active = Some(path);
        self.error = None;
        run.0 = Some(snapshot);
        Ok(())
    }
}

fn next_save_path(directory: &Path, name: &str, seconds: u64) -> PathBuf {
    let stem = format!("{name}-{seconds}");
    let mut path = directory.join(format!("{stem}.save"));
    let mut suffix = 2;
    while path.exists() {
        path = directory.join(format!("{stem}-{suffix}.save"));
        suffix += 1;
    }
    path
}

pub(crate) fn data_path() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/share"))
        })
        .map(|data| data.join("plutonian-rpg"))
}

fn unique_suffix() -> String {
    // The timestamp alone is not a uniqueness guarantee: parallel tests (and
    // concurrent saves) can observe the same clock value, and two callers
    // sharing a suffix share the path built from it — one caller's cleanup
    // can then delete the other's directory mid-write. The counter makes
    // every suffix in this process distinct.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{}", std::process::id(), now.as_nanos(), count)
}

pub(crate) fn read_save(path: &Path) -> io::Result<Snapshot> {
    let max_save_bytes = u64::try_from(MAX_SAVE_BYTES).expect("save limit fits in u64");
    let mut file = File::open(path)?.take(max_save_bytes + 1);
    let mut data = Vec::new();
    file.read_to_end(&mut data)?;
    if data.len() > MAX_SAVE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Save file is too large",
        ));
    }
    let Some(payload) = data.strip_prefix(HEADER) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid or unsupported save header",
        ));
    };
    let (base, npcs): (Vec<u8>, BTreeMap<String, SavedNpc>) =
        bitcode::decode(payload).map_err(invalid_save)?;
    let mut snapshot = content_ids::decode(&base)?;
    snapshot.npcs = parse_npcs(npcs)?;
    snapshot
        .is_valid()
        .then_some(snapshot)
        .ok_or_else(|| invalid_save("Invalid save contents"))
}

fn parse_npcs(npcs: BTreeMap<String, SavedNpc>) -> io::Result<BTreeMap<NpcId, SavedNpc>> {
    npcs.into_iter()
        .map(|(key, actor)| {
            NpcId::persistent_id(&key)
                .map(|id| (id, actor))
                .ok_or_else(|| invalid_save(format!("Unknown persistent NPC {key}")))
        })
        .collect()
}

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(deny_unknown_fields)]
struct InspectorDocument {
    format_version: u16,
    #[serde(flatten)]
    snapshot: content_ids::WireSnapshot,
    collected_pickups: BTreeSet<String>,
    cavern_defeats: BTreeSet<String>,
    npcs: BTreeMap<String, SavedNpc>,
}

pub(crate) fn inspection_data(snapshot: &Snapshot) -> io::Result<serde_json::Value> {
    let document = InspectorDocument {
        format_version: SAVE_FORMAT_VERSION,
        snapshot: content_ids::wire_snapshot(snapshot),
        collected_pickups: snapshot
            .collected_pickups
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        cavern_defeats: snapshot
            .journal
            .cavern_defeats
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        npcs: snapshot
            .npcs
            .iter()
            .map(|(id, actor)| (id.key().to_owned(), actor.clone()))
            .collect(),
    };
    serde_json::to_value(document).map_err(io::Error::other)
}

pub(crate) fn inspection_schema() -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(&schemars::schema_for!(InspectorDocument))
}

pub(crate) fn create_from_json(input: &Path, output: &Path) -> io::Result<()> {
    use crate::{content, quest::QuestCatalog, world::WorldLayout};

    let source = fs::read(input)?;
    let json: serde_json::Value = serde_json::from_slice(&source).map_err(invalid_save)?;
    let version = json
        .get("format_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| invalid_save("Expected an integer format_version"))?;
    if version != u64::from(SAVE_FORMAT_VERSION) {
        return Err(invalid_save(format!(
            "Unsupported save format version {version}, expected {SAVE_FORMAT_VERSION}"
        )));
    }
    let document: InspectorDocument = serde_json::from_slice(&source).map_err(invalid_save)?;
    let mut snapshot = content_ids::into_snapshot(
        document.snapshot,
        document.cavern_defeats,
        document.collected_pickups,
    )?;
    snapshot.npcs = parse_npcs(document.npcs)?;
    if !snapshot.is_valid() {
        return Err(invalid_save("Invalid save contents"));
    }

    let data = bevy::asset::io::file::FileAssetReader::get_base_path().join("data");
    let (items, placements, powers, recipes) = content::read_save_catalogs(&data)?;
    validate_fixture_placements(&snapshot, &placements)?;
    // Loading can move gear to the bag. Validate those changes on a copy so the
    // written save still describes the state provided by the fixture.
    snapshot
        .clone()
        .apply_catalogs(&items, &placements, &powers, &recipes)
        .map_err(invalid_save)?;
    let quests: QuestCatalog = content::read_ron(data.join(QuestCatalog::PATH))?;
    quests.validate().map_err(invalid_save)?;
    QuestJournal::from_snapshot(quests, WorldLayout::Outpost, &snapshot.journal)
        .map_err(invalid_save)?;
    if inspection_data(&snapshot)? != json {
        return Err(invalid_save(
            "Fixture differs from the inspect --json representation after decoding",
        ));
    }
    write_save(output, &snapshot)
}

fn validate_fixture_placements(snapshot: &Snapshot, placements: &Placements) -> io::Result<()> {
    let classes: BTreeMap<_, _> = placements.encounter_classes().collect();
    for id in snapshot.encounters.keys() {
        if !classes.contains_key(id) {
            return Err(invalid_save(format!("Unknown encounter ID {}", id.key())));
        }
    }
    // Loading prunes these records; the authoring tool rejects them instead of
    // silently dropping state the fixture asked to persist.
    for id in snapshot.corpse_loot.keys() {
        if classes.get(id) != Some(&EncounterClass::Consequential) {
            return Err(invalid_save(format!(
                "Corpse loot for non-consequential encounter {}",
                id.key()
            )));
        }
    }
    for id in &snapshot.experience.encounter_contributions {
        if classes.get(id) != Some(&EncounterClass::Consequential) {
            return Err(invalid_save(format!(
                "XP contribution for non-consequential encounter {}",
                id.key()
            )));
        }
    }
    let authored_pickups: BTreeSet<_> = placements.pickups().map(|pickup| pickup.id).collect();
    if let Some(id) = snapshot
        .collected_pickups
        .difference(&authored_pickups)
        .next()
    {
        return Err(invalid_save(format!("Unknown collected pickup ID {id}")));
    }
    Ok(())
}

fn invalid_save(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn set_cavern_defeats(journal: &mut SavedJournal, defeats: BTreeSet<ContentId>) -> io::Result<()> {
    if defeats.len() > crate::quest::CAVERN_HUSHCAP_GOAL
        || defeats
            .iter()
            .any(|id| !crate::quest::CAVERN_HUSHCAP_IDS.contains(id))
    {
        return Err(invalid_save("Invalid credited cavern defeats"));
    }
    journal.cavern_defeats = defeats;
    Ok(())
}

fn write_save(path: &Path, snapshot: &Snapshot) -> io::Result<()> {
    if !snapshot.is_valid() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid save contents",
        ));
    }
    let npcs: BTreeMap<_, _> = snapshot
        .npcs
        .iter()
        .map(|(id, actor)| (id.key(), actor.clone()))
        .collect();
    let bytes = bitcode::encode(&(content_ids::encode(snapshot), npcs));
    if HEADER.len() + bytes.len() > MAX_SAVE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Save file is too large",
        ));
    }
    let parent = path
        .parent()
        .expect("save path must have a parent directory");
    fs::create_dir_all(parent)?;
    let temp = path.with_extension(format!("{}.tmp", unique_suffix()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = file
        .write_all(HEADER)
        .and_then(|()| file.write_all(&bytes))
        .and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[derive(Resource, Default)]
pub(crate) struct SaveNotice {
    pub(crate) text: Option<&'static str>,
    remaining: f32,
}

fn age_notice(time: Res<Time>, mut notice: ResMut<SaveNotice>) {
    if notice.text.is_some() {
        notice.remaining -= time.delta_secs();
        if notice.remaining <= 0.0 {
            notice.text = None;
        }
    }
}

pub(crate) struct SavePlugin {
    pub(crate) smoke: bool,
    pub(crate) directory: Option<PathBuf>,
}

fn select_save_directory(
    smoke: Option<PathBuf>,
    override_directory: Option<PathBuf>,
    default: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    smoke.or(override_directory).or_else(default)
}

fn playing_or_sleeping(state: Res<State<GameState>>) -> bool {
    matches!(state.get(), GameState::Playing | GameState::Sleeping)
}

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        let smoke_directory = self
            .smoke
            .then(|| std::env::temp_dir().join(format!("plutonian-smoke-{}", unique_suffix())));
        let path = select_save_directory(smoke_directory, self.directory.clone(), data_path);
        if !self.smoke
            && self.directory.is_some()
            && let Some(path) = &path
        {
            info!("Save directory: {}", path.display());
        }
        app.insert_resource(SaveSlot::new(path))
            .init_resource::<CollectedPickups>()
            .init_resource::<RunSave>()
            .init_resource::<RespawnClock>()
            .add_message::<SaveAtBed>()
            .add_message::<RenewArea>()
            .add_message::<SleepWithoutSaving>()
            .init_resource::<SaveNotice>()
            .add_systems(OnEnter(GameState::Loading), reset_session)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                restore_actors,
            )
            .add_systems(
                Update,
                (
                    crate::content::clear_sleep_mask,
                    record_disposable_deaths,
                    age_notice,
                    request_game_over,
                )
                    .chain()
                    .after(InteractionSystems)
                    .after(CombatSystems::Resolve)
                    .after(ExperienceUpdates)
                    .after(nemi::react_to_player_hit)
                    .after(guard::react_to_player_hit)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                save_at_bed
                    .in_set(BedSaveSet)
                    .after(InteractionSystems)
                    .after(CombatSystems::Resolve)
                    .after(ExperienceUpdates)
                    .after(nemi::react_to_player_hit)
                    .after(guard::react_to_player_hit)
                    .after(request_game_over)
                    .after(crate::ui::sleep::SleepFadeSet)
                    .run_if(playing_or_sleeping),
            )
            .add_systems(
                Update,
                sleep_without_saving
                    .in_set(SleepEffectsSet)
                    .after(crate::ui::sleep::SleepFadeSet)
                    .run_if(in_state(GameState::Sleeping)),
            )
            .add_systems(
                Update,
                (
                    crate::content::renew_encounters,
                    crate::inventory::renew_pickups,
                )
                    .after(BedSaveSet)
                    .after(SleepEffectsSet)
                    .run_if(playing_or_sleeping),
            );
    }
}

fn record_disposable_deaths(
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
    nemi: Query<(&Transform, &Health, &FleeState, &ExperienceReward), With<Nemi>>,
    encounters: Query<(
        &EncounterId,
        &Transform,
        &Health,
        &CorpseLoot,
        &ExperienceReward,
        &EncounterClass,
    )>,
    pickups: Query<(&Pickup, &Transform), Without<PlacedPickup>>,
    caravan: Query<(&NpcId, &Transform, &Health, &FleeState), (Without<Nemi>, Without<Player>)>,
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
    let Ok((pose, health, nemi, nemi_reward)) = nemi.single() else {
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
        experience: capture_experience(*experience, health, nemi_reward, &encounters),
        scrip: *scrip,
        world: SavedWorld {
            guards_hostile: security.hostile,
            tovan_shop_unlocked: shop_unlocks.tovan,
            day: next_clock.day,
            surface_last_kill: next_clock.surface_last_kill,
            relay_last_kill: next_clock.relay_last_kill,
        },
        collected_pickups: collected_pickups_after_renewal(&collected, &placements, &due),
        npcs: capture_npcs(&caravan, pose, health, nemi),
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

/// The collected pickup IDs the checkpoint keeps: pickups that renew with an
/// area due for renewal return in the live world right after this snapshot,
/// so the checkpoint must not remember them as gathered.
fn collected_pickups_after_renewal(
    collected: &CollectedPickups,
    placements: &Placements,
    due: &[Area],
) -> BTreeSet<ContentId> {
    let mut ids = collected.0.clone();
    for area in due {
        for entry in placements.renewing_pickups(*area) {
            ids.remove(&entry.id);
        }
    }
    ids
}

fn capture_encounters(
    encounters: &Query<(
        &EncounterId,
        &Transform,
        &Health,
        &CorpseLoot,
        &ExperienceReward,
        &EncounterClass,
    )>,
    due: &[Area],
) -> BTreeMap<EncounterId, SavedEncounter> {
    encounters
        .iter()
        .filter(|(_, _, _, loot, _, class)| {
            // A due area replaces its disposable bodies, so saving them would
            // resurrect dead populations on load. Individuals always persist.
            !(class.is_disposable() && due.contains(&loot.area))
        })
        .map(|(&id, transform, health, ..)| {
            (
                id,
                SavedEncounter {
                    actor: SavedActor::capture(transform, health),
                },
            )
        })
        .collect()
}

/// Record remaining corpse stacks for dead consequential corpses only;
/// live actors carry no loot and dead disposables save none. Keys are
/// intersected with the already-captured encounters so a corpse in an
/// area due for renewal can never outlive its encounter entry.
fn capture_corpse_loot(
    encounters: &Query<(
        &EncounterId,
        &Transform,
        &Health,
        &CorpseLoot,
        &ExperienceReward,
        &EncounterClass,
    )>,
    captured: &BTreeMap<EncounterId, SavedEncounter>,
) -> BTreeMap<EncounterId, Vec<Pickup>> {
    encounters
        .iter()
        .filter_map(|(&id, _, health, loot, _, class)| {
            if captured.contains_key(&id)
                && health.current() <= 0.0
                && class.is_consequential()
                && !loot.is_empty()
            {
                Some((id, loot.stacks.clone()))
            } else {
                None
            }
        })
        .collect()
}

fn capture_experience(
    player: Experience,
    nemi_health: &Health,
    nemi_reward: &ExperienceReward,
    encounters: &Query<(
        &EncounterId,
        &Transform,
        &Health,
        &CorpseLoot,
        &ExperienceReward,
        &EncounterClass,
    )>,
) -> SavedExperience {
    SavedExperience {
        player,
        npc_contributions: (nemi_health.current() > 0.0 && nemi_reward.player_contributed)
            .then_some(NpcId::Nemi)
            .into_iter()
            .collect(),
        encounter_contributions: encounters
            .iter()
            .filter(|(_, _, health, _, reward, class)| {
                class.is_consequential() && health.current() > 0.0 && reward.player_contributed
            })
            .map(|(&id, ..)| id)
            .collect(),
    }
}

fn capture_npcs(
    caravan: &Query<(&NpcId, &Transform, &Health, &FleeState), (Without<Nemi>, Without<Player>)>,
    nemi_pose: &Transform,
    nemi_health: &Health,
    nemi_flee: &FleeState,
) -> BTreeMap<NpcId, SavedNpc> {
    caravan
        .iter()
        .map(|(&id, pose, health, flee)| {
            (
                id,
                SavedNpc {
                    actor: SavedActor::capture(pose, health),
                    flee: flee.snapshot(),
                },
            )
        })
        .chain(std::iter::once((
            NpcId::Nemi,
            SavedNpc {
                actor: SavedActor::capture(nemi_pose, nemi_health),
                flee: nemi_flee.snapshot(),
            },
        )))
        .collect()
}

fn next_sleep_clock(clock: &RespawnClock) -> (RespawnClock, Vec<Area>) {
    let mut next = clock.clone();
    next.day = next.day.saturating_add(1);
    let due: Vec<_> = [Area::Surface, Area::OldRelay]
        .into_iter()
        .filter(|&area| next.due(area))
        .collect();
    for &area in &due {
        *next.last_kill_mut(area) = None;
    }
    (next, due)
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

fn sleep_without_saving(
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

fn restore_actors(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_items;
    use crate::{
        equipment::EquipmentSlot,
        quest::{CONTAIN_THE_HUSHCAPS, restore_test_journal, test_journal, test_relay_journal},
        storage::ChestId,
        ui::settings::SettingsMenu,
        ui::title::TitlePlugin,
        world::WorldLayout,
    };
    use bevy::{asset::AssetPlugin, ecs::system::RunSystemOnce, state::app::StatesPlugin};

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let dir =
                Self(std::env::temp_dir().join(format!("plutonian-save-test-{}", unique_suffix())));
            fs::create_dir_all(&dir.0).expect("create the test save directory");
            dir
        }

        fn path(&self) -> PathBuf {
            fs::read_dir(&self.0)
                .expect("test directory")
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "save"))
                .max_by_key(|path| {
                    (
                        fs::metadata(path).and_then(|m| m.modified()).ok(),
                        path.clone(),
                    )
                })
                .unwrap_or_else(|| self.0.join("fixture.save"))
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn bed_world(path: PathBuf) -> (World, Entity, Entity, Entity) {
        bed_world_with_placements(path, crate::content::test_placements())
    }

    fn bed_world_with_placements(
        path: PathBuf,
        placements: &Placements,
    ) -> (World, Entity, Entity, Entity) {
        let mut world = World::new();
        world.insert_resource(SaveSlot::open(path.parent().map(Path::to_path_buf)));
        world.insert_resource(test_journal());
        world.init_resource::<RunSave>();
        world.init_resource::<OutpostSecurity>();
        world.init_resource::<ShopUnlocks>();
        world.init_resource::<SaveNotice>();
        world.init_resource::<NextState<GameState>>();
        world.init_resource::<Messages<SaveAtBed>>();
        world.init_resource::<Messages<SleepWithoutSaving>>();
        world.init_resource::<Messages<RenewArea>>();
        world.init_resource::<RespawnClock>();

        world.insert_resource(placements.stock());
        world.init_resource::<WeaponRackStorage>();
        world.init_resource::<CollectedPickups>();
        world.insert_resource(placements.clone());
        world.init_resource::<DungeonProgress>();

        let bed = world.spawn(Bed).id();
        let player = world
            .spawn((
                Player::default(),
                crate::player::PlayerName("Test Player".into()),
            ))
            .id();
        world
            .get_mut::<Health>(player)
            .expect("player health")
            .set_current(21.0);
        world.spawn((
            Nemi,
            Health::new(30.0),
            Transform::default(),
            Collider::sphere(0.5),
        ));
        let mut corpse = Entity::PLACEHOLDER;
        use EncounterId::*;
        let enemies = crate::content::test_enemies();
        let authored = placements.encounters().map(|entry| {
            let definition = enemies.get(entry.enemy).expect("fixture enemy exists");
            (
                Added(entry.id),
                entry.class(),
                Transform::from_translation(entry.position.into()),
                definition.body().health,
                definition
                    .body()
                    .loot
                    .first()
                    .map_or(ItemKind::Scrap, |entry| entry.item),
            )
        });
        let guards = placements.guard_posts().map(|entry| {
            (
                Guard(entry.post()),
                entry.class(),
                entry.home(),
                140,
                ItemKind::Scrap,
            )
        });
        for (id, class, home, health, item) in authored.chain(guards) {
            let mut entity = world.spawn((
                id,
                class,
                home,
                Health::new(f64::from(health)),
                CorpseLoot::new(item, Area::Surface),
                ExperienceReward::new(10),
                Collider::sphere(0.5),
            ));
            if id == Added(ContentId::new("relay_roach")) {
                entity
                    .get_mut::<Health>()
                    .expect("roach health")
                    .set_current(0.0);
                entity
                    .get_mut::<CorpseLoot>()
                    .expect("roach loot")
                    .stacks
                    .clear();
                corpse = entity.id();
            }
        }
        (world, bed, player, corpse)
    }

    #[test]
    fn sleeping_advances_clock_and_renews_only_due_areas() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        world.resource_mut::<RespawnClock>().surface_last_kill = Some(0);
        for expected in 1..=5 {
            interact_with(&mut world, bed);
            let clock = world.resource::<RespawnClock>();
            assert_eq!(clock.day, expected);
            assert_eq!(clock.surface_last_kill, Some(0));
        }
        interact_with(&mut world, bed);
        let clock = world.resource::<RespawnClock>();
        assert_eq!(clock.day, 6);
        assert_eq!(clock.surface_last_kill, None);
        let snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved");
        assert_eq!(snapshot.world.day, 6);
        assert_eq!(snapshot.world.surface_last_kill, None);
    }

    #[test]
    fn sleep_without_saving_advances_clock_heals_and_renews_without_checkpoint() {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let saved_day = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("save before sleep-only choice")
            .world
            .day;
        let files_before = fs::read_dir(&dir.0).expect("save directory").count();
        {
            let mut clock = world.resource_mut::<RespawnClock>();
            clock.day = 5;
            clock.surface_last_kill = Some(0);
            clock.relay_last_kill = Some(4);
        }
        world
            .get_mut::<Health>(player)
            .expect("player health")
            .set_current(1.0);
        let discovered = ContentId::new("south_basin");
        world
            .actor_data_mut::<DiscoveredLocations>()
            .0
            .insert(discovered);
        world.actor_data_mut::<LastDiscovery>().0 = Some(discovered);
        let mut renewals = world.resource::<Messages<RenewArea>>().get_cursor_current();
        world.write_message(SleepWithoutSaving(bed));
        world
            .run_system_once(sleep_without_saving)
            .expect("sleep without saving system");

        let clock = world.resource::<RespawnClock>();
        assert_eq!(clock.day, 6);
        assert_eq!(clock.surface_last_kill, None);
        assert_eq!(clock.relay_last_kill, Some(4));
        let emitted: Vec<_> = renewals
            .read(world.resource::<Messages<RenewArea>>())
            .map(|renewal| renewal.0)
            .collect();
        assert_eq!(emitted, [Area::Surface]);
        let health = world.get::<Health>(player).expect("restored player health");
        assert_eq!(health.current(), health.maximum());
        assert_eq!(world.actor_data::<LastDiscovery>().0, None);
        assert!(
            world
                .actor_data::<DiscoveredLocations>()
                .0
                .contains(&discovered)
        );
        assert_eq!(
            world
                .resource::<RunSave>()
                .checkpoint()
                .expect("sleep-only must preserve checkpoint")
                .world
                .day,
            saved_day
        );
        assert_eq!(
            world.resource::<SaveNotice>().text,
            Some("A new day dawns.")
        );
        assert_eq!(
            fs::read_dir(&dir.0).expect("save directory").count(),
            files_before
        );
    }

    fn interact_with(world: &mut World, entity: Entity) {
        world.resource_mut::<Messages<SaveAtBed>>().clear();
        world.write_message(SaveAtBed(entity));
        world.run_system_once(save_at_bed).expect("bed save system");
    }

    fn find_encounter(world: &mut World, id: EncounterId) -> Entity {
        world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .find_map(|(entity, found)| (*found == id).then_some(entity))
            .expect("test encounter exists")
    }

    /// Kill a consequential guard and a disposable worm, leaving loot on both.
    fn stage_corpses(world: &mut World) -> (Entity, Entity) {
        let guard = find_encounter(world, EncounterId::Guard(GuardPost::West));
        world
            .get_mut::<Health>(guard)
            .expect("guard health")
            .set_current(0.0);
        world.entity_mut(guard).insert((
            Dead,
            CorpseLoot {
                stacks: vec![
                    Pickup {
                        item: ItemKind::Scrap,
                        quantity: 2,
                    },
                    Pickup {
                        item: ItemKind::RoachMeat,
                        quantity: 1,
                    },
                ],
                area: Area::Surface,
            },
        ));
        let worm = find_encounter(world, EncounterId::Added(ContentId::new("near_trail_worm")));
        world
            .get_mut::<Health>(worm)
            .expect("worm health")
            .set_current(0.0);
        world.entity_mut(worm).insert((
            Dead,
            EncounterClass::Disposable,
            CorpseLoot {
                stacks: vec![Pickup {
                    item: ItemKind::WormMeat,
                    quantity: 3,
                }],
                area: Area::Surface,
            },
        ));
        (guard, worm)
    }

    #[test]
    fn sleep_clears_disposable_corpses_and_spares_consequential_ones() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let (guard, worm) = stage_corpses(&mut world);
        world.write_message(SleepWithoutSaving(bed));
        world
            .run_system_once(sleep_without_saving)
            .expect("sleep without saving system");
        assert!(world.get::<Dead>(worm).is_some());
        assert!(
            world
                .get::<CorpseLoot>(worm)
                .expect("cleared worm corpse")
                .is_empty()
        );
        assert_eq!(world.get::<Visibility>(worm), Some(&Visibility::Hidden));
        assert!(world.get::<Dead>(guard).is_some());
        assert_eq!(
            world
                .get::<CorpseLoot>(guard)
                .expect("guard corpse loot")
                .stacks,
            vec![
                Pickup {
                    item: ItemKind::Scrap,
                    quantity: 2,
                },
                Pickup {
                    item: ItemKind::RoachMeat,
                    quantity: 1,
                },
            ]
        );
    }

    #[test]
    fn sleep_without_saving_then_saving_keeps_disposable_corpse_dead() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        stage_corpses(&mut world);
        let worm_id = EncounterId::Added(ContentId::new("near_trail_worm"));
        world.write_message(SleepWithoutSaving(bed));
        world
            .run_system_once(sleep_without_saving)
            .expect("sleep without saving system");
        // A later bed save must still record the cleared kill, so loading
        // that save does not resurrect the worm before area renewal.
        interact_with(&mut world, bed);
        let snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved")
            .clone();
        assert_eq!(snapshot.encounters[&worm_id].actor.health, 0.0);
        assert!(!snapshot.corpse_loot.contains_key(&worm_id));
        let fresh_dir = TestDirectory::new();
        let (mut fresh, _, _, _) = bed_world(fresh_dir.path());
        fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
        fresh
            .run_system_once(restore_actors)
            .expect("restore actors");
        let fresh_worm = find_encounter(&mut fresh, worm_id);
        assert!(fresh.get::<Dead>(fresh_worm).is_some());
        assert!(
            fresh
                .get::<CorpseLoot>(fresh_worm)
                .expect("worm corpse loot")
                .is_empty()
        );
        assert_eq!(
            fresh.get::<Visibility>(fresh_worm),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn corpse_loot_validation_rejects_bad_stacks_and_stray_keys() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        stage_corpses(&mut world);
        interact_with(&mut world, bed);
        let base = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved")
            .clone();
        assert!(base.is_valid());
        let guard = EncounterId::Guard(GuardPost::West);
        let mut unknown_id = base.clone();
        unknown_id.corpse_loot.insert(
            EncounterId::Added(ContentId::new("no_such_fight")),
            vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            }],
        );
        assert!(!unknown_id.is_valid());
        let mut live_key = base.clone();
        live_key.corpse_loot.insert(
            EncounterId::Added(ContentId::new("far_trail_worm")),
            vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            }],
        );
        assert!(!live_key.is_valid());
        let mut zero_quantity = base.clone();
        zero_quantity.corpse_loot.insert(
            guard,
            vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 0,
            }],
        );
        assert!(!zero_quantity.is_valid());
        let mut quest_item = base.clone();
        quest_item.corpse_loot.insert(
            guard,
            vec![Pickup {
                item: ItemKind::BeaconCore,
                quantity: 1,
            }],
        );
        assert!(!quest_item.is_valid());
        let mut empty_stacks = base.clone();
        empty_stacks.corpse_loot.insert(guard, Vec::new());
        assert!(!empty_stacks.is_valid());
        // Structural decoding cannot see the placement catalog, so an authored
        // dead encounter's loot is well-formed even when the catalog later
        // classifies it as disposable. Catalog-aware loading prunes it.
        let mut authored_key = base.clone();
        authored_key.corpse_loot.insert(
            EncounterId::Added(ContentId::new("near_trail_worm")),
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }],
        );
        assert!(authored_key.is_valid());
    }

    #[test]
    fn apply_catalogs_prunes_corpse_loot_without_a_dead_encounter() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        stage_corpses(&mut world);
        interact_with(&mut world, bed);
        let mut snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved")
            .clone();
        let guard = EncounterId::Guard(GuardPost::West);
        assert!(snapshot.corpse_loot.contains_key(&guard));
        snapshot.corpse_loot.insert(
            EncounterId::Added(ContentId::new("no_such_fight")),
            vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            }],
        );
        snapshot.corpse_loot.insert(
            EncounterId::Added(ContentId::new("far_trail_worm")),
            vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            }],
        );
        snapshot.corpse_loot.insert(
            EncounterId::Added(ContentId::new("near_trail_worm")),
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }],
        );
        snapshot
            .apply_catalogs(
                test_items(),
                crate::content::test_placements(),
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect("pruning keeps the snapshot loadable");
        assert!(
            !snapshot
                .corpse_loot
                .contains_key(&EncounterId::Added(ContentId::new("no_such_fight")))
        );
        assert!(
            !snapshot
                .corpse_loot
                .contains_key(&EncounterId::Added(ContentId::new("far_trail_worm")))
        );
        assert!(
            !snapshot
                .corpse_loot
                .contains_key(&EncounterId::Added(ContentId::new("near_trail_worm")))
        );
        assert!(snapshot.corpse_loot.contains_key(&guard));
    }

    #[test]
    fn catalog_validation_rejects_disposable_corpse_loot_and_credit_but_load_prunes_them() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        stage_corpses(&mut world);
        interact_with(&mut world, bed);
        let mut snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved")
            .clone();
        let disposable = EncounterId::Added(ContentId::new("near_trail_worm"));
        let live_disposable = EncounterId::Added(ContentId::new("far_trail_worm"));
        snapshot.corpse_loot.insert(
            disposable,
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }],
        );
        snapshot
            .experience
            .encounter_contributions
            .insert(live_disposable);
        assert!(
            snapshot.is_valid(),
            "structural decoding accepts both records"
        );

        let error = validate_fixture_placements(&snapshot, crate::content::test_placements())
            .expect_err("the authoring tool rejects disposable persistence");
        assert!(error.to_string().contains("non-consequential"));

        snapshot
            .apply_catalogs(
                test_items(),
                crate::content::test_placements(),
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect("loading prunes records for disposable placements");
        assert!(!snapshot.corpse_loot.contains_key(&disposable));
        assert!(
            !snapshot
                .experience
                .encounter_contributions
                .contains(&live_disposable)
        );
        assert!(
            snapshot
                .corpse_loot
                .contains_key(&EncounterId::Guard(GuardPost::West))
        );
    }

    #[test]
    fn restore_treats_empty_corpse_loot_as_looted() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        stage_corpses(&mut world);
        interact_with(&mut world, bed);
        let mut snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved")
            .clone();
        snapshot
            .corpse_loot
            .insert(EncounterId::Guard(GuardPost::West), Vec::new());
        let fresh_dir = TestDirectory::new();
        let (mut fresh, _, _, _) = bed_world(fresh_dir.path());
        fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
        fresh
            .run_system_once(restore_actors)
            .expect("restore actors");
        let guard = find_encounter(&mut fresh, EncounterId::Guard(GuardPost::West));
        assert!(fresh.get::<Dead>(guard).is_some());
        assert!(
            fresh
                .get::<CorpseLoot>(guard)
                .expect("guard corpse loot")
                .is_empty()
        );
        assert_eq!(fresh.get::<Visibility>(guard), Some(&Visibility::Hidden));
    }

    #[test]
    fn bed_save_round_trips_consequential_corpse_loot_but_not_disposable_loot() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let (guard, worm) = stage_corpses(&mut world);
        interact_with(&mut world, bed);
        // Sleep-and-save commits the shared sleep effects, so the disposable
        // corpse is cleared and hidden while the guard corpse persists.
        assert!(world.get::<Dead>(worm).is_some());
        assert!(
            world
                .get::<CorpseLoot>(worm)
                .expect("cleared worm corpse")
                .is_empty()
        );
        assert_eq!(world.get::<Visibility>(worm), Some(&Visibility::Hidden));
        assert!(world.get::<Dead>(guard).is_some());
        let snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved")
            .clone();
        assert_eq!(
            snapshot.corpse_loot[&EncounterId::Guard(GuardPost::West)],
            vec![
                Pickup {
                    item: ItemKind::Scrap,
                    quantity: 2,
                },
                Pickup {
                    item: ItemKind::RoachMeat,
                    quantity: 1,
                },
            ]
        );
        assert!(
            !snapshot
                .corpse_loot
                .contains_key(&EncounterId::Added(ContentId::new("near_trail_worm")))
        );
        // Restore into a fresh world: the guard keeps its stacks and stays
        // lootable, while the worm stays a hidden, empty husk.
        let fresh_dir = TestDirectory::new();
        let (mut fresh, _, _, _) = bed_world(fresh_dir.path());
        fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
        fresh
            .run_system_once(restore_actors)
            .expect("restore actors");
        let fresh_guard = find_encounter(&mut fresh, EncounterId::Guard(GuardPost::West));
        assert!(fresh.get::<Dead>(fresh_guard).is_some());
        assert!(fresh.get::<Collider>(fresh_guard).is_none());
        assert_eq!(
            fresh
                .get::<CorpseLoot>(fresh_guard)
                .expect("guard corpse loot")
                .stacks,
            vec![
                Pickup {
                    item: ItemKind::Scrap,
                    quantity: 2,
                },
                Pickup {
                    item: ItemKind::RoachMeat,
                    quantity: 1,
                },
            ]
        );
        assert!(fresh.get::<Visibility>(fresh_guard).is_none());
        let fresh_worm = find_encounter(
            &mut fresh,
            EncounterId::Added(ContentId::new("near_trail_worm")),
        );
        assert!(fresh.get::<Dead>(fresh_worm).is_some());
        assert!(
            fresh
                .get::<CorpseLoot>(fresh_worm)
                .expect("worm corpse loot")
                .is_empty()
        );
        assert_eq!(
            fresh.get::<Visibility>(fresh_worm),
            Some(&Visibility::Hidden)
        );
        // Once the guard is fully looted, the next save records no loot and
        // the corpse does not return on load.
        world
            .get_mut::<CorpseLoot>(guard)
            .expect("looted guard corpse")
            .stacks
            .clear();
        let day = world.resource::<RespawnClock>().day;
        *world.resource_mut::<RespawnClock>() = RespawnClock {
            day: day + RESPAWN_DAYS - 1,
            surface_last_kill: Some(day),
            ..default()
        };
        interact_with(&mut world, bed);
        assert!(
            world
                .resource::<Messages<RenewArea>>()
                .get_cursor()
                .read(world.resource::<Messages<RenewArea>>())
                .any(|renewal| renewal.0 == Area::Surface)
        );
        let resave = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("resave after looting")
            .clone();
        assert!(
            !resave
                .corpse_loot
                .contains_key(&EncounterId::Guard(GuardPost::West))
        );
        let reloaded_dir = TestDirectory::new();
        let (mut reloaded, _, _, _) = bed_world(reloaded_dir.path());
        reloaded.insert_resource(RunSave(Some(Arc::new(resave))));
        reloaded
            .run_system_once(restore_actors)
            .expect("restore resave");
        let reloaded_guard = find_encounter(&mut reloaded, EncounterId::Guard(GuardPost::West));
        assert!(reloaded.get::<Dead>(reloaded_guard).is_some());
        assert!(
            reloaded
                .get::<CorpseLoot>(reloaded_guard)
                .expect("guard corpse loot")
                .is_empty()
        );
        assert_eq!(
            reloaded.get::<Visibility>(reloaded_guard),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn inspection_reports_complete_current_snapshot_without_changing_the_save() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let file = dir.path();
        let before = fs::read(&file).expect("read game-written save");
        let data = crate::save_inspector::inspect(Some(&file)).expect("inspect game save");
        assert_eq!(data["format_version"], u64::from(SAVE_FORMAT_VERSION));
        assert_eq!(data["player_name"], "Test Player");
        assert!(data["journal"]["progress"].get("last_light").is_some());
        assert_eq!(data["encounters"]["relay_roach"]["actor"]["health"], 0.0);
        for field in [
            "inventory",
            "equipment",
            "progression",
            "meal",
            "experience",
            "scrip",
            "chests",
            "weapon_rack",
            "dungeons",
            "pickups",
            "collected_pickups",
            "cavern_defeats",
            "world",
            "npcs",
            "merchants",
        ] {
            assert!(data.get(field).is_some(), "missing {field}");
        }
        let report = crate::save_inspector::text_report(&data);
        for expected in ["Test Player", "last_light", "relay_roach", "health: 0"] {
            assert!(report.contains(expected), "report missing {expected}");
        }
        assert_eq!(fs::read(&file).expect("read save after inspection"), before);
        let mut loaded = read_save(&file).expect("game reads inspected save");
        loaded
            .apply_catalogs(
                test_items(),
                crate::content::test_placements(),
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect("game validates inspected save against catalogs");
    }

    /// Committed inspector fixture in inspect/create JSON form.
    ///
    /// Tests build a current-version binary from this source, so editing
    /// the JSON changes what the tests inspect.
    const INSPECTOR_JSON: &str = include_str!("../tests/fixtures/inspector.json");

    /// Build a current-version save from the committed JSON fixture.
    ///
    /// Validates the JSON into `dir` with the save tool's create-from-JSON
    /// command, returning the generated save beside a removed staging input.
    fn inspector_save(dir: &TestDirectory) -> PathBuf {
        let input = dir.0.join("inspector.fixture.json");
        let output = dir.0.join("inspector.save");
        fs::write(&input, INSPECTOR_JSON).expect("write inspector JSON fixture");
        crate::save_inspector::create(&input, &output).expect("create inspector save from JSON");
        fs::remove_file(&input).expect("remove staging inspector JSON");
        output
    }

    #[test]
    fn previous_version_inspector_fixture_is_rejected() {
        let file =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/inspector-previous.save");
        assert!(read_save(&file).is_err());
    }

    #[test]
    fn inspector_game_fixture_loads_with_current_catalogs_and_quest_journal() {
        let dir = TestDirectory::new();
        let file = inspector_save(&dir);
        let before = fs::read(&file).expect("read fixture");
        crate::save_inspector::inspect(Some(&file)).expect("inspect fixture");
        let mut save = read_save(&file).expect("decode inspected fixture");
        save.apply_catalogs(
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("validate inspected fixture");
        assert_eq!(
            save.corpse_loot[&EncounterId::Guard(GuardPost::West)],
            vec![Pickup {
                item: ItemKind::parse("guard_polearm").expect("shipped guard weapon"),
                quantity: 1,
            }],
            "the fixture's dead guard round-trips its corpse stacks through the wire format"
        );
        let catalog =
            ron::from_str(include_str!("../data/quests/catalog.quest.ron")).expect("quest catalog");
        QuestJournal::from_snapshot(catalog, WorldLayout::Outpost, &save.journal)
            .expect("restore inspected quest journal");
        assert_eq!(fs::read(&file).expect("read inspected fixture"), before);
    }

    #[test]
    fn inspector_rejects_decodable_but_invalid_saved_contents() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let file = dir.path();
        let mut snapshot = read_save(&file).expect("valid checkpoint");
        snapshot.player_name.clear();
        let npcs: BTreeMap<_, _> = snapshot
            .npcs
            .iter()
            .map(|(id, npc)| (id.key(), npc.clone()))
            .collect();
        let mut bytes = HEADER.to_vec();
        bytes.extend(bitcode::encode(&(content_ids::encode(&snapshot), npcs)));
        fs::write(&file, bytes).expect("write invalid snapshot");
        let error =
            crate::save_inspector::inspect(Some(&file)).expect_err("invalid snapshot rejected");
        assert!(error.to_string().contains("Invalid save contents"));
    }

    #[test]
    fn save_directory_selection_prefers_smoke_then_override_then_default() {
        let smoke = PathBuf::from("/tmp/smoke");
        let override_path = PathBuf::from("/tmp/golden");
        let default_path = PathBuf::from("/tmp/default");
        assert_eq!(
            select_save_directory(Some(smoke.clone()), Some(override_path.clone()), || Some(
                default_path.clone()
            )),
            Some(smoke)
        );
        assert_eq!(
            select_save_directory(None, Some(override_path.clone()), || Some(
                default_path.clone()
            )),
            Some(override_path)
        );
        assert_eq!(
            select_save_directory(None, None, || Some(default_path.clone())),
            Some(default_path)
        );
        assert_eq!(select_save_directory(None, None, || None), None);
    }

    #[test]
    fn override_directory_confines_listing_loading_saving_and_deletion() {
        let default_dir = TestDirectory::new();
        let override_dir = TestDirectory::new();
        let (mut default_world, default_bed, _, _) = bed_world(default_dir.path());
        interact_with(&mut default_world, default_bed);
        let default_file = default_dir.path();
        let default_bytes = fs::read(&default_file).expect("default save");

        let (mut world, bed, _, _) = bed_world(override_dir.path());
        let selected = select_save_directory(None, Some(override_dir.0.clone()), || {
            Some(default_dir.0.clone())
        });
        world.insert_resource(SaveSlot::open(selected));
        interact_with(&mut world, bed);
        interact_with(&mut world, bed);
        let slot = SaveSlot::open(Some(override_dir.0.clone()));
        assert_eq!(slot.entries.len(), 2);
        assert!(
            slot.entries
                .iter()
                .all(|entry| entry.name.as_deref() == Some("Test Player")
                    && entry.modified.is_some())
        );
        let first_entry = slot.entries[0].path.clone();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::controls::Keybinds>()
            .init_resource::<SettingsMenu>()
            .init_resource::<RunSave>()
            .insert_resource(test_items().clone())
            .insert_resource(crate::content::test_placements().clone())
            .insert_resource(crate::content::test_powers().clone())
            .insert_resource(crate::content::test_recipes().clone())
            .insert_resource(slot)
            .add_plugins(TitlePlugin);
        app.update();
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
        };
        press(&mut app, KeyCode::KeyS);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<SaveSlot>().active.as_ref(),
            Some(&first_entry)
        );
        let loaded = app.world().resource::<RunSave>().0.clone();
        assert!(loaded.is_some());
        world.insert_resource(RunSave(loaded));
        interact_with(&mut world, bed);
        let new_save = override_dir.path();
        assert_ne!(new_save, first_entry);
        assert_eq!(
            fs::read_dir(&override_dir.0)
                .expect("override directory")
                .count(),
            3
        );
        app.update();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
        press(&mut app, KeyCode::KeyS);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Delete);
        assert!(new_save.exists());
        press(&mut app, KeyCode::Enter);
        assert!(!new_save.exists());
        assert!(first_entry.exists());
        assert_eq!(app.world().resource::<SaveSlot>().entries.len(), 2);
        assert_eq!(
            fs::read(default_file).expect("default save remains"),
            default_bytes
        );
        assert_eq!(
            fs::read_dir(&default_dir.0)
                .expect("default directory")
                .count(),
            1
        );
    }

    #[test]
    fn bed_saves_coexist_and_loading_an_older_save_preserves_its_checkpoint() {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let first = dir.path();
        let first_bytes = fs::read(&first).expect("first save");
        File::options()
            .write(true)
            .open(&first)
            .expect("open first save")
            .set_times(
                fs::FileTimes::new().set_modified(UNIX_EPOCH + std::time::Duration::from_secs(100)),
            )
            .expect("set first save time");
        world
            .entity_mut(player)
            .insert(crate::player::PlayerName("Other Player".into()));
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 2)
        );
        interact_with(&mut world, bed);
        let second = dir.path();
        assert_ne!(first, second);
        assert_eq!(fs::read(&first).expect("first save remains"), first_bytes);
        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        assert_eq!(slot.entries.len(), 2);
        assert_eq!(slot.entries[0].path, second);
        assert_eq!(slot.entries[0].name.as_deref(), Some("Other Player"));
        assert_eq!(slot.entries[1].name.as_deref(), Some("Test Player"));
        let mut run = RunSave::default();
        assert!(slot.load_into(
            1,
            &mut run,
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        ));
        assert_eq!(slot.active.as_ref(), Some(&first));
        assert_eq!(
            run.checkpoint()
                .expect("loaded save")
                .inventory
                .count(ItemKind::Battery),
            0
        );
        world.insert_resource(run);
        world.entity_mut(player).insert(Dead);
        world
            .run_system_once(request_game_over)
            .expect("recovery system");
        assert_eq!(
            world
                .resource::<RunSave>()
                .checkpoint()
                .expect("recovery checkpoint")
                .inventory
                .count(ItemKind::Battery),
            0
        );
    }

    #[test]
    fn unreadable_saves_can_be_deleted_without_touching_other_files() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let valid = dir.path();
        let original = fs::read(&valid).expect("valid save");
        let garbage = dir.0.join("garbage-1.save");
        fs::write(&garbage, b"garbage").expect("garbage file");
        fs::write(dir.0.join("save.bin"), b"old layout").expect("legacy file");
        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        assert_eq!(slot.entries.len(), 2);
        let bad = slot
            .entries
            .iter()
            .position(|entry| entry.path == garbage)
            .expect("unreadable entry");
        assert!(slot.entries[bad].name.is_none());
        let mut run = RunSave::default();
        assert!(!slot.load_into(
            bad,
            &mut run,
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        ));
        slot.delete(bad).expect("delete unreadable save");
        assert!(!garbage.exists());
        assert_eq!(fs::read(valid).expect("valid save remains"), original);
        assert!(dir.0.join("save.bin").exists());
        assert!(slot.load_into(
            0,
            &mut run,
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        ));
    }

    #[test]
    fn save_filename_collision_uses_increasing_suffixes() {
        let dir = TestDirectory::new();
        let first = next_save_path(&dir.0, "Test Player", 42);
        assert!(first.ends_with("Test Player-42.save"));
        fs::write(&first, b"first").expect("reserve first name");
        let second = next_save_path(&dir.0, "Test Player", 42);
        assert!(second.ends_with("Test Player-42-2.save"));
        fs::write(&second, b"second").expect("reserve second name");
        assert!(next_save_path(&dir.0, "Test Player", 42).ends_with("Test Player-42-3.save"));
    }

    #[test]
    fn authored_ids_round_trip_and_removed_placements_do_not_revive_loot() {
        use crate::content::tests::{variant_enemies, variant_items, variant_placements};

        let items = variant_items();
        let enemies = variant_enemies(&items);
        let placements = variant_placements(&items, &enemies);
        let pickup = placements.pickups().next().expect("authored pickup");
        let (encounter, _) = placements
            .encounter_classes()
            .next()
            .expect("authored encounter");
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let mut added = read_save(&dir.path()).expect("checkpoint predates the placement");
        added
            .apply_catalogs(
                &items,
                &placements,
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect("new placements permit old saves");
        assert!(
            !added.encounters.contains_key(&encounter),
            "no saved actor overrides its fresh spawn"
        );

        let mut bag = placements
            .stock()
            .get(crate::storage::ChestId::Gear)
            .clone();
        assert_eq!(
            world
                .actor_data_mut::<Equipment>()
                .equip(&mut bag, pickup.stack.item, 10, 5, &items),
            Ok(true)
        );
        world.resource_mut::<CollectedPickups>().0.insert(pickup.id);
        let dropped = world
            .spawn((pickup.stack, Transform::from_xyz(5.0, 1.0, 4.0)))
            .id();
        world.spawn((
            pickup.stack,
            Transform::default(),
            PlacedPickup {
                id: pickup.id,
                area: pickup.area,
            },
        ));
        world.spawn((
            encounter,
            EncounterClass::Disposable,
            Transform::default(),
            Health::new(0.0),
            CorpseLoot::empty(Area::Surface),
            ExperienceReward::new(82),
        ));
        interact_with(&mut world, bed);

        let mut saved = read_save(&dir.path()).expect("reload authored IDs");
        assert_eq!(saved.collected_pickups, BTreeSet::from([pickup.id]));
        assert_eq!(saved.pickups.len(), 1, "authored pickups are reconstructed");
        assert_eq!(saved.pickups[0].stack, pickup.stack);
        assert_eq!(
            saved.equipment.get(EquipmentSlot::MainHand),
            Some(pickup.stack.item)
        );
        assert_eq!(saved.encounters[&encounter].actor.health, 0.0);
        assert!(!saved.corpse_loot.contains_key(&encounter));
        assert!(
            saved
                .apply_catalogs(
                    test_items(),
                    &placements,
                    crate::content::test_powers(),
                    crate::content::test_recipes()
                )
                .expect_err("dropped variants need their item definition")
                .contains("relay_pike")
        );
        assert!(world.despawn(dropped));
        world.actor_data_mut::<Equipment>().slots.clear();
        interact_with(&mut world, bed);

        let mut saved =
            read_save(&dir.path()).expect("checkpoint after removing the dropped pickup");
        saved
            .apply_catalogs(
                test_items(),
                crate::content::test_placements(),
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect("removed placements do not invalidate the checkpoint");
        assert!(!saved.encounters.contains_key(&encounter));
        assert!(saved.collected_pickups.contains(&pickup.id));
    }

    #[test]
    fn loading_after_balance_changes_returns_gear_and_caps_living_actor_health() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        world
            .actor_data_mut::<Equipment>()
            .slots
            .insert(EquipmentSlot::Body, ItemKind::FieldArmor);
        interact_with(&mut world, bed);
        let mut saved = read_save(&dir.path()).expect("read pre-edit checkpoint");
        let text = include_str!("../data/items/catalog.item.ron").replace(
            "slot: Body, defense: 2, minimum_strength: 1",
            "slot: Body, defense: 2, minimum_strength: 50",
        );
        let items: Items = ron::from_str(&text).expect("updated RON parses");
        saved
            .apply_catalogs(
                &items,
                crate::content::test_placements(),
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect("gear can go into the bag");
        assert!(saved.equipment.get(EquipmentSlot::Body).is_none());
        assert_eq!(saved.inventory.count(ItemKind::FieldArmor), 1);

        let (mut rebuilt, _, _, dead_roach) = bed_world(dir.path());
        let worm = encounter_entity(
            &mut rebuilt,
            crate::content::ContentId::new("cave_first_worm"),
        );
        rebuilt.entity_mut(worm).insert(Health::new(10.0));
        rebuilt.insert_resource(RunSave(Some(Arc::new(saved))));
        rebuilt
            .run_system_once(restore_actors)
            .expect("apply saved health");
        assert_eq!(
            rebuilt.get::<Health>(worm).expect("worm health").current(),
            10.0
        );
        assert!(rebuilt.get::<Dead>(dead_roach).is_some());
        assert!(
            rebuilt
                .get::<CorpseLoot>(dead_roach)
                .expect("saved corpse")
                .is_empty()
        );
    }

    #[test]
    fn current_save_restores_nemi_health_and_keeps_defeat() {
        let dir = TestDirectory::new();
        let path = dir.path();
        let (mut world, bed, _, _) = bed_world(path.clone());
        interact_with(&mut world, bed);
        let path = dir.path();
        let mut checkpoint = read_save(&path).expect("fixture checkpoint");
        for expected in [30.0, 15.0, 0.0] {
            checkpoint
                .npcs
                .get_mut(&NpcId::Nemi)
                .expect("Nemi")
                .actor
                .health = expected;
            write_save(&path, &checkpoint).expect("write the current format");
            let loaded = read_save(&path).expect("current save still loads");
            let (mut rebuilt, _, _, _) = bed_world(path.clone());
            let keeper = rebuilt
                .query_filtered::<Entity, With<Nemi>>()
                .single(&rebuilt)
                .expect("keeper");
            rebuilt.entity_mut(keeper).insert(Health::new(84.0));
            rebuilt.insert_resource(RunSave(Some(Arc::new(loaded))));
            rebuilt
                .run_system_once(restore_actors)
                .expect("restore Nemi");
            assert_eq!(
                rebuilt
                    .get::<Health>(keeper)
                    .expect("Nemi health")
                    .current(),
                expected
            );
            assert_eq!(rebuilt.get::<Dead>(keeper).is_some(), expected == 0.0);
        }
    }

    #[test]
    fn nemi_pose_and_flee_state_survive_save_and_restore() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let nemi = world
            .query_filtered::<Entity, With<Nemi>>()
            .single(&world)
            .expect("Nemi");
        let position = Vec3::new(4.0, 1.0, 9.0);
        world
            .get_mut::<Transform>(nemi)
            .expect("Nemi pose")
            .translation = position;
        world
            .get_mut::<FleeState>(nemi)
            .expect("Nemi flee state")
            .set_residence(Vec3::new(8.0, 0.0, 3.0), None);
        let expected = serde_json::to_value(
            world
                .get::<FleeState>(nemi)
                .expect("Nemi flee state")
                .snapshot(),
        )
        .expect("serialize flee state");
        interact_with(&mut world, bed);
        let checkpoint = read_save(&dir.path()).expect("read checkpoint");
        let (mut rebuilt, _, _, _) = bed_world(dir.path());
        let restored = rebuilt
            .query_filtered::<Entity, With<Nemi>>()
            .single(&rebuilt)
            .expect("Nemi");
        rebuilt.insert_resource(RunSave(Some(Arc::new(checkpoint))));
        rebuilt
            .run_system_once(restore_actors)
            .expect("restore Nemi");
        assert_eq!(
            rebuilt
                .get::<Transform>(restored)
                .expect("Nemi pose")
                .translation,
            position
        );
        let actual = serde_json::to_value(
            rebuilt
                .get::<FleeState>(restored)
                .expect("Nemi flee state")
                .snapshot(),
        )
        .expect("serialize flee state");
        assert_eq!(actual, expected);
    }

    #[test]
    fn save_round_trip_preserves_loaded_counts_in_bag_chest_and_rack() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 3));
        assert!(bag.deposit(ItemKind::MethaneMusket, 2, 1));
        let mut equipment = Equipment::default();
        equipment
            .equip(&mut bag, ItemKind::MethaneMusket, 5, 5, test_items())
            .expect("equip a loaded musket");
        assert!(equipment.is_loaded(EquipmentSlot::MainHand));
        world.set_player_data((bag, equipment));
        world
            .resource_mut::<ChestStorage>()
            .get_mut(ChestId::Lamp)
            .deposit(ItemKind::MethaneMusket, 1, 1);
        assert!(
            world
                .resource_mut::<WeaponRackStorage>()
                .deposit(ItemKind::MethaneMusket, true)
        );
        interact_with(&mut world, bed);
        let saved = read_save(&dir.path()).expect("read loaded checkpoint");
        assert_eq!(saved.inventory.count(ItemKind::MethaneMusket), 1);
        assert_eq!(saved.inventory.loaded_count(ItemKind::MethaneMusket), 0);
        assert_eq!(
            saved.equipment.get(EquipmentSlot::MainHand),
            Some(ItemKind::MethaneMusket)
        );
        assert!(saved.equipment.is_loaded(EquipmentSlot::MainHand));
        let lamp = saved.chests.get(ChestId::Lamp);
        assert_eq!(lamp.count(ItemKind::MethaneMusket), 1);
        assert_eq!(lamp.loaded_count(ItemKind::MethaneMusket), 1);
        assert_eq!(
            saved.weapon_rack.slots,
            [Some(ItemKind::MethaneMusket), None]
        );
        assert_eq!(saved.weapon_rack.loaded, [true, false]);
    }

    #[test]
    fn save_round_trip_preserves_pistol_loaded_counts() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 3));
        assert!(bag.deposit(ItemKind::ScatterPistol, 2, 1));
        let mut equipment = Equipment::default();
        equipment
            .equip(&mut bag, ItemKind::ScatterPistol, 5, 5, test_items())
            .expect("equip a loaded pistol");
        assert!(equipment.is_loaded(EquipmentSlot::MainHand));
        world.set_player_data((bag, equipment));
        world
            .resource_mut::<ChestStorage>()
            .get_mut(ChestId::Lamp)
            .deposit(ItemKind::ScatterPistol, 1, 1);
        assert!(
            world
                .resource_mut::<WeaponRackStorage>()
                .deposit(ItemKind::ScatterPistol, true)
        );
        interact_with(&mut world, bed);
        let saved = read_save(&dir.path()).expect("read loaded checkpoint");
        assert_eq!(saved.inventory.count(ItemKind::ScatterPistol), 1);
        assert_eq!(saved.inventory.loaded_count(ItemKind::ScatterPistol), 0);
        assert_eq!(
            saved.equipment.get(EquipmentSlot::MainHand),
            Some(ItemKind::ScatterPistol)
        );
        assert!(saved.equipment.is_loaded(EquipmentSlot::MainHand));
        let lamp = saved.chests.get(ChestId::Lamp);
        assert_eq!(lamp.count(ItemKind::ScatterPistol), 1);
        assert_eq!(lamp.loaded_count(ItemKind::ScatterPistol), 1);
        assert_eq!(
            saved.weapon_rack.slots,
            [Some(ItemKind::ScatterPistol), None]
        );
        assert_eq!(saved.weapon_rack.loaded, [true, false]);
    }

    #[test]
    fn version_thirteen_round_trips_caravan_casualties_and_poses() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        world
            .resource_mut::<QuestJournal>()
            .record(QuestAction::CaravanArrived);
        let position = Vec3::new(-25.0, 0.0, 18.0);
        world.spawn((
            NpcId::Tovan,
            Transform::from_translation(position),
            Health::new(0.0),
            FleeState::civilian(),
        ));
        world.spawn((
            NpcId::Isera,
            Transform::default(),
            Health::new(64.0),
            FleeState::civilian(),
        ));
        interact_with(&mut world, bed);
        let checkpoint = read_save(&dir.path()).expect("read v14 checkpoint");
        let inspection =
            crate::save_inspector::inspect(Some(&dir.path())).expect("inspect caravan");
        assert_eq!(
            inspection["npcs"][NpcId::Tovan.key()]["actor"]["health"],
            0.0
        );
        assert_eq!(
            inspection["npcs"][NpcId::Isera.key()]["actor"]["health"],
            64.0
        );
        assert_eq!(checkpoint.player_name, "Test Player");
        let tovan = checkpoint
            .caravan_speaker(NpcId::Tovan)
            .expect("Tovan checkpoint");
        assert_eq!(tovan.actor.position, position.to_array());
        assert_eq!(tovan.actor.health, 0.0);
        assert_eq!(
            checkpoint
                .caravan_speaker(NpcId::Isera)
                .expect("Isera checkpoint")
                .actor
                .health,
            64.0
        );
    }

    #[test]
    fn bed_is_the_only_save_target_and_the_latest_save_restores_world_progress() {
        let dir = TestDirectory::new();
        let (mut world, bed, player, corpse) = bed_world(dir.path());
        interact_with(&mut world, player);
        assert!(!dir.path().exists());
        assert_eq!(
            world
                .get::<Health>(player)
                .expect("player health")
                .current(),
            21.0
        );
        interact_with(&mut world, bed);
        assert_eq!(
            world
                .get::<Health>(player)
                .expect("player health")
                .current(),
            AttributeRanks::default().effects().health
        );

        let journal = &mut *world.resource_mut::<QuestJournal>();
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::Scrap, 3));
        assert!(inventory.add(ItemKind::FieldArmor, 1));
        world
            .actor_data_mut::<Equipment>()
            .equip(&mut inventory, ItemKind::FieldArmor, 10, 5, test_items())
            .expect("equip armor");
        world.set_player_data(inventory);
        let lamp = world
            .resource_mut::<ChestStorage>()
            .into_inner()
            .get_mut(ChestId::Lamp);
        assert!(lamp.remove(ItemKind::Battery, 1));
        let dropped_at = Vec3::new(5.0, -1.25, -8.0);
        world.spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 1,
            },
            Transform::from_translation(dropped_at),
        ));
        interact_with(&mut world, bed);

        let slot = SaveSlot::open(Some(dir.0.clone()));
        let mut restarted = RunSave::default();
        let mut slot = slot;
        assert!(slot.load_into(
            0,
            &mut restarted,
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        ));
        let save = restarted.checkpoint().expect("saved run");
        assert_eq!(save.inventory.count(ItemKind::Scrap), 3);
        assert_eq!(
            save.equipment.get(EquipmentSlot::Body),
            Some(ItemKind::FieldArmor)
        );
        assert_eq!(save.chests.get(ChestId::Lamp).count(ItemKind::Battery), 1);
        assert_eq!(save.pickups[0].position, dropped_at.to_array());
        assert_eq!(save.pickups[0].stack.quantity, 1);
        assert!(
            save.encounters
                .contains_key(&EncounterId::Added(crate::content::ContentId::new(
                    "relay_roach"
                )))
        );

        let catalog =
            ron::from_str(include_str!("../data/quests/catalog.quest.ron")).expect("quest catalog");
        let journal = QuestJournal::from_snapshot(catalog, WorldLayout::Outpost, &save.journal)
            .expect("saved quest progress");
        assert!(journal.beacon_powered());
        assert!(journal.has_occurred(QuestAction::RecoveredCore));
        world.insert_resource(journal);
        world.insert_resource(restarted);
        let core = world.spawn(Target::Core).id();
        world
            .get_mut::<Health>(corpse)
            .expect("roach health")
            .restore();
        world
            .get_mut::<CorpseLoot>(corpse)
            .expect("roach loot")
            .stacks = vec![Pickup {
            item: ItemKind::RoachMeat,
            quantity: 1,
        }];
        world
            .run_system_once(restore_actors)
            .expect("restore actors");
        assert!(world.get_entity(core).is_err());
        assert!(world.get::<Dead>(corpse).is_some());
        assert!(world.get::<Collider>(corpse).is_none());
        assert!(
            world
                .get::<CorpseLoot>(corpse)
                .expect("roach loot")
                .is_empty()
        );
    }

    #[test]
    fn failed_write_preserves_slot_checkpoint_and_health() {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let previous_file = fs::read(dir.path()).expect("first save");
        let previous_checkpoint = world.resource::<RunSave>().0.clone().expect("checkpoint");
        let previous_day = world.resource::<RespawnClock>().day;

        let bad_destination = dir.0.join("directory");
        fs::write(&bad_destination, b"block").expect("file blocks directory creation");
        world.resource_mut::<SaveSlot>().directory = Some(bad_destination);
        world
            .get_mut::<Health>(player)
            .expect("player health")
            .set_current(19.0);
        assert!(world.actor_data_mut::<Inventory>().add(ItemKind::Scrap, 2));
        interact_with(&mut world, bed);
        let active = world
            .resource::<RunSave>()
            .0
            .as_ref()
            .expect("retained checkpoint");
        assert!(Arc::ptr_eq(active, &previous_checkpoint));
        assert_eq!(world.resource::<RespawnClock>().day, previous_day);
        assert_eq!(fs::read(dir.path()).expect("previous save"), previous_file);
        assert_eq!(
            world
                .get::<Health>(player)
                .expect("player health")
                .current(),
            19.0
        );
        assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
        assert_eq!(fs::read_dir(&dir.0).expect("test directory").count(), 2);
    }

    #[test]
    fn death_takes_priority_over_a_bed_request() {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let previous = fs::read(dir.path()).expect("bed save");
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 2)
        );
        world.entity_mut(player).insert(Dead);
        world
            .run_system_once(request_game_over)
            .expect("death recovery");
        interact_with(&mut world, bed);
        assert!(matches!(
            *world.resource::<NextState<GameState>>(),
            NextState::Pending(GameState::GameOver)
        ));
        assert_eq!(fs::read(dir.path()).expect("retained save"), previous);
        let save = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("retained checkpoint");
        assert_eq!(save.inventory.count(ItemKind::Battery), 0);
    }

    #[test]
    fn save_with_unsupported_version_or_truncated_payload_is_unavailable() {
        let dir = TestDirectory::new();
        fs::write(
            dir.path(),
            include_bytes!("../tests/fixtures/inspector-previous.save"),
        )
        .expect("write previous version fixture");
        assert!(
            read_save(&dir.path()).is_err(),
            "previous version saves must be rejected"
        );
        fs::remove_file(dir.path()).expect("remove previous version test fixture");
        let (mut world, bed, _, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let mut bytes = fs::read(dir.path()).expect("first save");
        bytes[4] = 14;
        fs::write(dir.path(), bytes).expect("write unsupported version");
        assert!(
            read_save(&dir.path())
                .err()
                .expect("previous version rejected")
                .to_string()
                .contains("Invalid or unsupported save header")
        );
        let slot = SaveSlot::open(Some(dir.0.clone()));
        assert!(slot.available());
        assert!(slot.entries[0].name.is_none());

        fs::write(dir.path(), HEADER).expect("write header only");
        assert!(
            SaveSlot::open(Some(dir.0.clone())).entries[0]
                .name
                .is_none()
        );
    }

    #[test]
    fn learned_recipes_survive_save_round_trip() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let learned = ContentId::new("methane_pouch");
        let unlearned = ContentId::new("other_recipe");
        world
            .actor_data_mut::<crate::crafting::KnownRecipes>()
            .learn(learned);
        interact_with(&mut world, bed);
        let saved = read_save(&dir.path()).expect("reload save with recipes");
        assert!(saved.recipes.knows(learned));
        assert!(!saved.recipes.knows(unlearned));
    }

    #[test]
    fn a_meal_benefits_both_pools_survives_loading_and_ends_on_sleep() {
        use crate::{combat::Uumma, headless::playing_game};

        let dir = TestDirectory::new();
        let mut app = playing_game();
        let soup = ItemKind::parse("worm_shroom_soup").expect("shipped soup item");
        let world = app.world_mut();
        world.insert_resource(SaveSlot::open(Some(dir.0.clone())));
        world.actor_data_mut::<crate::player::PlayerName>().0 = "Meal Test".into();
        world.set_player_data(
            AttributeRanks::default()
                .with_rank(AttributeId::Vitality, 17)
                .with_rank(AttributeId::Focus, 15),
        );
        assert!(world.actor_data_mut::<Inventory>().add(soup, 2));
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Mycelium, 2)
        );
        let bed = world
            .query_filtered::<Entity, With<Bed>>()
            .single(world)
            .expect("outpost bed");
        world.write_message(SaveAtBed(bed));
        app.update();

        let world = app.world_mut();
        let base = world.actor_data::<AttributeRanks>().effects();
        let health = base.health / 2.0;
        let uumma = base.uumma / 2.0;
        world.actor_data_mut::<Health>().set_current(health);
        world.actor_data_mut::<Uumma>().set_current(uumma);
        world.resource_mut::<Time<Virtual>>().pause();
        eat_from_inventory(&mut app, soup);
        let world = app.world_mut();
        assert_eq!(world.actor_data::<Health>().current(), health);
        assert_eq!(world.actor_data::<Uumma>().current(), uumma);
        assert_eq!(world.actor_data::<Inventory>().count(soup), 1);
        assert_food_pools(world, soup);
        world.resource_mut::<Time<Virtual>>().unpause();

        let meal = *world.actor_data::<Meal>();
        let day = world.resource::<RespawnClock>().day();
        let file = save_midday_meal_fixture(world, &dir);
        load_meal_fixture(&mut app, &dir, &file);
        assert_eq!(*app.world().actor_data::<Meal>(), meal);
        assert_eq!(app.world().resource::<RespawnClock>().day(), day);
        assert_food_pools(app.world(), soup);
        assert_refuses_food(&mut app, ItemKind::Mycelium, 2);
        assert_eq!(*app.world().actor_data::<Meal>(), meal);
        assert_food_pools(app.world(), soup);

        sleep_via_menu(&mut app, "Sleep");
        assert_eq!(app.world().resource::<RespawnClock>().day(), day + 1);
        assert_eq!(*app.world().actor_data::<Meal>(), Meal::default());
        assert_eq!(app.world().actor_data::<Health>().maximum(), base.health);
        assert_eq!(
            app.world().actor_data::<Uumma>().rate(),
            base.uumma_per_second
        );
        assert_eq!(
            app.world()
                .resource::<RunSave>()
                .checkpoint()
                .expect("midday checkpoint")
                .meal,
            meal
        );

        eat_from_inventory(&mut app, ItemKind::Mycelium);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Mycelium),
            1
        );
        assert_food_pools(app.world(), ItemKind::Mycelium);
        assert_refuses_food(&mut app, soup, 1);
        assert_food_pools(app.world(), ItemKind::Mycelium);

        sleep_via_menu(&mut app, "Sleep and Save");
        assert_eq!(app.world().resource::<RespawnClock>().day(), day + 2);
        assert_eq!(*app.world().actor_data::<Meal>(), Meal::default());
        assert_eq!(
            app.world().actor_data::<Uumma>().rate(),
            base.uumma_per_second
        );
        let path = app
            .world()
            .resource::<SaveSlot>()
            .active
            .as_ref()
            .expect("morning checkpoint");
        let morning = read_save(path).expect("read morning checkpoint");
        assert_eq!(morning.meal, Meal::default());
        assert_eq!(morning.inventory.count(ItemKind::Mycelium), 1);
    }

    fn eat_from_inventory(app: &mut App, item: ItemKind) {
        use crate::ui::{
            inventory_ui::{InventoryAction, InventoryRow},
            menu_ui::MenuTab,
        };

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        app.update();
        let world = app.world_mut();
        let mut actions = world.query::<(Entity, &InventoryAction)>();
        let row = actions
            .iter(world)
            .find(|(_, action)| **action == InventoryAction::Select(InventoryRow::Stack(item)))
            .expect("food row")
            .0;
        let eat = actions
            .iter(world)
            .find(|(_, action)| **action == InventoryAction::Eat)
            .expect("Eat button")
            .0;
        click(world, row);
        app.update();
        let world = app.world_mut();
        assert_ne!(
            world.get::<Node>(eat).expect("Eat button layout").display,
            Display::None
        );
        click(world, eat);
        app.update();
    }

    fn click(world: &mut World, entity: Entity) {
        // Pointer events bubble up the UI hierarchy and stop at a Window.
        let window = world.spawn(Window::default()).id();
        let camera = world.spawn_empty().id();
        world.trigger(crate::interaction::pointer_click(entity, window, camera));
        world.flush();
        world.despawn(window);
        world.despawn(camera);
    }

    fn assert_food_pools(world: &World, item: ItemKind) {
        use crate::{
            combat::{HealthRecovery, Uumma},
            food::PoolBonus,
        };

        let effects = test_items()[item].food_effects().expect("food has effects");
        let base = world.actor_data::<AttributeRanks>().effects();
        let maximum = match effects.health {
            Some(PoolBonus::Fortify(points)) => base.health + f64::from(points),
            None if item == ItemKind::Mycelium => base.health,
            _ => panic!("the soup must fortify health"),
        };
        let Some(PoolBonus::Quicken(rate)) = effects.uumma else {
            panic!("soup and mycelium must quicken Uumma recovery");
        };
        assert_eq!(world.actor_data::<Meal>().effects(), effects);
        assert_eq!(world.actor_data::<Health>().maximum(), maximum);
        assert_eq!(
            world.actor_data::<HealthRecovery>().rate(),
            base.health_per_second
        );
        assert_eq!(
            world.actor_data::<Uumma>().tuning(),
            (base.uumma, base.uumma_per_second + rate)
        );
    }

    fn assert_refuses_food(app: &mut App, item: ItemKind, quantity: u32) {
        eat_from_inventory(app, item);
        assert_eq!(
            app.world().resource::<InventoryNotice>().0,
            "You've already eaten today."
        );
        assert_eq!(app.world().actor_data::<Inventory>().count(item), quantity);
    }

    fn save_midday_meal_fixture(world: &World, dir: &TestDirectory) -> PathBuf {
        // The only in-game save sleeps first. Use its world snapshot with the
        // live meal and bag to test a checkpoint taken before the next sleep.
        let mut snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("bed checkpoint")
            .clone();
        snapshot.meal = *world.actor_data::<Meal>();
        snapshot.inventory = world.actor_data::<Inventory>().clone();
        let file = dir.0.join("midday.save");
        write_save(&file, &snapshot).expect("write midday checkpoint");
        file
    }

    fn load_meal_fixture(app: &mut App, dir: &TestDirectory, path: &Path) {
        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        let index = slot
            .entries
            .iter()
            .position(|entry| entry.path == path)
            .expect("midday entry");
        let world = app.world_mut();
        assert!(slot.load_into(
            index,
            &mut world.resource_mut::<RunSave>(),
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        ));
        world.insert_resource(slot);
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        crate::headless::step_until(app, 20_000, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Playing
        });
    }

    fn sleep_via_menu(app: &mut App, label: &str) {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::SleepMenu);
        app.update();
        let world = app.world_mut();
        let button = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, child)| (text.0 == label).then_some(child.parent()))
            .expect("sleep option");
        click(world, button);
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Sleeping
        );
        crate::headless::step_until(app, 300, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Playing
        });
    }

    #[test]
    fn loading_rejects_unknown_recipes_without_replacing_checkpoint() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        world
            .actor_data_mut::<crate::crafting::KnownRecipes>()
            .learn(ContentId::new("methane_pouch"));
        interact_with(&mut world, bed);
        let mut snapshot = read_save(&dir.path()).expect("valid checkpoint");
        snapshot.recipes.learn(ContentId::new("removed_recipe"));
        let invalid_path = dir.0.join("removed-recipe.save");
        write_save(&invalid_path, &snapshot).expect("write structurally valid save");
        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        let index = slot
            .entries
            .iter()
            .position(|entry| entry.path == invalid_path)
            .expect("invalid catalog reference appears in picker");
        let mut run = RunSave(world.resource::<RunSave>().0.clone());
        assert!(!slot.load_into(
            index,
            &mut run,
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes()
        ));
        assert!(slot.error().expect("load error").contains("removed_recipe"));
        let known = &run.checkpoint().expect("old checkpoint retained").recipes;
        assert!(known.knows(ContentId::new("methane_pouch")));
        assert!(!known.knows(ContentId::new("removed_recipe")));
    }

    #[test]
    fn inspector_create_rejects_unknown_recipe_ids() {
        let dir = TestDirectory::new();
        let input = dir.0.join("unknown-recipe.json");
        let output = dir.0.join("unknown-recipe.save");
        let fixture = INSPECTOR_JSON.replace(
            "\"recipes\": [\"methane_pouch\"]",
            "\"recipes\": [\"removed_recipe\"]",
        );
        assert_ne!(
            fixture, INSPECTOR_JSON,
            "fixture contains the learned recipe"
        );
        fs::write(&input, fixture).expect("write modified fixture");
        let error = crate::save_inspector::create(&input, &output)
            .expect_err("unknown recipe must not be written");
        assert!(error.to_string().contains("removed_recipe"), "{error}");
        assert!(!output.exists());
    }

    #[test]
    fn known_and_active_powers_survive_save_round_trip() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let heal = ContentId::new("heal");
        let bolt = ContentId::new("crystal_bolt");
        world.insert_resource(test_items().clone());
        world.insert_resource(crate::content::test_powers().clone());
        world.init_resource::<crate::inventory::InventoryNotice>();
        world.add_observer(crate::inventory::read_manual);
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::HealManual, 1)
        );
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::CrystalBoltManual, 1)
        );
        world.trigger(crate::inventory::ReadManual(ItemKind::HealManual));
        world.trigger(crate::inventory::ReadManual(ItemKind::CrystalBoltManual));
        {
            let mut powers = world.actor_data_mut::<KnownPowers>();
            powers.set_active(Some(bolt)).expect("learned power");
        }
        interact_with(&mut world, bed);
        let mut saved = read_save(&dir.path()).expect("reload save with powers");
        saved
            .apply_catalogs(
                test_items(),
                crate::content::test_placements(),
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect("validate saved powers");
        let restored = saved.player_powers();
        assert!(restored.knows(heal));
        assert!(restored.knows(bolt));
        assert_eq!(restored.active(), Some(bolt));
    }

    #[test]
    fn bed_save_preserves_the_chosen_background() {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        world.entity_mut(player).insert(BackgroundId::Guard);
        interact_with(&mut world, bed);
        let saved = read_save(&dir.path()).expect("read the background save");
        assert_eq!(saved.background, Some(BackgroundId::Guard));
        let data =
            crate::save_inspector::inspect(Some(&dir.path())).expect("inspect background save");
        assert_eq!(data["background"], "guard");
    }

    #[test]
    fn discovered_locations_survive_bed_save_and_reload() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let nest = ContentId::new("worm_nest");
        assert_eq!(
            world.actor_data::<DiscoveredLocations>().0,
            BTreeSet::from([ContentId::new("nivalis")])
        );
        world.actor_data_mut::<DiscoveredLocations>().0.insert(nest);
        world.actor_data_mut::<LastDiscovery>().0 = Some(nest);
        interact_with(&mut world, bed);
        assert_eq!(world.actor_data::<LastDiscovery>().0, None);
        world
            .actor_data_mut::<DiscoveredLocations>()
            .0
            .insert(ContentId::new("crossing"));
        let saved = read_save(&dir.path()).expect("reload saved discoveries");
        assert_eq!(
            saved.discovered_locations.0,
            BTreeSet::from([ContentId::new("nivalis"), nest])
        );
    }

    #[test]
    fn bed_save_restores_ranks_points_and_full_derived_pools() {
        use crate::{combat::Uumma, player::Stamina};

        let dir = TestDirectory::new();
        let file = dir.path();
        let (mut world, bed, player, _) = bed_world(file.clone());
        let ranks = AttributeRanks::default()
            .with_rank(AttributeId::Vitality, 12)
            .with_rank(AttributeId::Endurance, 10)
            .with_rank(AttributeId::Focus, 8);
        let progress = CharacterProgress {
            level: crate::level::Level::new(8).expect("valid test level"),
            unspent: 9,
        };
        let xp = Experience(41);
        world
            .entity_mut(player)
            .insert((ranks.clone(), progress, xp));
        interact_with(&mut world, bed);
        let saved = read_save(&dir.path()).expect("read the saved progression");
        let restored = world.spawn((
            Player::default(),
            saved.progression.player_components(saved.meal),
            saved.player_experience(),
        ));
        assert_eq!(restored.get::<AttributeRanks>(), Some(&ranks));
        assert_eq!(restored.get::<CharacterProgress>(), Some(&progress));
        assert_eq!(restored.get::<Experience>(), Some(&xp));
        assert_eq!(
            restored.get::<Health>().expect("derived health").current(),
            108.0
        );
        assert_eq!(
            restored.get::<Stamina>().expect("derived stamina").tuning(),
            (100.0, 25.0)
        );
        assert_eq!(
            restored
                .get::<Stamina>()
                .expect("derived stamina")
                .fraction(),
            1.0
        );
        let pool = restored.get::<Uumma>().expect("derived uumma");
        assert_eq!((pool.current(), pool.maximum()), (92.0, 92.0));
        assert!(
            (pool.rate() - 4.6).abs() < 1e-9,
            "uumma rate for Focus 8 restores to 4.6/s, got {}",
            pool.rate()
        );
        assert_eq!(
            restored
                .get::<AttributeRanks>()
                .expect("restored ranks")
                .rank(AttributeId::Focus),
            8
        );
    }

    #[test]
    fn current_save_restores_nemi_credit_but_not_disposable_credit() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, corpse) = bed_world(dir.path());
        let nemi = world
            .query_filtered::<Entity, With<Nemi>>()
            .single(&world)
            .expect("Nemi");
        let worm = world
            .query::<(Entity, &EncounterId)>()
            .iter(&world)
            .find_map(|(entity, id)| {
                (*id == EncounterId::Added(crate::content::ContentId::new("near_trail_worm")))
                    .then_some(entity)
            })
            .expect("near trail encounter");
        for actor in [nemi, worm, corpse] {
            world
                .get_mut::<ExperienceReward>(actor)
                .expect("actor XP")
                .player_contributed = true;
        }
        interact_with(&mut world, bed);
        let loaded = read_save(&dir.path()).expect("valid XP checkpoint");
        world.insert_resource(RunSave(Some(Arc::new(loaded))));
        for actor in [nemi, worm] {
            world
                .get_mut::<ExperienceReward>(actor)
                .expect("actor XP")
                .player_contributed = false;
        }
        world
            .run_system_once(restore_actors)
            .expect("restore actors");
        for (actor, credited) in [(nemi, true), (worm, false), (corpse, false)] {
            assert_eq!(
                world
                    .get::<ExperienceReward>(actor)
                    .expect("actor XP")
                    .player_contributed,
                credited
            );
        }
    }

    #[test]
    fn consequential_placement_deaths_do_not_start_the_renewal_clock() {
        let dir = TestDirectory::new();
        let (mut world, _, _, _) =
            bed_world_with_placements(dir.path(), crate::content::test_consequential_placements());
        world.init_resource::<Messages<ActorDefeated>>();
        let individual = find_encounter(
            &mut world,
            EncounterId::Added(ContentId::new("near_trail_worm")),
        );
        let population = find_encounter(
            &mut world,
            EncounterId::Added(ContentId::new("far_trail_worm")),
        );
        world.resource_mut::<RespawnClock>().day = 3;

        world.write_message(ActorDefeated(individual));
        world
            .run_system_once(record_disposable_deaths)
            .expect("death clock system");
        assert_eq!(world.resource::<RespawnClock>().surface_last_kill, None);

        world.write_message(ActorDefeated(population));
        world
            .run_system_once(record_disposable_deaths)
            .expect("death clock system");
        assert_eq!(world.resource::<RespawnClock>().surface_last_kill, Some(3));
    }

    #[test]
    fn consequential_placement_health_and_credit_survive_due_renewal() {
        let dir = TestDirectory::new();
        let placements = crate::content::test_consequential_placements();
        let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), placements);
        let individual = find_encounter(
            &mut world,
            EncounterId::Added(ContentId::new("near_trail_worm")),
        );
        let population = find_encounter(
            &mut world,
            EncounterId::Added(ContentId::new("far_trail_worm")),
        );
        let pose = Vec3::new(1.5, 2.0, -2.5);
        world
            .get_mut::<Health>(individual)
            .expect("individual health")
            .set_current(21.0);
        world
            .get_mut::<Transform>(individual)
            .expect("individual pose")
            .translation = pose;
        world
            .get_mut::<ExperienceReward>(individual)
            .expect("individual reward")
            .player_contributed = true;
        world
            .get_mut::<Health>(population)
            .expect("population health")
            .set_current(0.0);
        world.entity_mut(population).insert(Dead);
        {
            let mut clock = world.resource_mut::<RespawnClock>();
            clock.day = 5;
            clock.surface_last_kill = Some(0);
        }

        interact_with(&mut world, bed);
        let snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("due-area save")
            .clone();
        assert_eq!(
            snapshot.encounters[&EncounterId::Added(ContentId::new("near_trail_worm"))]
                .actor
                .health,
            21.0
        );
        assert!(
            !snapshot
                .encounters
                .contains_key(&EncounterId::Added(ContentId::new("far_trail_worm")))
        );
        assert!(
            snapshot
                .experience
                .encounter_contributions
                .contains(&EncounterId::Added(ContentId::new("near_trail_worm")))
        );
        assert!(
            !snapshot
                .corpse_loot
                .contains_key(&EncounterId::Added(ContentId::new("near_trail_worm")))
        );

        let fresh_dir = TestDirectory::new();
        let (mut fresh, _, _, _) = bed_world_with_placements(fresh_dir.path(), placements);
        let fresh_population = find_encounter(
            &mut fresh,
            EncounterId::Added(ContentId::new("far_trail_worm")),
        );
        let population_health = fresh
            .get::<Health>(fresh_population)
            .expect("fresh population health")
            .maximum();
        fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
        fresh
            .run_system_once(restore_actors)
            .expect("restore due-area save");

        let fresh_individual = find_encounter(
            &mut fresh,
            EncounterId::Added(ContentId::new("near_trail_worm")),
        );
        assert_eq!(
            fresh
                .get::<Health>(fresh_individual)
                .expect("restored individual health")
                .current(),
            21.0
        );
        assert_eq!(
            fresh
                .get::<Transform>(fresh_individual)
                .expect("restored individual pose")
                .translation,
            pose
        );
        assert!(
            fresh
                .get::<ExperienceReward>(fresh_individual)
                .expect("restored individual reward")
                .player_contributed
        );
        assert!(fresh.get::<Dead>(fresh_population).is_none());
        assert_eq!(
            fresh
                .get::<Health>(fresh_population)
                .expect("renewed population health")
                .current(),
            population_health
        );
    }

    #[test]
    fn consequential_placement_corpse_and_loot_survive_due_renewal_until_looted() {
        let dir = TestDirectory::new();
        let placements = crate::content::test_consequential_placements();
        let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), placements);
        let individual = find_encounter(
            &mut world,
            EncounterId::Added(ContentId::new("near_trail_worm")),
        );
        let loot = vec![
            Pickup {
                item: ItemKind::WormMeat,
                quantity: 2,
            },
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
        ];
        world
            .get_mut::<Health>(individual)
            .expect("individual health")
            .set_current(0.0);
        world.entity_mut(individual).insert((
            Dead,
            CorpseLoot {
                stacks: loot.clone(),
                area: Area::Surface,
            },
        ));
        {
            let mut clock = world.resource_mut::<RespawnClock>();
            clock.day = 5;
            clock.surface_last_kill = Some(0);
        }

        interact_with(&mut world, bed);
        let snapshot = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("dead individual save")
            .clone();
        let id = EncounterId::Added(ContentId::new("near_trail_worm"));
        assert_eq!(snapshot.encounters[&id].actor.health, 0.0);
        assert_eq!(snapshot.corpse_loot[&id], loot);

        let fresh_dir = TestDirectory::new();
        let (mut fresh, fresh_bed, _, _) = bed_world_with_placements(fresh_dir.path(), placements);
        fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
        fresh
            .run_system_once(restore_actors)
            .expect("restore dead individual");
        let restored = find_encounter(&mut fresh, id);
        assert!(fresh.get::<Dead>(restored).is_some());
        assert_eq!(
            fresh
                .get::<CorpseLoot>(restored)
                .expect("restored corpse")
                .stacks,
            loot
        );
        assert!(fresh.get::<Visibility>(restored).is_none());

        fresh
            .get_mut::<CorpseLoot>(restored)
            .expect("looted corpse")
            .stacks
            .clear();
        interact_with(&mut fresh, fresh_bed);
        let looted = fresh
            .resource::<RunSave>()
            .checkpoint()
            .expect("looted save")
            .clone();
        assert!(!looted.corpse_loot.contains_key(&id));

        let reloaded_dir = TestDirectory::new();
        let (mut reloaded, _, _, _) = bed_world_with_placements(reloaded_dir.path(), placements);
        reloaded.insert_resource(RunSave(Some(Arc::new(looted))));
        reloaded
            .run_system_once(restore_actors)
            .expect("restore looted individual");
        let hidden = find_encounter(&mut reloaded, id);
        assert!(reloaded.get::<Dead>(hidden).is_some());
        assert!(
            reloaded
                .get::<CorpseLoot>(hidden)
                .expect("hidden corpse")
                .is_empty()
        );
        assert_eq!(
            reloaded.get::<Visibility>(hidden),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn guard_checkpoint_restores_hostility_damage_and_the_unlooted_corpse() {
        let dir = TestDirectory::new();
        let path = dir.path();
        let (mut world, bed, _, _) = bed_world(path.clone());
        let west = guard_entity(&mut world, GuardPost::West);
        let east = guard_entity(&mut world, GuardPost::East);
        world.resource_mut::<OutpostSecurity>().hostile = true;
        let fight_site = Vec3::new(3.0, 0.0, 1.0);
        let defeated_pose =
            Transform::from_translation(fight_site).with_rotation(Quat::from_rotation_y(1.0));
        world
            .get_mut::<Transform>(west)
            .expect("west pose")
            .translation = fight_site;
        *world.get_mut::<Transform>(east).expect("east pose") = defeated_pose;
        world
            .get_mut::<Health>(west)
            .expect("west health")
            .set_current(90.0);
        world
            .get_mut::<Health>(east)
            .expect("east health")
            .set_current(0.0);
        let (_, _, equipment) = crate::content::test_npcs().loadout(NpcId::Orren, test_items());
        let weapon = equipment
            .get(EquipmentSlot::MainHand)
            .expect("guard weapon");
        let loot = Pickup {
            item: weapon,
            quantity: 1,
        };
        world
            .entity_mut(east)
            .insert((Dead, CorpseLoot::new(weapon, Area::Surface)));
        world
            .get_mut::<ExperienceReward>(west)
            .expect("west XP")
            .player_contributed = true;
        interact_with(&mut world, bed);
        assert_eq!(
            world.get::<CorpseLoot>(east).expect("east loot").stacks,
            [loot]
        );

        let path = dir.path();
        let saved = read_save(&path).expect("guard checkpoint");
        let placements = crate::content::test_relocated_guard_post();
        let (mut rebuilt, _, _, _) = bed_world_with_placements(path, &placements);
        let west = guard_entity(&mut rebuilt, GuardPost::West);
        let east = guard_entity(&mut rebuilt, GuardPost::East);
        rebuilt.insert_resource(RunSave(Some(Arc::new(saved))));
        rebuilt
            .run_system_once(restore_actors)
            .expect("restore guards");
        assert!(rebuilt.resource::<OutpostSecurity>().hostile);
        assert_eq!(
            rebuilt.get::<Health>(west).expect("west health").current(),
            90.0
        );
        assert_eq!(
            *rebuilt.get::<Transform>(west).expect("west pose"),
            placements.guard_post(GuardPost::West).home()
        );
        assert!(
            rebuilt
                .get::<ExperienceReward>(west)
                .expect("west XP")
                .player_contributed
        );
        assert_eq!(
            *rebuilt.get::<Transform>(east).expect("east pose"),
            defeated_pose
        );
        assert!(rebuilt.get::<Dead>(east).is_some());
        assert!(rebuilt.get::<Collider>(east).is_none());
        assert_eq!(
            rebuilt.get::<CorpseLoot>(east).expect("east loot").stacks,
            [loot]
        );
        assert_ne!(rebuilt.get::<Visibility>(east), Some(&Visibility::Hidden));
    }

    fn guard_entity(world: &mut World, post: GuardPost) -> Entity {
        world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .find_map(|(entity, id)| (*id == EncounterId::Guard(post)).then_some(entity))
            .expect("guard fixture")
    }

    #[test]
    fn the_cavern_quest_restores_its_current_step_and_completion_without_repeating_xp() {
        let dir = TestDirectory::new();
        let path = dir.path();
        let (mut world, bed, _, _) = bed_world(path.clone());
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record(QuestAction::ReportedArchiveHushcap);
        for id in [
            crate::content::ContentId::new("cave_first_west_hushcap"),
            crate::content::ContentId::new("cave_first_east_hushcap"),
            crate::content::ContentId::new("cave_split_west_hushcap"),
            crate::content::ContentId::new("cave_split_east_hushcap"),
        ] {
            journal.credit_cavern_defeat(id);
        }
        world.insert_resource(journal);
        interact_with(&mut world, bed);

        let checkpoint = read_save(&dir.path()).expect("read the cave quest checkpoint");
        let inspection =
            crate::save_inspector::inspect(Some(&dir.path())).expect("inspect cavern credits");
        let first_id =
            EncounterId::Added(crate::content::ContentId::new("cave_first_west_hushcap")).key();
        assert!(
            inspection["cavern_defeats"]
                .as_array()
                .expect("credited IDs")
                .iter()
                .any(|id| id == first_id.as_str())
        );
        let mut restored = restore_test_journal(&checkpoint.journal);
        assert_eq!(restored.cavern_defeat_count(), 4);
        restored.credit_cavern_defeat(crate::content::ContentId::new("cave_first_west_hushcap"));
        assert!(!restored.has_occurred(QuestAction::DefeatedFiveCavernHushcaps));
        restored.credit_cavern_defeat(crate::content::ContentId::new("cave_split_far_hushcap"));
        assert_eq!(restored.cavern_defeat_count(), 5);
        assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
        assert_eq!(restored.take_completion_xp(), 150);
        restored.record(QuestAction::CaravanArrived);
        assert!(restored.expects(QuestAction::ShowedTovanMycelium));
        restored.record(QuestAction::ShowedTovanMycelium);
        assert!(restored.is_complete(crate::quest::TOVANS_MYCELIUM));
        assert_eq!(restored.take_completion_xp(), 60);
        world.insert_resource(restored);
        interact_with(&mut world, bed);

        let checkpoint = read_save(&dir.path()).expect("read the completed cave quest checkpoint");
        let mut restored = restore_test_journal(&checkpoint.journal);
        assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
        assert!(restored.is_complete(crate::quest::TOVANS_MYCELIUM));
        assert!(restored.has_occurred(QuestAction::CaravanArrived));
        assert_eq!(restored.cavern_defeat_count(), 5);
        assert_eq!(restored.take_completion_xp(), 0);
    }

    fn encounter_entity(world: &mut World, id: ContentId) -> Entity {
        world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .find_map(|(entity, found)| (*found == EncounterId::Added(id)).then_some(entity))
            .expect("the cave encounter is in the checkpoint fixture")
    }

    #[test]
    fn bed_checkpoint_restores_damaged_defeated_and_looted_cave_encounters() {
        let path = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(path.path());
        let damaged = encountered_cave_actors(&mut world);
        let [hushcap, worm, roach] = damaged;
        let moved = world
            .get::<Transform>(hushcap)
            .expect("Hushcap pose")
            .translation
            + Vec3::X;
        world
            .get_mut::<Transform>(hushcap)
            .expect("Hushcap pose")
            .translation = moved;
        world
            .get_mut::<Health>(hushcap)
            .expect("Hushcap health")
            .set_current(23.0);
        world
            .get_mut::<ExperienceReward>(hushcap)
            .expect("Hushcap award")
            .player_contributed = true;
        for defeated in [worm, roach] {
            world
                .get_mut::<Health>(defeated)
                .expect("encounter health")
                .set_current(0.0);
        }
        world
            .get_mut::<CorpseLoot>(roach)
            .expect("roach corpse loot")
            .stacks
            .clear();
        interact_with(&mut world, bed);

        let (mut rebuilt, _, _, _) = bed_world(path.path());
        let [hushcap, worm, roach] = encountered_cave_actors(&mut rebuilt);
        rebuilt.insert_resource(RunSave(Some(Arc::new(
            read_save(&path.path()).expect("load the v6 cave checkpoint"),
        ))));
        rebuilt
            .run_system_once(restore_actors)
            .expect("restore cave encounters");
        assert_eq!(
            rebuilt
                .get::<Transform>(hushcap)
                .expect("restored Hushcap")
                .translation,
            moved
        );
        assert_eq!(
            rebuilt
                .get::<Health>(hushcap)
                .expect("restored health")
                .current(),
            23.0
        );
        assert!(
            !rebuilt
                .get::<ExperienceReward>(hushcap)
                .expect("restored reward")
                .player_contributed
        );
        for defeated in [worm, roach] {
            assert!(rebuilt.get::<Dead>(defeated).is_some());
            assert!(rebuilt.get::<Collider>(defeated).is_none());
        }
        // The worm's unlooted stacks are lost at sleep: disposable
        // corpse loot never enters the save format.
        assert!(
            rebuilt
                .get::<CorpseLoot>(worm)
                .expect("worm corpse")
                .is_empty()
        );
        assert!(
            rebuilt
                .get::<CorpseLoot>(roach)
                .expect("roach corpse")
                .is_empty()
        );
        assert_eq!(rebuilt.get::<Visibility>(worm), Some(&Visibility::Hidden));
        assert_eq!(rebuilt.get::<Visibility>(roach), Some(&Visibility::Hidden));
    }

    fn encountered_cave_actors(world: &mut World) -> [Entity; 3] {
        [
            crate::content::ContentId::new("cave_first_west_hushcap"),
            crate::content::ContentId::new("cave_split_worm"),
            crate::content::ContentId::new("cave_gallery_roach"),
        ]
        .map(|id| encounter_entity(world, id))
    }

    #[test]
    fn title_picker_requires_confirmation_before_deleting_a_save() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let file = dir.path();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::controls::Keybinds>()
            .init_resource::<SettingsMenu>()
            .init_resource::<RunSave>()
            .insert_resource(test_items().clone())
            .insert_resource(crate::content::test_placements().clone())
            .insert_resource(crate::content::test_powers().clone())
            .insert_resource(crate::content::test_recipes().clone())
            .insert_resource(SaveSlot::open(Some(dir.0.clone())))
            .add_plugins(TitlePlugin);
        app.update();
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
        };
        press(&mut app, KeyCode::KeyS);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Delete);
        assert!(file.exists());
        press(&mut app, KeyCode::Escape);
        assert!(file.exists());
        press(&mut app, KeyCode::Delete);
        assert!(file.exists());
        press(&mut app, KeyCode::Enter);
        assert!(!file.exists());
    }

    #[test]
    fn pause_picker_loads_the_selected_save_into_the_loading_state() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 3)
        );
        interact_with(&mut world, bed);

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::controls::Keybinds>()
            .init_resource::<SettingsMenu>()
            .init_resource::<RunSave>()
            .insert_resource(test_items().clone())
            .insert_resource(crate::content::test_placements().clone())
            .insert_resource(crate::content::test_powers().clone())
            .insert_resource(crate::content::test_recipes().clone())
            .insert_resource(SaveSlot::open(Some(dir.0.clone())))
            .add_plugins(TitlePlugin);
        app.update();

        app.world_mut()
            .resource_mut::<crate::ui::title::picker::SavePicker>()
            .open();
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.update();

        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Loading
        );
        let save = app
            .world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("pause picker loaded the selected checkpoint");
        assert_eq!(save.inventory.count(ItemKind::Battery), 3);
    }

    #[test]
    fn title_mouse_and_keyboard_load_a_saved_run_and_start_leaves_the_slot_intact() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 3)
        );
        interact_with(&mut world, bed);

        for control in [Some(KeyCode::KeyS), Some(KeyCode::Tab), None] {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
                .init_asset::<Image>()
                .init_state::<GameState>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<crate::controls::Keybinds>()
                .init_resource::<SettingsMenu>()
                .init_resource::<RunSave>()
                .insert_resource(test_items().clone())
                .insert_resource(crate::content::test_placements().clone())
                .insert_resource(crate::content::test_powers().clone())
                .insert_resource(crate::content::test_recipes().clone())
                .insert_resource(crate::content::test_backgrounds().clone())
                .insert_resource(SaveSlot::open(Some(dir.0.clone())))
                .add_plugins(TitlePlugin);
            app.update();

            let world = app.world_mut();
            if let Some(key) = control {
                let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
                keys.press(key);
                keys.press(KeyCode::Enter);
            } else {
                let mut query = world.query::<(&Text, &ChildOf)>();
                let load = query
                    .iter(world)
                    .find_map(|(text, parent)| {
                        (text.as_str() == "Load Game").then_some(parent.parent())
                    })
                    .expect("load button exists");
                let window = world.spawn_empty().id();
                let camera = world.spawn_empty().id();
                world.trigger(crate::interaction::pointer_click(load, window, camera));
            }
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Enter);
            app.update();
            app.update();
            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Loading
            );
            let save = app
                .world()
                .resource::<RunSave>()
                .checkpoint()
                .expect("loaded checkpoint");
            assert_eq!(save.inventory.count(ItemKind::Battery), 3);

            let world = app.world_mut();
            world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
            world
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Title);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Enter);
            app.update();
            assert!(app.world().resource::<RunSave>().checkpoint().is_some());
            assert!(app.world().resource::<SaveSlot>().available());
            submit_name_then_confirm_profession(&mut app);
        }
    }

    /// Type a name on the title screen, then confirm the profession question.
    /// The fresh run starts on confirmation, clearing any loaded checkpoint.
    fn submit_name_then_confirm_profession(app: &mut App) {
        let window = app.world_mut().spawn_empty().id();
        for (logical_key, text) in [
            (bevy::input::keyboard::Key::Enter, None),
            (
                bevy::input::keyboard::Key::Character("invalid!".into()),
                Some("invalid!".into()),
            ),
            (
                bevy::input::keyboard::Key::Character("abcdefghijklmnopq".into()),
                Some("abcdefghijklmnopq".into()),
            ),
            (bevy::input::keyboard::Key::Enter, None),
        ] {
            app.world_mut()
                .write_message(bevy::input::keyboard::KeyboardInput {
                    key_code: KeyCode::Enter,
                    logical_key,
                    state: bevy::input::ButtonState::Pressed,
                    text,
                    repeat: false,
                    window,
                });
            app.update();
            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Title
            );
            assert!(
                app.world()
                    .resource::<crate::player::NewPlayerName>()
                    .0
                    .is_empty()
            );
        }
        for (logical_key, text) in [
            (
                bevy::input::keyboard::Key::Character("New Name".into()),
                Some("New Name".into()),
            ),
            (bevy::input::keyboard::Key::Enter, None),
        ] {
            app.world_mut()
                .write_message(bevy::input::keyboard::KeyboardInput {
                    key_code: KeyCode::Enter,
                    logical_key,
                    state: bevy::input::ButtonState::Pressed,
                    text,
                    repeat: false,
                    window,
                });
            app.update();
        }
        assert!(
            app.world()
                .resource::<crate::ui::title::profession::ProfessionPicker>()
                .is_open()
        );
        assert!(app.world().resource::<RunSave>().checkpoint().is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Loading
        );
        assert!(app.world().resource::<RunSave>().checkpoint().is_none());
        assert_eq!(
            app.world().resource::<crate::player::NewPlayerName>().0,
            "New Name"
        );
        assert!(
            app.world()
                .resource::<crate::player::NewBackground>()
                .0
                .is_some()
        );
    }

    #[test]
    fn bed_save_preserves_scrip_and_merchant_state_and_restocks_after_six_sleeps() {
        use crate::{attributes::PriceMultiplier, trading::buy_price};

        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        let items = test_items();
        let merchant_id = ContentId::new("tovan");
        let initial_stock = BTreeMap::from([
            (ItemKind::MethanePouch, 4),
            (ItemKind::Scrap, 6),
            (ItemKind::MethaneIce, 5),
        ]);
        let initial_purse = 250;
        let merchant_entity = world
            .spawn(Merchant::new(merchant_id, initial_stock, initial_purse))
            .id();
        world.entity_mut(player).insert(Scrip(500));

        let charm = *world
            .get::<PriceMultiplier>(player)
            .expect("player charm multiplier");
        let pouch_cost = buy_price(
            items[ItemKind::MethanePouch]
                .base_value()
                .expect("methane pouch is tradable"),
            charm,
        );
        {
            let mut bag = Inventory::default();
            let mut scrip = *world.get::<Scrip>(player).expect("player scrip");
            let mut merchant = world
                .get_mut::<Merchant>(merchant_entity)
                .expect("spawned merchant");
            merchant
                .buy(
                    ItemKind::MethanePouch,
                    2,
                    items,
                    charm,
                    0,
                    &mut bag,
                    &mut scrip,
                )
                .expect("valid buy depletes merchant stock");
            world.entity_mut(player).insert((bag, scrip));
        }

        // Days 1..=5 preserve the modified merchant state and player scrip without restocking.
        for day in 1..=5 {
            interact_with(&mut world, bed);
            let saved = read_save(&dir.path()).expect("read save");
            assert_eq!(saved.player_scrip(), Scrip(500 - pouch_cost * 2));
            let saved_merchant = saved
                .merchant(merchant_id)
                .expect("merchant saved in snapshot");
            assert_eq!(saved_merchant.stock.get(&ItemKind::MethanePouch), Some(&2));
            assert_eq!(saved_merchant.purse, initial_purse + pouch_cost * 2);
            assert_eq!(saved_merchant.restock_started_day, Some(0));
            assert_eq!(saved.world.day, day);

            let live_merchant = world
                .get::<Merchant>(merchant_entity)
                .expect("live merchant");
            assert_eq!(live_merchant.stock_of(ItemKind::MethanePouch), 2);
            assert_eq!(live_merchant.purse(), initial_purse + pouch_cost * 2);
            assert_eq!(live_merchant.restock_started_day(), Some(0));
        }

        // Restore into a fresh merchant with baseline values to verify restore_actors reloads saved state.
        let mut reloaded = read_save(&dir.path()).expect("reload day-5 save");
        reloaded
            .apply_catalogs(
                items,
                crate::content::test_placements(),
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect("validate merchant save");
        world.insert_resource(RunSave(Some(Arc::new(reloaded))));
        {
            let mut merchant = world
                .get_mut::<Merchant>(merchant_entity)
                .expect("live merchant");
            *merchant = Merchant::new(
                merchant_id,
                BTreeMap::from([
                    (ItemKind::MethanePouch, 4),
                    (ItemKind::Scrap, 6),
                    (ItemKind::MethaneIce, 5),
                ]),
                initial_purse,
            );
        }
        world
            .run_system_once(restore_actors)
            .expect("restore actors");
        let restored_merchant = world
            .get::<Merchant>(merchant_entity)
            .expect("restored merchant");
        assert_eq!(restored_merchant.stock_of(ItemKind::MethanePouch), 2);
        assert_eq!(restored_merchant.purse(), initial_purse + pouch_cost * 2);
        assert_eq!(restored_merchant.restock_started_day(), Some(0));

        // Sleep 6th day without saving first to verify sleep_without_saving also restocks.
        world.write_message(SleepWithoutSaving(bed));
        world
            .run_system_once(sleep_without_saving)
            .expect("sleep without saving");
        let live_merchant = world
            .get::<Merchant>(merchant_entity)
            .expect("restocked merchant");
        assert_eq!(live_merchant.stock_of(ItemKind::MethanePouch), 4);
        assert_eq!(live_merchant.purse(), initial_purse);
        assert_eq!(live_merchant.restock_started_day(), None);
        // Checkpoint remains on day 5 with the pre-restock state.
        let checkpoint = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("checkpoint preserved")
            .clone();
        assert_eq!(checkpoint.world.day, 5);
        assert_eq!(
            checkpoint
                .merchant(merchant_id)
                .expect("checkpoint merchant")
                .stock
                .get(&ItemKind::MethanePouch),
            Some(&2)
        );

        // Save at bed on day 6 from the day-5 checkpoint to verify saved restock persistence.
        world.resource_mut::<RespawnClock>().day = 5;
        world
            .run_system_once(restore_actors)
            .expect("restore day-5 merchant");
        interact_with(&mut world, bed);
        let day_6 = read_save(&dir.path()).expect("read day-6 save");
        let restocked = day_6.merchant(merchant_id).expect("day-6 merchant");
        assert_eq!(restocked.stock.get(&ItemKind::MethanePouch), Some(&4));
        assert_eq!(restocked.purse, initial_purse);
        assert_eq!(restocked.restock_started_day, None);
    }

    #[test]
    fn merchant_save_rejects_future_restock_day_and_non_tradable_stock() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        let merchant_id = ContentId::new("tovan");
        world.spawn(Merchant::new(
            merchant_id,
            BTreeMap::from([(ItemKind::Scrap, 3)]),
            100,
        ));
        interact_with(&mut world, bed);
        let file = dir.path();
        let mut snapshot = read_save(&file).expect("valid checkpoint");

        let mut future_restock = snapshot.clone();
        future_restock
            .merchants
            .get_mut(&merchant_id)
            .expect("saved merchant")
            .restock_started_day = Some(snapshot.world.day + 1);
        assert!(!future_restock.is_valid());

        snapshot
            .merchants
            .get_mut(&merchant_id)
            .expect("saved merchant")
            .stock
            .insert(ItemKind::Battery, 1);
        let error = snapshot
            .apply_catalogs(
                test_items(),
                crate::content::test_placements(),
                crate::content::test_powers(),
                crate::content::test_recipes(),
            )
            .expect_err("non-tradable stock must be rejected");
        assert!(error.contains("non-tradable"), "{error}");
    }

    #[test]
    fn tovan_shop_unlock_survives_bed_save_and_restore() {
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        assert!(!world.resource::<ShopUnlocks>().tovan);

        world.resource_mut::<ShopUnlocks>().tovan = true;
        interact_with(&mut world, bed);

        let saved = read_save(&dir.path()).expect("read shop unlock checkpoint");
        assert!(saved.world.tovan_shop_unlocked);

        world.resource_mut::<ShopUnlocks>().tovan = false;
        world.insert_resource(RunSave(Some(Arc::new(saved))));
        world
            .run_system_once(restore_actors)
            .expect("restore shop unlock flag");
        assert!(world.resource::<ShopUnlocks>().tovan);
    }
}
