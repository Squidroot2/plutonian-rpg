use super::{
    sections::{
        ActorCheckpoint, Checkpoint, GearCheckpoint, PlayerCheckpoint, StoredCheckpoint,
        StoredWorld,
    },
    *,
};

// The stored checkpoint keeps item, encounter, and other authored IDs as
// strings so they stay stable across code changes. This module converts
// between the runtime `Snapshot` and the four stored sections;
// the player and gear sections convert themselves.

pub(super) fn string_item(id: ItemKind) -> String {
    id.as_str().to_owned()
}

pub(super) fn parse_item(id: &str) -> io::Result<ItemKind> {
    ItemKind::parse(id).map_err(invalid_save)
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

pub(super) fn to_stored(snapshot: &Snapshot) -> StoredCheckpoint {
    Checkpoint {
        player: snapshot.player.to_stored(),
        gear: snapshot.gear.to_stored(),
        actors: snapshot.actors.to_stored(),
        world: store_world(snapshot),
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
        player,
        gear,
        actors,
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
        player: PlayerCheckpoint::from_stored(player)?,
        gear: GearCheckpoint::from_stored(gear)?,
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
        actors: ActorCheckpoint::from_stored(actors)?,
        world: parse_world(world)?,
        merchants: parse_merchants(merchants)?,
        collected_pickups: collected_pickups
            .into_iter()
            .map(|id| ContentId::parse(&id).map_err(invalid_save))
            .collect::<io::Result<_>>()?,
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
