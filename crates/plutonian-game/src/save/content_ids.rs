use super::*;
use crate::{
    content::{AppearanceChoices, BodyBuild, GrowthStyle, MarkingStyle, SurfaceRole},
    inventory::InventoryEntry,
    player::PlayerAppearance,
};

// The save wire format stores item and encounter IDs as strings so authored
// IDs stay stable across code changes. `WireSnapshot` mirrors the runtime
// `Snapshot` field-for-field, with string IDs in place of the runtime ID
// types; collected pickups and credited cavern defeats travel alongside it
// as string sets in `encode`/`decode`.
#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(super) struct WireSnapshot {
    player_name: String,
    checkpoint_bed: String,
    background: Option<BackgroundId>,
    appearance: WireAppearance,
    order_rank: OrderRank,
    journal: SavedJournal,
    inventory: Inventory<String>,
    equipment: Equipment<String>,
    chests: ChestStorage<String>,
    weapon_rack: WeaponRackStorage<String>,
    dungeons: BTreeMap<String, DungeonProgress>,
    waystones: BTreeMap<String, WaystoneState>,
    pickups: Vec<SavedPickup<String>>,
    encounters: BTreeMap<String, SavedEncounter>,
    corpse_loot: BTreeMap<String, Vec<Pickup<String>>>,
    progression: SavedProgress<String>,
    experience: SavedExperience<String, String>,
    scrip: Scrip,
    world: SavedWorld<String>,
    powers: KnownPowers<String>,
    equipped_consumable: Option<String>,
    lantern: crate::lantern::LanternState,
    recipes: BTreeSet<String>,
    meal: Meal,
    discovered_locations: BTreeSet<String>,
    merchants: BTreeMap<String, SavedMerchant<String>>,
}

/// The player's look under its semantic keys.
#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
struct WireAppearance {
    scale: f32,
    build: String,
    growth: Option<String>,
    marking: Option<String>,
    tints: BTreeMap<String, [f32; 3]>,
}

fn wire_appearance(appearance: &PlayerAppearance) -> WireAppearance {
    let choices = appearance.profile().choices();
    WireAppearance {
        scale: choices.scale,
        build: choices.build.key().to_owned(),
        growth: choices.growth.map(|style| style.key().to_owned()),
        marking: choices.marking.map(|style| style.key().to_owned()),
        tints: choices
            .tints
            .iter()
            .map(|(role, &color)| (role.key().to_owned(), color))
            .collect(),
    }
}

fn parse_appearance(wire: &WireAppearance) -> io::Result<PlayerAppearance> {
    fn known<T>(
        parse: impl Fn(&str) -> Option<T>,
        what: &'static str,
    ) -> impl Fn(&String) -> io::Result<T> {
        move |key| parse(key).ok_or_else(|| invalid_save(format!("Unknown {what} {key}")))
    }
    PlayerAppearance::new(AppearanceChoices {
        scale: wire.scale,
        build: known(BodyBuild::from_key, "body build")(&wire.build)?,
        growth: wire
            .growth
            .as_ref()
            .map(known(GrowthStyle::from_key, "head growth"))
            .transpose()?,
        marking: wire
            .marking
            .as_ref()
            .map(known(MarkingStyle::from_key, "body marking"))
            .transpose()?,
        tints: wire
            .tints
            .iter()
            .map(|(role, &color)| Ok((known(SurfaceRole::from_key, "surface role")(role)?, color)))
            .collect::<io::Result<_>>()?,
    })
    .map_err(invalid_save)
}

fn string_item(id: ItemKind) -> String {
    id.as_str().to_owned()
}

fn string_encounter(id: EncounterId) -> String {
    id.key().as_str().to_owned()
}

fn parse_item(id: &str) -> io::Result<ItemKind> {
    ItemKind::parse(id).map_err(invalid_save)
}

fn parse_powers(powers: KnownPowers<String>) -> io::Result<KnownPowers> {
    Ok(KnownPowers {
        known: powers
            .known
            .into_iter()
            .map(|id| ContentId::parse(&id).map_err(invalid_save))
            .collect::<io::Result<_>>()?,
        active: powers
            .active
            .as_deref()
            .map(ContentId::parse)
            .transpose()
            .map_err(invalid_save)?,
    })
}

fn parse_recipes(ids: BTreeSet<String>) -> io::Result<crate::crafting::KnownRecipes> {
    Ok(crate::crafting::KnownRecipes(
        ids.into_iter()
            .map(|id| ContentId::parse(&id).map_err(invalid_save))
            .collect::<io::Result<_>>()?,
    ))
}

fn parse_waystones(states: BTreeMap<String, WaystoneState>) -> io::Result<WaystoneRepairs> {
    Ok(WaystoneRepairs(
        states
            .into_iter()
            .map(|(id, state)| {
                REPAIRABLE_WAYSTONES
                    .into_iter()
                    .find(|waystone| waystone.as_str() == id)
                    .map(|waystone| (waystone, state))
                    .ok_or_else(|| invalid_save(format!("Unknown waystone {id}")))
            })
            .collect::<io::Result<_>>()?,
    ))
}

fn parse_checkpoint_bed(id: &str) -> io::Result<ContentId> {
    let bed = ContentId::parse(id).map_err(invalid_save)?;
    checkpoint_origin(bed).ok_or_else(|| invalid_save(format!("Unknown checkpoint bed {bed}")))?;
    Ok(bed)
}

fn parse_encounter(id: &str) -> io::Result<EncounterId> {
    ContentId::parse(id)
        .map(EncounterId::from_key)
        .map_err(invalid_save)
}

fn string_inventory(inventory: &Inventory) -> Inventory<String> {
    Inventory {
        next_key: inventory.next_key,
        entries: inventory
            .entries()
            .map(|entry| InventoryEntry {
                key: entry.key,
                item: string_item(entry.item),
                contents: entry.contents,
            })
            .collect(),
    }
}

fn parse_inventory(inventory: Inventory<String>) -> io::Result<Inventory> {
    Ok(Inventory {
        next_key: inventory.next_key,
        entries: inventory
            .entries
            .into_iter()
            .map(|entry| {
                Ok(InventoryEntry {
                    key: entry.key,
                    item: parse_item(&entry.item)?,
                    contents: entry.contents,
                })
            })
            .collect::<io::Result<_>>()?,
    })
}

/// The NPC records travel beside the wire snapshot in the binary save,
/// so they convert between runtime and string item IDs here as well.
pub(super) fn wire_npcs(npcs: &BTreeMap<NpcId, SavedNpc>) -> BTreeMap<String, SavedNpc<String>> {
    npcs.iter()
        .map(|(&id, npc)| {
            (
                id.key().to_owned(),
                SavedNpc {
                    actor: npc.actor.clone(),
                    flee: npc.flee.clone(),
                    corpse_loot: npc
                        .corpse_loot
                        .iter()
                        .map(|stack| Pickup {
                            item: string_item(stack.item),
                            quantity: stack.quantity,
                        })
                        .collect(),
                },
            )
        })
        .collect()
}

pub(super) fn parse_npcs(
    npcs: BTreeMap<String, SavedNpc<String>>,
) -> io::Result<BTreeMap<NpcId, SavedNpc>> {
    npcs.into_iter()
        .map(|(key, npc)| {
            let id = NpcId::parse(&key).map_err(invalid_save)?;
            let corpse_loot = npc
                .corpse_loot
                .into_iter()
                .map(|stack| {
                    Ok(Pickup {
                        item: parse_item(&stack.item)?,
                        quantity: stack.quantity,
                    })
                })
                .collect::<io::Result<_>>()?;
            Ok((
                id,
                SavedNpc {
                    actor: npc.actor,
                    flee: npc.flee,
                    corpse_loot,
                },
            ))
        })
        .collect()
}

pub(super) fn wire_snapshot(snapshot: &Snapshot) -> WireSnapshot {
    WireSnapshot {
        player_name: snapshot.player_name.clone(),
        checkpoint_bed: snapshot.checkpoint_bed.as_str().to_owned(),
        background: snapshot.background,
        order_rank: snapshot.order_rank,
        appearance: wire_appearance(&snapshot.appearance),
        journal: snapshot.journal.clone(),
        inventory: string_inventory(&snapshot.inventory),
        equipment: Equipment {
            slots: snapshot
                .equipment
                .slots
                .iter()
                .map(|(&slot, &id)| (slot, string_item(id)))
                .collect(),
            loaded: snapshot.equipment.loaded.clone(),
        },
        chests: ChestStorage(
            snapshot
                .chests
                .0
                .iter()
                .map(|(&chest, inventory)| (chest, string_inventory(inventory)))
                .collect(),
        ),
        weapon_rack: WeaponRackStorage {
            slots: snapshot.weapon_rack.slots.map(|slot| slot.map(string_item)),
            loaded: snapshot.weapon_rack.loaded,
        },
        dungeons: snapshot
            .dungeons
            .iter()
            .map(|(id, progress)| (id.as_str().to_owned(), *progress))
            .collect(),
        waystones: snapshot
            .waystones
            .0
            .iter()
            .map(|(id, state)| (id.as_str().to_owned(), *state))
            .collect(),
        pickups: snapshot
            .pickups
            .iter()
            .map(|pickup| SavedPickup {
                stack: Pickup {
                    item: string_item(pickup.stack.item),
                    quantity: pickup.stack.quantity,
                },
                area: pickup.area,
                position: pickup.position,
            })
            .collect(),
        encounters: snapshot
            .encounters
            .iter()
            .map(|(&id, actor)| (string_encounter(id), actor.clone()))
            .collect(),
        corpse_loot: snapshot
            .corpse_loot
            .iter()
            .map(|(&id, stacks)| {
                (
                    string_encounter(id),
                    stacks
                        .iter()
                        .map(|stack| Pickup {
                            item: string_item(stack.item),
                            quantity: stack.quantity,
                        })
                        .collect(),
                )
            })
            .collect(),
        progression: snapshot.progression.to_wire(),
        experience: SavedExperience {
            player: snapshot.experience.player,
            npc_contributions: snapshot
                .experience
                .npc_contributions
                .iter()
                .map(|id| id.key().to_owned())
                .collect(),
            encounter_contributions: snapshot
                .experience
                .encounter_contributions
                .iter()
                .copied()
                .map(string_encounter)
                .collect(),
        },
        world: SavedWorld {
            hostile_groups: snapshot.world.hostile_groups.clone(),
            unlocked_shops: snapshot
                .world
                .unlocked_shops
                .iter()
                .map(|id| id.key().to_owned())
                .collect(),
            day: snapshot.world.day,
            nivalis_basin_last_kill: snapshot.world.nivalis_basin_last_kill,
            relay_last_kill: snapshot.world.relay_last_kill,
            worm_nest_last_kill: snapshot.world.worm_nest_last_kill,
            inn_cellar_last_kill: snapshot.world.inn_cellar_last_kill,
            clara_abbey_last_kill: snapshot.world.clara_abbey_last_kill,
            auditor_meeting_day: snapshot.world.auditor_meeting_day,
        },
        scrip: snapshot.scrip,
        powers: KnownPowers {
            known: snapshot
                .powers
                .known
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            active: snapshot.powers.active.map(|id| id.as_str().to_owned()),
        },
        equipped_consumable: snapshot.equipped_consumable.map(string_item),
        lantern: snapshot.lantern,
        recipes: snapshot
            .recipes
            .0
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        meal: snapshot.meal,
        discovered_locations: snapshot
            .discovered_locations
            .0
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        merchants: snapshot
            .merchants
            .iter()
            .map(|(id, merchant)| {
                (
                    id.key().to_owned(),
                    SavedMerchant {
                        stock: merchant
                            .stock
                            .iter()
                            .map(|(&item, &quantity)| (string_item(item), quantity))
                            .collect(),
                        purse: merchant.purse,
                        restock_started_day: merchant.restock_started_day,
                    },
                )
            })
            .collect(),
    }
}

pub(super) fn encode(snapshot: &Snapshot) -> Vec<u8> {
    let wire = wire_snapshot(snapshot);
    let pickups: BTreeSet<_> = snapshot
        .collected_pickups
        .iter()
        .map(|id| id.as_str())
        .collect();
    let defeats: BTreeSet<_> = snapshot
        .journal
        .cavern_defeats
        .iter()
        .copied()
        .map(|id| id.as_str().to_owned())
        .collect();
    bitcode::encode(&(wire, defeats, pickups))
}

pub(super) fn decode(bytes: &[u8]) -> io::Result<Snapshot> {
    let (wire, defeats, collected): (WireSnapshot, BTreeSet<String>, BTreeSet<String>) =
        bitcode::decode(bytes).map_err(invalid_save)?;
    into_snapshot(wire, defeats, collected)
}

pub(super) fn into_snapshot(
    wire: WireSnapshot,
    defeats: BTreeSet<String>,
    collected: BTreeSet<String>,
) -> io::Result<Snapshot> {
    let mut journal = wire.journal;
    let defeats = defeats
        .iter()
        .map(|id| ContentId::parse(id).map_err(invalid_save))
        .collect::<io::Result<_>>()?;
    set_cavern_defeats(&mut journal, defeats)?;
    Ok(Snapshot {
        player_name: wire.player_name,
        checkpoint_bed: parse_checkpoint_bed(&wire.checkpoint_bed)?,
        background: wire.background,
        order_rank: wire.order_rank,
        appearance: parse_appearance(&wire.appearance)?,
        journal,
        inventory: parse_inventory(wire.inventory)?,
        equipment: Equipment {
            slots: wire
                .equipment
                .slots
                .into_iter()
                .map(|(slot, id)| Ok((slot, parse_item(&id)?)))
                .collect::<io::Result<_>>()?,
            loaded: wire.equipment.loaded,
        },
        chests: ChestStorage(
            wire.chests
                .0
                .into_iter()
                .map(|(chest, inventory)| Ok((chest, parse_inventory(inventory)?)))
                .collect::<io::Result<_>>()?,
        ),
        weapon_rack: WeaponRackStorage {
            slots: [
                wire.weapon_rack.slots[0]
                    .as_deref()
                    .map(parse_item)
                    .transpose()?,
                wire.weapon_rack.slots[1]
                    .as_deref()
                    .map(parse_item)
                    .transpose()?,
            ],
            loaded: wire.weapon_rack.loaded,
        },
        dungeons: wire
            .dungeons
            .into_iter()
            .map(|(id, progress)| Ok((ContentId::parse(&id).map_err(invalid_save)?, progress)))
            .collect::<io::Result<_>>()?,
        waystones: parse_waystones(wire.waystones)?,
        pickups: wire
            .pickups
            .into_iter()
            .map(|pickup| {
                Ok(SavedPickup {
                    stack: Pickup {
                        item: parse_item(&pickup.stack.item)?,
                        quantity: pickup.stack.quantity,
                    },
                    area: pickup.area,
                    position: pickup.position,
                })
            })
            .collect::<io::Result<_>>()?,
        encounters: wire
            .encounters
            .into_iter()
            .map(|(id, actor)| Ok((parse_encounter(&id)?, actor)))
            .collect::<io::Result<_>>()?,
        corpse_loot: wire
            .corpse_loot
            .into_iter()
            .map(|(id, stacks)| {
                Ok((
                    parse_encounter(&id)?,
                    stacks
                        .into_iter()
                        .map(|stack| {
                            Ok(Pickup {
                                item: parse_item(&stack.item)?,
                                quantity: stack.quantity,
                            })
                        })
                        .collect::<io::Result<_>>()?,
                ))
            })
            .collect::<io::Result<_>>()?,
        progression: SavedProgress::from_wire(wire.progression).map_err(invalid_save)?,
        experience: SavedExperience {
            player: wire.experience.player,
            npc_contributions: wire
                .experience
                .npc_contributions
                .into_iter()
                .map(|id| NpcId::parse(&id).map_err(invalid_save))
                .collect::<io::Result<_>>()?,
            encounter_contributions: wire
                .experience
                .encounter_contributions
                .into_iter()
                .map(|id| parse_encounter(&id))
                .collect::<io::Result<_>>()?,
        },
        world: parse_world(wire.world)?,
        scrip: wire.scrip,
        powers: parse_powers(wire.powers)?,
        equipped_consumable: wire
            .equipped_consumable
            .as_deref()
            .map(parse_item)
            .transpose()?,
        lantern: wire.lantern,
        recipes: parse_recipes(wire.recipes)?,
        meal: wire.meal,
        discovered_locations: DiscoveredLocations(
            wire.discovered_locations
                .into_iter()
                .map(|id| ContentId::parse(&id).map_err(invalid_save))
                .collect::<io::Result<_>>()?,
        ),
        merchants: parse_merchants(wire.merchants)?,
        collected_pickups: collected
            .into_iter()
            .map(|id| ContentId::parse(&id).map_err(invalid_save))
            .collect::<io::Result<_>>()?,
        npcs: BTreeMap::new(),
    })
}

fn parse_world(world: SavedWorld<String>) -> io::Result<SavedWorld> {
    Ok(SavedWorld {
        hostile_groups: world.hostile_groups,
        unlocked_shops: world
            .unlocked_shops
            .into_iter()
            .map(|id| ShopId::parse(&id).map_err(invalid_save))
            .collect::<io::Result<_>>()?,
        day: world.day,
        nivalis_basin_last_kill: world.nivalis_basin_last_kill,
        relay_last_kill: world.relay_last_kill,
        worm_nest_last_kill: world.worm_nest_last_kill,
        inn_cellar_last_kill: world.inn_cellar_last_kill,
        clara_abbey_last_kill: world.clara_abbey_last_kill,
        auditor_meeting_day: world.auditor_meeting_day,
    })
}

fn parse_merchants(
    merchants: BTreeMap<String, SavedMerchant<String>>,
) -> io::Result<BTreeMap<ShopId, SavedMerchant>> {
    merchants
        .into_iter()
        .map(|(id, merchant)| {
            let id = ShopId::parse(&id).map_err(invalid_save)?;
            let stock = merchant
                .stock
                .into_iter()
                .map(|(item, quantity)| Ok((parse_item(&item)?, quantity)))
                .collect::<io::Result<_>>()?;
            Ok((
                id,
                SavedMerchant {
                    stock,
                    purse: merchant.purse,
                    restock_started_day: merchant.restock_started_day,
                },
            ))
        })
        .collect()
}
