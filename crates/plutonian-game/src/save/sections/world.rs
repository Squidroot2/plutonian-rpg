//! The world outside the player and individual actors: dungeons, waystones,
//! loose pickups, gathered pickup IDs, merchant stock, and the shared clock
//! and alarm state.
use crate::{
    content::{Areas, ContentId, Items, PlacedPickup, Placements, ShopId, Shops},
    crossing::{REPAIRABLE_WAYSTONES, WaystoneRepairs, WaystoneState},
    dungeon::DungeonProgress,
    inventory::{Pickup, PickupArea},
    save::{
        LiveAreaRecords, OLD_RELAY, SavedPickup, SavedWorld, Turnover, invalid_save,
        sections::{parse_item, string_item},
    },
    trading::{Merchant, SavedMerchant, ShopUnlocks},
};
use bevy::prelude::{Query, Transform, Vec3, Without};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(in crate::save) struct StoredWorld {
    pub(in crate::save) dungeons: BTreeMap<String, DungeonProgress>,
    pub(in crate::save) waystones: BTreeMap<String, WaystoneState>,
    pub(in crate::save) pickups: Vec<SavedPickup<String>>,
    pub(in crate::save) collected_pickups: BTreeSet<String>,
    pub(in crate::save) merchants: BTreeMap<String, SavedMerchant<String>>,
    pub(in crate::save) world: SavedWorld<String, String>,
}

/// The world section of a checkpoint, with the membership of [`StoredWorld`].
#[derive(Clone)]
pub struct WorldCheckpoint {
    pub(in crate::save) dungeons: BTreeMap<ContentId, DungeonProgress>,
    pub(in crate::save) waystones: WaystoneRepairs,
    pub(in crate::save) pickups: Vec<SavedPickup>,
    pub(in crate::save) collected_pickups: BTreeSet<ContentId>,
    pub(in crate::save) merchants: BTreeMap<ShopId, SavedMerchant>,
    pub(in crate::save) world: SavedWorld,
}

impl WorldCheckpoint {
    /// Project the morning world state from live resources, absent Area
    /// records, resident pickup and merchant queries, and the shared
    /// [`Turnover`] decision.
    pub(in crate::save) fn capture<'a>(
        dungeon: &DungeonProgress,
        waystones: &WaystoneRepairs,
        shop_unlocks: &ShopUnlocks,
        collected: &crate::content::CollectedPickups,
        turnover: &Turnover,
        live: &LiveAreaRecords,
        pickups: &Query<(&Pickup, &Transform, &PickupArea), Without<PlacedPickup>>,
        merchants: impl IntoIterator<Item = &'a Merchant>,
    ) -> Self {
        let next_day = turnover.next_day();
        Self {
            dungeons: BTreeMap::from([(OLD_RELAY, *dungeon)]),
            waystones: waystones.clone(),
            pickups: merge_loose_pickups(live, pickups),
            collected_pickups: collected_pickups_after_renewal(collected, &turnover.due_pickups),
            merchants: merge_merchants(live, merchants, next_day),
            world: SavedWorld {
                hostile_groups: turnover.hostility.clone(),
                unlocked_shops: shop_unlocks.unlocked().collect(),
                day: turnover.next_clock.day,
                last_kill_days: turnover.next_clock.last_kill_days.clone(),
                gathered_pickup_days: turnover.next_clock.gathered_pickup_days.clone(),
                auditor_meeting_day: turnover.next_clock.auditor_meeting_day,
            },
        }
    }

    pub(in crate::save) fn to_stored(&self) -> StoredWorld {
        StoredWorld {
            dungeons: self
                .dungeons
                .iter()
                .map(|(id, progress)| (id.as_str().to_owned(), *progress))
                .collect(),
            waystones: self
                .waystones
                .0
                .iter()
                .map(|(id, state)| (id.as_str().to_owned(), *state))
                .collect(),
            pickups: self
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
            collected_pickups: self
                .collected_pickups
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            merchants: self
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
            world: wire_world(&self.world),
        }
    }

    pub(in crate::save) fn from_stored(stored: StoredWorld) -> io::Result<Self> {
        let StoredWorld {
            dungeons,
            waystones,
            pickups,
            collected_pickups,
            merchants,
            world,
        } = stored;
        Ok(Self {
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
            collected_pickups: collected_pickups
                .into_iter()
                .map(|id| ContentId::parse(&id).map_err(invalid_save))
                .collect::<io::Result<_>>()?,
            merchants: parse_merchants(merchants)?,
            world: parse_world(world)?,
        })
    }

    /// Structural checks that need no catalog.
    pub(in crate::save) fn is_valid(&self) -> bool {
        self.world.hostile_groups.is_valid()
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
            && self.dungeons.contains_key(&OLD_RELAY)
            && self.dungeons.values().all(DungeonProgress::is_valid)
            && self.pickups.iter().all(|pickup| {
                pickup.stack.quantity > 0
                    && !pickup.stack.item.is_unique_quest_item()
                    && Vec3::from_array(pickup.position).is_finite()
            })
            && self
                .merchants
                .values()
                .all(|merchant| merchant.is_valid(self.world.day))
    }

    /// Reject Areas, shops, and pickup or merchant items the catalogs do not
    /// describe, and reject non-tradable merchant stock.
    pub(in crate::save) fn check_catalog(
        &self,
        areas: &Areas,
        items: &Items,
        shops: &Shops,
    ) -> Result<(), String> {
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
        if let Some(id) = self
            .world
            .unlocked_shops
            .iter()
            .chain(self.merchants.keys())
            .find(|&&id| !shops.contains(id))
        {
            return Err(format!("Save references unknown shop {id}"));
        }
        for item in self.pickups.iter().map(|pickup| pickup.stack.item).chain(
            self.merchants
                .values()
                .flat_map(|merchant| merchant.stock.keys().copied()),
        ) {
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
        Ok(())
    }

    /// Reject collected IDs or pickup cooldowns that the placement catalog
    /// cannot honor when authoring a fixture.
    pub(in crate::save) fn validate_placements(&self, placements: &Placements) -> io::Result<()> {
        let authored_pickups: BTreeSet<_> = placements.pickups().map(|pickup| pickup.id).collect();
        if let Some(id) = self.collected_pickups.difference(&authored_pickups).next() {
            return Err(invalid_save(format!("Unknown collected pickup ID {id}")));
        }
        // Loading prunes cooldowns for placements that no longer renew; the
        // authoring tool rejects them instead of silently dropping state the
        // fixture asked to persist.
        for id in self.world.gathered_pickup_days.keys() {
            if !placements.pickup(*id).is_some_and(|entry| entry.renews) {
                return Err(invalid_save(format!(
                    "Gathered cooldown for unknown or non-renewing pickup {id}"
                )));
            }
        }
        Ok(())
    }

    /// Drop cooldowns for placements that no longer renew or no longer exist,
    /// since they cool down nothing.
    pub(in crate::save) fn prune_placements(&mut self, placements: &Placements) {
        self.world
            .gathered_pickup_days
            .retain(|id, _| placements.pickup(*id).is_some_and(|entry| entry.renews));
    }
}

/// The collected pickup IDs the checkpoint keeps: renewing pickups whose
/// own cooldown ends after this sleep return in the live world right
/// after this snapshot, so the checkpoint must not remember them as
/// gathered. Encounter renewal plays no part here.
fn collected_pickups_after_renewal(
    collected: &crate::content::CollectedPickups,
    due_pickups: &[ContentId],
) -> BTreeSet<ContentId> {
    let mut ids = collected.0.clone();
    for id in due_pickups {
        ids.remove(id);
    }
    ids
}

/// Merge resident loose pickups into the absent Areas' live records.
/// Stacks carry no key, so each resident stack supersedes at most one equal
/// absent entry by Area, position, and stack. Residents never match each
/// other, so two identical stacks at one pose stay two stacks.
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

/// Absent Areas contribute their saved merchant state from the live
/// records; resident merchants save their post-sleep state on top,
/// winning by shop ID.
fn merge_merchants<'a>(
    live: &LiveAreaRecords,
    merchants: impl IntoIterator<Item = &'a Merchant>,
    next_day: u32,
) -> BTreeMap<ShopId, SavedMerchant> {
    let mut merged = live.absent_merchants(next_day);
    merged.extend(
        merchants
            .into_iter()
            .map(|merchant| (merchant.id(), merchant.saved_after_sleep(next_day))),
    );
    merged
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::AreaId,
        inventory::{ItemKind, Pickup},
        save::{LiveAreaRecords, capture_area_records},
        trading::RESTOCK_DAYS,
    };
    use bevy::{ecs::system::RunSystemOnce, prelude::*};

    fn loose(area: AreaId, position: [f32; 3], item: ItemKind, quantity: u32) -> SavedPickup {
        SavedPickup {
            stack: Pickup { item, quantity },
            area,
            position,
        }
    }

    #[test]
    fn merge_loose_pickups_matches_one_absent_per_resident_and_keeps_twins() {
        let mut world = World::new();
        world.insert_resource(crate::content::test_npcs());
        world.init_resource::<LiveAreaRecords>();
        let pose = [1.0, 2.0, 3.0];
        let stack = Pickup {
            item: ItemKind::Scrap,
            quantity: 7,
        };
        // Absent Area carries two identical stacks at `pose` (one overlaps the
        // first resident, one remains when only one resident exists) and a
        // third stack in a different Area.
        let a1 = world
            .spawn((
                stack,
                PickupArea(AreaId::WormNest),
                Transform::from_translation(pose.into()),
            ))
            .id();
        let a2 = world
            .spawn((
                stack,
                PickupArea(AreaId::WormNest),
                Transform::from_translation(pose.into()),
            ))
            .id();
        let other = world
            .spawn((
                stack,
                PickupArea(AreaId::OldRelay),
                Transform::from_translation(pose.into()),
            ))
            .id();
        capture_area_records(&mut world, AreaId::WormNest);
        capture_area_records(&mut world, AreaId::OldRelay);
        for entity in [a1, a2, other] {
            world.despawn(entity);
        }
        // Resident view has two equal stacks for WormNest (re-matching both
        // absent entries without adding a third or collapsing the twins) and
        // two equal stacks for NivalisBasin (neither matches OldRelay).
        for area in [
            AreaId::WormNest,
            AreaId::WormNest,
            AreaId::NivalisBasin,
            AreaId::NivalisBasin,
        ] {
            world.spawn((
                stack,
                PickupArea(area),
                Transform::from_translation(pose.into()),
            ));
        }
        let merged = world
            .run_system_once(
                |live: Res<LiveAreaRecords>,
                 pickups: Query<(&Pickup, &Transform, &PickupArea), Without<PlacedPickup>>| {
                    merge_loose_pickups(&live, &pickups)
                },
            )
            .expect("merge loose pickups");
        assert_eq!(merged.len(), 5);
        assert_eq!(
            merged
                .iter()
                .filter(|p| **p == loose(AreaId::WormNest, pose, ItemKind::Scrap, 7))
                .count(),
            2
        );
        assert_eq!(
            merged
                .iter()
                .filter(|p| **p == loose(AreaId::NivalisBasin, pose, ItemKind::Scrap, 7))
                .count(),
            2
        );
        assert_eq!(
            merged
                .iter()
                .filter(|p| **p == loose(AreaId::OldRelay, pose, ItemKind::Scrap, 7))
                .count(),
            1
        );
    }

    #[test]
    fn merge_merchants_prefers_resident_and_keeps_baselines_independent() {
        let mut world = World::new();
        world.insert_resource(crate::content::test_npcs());
        world.init_resource::<LiveAreaRecords>();
        let tovan_id = ShopId::new("tovan");
        let other_id = ShopId::new("quartermaster");
        let mut absent_tovan = Merchant::new(tovan_id, BTreeMap::from([(ItemKind::Scrap, 8)]), 300);
        absent_tovan.apply_saved(&SavedMerchant {
            stock: BTreeMap::from([(ItemKind::Scrap, 1)]),
            purse: 999,
            restock_started_day: Some(0),
        });
        let mut other = Merchant::new(other_id, BTreeMap::from([(ItemKind::MethaneIce, 5)]), 120);
        other.apply_saved(&SavedMerchant {
            stock: BTreeMap::from([(ItemKind::MethaneIce, 2)]),
            purse: 180,
            restock_started_day: Some(0),
        });
        // `tovan` and `other` both go absent with NivalisBasin; then a live
        // `tovan` supersedes the absent `tovan` by shop ID.
        let t_absent = world.spawn(absent_tovan).id();
        let o_absent = world.spawn(other).id();
        capture_area_records(&mut world, AreaId::NivalisBasin);
        world.despawn(t_absent);
        world.despawn(o_absent);
        let mut resident_tovan =
            Merchant::new(tovan_id, BTreeMap::from([(ItemKind::Scrap, 8)]), 300);
        resident_tovan.apply_saved(&SavedMerchant {
            stock: BTreeMap::from([(ItemKind::Scrap, 4)]),
            purse: 350,
            restock_started_day: Some(RESTOCK_DAYS - 1),
        });
        world.spawn(resident_tovan);
        let merged = world
            .run_system_once(|live: Res<LiveAreaRecords>, merchants: Query<&Merchant>| {
                merge_merchants(&live, merchants.iter(), RESTOCK_DAYS)
            })
            .expect("merge merchants");
        // Resident tovan wins and is NOT yet due on RESTOCK_DAYS.
        assert_eq!(
            merged[&tovan_id],
            SavedMerchant {
                stock: BTreeMap::from([(ItemKind::Scrap, 4)]),
                purse: 350,
                restock_started_day: Some(RESTOCK_DAYS - 1),
            }
        );
        // Absent other shop restocks independently to its own baseline stock and purse.
        assert_eq!(
            merged[&other_id],
            SavedMerchant {
                stock: BTreeMap::from([(ItemKind::MethaneIce, 5)]),
                purse: 120,
                restock_started_day: None,
            }
        );
    }
}
