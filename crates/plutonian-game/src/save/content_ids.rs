use super::{
    sections::{
        Checkpoint, StoredActors, StoredCheckpoint, StoredGear, StoredPlayer, StoredWorld,
        WireAppearance,
    },
    *,
};
use crate::{
    content::{AppearanceChoices, BodyBuild, GrowthStyle, MarkingStyle, SurfaceRole},
    inventory::InventoryEntry,
    player::PlayerAppearance,
};

// The stored checkpoint keeps item, encounter, and other authored IDs as
// strings so they stay stable across code changes. This module converts
// between the flat runtime `Snapshot` and the four stored sections.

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

fn wire_corpse_loot(loot: &SavedCorpseLoot) -> SavedCorpseLoot<String> {
    SavedCorpseLoot {
        stacks: loot
            .stacks
            .iter()
            .map(|stack| Pickup {
                item: string_item(stack.item),
                quantity: stack.quantity,
            })
            .collect(),
        scrip: loot.scrip,
    }
}

fn parse_corpse_loot(loot: SavedCorpseLoot<String>) -> io::Result<SavedCorpseLoot> {
    Ok(SavedCorpseLoot {
        stacks: loot
            .stacks
            .into_iter()
            .map(|stack| {
                Ok(Pickup {
                    item: parse_item(&stack.item)?,
                    quantity: stack.quantity,
                })
            })
            .collect::<io::Result<_>>()?,
        scrip: loot.scrip,
    })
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

fn wire_npcs(npcs: &BTreeMap<NpcId, SavedNpc>) -> BTreeMap<String, SavedNpc<String>> {
    npcs.iter()
        .map(|(&id, npc)| {
            (
                id.key().to_owned(),
                SavedNpc {
                    actor: npc.actor.clone(),
                    flee: npc.flee.clone(),
                    corpse_loot: wire_corpse_loot(&npc.corpse_loot),
                },
            )
        })
        .collect()
}

fn parse_npcs(npcs: BTreeMap<String, SavedNpc<String>>) -> io::Result<BTreeMap<NpcId, SavedNpc>> {
    npcs.into_iter()
        .map(|(key, npc)| {
            let id = NpcId::parse(&key).map_err(invalid_save)?;
            let corpse_loot = parse_corpse_loot(npc.corpse_loot)?;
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

pub(super) fn to_stored(snapshot: &Snapshot) -> StoredCheckpoint {
    Checkpoint {
        player: store_player(snapshot),
        gear: store_gear(snapshot),
        actors: store_actors(snapshot),
        world: store_world(snapshot),
    }
}

fn store_player(snapshot: &Snapshot) -> StoredPlayer {
    StoredPlayer {
        player_name: snapshot.player_name.clone(),
        checkpoint_bed: snapshot.checkpoint_bed.as_str().to_owned(),
        background: snapshot.background,
        appearance: wire_appearance(&snapshot.appearance),
        order_rank: snapshot.order_rank,
        journal: snapshot.journal.clone(),
        progression: snapshot.progression.to_wire(),
        powers: KnownPowers {
            known: snapshot
                .powers
                .known
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            active: snapshot.powers.active.map(|id| id.as_str().to_owned()),
        },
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
        visited_areas: snapshot.visited_areas.0.clone(),
    }
}

fn store_gear(snapshot: &Snapshot) -> StoredGear {
    StoredGear {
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
        scrip: snapshot.scrip,
        equipped_consumable: snapshot.equipped_consumable.map(string_item),
        lantern: snapshot.lantern,
    }
}

fn store_actors(snapshot: &Snapshot) -> StoredActors {
    StoredActors {
        encounters: snapshot
            .encounters
            .iter()
            .map(|(&id, actor)| (string_encounter(id), actor.clone()))
            .collect(),
        corpse_loot: snapshot
            .corpse_loot
            .iter()
            .map(|(&id, loot)| (string_encounter(id), wire_corpse_loot(loot)))
            .collect(),
        npcs: wire_npcs(&snapshot.npcs),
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
    }
}

fn store_world(snapshot: &Snapshot) -> StoredWorld {
    StoredWorld {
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
        collected_pickups: snapshot
            .collected_pickups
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
        world: wire_world(&snapshot.world),
    }
}

pub(super) fn from_stored(stored: StoredCheckpoint) -> io::Result<Snapshot> {
    let Checkpoint {
        player:
            StoredPlayer {
                player_name,
                checkpoint_bed,
                background,
                appearance,
                order_rank,
                journal,
                progression,
                powers,
                recipes,
                meal,
                discovered_locations,
                visited_areas,
            },
        gear:
            StoredGear {
                inventory,
                equipment,
                chests,
                weapon_rack,
                scrip,
                equipped_consumable,
                lantern,
            },
        actors:
            StoredActors {
                encounters,
                corpse_loot,
                npcs,
                experience,
            },
        world:
            StoredWorld {
                dungeons,
                waystones,
                pickups,
                collected_pickups,
                merchants,
                world,
            },
    } = stored;
    Ok(Snapshot {
        player_name,
        checkpoint_bed: parse_checkpoint_bed(&checkpoint_bed)?,
        background,
        order_rank,
        appearance: parse_appearance(&appearance)?,
        journal,
        inventory: parse_inventory(inventory)?,
        equipment: Equipment {
            slots: equipment
                .slots
                .into_iter()
                .map(|(slot, id)| Ok((slot, parse_item(&id)?)))
                .collect::<io::Result<_>>()?,
            loaded: equipment.loaded,
        },
        chests: ChestStorage(
            chests
                .0
                .into_iter()
                .map(|(chest, inventory)| Ok((chest, parse_inventory(inventory)?)))
                .collect::<io::Result<_>>()?,
        ),
        weapon_rack: WeaponRackStorage {
            slots: [
                weapon_rack.slots[0]
                    .as_deref()
                    .map(parse_item)
                    .transpose()?,
                weapon_rack.slots[1]
                    .as_deref()
                    .map(parse_item)
                    .transpose()?,
            ],
            loaded: weapon_rack.loaded,
        },
        dungeons: dungeons
            .into_iter()
            .map(|(id, progress)| Ok((ContentId::parse(&id).map_err(invalid_save)?, progress)))
            .collect::<io::Result<_>>()?,
        waystones: parse_waystones(waystones)?,
        pickups: pickups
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
        encounters: encounters
            .into_iter()
            .map(|(id, actor)| Ok((parse_encounter(&id)?, actor)))
            .collect::<io::Result<_>>()?,
        corpse_loot: corpse_loot
            .into_iter()
            .map(|(id, loot)| Ok((parse_encounter(&id)?, parse_corpse_loot(loot)?)))
            .collect::<io::Result<_>>()?,
        progression: SavedProgress::from_wire(progression).map_err(invalid_save)?,
        experience: SavedExperience {
            player: experience.player,
            npc_contributions: experience
                .npc_contributions
                .into_iter()
                .map(|id| NpcId::parse(&id).map_err(invalid_save))
                .collect::<io::Result<_>>()?,
            encounter_contributions: experience
                .encounter_contributions
                .into_iter()
                .map(|id| parse_encounter(&id))
                .collect::<io::Result<_>>()?,
        },
        world: parse_world(world)?,
        scrip,
        powers: parse_powers(powers)?,
        equipped_consumable: equipped_consumable.as_deref().map(parse_item).transpose()?,
        lantern,
        recipes: parse_recipes(recipes)?,
        meal,
        discovered_locations: DiscoveredLocations(
            discovered_locations
                .into_iter()
                .map(|id| ContentId::parse(&id).map_err(invalid_save))
                .collect::<io::Result<_>>()?,
        ),
        visited_areas: VisitedAreas(visited_areas),
        merchants: parse_merchants(merchants)?,
        collected_pickups: collected_pickups
            .into_iter()
            .map(|id| ContentId::parse(&id).map_err(invalid_save))
            .collect::<io::Result<_>>()?,
        npcs: parse_npcs(npcs)?,
    })
}

fn wire_world(world: &SavedWorld) -> SavedWorld<String, String> {
    SavedWorld {
        hostile_groups: world.hostile_groups.clone(),
        unlocked_shops: world
            .unlocked_shops
            .iter()
            .map(|id| id.key().to_owned())
            .collect(),
        day: world.day,
        last_kill_days: world.last_kill_days.clone(),
        gathered_pickup_days: world
            .gathered_pickup_days
            .iter()
            .map(|(&id, &day)| (id.as_str().to_owned(), day))
            .collect(),
        auditor_meeting_day: world.auditor_meeting_day,
    }
}

fn parse_world(world: SavedWorld<String, String>) -> io::Result<SavedWorld> {
    Ok(SavedWorld {
        hostile_groups: world.hostile_groups,
        unlocked_shops: world
            .unlocked_shops
            .into_iter()
            .map(|id| ShopId::parse(&id).map_err(invalid_save))
            .collect::<io::Result<_>>()?,
        day: world.day,
        last_kill_days: world.last_kill_days,
        gathered_pickup_days: world
            .gathered_pickup_days
            .into_iter()
            .map(|(id, day)| Ok((ContentId::parse(&id).map_err(invalid_save)?, day)))
            .collect::<io::Result<_>>()?,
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
