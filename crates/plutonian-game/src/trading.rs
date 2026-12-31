//! Currency, Charm-scaled item prices, and finite-stock merchant trading.
use std::collections::{BTreeMap, BTreeSet};

use az::CheckedAs;
use bevy::prelude::*;

use crate::{
    attributes::PriceMultiplier,
    combat::Dead,
    content::{Items, ShopId},
    inventory::{Inventory, ItemKind},
    player::Player,
    save::RespawnClock,
};

/// Days of sleep required before a merchant batch restocks, matching area respawn.
pub const RESTOCK_DAYS: u32 = 6;

const BUY_MARKUP: f64 = 1.5;
const SELL_FRACTION: f64 = 0.35;
const MINIMUM_PRICE: u64 = 1;

/// Player currency counter, tracked outside the inventory with zero weight or slots.
#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub struct Scrip(pub u64);

impl Scrip {
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Charm-adjusted unit buy and sell prices for one tradable item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TradePrices {
    pub buy: u64,
    pub sell: u64,
}

/// Reason a merchant trade request was refused without mutating state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TradeError {
    ZeroQuantity,
    NotTradable,
    InsufficientStock,
    InsufficientScrip,
    InsufficientPurse,
    NotCarried,
    Overflow,
}

/// Unit sell price a merchant pays the player for an item of `base_value`.
pub(crate) fn sell_price(base_value: u32, charm: PriceMultiplier) -> u64 {
    let multiplier = f64::from(charm.percent()) / 100.0;
    let raw = (f64::from(base_value) * SELL_FRACTION * multiplier).round();
    raw.checked_as::<u64>()
        .expect("rounded sell price is non-negative and fits in u64")
        .max(MINIMUM_PRICE)
}

/// Unit buy price a player pays the merchant; always exceeds `sell_price` by at least 1.
pub(crate) fn buy_price(base_value: u32, charm: PriceMultiplier) -> u64 {
    let multiplier = f64::from(charm.percent()) / 100.0;
    let raw = (f64::from(base_value) * BUY_MARKUP / multiplier).round();
    let rounded = raw
        .checked_as::<u64>()
        .expect("rounded buy price is non-negative and fits in u64")
        .max(MINIMUM_PRICE);
    rounded.max(sell_price(base_value, charm) + 1)
}

/// Buy and sell unit prices for `item`, or `None` when the item is not tradable.
pub fn item_prices(items: &Items, item: ItemKind, charm: PriceMultiplier) -> Option<TradePrices> {
    let base_value = items[item].base_value()?;
    Some(TradePrices {
        buy: buy_price(base_value, charm),
        sell: sell_price(base_value, charm),
    })
}

/// Serialized merchant state preserved across bed saves.
#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct SavedMerchant<I: Ord = ItemKind> {
    pub(crate) stock: BTreeMap<I, u32>,
    pub(crate) purse: u64,
    pub(crate) restock_started_day: Option<u32>,
}

impl SavedMerchant {
    pub(crate) fn is_valid(&self, world_day: u32) -> bool {
        self.stock.values().all(|&quantity| quantity > 0)
            && self
                .restock_started_day
                .is_none_or(|started| started <= world_day)
    }
}

/// Finite merchant stock, purse, and six-day restock cycle owned by a trader entity.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Merchant {
    id: ShopId,
    stock: BTreeMap<ItemKind, u32>,
    base_stock: BTreeMap<ItemKind, u32>,
    purse: u64,
    base_purse: u64,
    restock_started_day: Option<u32>,
}

impl Merchant {
    pub fn new(id: ShopId, stock: BTreeMap<ItemKind, u32>, purse: u64) -> Self {
        let mut stock = stock;
        stock.retain(|_, quantity| *quantity > 0);
        Self {
            id,
            base_stock: stock.clone(),
            stock,
            purse,
            base_purse: purse,
            restock_started_day: None,
        }
    }

    /// Rebuild a merchant from checkpoint state for an absent Area record.
    /// The snapshot stores no restock baseline,
    /// so the saved stock and purse become the baseline;
    /// a resident spawn instead keeps its catalog baseline via `apply_saved`.
    pub(crate) fn from_saved(id: ShopId, saved: &SavedMerchant) -> Self {
        let mut merchant = Self::new(id, saved.stock.clone(), saved.purse);
        merchant.apply_saved(saved);
        merchant
    }

    pub fn id(&self) -> ShopId {
        self.id
    }

    pub fn stock_of(&self, item: ItemKind) -> u32 {
        self.stock.get(&item).copied().unwrap_or(0)
    }

    /// Current stock as positive `(item, quantity)` pairs, in no display order.
    pub fn stock_entries(&self) -> impl Iterator<Item = (ItemKind, u32)> + '_ {
        self.stock.iter().map(|(&item, &quantity)| (item, quantity))
    }

    pub fn purse(&self) -> u64 {
        self.purse
    }

    #[cfg(test)]
    pub(crate) fn base_purse(&self) -> u64 {
        self.base_purse
    }

    #[cfg(test)]
    pub(crate) fn restock_started_day(&self) -> Option<u32> {
        self.restock_started_day
    }

    /// Validate buying `quantity` of `item` and return the total scrip cost without mutating state.
    pub fn preview_buy(
        &self,
        item: ItemKind,
        quantity: u32,
        items: &Items,
        charm: PriceMultiplier,
        bag: &Inventory,
        scrip: Scrip,
    ) -> Result<u64, TradeError> {
        if quantity == 0 {
            return Err(TradeError::ZeroQuantity);
        }
        let prices = item_prices(items, item, charm).ok_or(TradeError::NotTradable)?;
        let available = self.stock_of(item);
        if available < quantity {
            return Err(TradeError::InsufficientStock);
        }
        let total = prices
            .buy
            .checked_mul(u64::from(quantity))
            .ok_or(TradeError::Overflow)?;
        if scrip.0 < total {
            return Err(TradeError::InsufficientScrip);
        }
        self.purse.checked_add(total).ok_or(TradeError::Overflow)?;
        if !bag.can_add(item, quantity, items) {
            return Err(TradeError::Overflow);
        }
        Ok(total)
    }

    /// Validate selling `quantity` of `item` and return the total scrip payout without mutating state.
    pub fn preview_sell(
        &self,
        item: ItemKind,
        quantity: u32,
        items: &Items,
        charm: PriceMultiplier,
        bag: &Inventory,
        scrip: Scrip,
    ) -> Result<u64, TradeError> {
        if quantity == 0 {
            return Err(TradeError::ZeroQuantity);
        }
        let prices = item_prices(items, item, charm).ok_or(TradeError::NotTradable)?;
        if bag.count(item) < quantity {
            return Err(TradeError::NotCarried);
        }
        let total = prices
            .sell
            .checked_mul(u64::from(quantity))
            .ok_or(TradeError::Overflow)?;
        if self.purse < total {
            return Err(TradeError::InsufficientPurse);
        }
        scrip.0.checked_add(total).ok_or(TradeError::Overflow)?;
        self.stock_of(item)
            .checked_add(quantity)
            .ok_or(TradeError::Overflow)?;
        Ok(total)
    }

    /// Sell `quantity` of `item` from this merchant to the player.
    pub(crate) fn buy(
        &mut self,
        item: ItemKind,
        quantity: u32,
        items: &Items,
        charm: PriceMultiplier,
        current_day: u32,
        bag: &mut Inventory,
        scrip: &mut Scrip,
    ) -> Result<(), TradeError> {
        let total = self.preview_buy(item, quantity, items, charm, bag, *scrip)?;
        let available = self.stock_of(item);
        if !bag.add(item, quantity, items) {
            return Err(TradeError::Overflow);
        }
        scrip.0 -= total;
        self.purse += total;
        if available == quantity {
            self.stock.remove(&item);
        } else {
            self.stock.insert(item, available - quantity);
        }
        self.restock_started_day.get_or_insert(current_day);
        Ok(())
    }

    /// Buy `quantity` of `item` from the player into this merchant's stock and purse.
    pub(crate) fn sell(
        &mut self,
        item: ItemKind,
        quantity: u32,
        items: &Items,
        charm: PriceMultiplier,
        current_day: u32,
        bag: &mut Inventory,
        scrip: &mut Scrip,
    ) -> Result<(), TradeError> {
        let total = self.preview_sell(item, quantity, items, charm, bag, *scrip)?;
        let next_stock = self.stock_of(item) + quantity;
        assert!(
            bag.take_unloaded_first(item, quantity).is_some(),
            "preconditions guarantee bag removal succeeds"
        );
        self.stock.insert(item, next_stock);
        self.purse -= total;
        scrip.0 += total;
        self.restock_started_day.get_or_insert(current_day);
        Ok(())
    }

    pub(crate) fn is_restock_due(&self, day: u32) -> bool {
        self.restock_started_day
            .is_some_and(|started| day.saturating_sub(started) >= RESTOCK_DAYS)
    }

    pub(crate) fn restock_if_due(&mut self, day: u32) -> bool {
        if !self.is_restock_due(day) {
            return false;
        }
        self.stock = self.base_stock.clone();
        self.purse = self.base_purse;
        self.restock_started_day = None;
        true
    }

    /// Snapshot state after advancing the sleep clock to `next_day` without mutating `self`.
    pub(crate) fn saved_after_sleep(&self, next_day: u32) -> SavedMerchant {
        if self.is_restock_due(next_day) {
            SavedMerchant {
                stock: self.base_stock.clone(),
                purse: self.base_purse,
                restock_started_day: None,
            }
        } else {
            SavedMerchant {
                stock: self.stock.clone(),
                purse: self.purse,
                restock_started_day: self.restock_started_day,
            }
        }
    }

    pub(crate) fn apply_saved(&mut self, saved: &SavedMerchant) {
        self.stock = saved.stock.clone();
        self.purse = saved.purse;
        self.restock_started_day = saved.restock_started_day;
    }
}

/// Currently active merchant entity for the trading UI.
#[derive(Resource, Default)]
pub struct ActiveMerchant(pub Option<Entity>);

/// World flags tracking which merchant shops have been permanently unlocked.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct ShopUnlocks(BTreeSet<ShopId>);

impl ShopUnlocks {
    pub fn is_unlocked(&self, shop: ShopId) -> bool {
        self.0.contains(&shop)
    }

    pub fn unlock(&mut self, shop: ShopId) {
        self.0.insert(shop);
    }

    pub fn unlocked(&self) -> impl Iterator<Item = ShopId> + '_ {
        self.0.iter().copied()
    }

    pub(crate) fn replace(&mut self, unlocked: BTreeSet<ShopId>) {
        self.0 = unlocked;
    }
}

/// Request buying `quantity` units of `item` from `merchant`.
#[derive(Event)]
pub struct BuyFromMerchant {
    pub merchant: Entity,
    pub item: ItemKind,
    pub quantity: u32,
}

/// Request selling `quantity` units of `item` to `merchant`.
#[derive(Event)]
pub struct SellToMerchant {
    pub merchant: Entity,
    pub item: ItemKind,
    pub quantity: u32,
}

pub struct TradingPlugin;

impl Plugin for TradingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActiveMerchant>()
            .init_resource::<ShopUnlocks>()
            .add_observer(apply_buy)
            .add_observer(apply_sell);
    }
}

fn apply_buy(
    trigger: On<BuyFromMerchant>,
    items: Res<Items>,
    clock: Res<RespawnClock>,
    mut player: Query<
        (&mut Inventory, &mut Scrip, &PriceMultiplier),
        (With<Player>, Without<Dead>),
    >,
    mut merchants: Query<&mut Merchant, Without<Dead>>,
) {
    let Ok((mut bag, mut scrip, &charm)) = player.single_mut() else {
        return;
    };
    let Ok(mut merchant) = merchants.get_mut(trigger.merchant) else {
        return;
    };
    let _ = merchant.buy(
        trigger.item,
        trigger.quantity,
        &items,
        charm,
        clock.day(),
        &mut bag,
        &mut scrip,
    );
}

fn apply_sell(
    trigger: On<SellToMerchant>,
    items: Res<Items>,
    clock: Res<RespawnClock>,
    mut player: Query<
        (&mut Inventory, &mut Scrip, &PriceMultiplier),
        (With<Player>, Without<Dead>),
    >,
    mut merchants: Query<&mut Merchant, Without<Dead>>,
) {
    let Ok((mut bag, mut scrip, &charm)) = player.single_mut() else {
        return;
    };
    let Ok(mut merchant) = merchants.get_mut(trigger.merchant) else {
        return;
    };
    let _ = merchant.sell(
        trigger.item,
        trigger.quantity,
        &items,
        charm,
        clock.day(),
        &mut bag,
        &mut scrip,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_items;

    fn test_merchant() -> Merchant {
        Merchant::new(
            ShopId::new("test_merchant"),
            BTreeMap::from([
                (ItemKind::MethanePouch, 4),
                (ItemKind::Scrap, 6),
                (ItemKind::MethaneIce, 5),
            ]),
            200,
        )
    }

    #[test]
    fn charm_keeps_buy_prices_above_sell_prices() {
        let items = test_items();
        for rank in 1..=crate::attributes::MAX_RANK {
            let charm = PriceMultiplier::for_rank(rank);
            for base in [1, 100] {
                let buy = buy_price(base, charm);
                let sell = sell_price(base, charm);
                assert!(sell >= 1, "sell must be >= 1 at rank {rank}, base {base}");
                assert!(
                    buy > sell,
                    "buy ({buy}) must exceed sell ({sell}) at rank {rank}, base {base}"
                );
            }
            // Crafting ingredients + Mycelium sell value stay below finished pouch buy price.
            let pouch = item_prices(items, ItemKind::MethanePouch, charm).expect("tradable");
            let scrap = item_prices(items, ItemKind::Scrap, charm).expect("tradable");
            let ice = item_prices(items, ItemKind::MethaneIce, charm).expect("tradable");
            let mycelium = item_prices(items, ItemKind::Mycelium, charm).expect("tradable");
            assert!(
                pouch.buy > scrap.buy + ice.buy + mycelium.sell,
                "finished pouch must cost more than ingredients at rank {rank}"
            );
        }
    }

    #[test]
    fn every_gear_item_can_be_sold_and_bought_back_while_quest_items_stay_untradable() {
        let items = test_items();
        let charm = PriceMultiplier::default();

        for item in items.gear_ids() {
            let prices = item_prices(items, item, charm).expect("gear has a trade price");
            let mut merchant = Merchant::new(
                ShopId::new("gear_test_merchant"),
                BTreeMap::from([(item, 1)]),
                prices.sell + prices.buy,
            );
            let mut bag = Inventory::default();
            assert!(bag.add(item, 1, items));
            let mut scrip = Scrip(prices.buy);

            assert_eq!(
                merchant.sell(item, 1, items, charm, 0, &mut bag, &mut scrip),
                Ok(())
            );
            assert_eq!(
                merchant.buy(item, 1, items, charm, 0, &mut bag, &mut scrip),
                Ok(())
            );
            assert_eq!(bag.count(item), 1);
        }

        let merchant = test_merchant();
        assert_eq!(
            merchant.preview_sell(
                ItemKind::BeaconCore,
                1,
                items,
                charm,
                &Inventory::default(),
                Scrip(0),
            ),
            Err(TradeError::NotTradable)
        );
    }

    #[test]
    fn selling_ranged_weapons_preserves_loaded_copies_when_unloaded_copies_are_available() {
        let items = test_items();
        let item = ItemKind::ScatterPistol;
        let charm = PriceMultiplier::default();
        let prices = item_prices(items, item, charm).expect("ranged gear has a trade price");
        let mut merchant = Merchant::new(
            ShopId::new("loaded_weapon_test_merchant"),
            BTreeMap::new(),
            prices.sell,
        );
        let mut bag = Inventory::default();
        assert!(bag.deposit(item, 2, 1, items));
        let mut scrip = Scrip(0);

        assert_eq!(
            merchant.sell(item, 1, items, charm, 0, &mut bag, &mut scrip),
            Ok(())
        );
        assert_eq!(bag.count(item), 1);
        assert_eq!(bag.loaded_count(item), 1);
    }

    #[test]
    fn buying_individual_items_in_bulk_is_atomic() {
        let item = ItemKind::Shortsword;
        let items = test_items().with_test_base_value(item, 10);
        let charm = PriceMultiplier::default();
        let quantity = 2;
        let mut merchant = Merchant::new(
            ShopId::new("test_merchant"),
            BTreeMap::from([(item, quantity)]),
            0,
        );
        let cost = item_prices(&items, item, charm)
            .expect("tradable sword")
            .buy
            * u64::from(quantity);
        let mut scrip = Scrip(cost);
        let mut bag = Inventory::default();
        let mut full = bag.clone();
        full.next_key = u32::MAX - 1;
        let before = full.clone();
        assert_eq!(
            merchant.buy(item, quantity, &items, charm, 0, &mut full, &mut scrip),
            Err(TradeError::Overflow)
        );
        assert_eq!(full, before);
        assert_eq!(scrip, Scrip(cost));
        assert_eq!(merchant.stock_of(item), quantity);
        assert_eq!(merchant.purse(), 0);
        assert_eq!(merchant.restock_started_day(), None);

        assert_eq!(
            merchant.buy(item, quantity, &items, charm, 0, &mut bag, &mut scrip),
            Ok(())
        );
        assert_eq!(bag.count(item), quantity);
        assert_eq!(bag.entries().count(), 2);
        assert_eq!(scrip, Scrip(0));
        assert_eq!(merchant.stock_of(item), 0);
        assert_eq!(merchant.purse(), cost);
    }

    #[test]
    fn buy_and_sell_enforce_stock_scrip_bag_and_purse_atomically() {
        let items = test_items();
        let charm = PriceMultiplier::default();
        let pouch_prices = item_prices(items, ItemKind::MethanePouch, charm).expect("tradable");
        let meat_prices = item_prices(items, ItemKind::WormMeat, charm).expect("tradable");

        let mut merchant = test_merchant();
        let mut bag = Inventory::default();
        let mut scrip = Scrip(pouch_prices.buy * 2);

        // Buying within stock and scrip moves scrip to merchant purse and items to bag.
        assert_eq!(
            merchant.buy(
                ItemKind::MethanePouch,
                2,
                items,
                charm,
                0,
                &mut bag,
                &mut scrip
            ),
            Ok(())
        );
        assert_eq!(scrip.get(), 0);
        assert_eq!(merchant.purse(), 200 + pouch_prices.buy * 2);
        assert_eq!(merchant.stock_of(ItemKind::MethanePouch), 2);
        assert_eq!(bag.count(ItemKind::MethanePouch), 2);
        assert_eq!(merchant.restock_started_day(), Some(0));

        // Refused beyond player scrip.
        assert_eq!(
            merchant.buy(
                ItemKind::MethanePouch,
                1,
                items,
                charm,
                0,
                &mut bag,
                &mut scrip
            ),
            Err(TradeError::InsufficientScrip)
        );
        // Refused beyond merchant stock.
        scrip.0 = 10_000;
        assert_eq!(
            merchant.buy(
                ItemKind::MethanePouch,
                3,
                items,
                charm,
                0,
                &mut bag,
                &mut scrip
            ),
            Err(TradeError::InsufficientStock)
        );
        // Refused for non-tradable or zero quantity.
        assert_eq!(
            merchant.buy(
                ItemKind::MethanePouch,
                0,
                items,
                charm,
                0,
                &mut bag,
                &mut scrip
            ),
            Err(TradeError::ZeroQuantity)
        );
        assert_eq!(
            merchant.buy(ItemKind::Battery, 1, items, charm, 0, &mut bag, &mut scrip),
            Err(TradeError::NotTradable)
        );

        // Refused when player does not carry enough to sell.
        assert_eq!(
            merchant.sell(ItemKind::WormMeat, 1, items, charm, 0, &mut bag, &mut scrip),
            Err(TradeError::NotCarried)
        );

        // Selling carried loot transfers item to merchant stock and scrip from purse.
        assert!(bag.add(ItemKind::WormMeat, 3, items));
        let scrip_before = scrip.get();
        let purse_before = merchant.purse();
        assert_eq!(
            merchant.sell(ItemKind::WormMeat, 2, items, charm, 0, &mut bag, &mut scrip),
            Ok(())
        );
        assert_eq!(bag.count(ItemKind::WormMeat), 1);
        assert_eq!(merchant.stock_of(ItemKind::WormMeat), 2);
        assert_eq!(scrip.get(), scrip_before + meat_prices.sell * 2);
        assert_eq!(merchant.purse(), purse_before - meat_prices.sell * 2);

        // Selling non-tradable item is refused.
        assert!(bag.add(ItemKind::BeaconCore, 1, items));
        assert_eq!(
            merchant.sell(
                ItemKind::BeaconCore,
                1,
                items,
                charm,
                0,
                &mut bag,
                &mut scrip
            ),
            Err(TradeError::NotTradable)
        );
        assert_eq!(bag.count(ItemKind::BeaconCore), 1);

        // Merchant refuses purchase his purse cannot cover without mutating bag or scrip.
        let mut poor_merchant =
            Merchant::new(ShopId::new("poor"), BTreeMap::new(), meat_prices.sell - 1);
        let scrip_snapshot = scrip;
        assert_eq!(
            poor_merchant.sell(ItemKind::WormMeat, 1, items, charm, 0, &mut bag, &mut scrip),
            Err(TradeError::InsufficientPurse)
        );
        assert_eq!(bag.count(ItemKind::WormMeat), 1);
        assert_eq!(scrip, scrip_snapshot);
        assert_eq!(poor_merchant.purse(), meat_prices.sell - 1);
        assert_eq!(poor_merchant.stock_of(ItemKind::WormMeat), 0);
    }

    #[test]
    fn restock_fires_only_after_six_days_and_refreshes_stock_and_purse_together() {
        let items = test_items();
        let charm = PriceMultiplier::default();
        let mut merchant = test_merchant();
        let mut bag = Inventory::default();
        let mut scrip = Scrip(1_000);

        assert!(bag.add(ItemKind::WormMeat, 2, items));
        assert_eq!(
            merchant.buy(
                ItemKind::MethanePouch,
                4,
                items,
                charm,
                0,
                &mut bag,
                &mut scrip
            ),
            Ok(())
        );
        assert_eq!(
            merchant.sell(ItemKind::WormMeat, 2, items, charm, 2, &mut bag, &mut scrip),
            Ok(())
        );
        // Subsequent trade on day 2 must not push back the day-0 restock anchor.
        assert_eq!(merchant.restock_started_day(), Some(0));

        for day in 1..RESTOCK_DAYS {
            assert!(
                !merchant.restock_if_due(day),
                "must not restock on day {day}"
            );
            assert_eq!(merchant.stock_of(ItemKind::MethanePouch), 0);
            assert_eq!(merchant.stock_of(ItemKind::WormMeat), 2);
            assert_ne!(merchant.purse(), merchant.base_purse());
        }

        assert!(merchant.restock_if_due(RESTOCK_DAYS));
        assert_eq!(merchant.stock_of(ItemKind::MethanePouch), 4);
        assert_eq!(merchant.stock_of(ItemKind::Scrap), 6);
        assert_eq!(merchant.stock_of(ItemKind::MethaneIce), 5);
        assert_eq!(merchant.stock_of(ItemKind::WormMeat), 0);
        assert_eq!(merchant.purse(), merchant.base_purse());
        assert_eq!(merchant.restock_started_day(), None);
    }

    #[test]
    fn trade_observers_skip_dead_merchants_and_apply_valid_requests() {
        let mut app = App::new();
        app.insert_resource(test_items().clone())
            .init_resource::<RespawnClock>()
            .add_plugins(TradingPlugin);
        let player = app.world_mut().spawn((Player::default(), Scrip(500))).id();
        let merchant = app.world_mut().spawn(test_merchant()).id();
        app.finish();
        app.cleanup();

        app.world_mut().trigger(BuyFromMerchant {
            merchant,
            item: ItemKind::Scrap,
            quantity: 2,
        });
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .expect("player bag")
                .count(ItemKind::Scrap),
            2
        );
        assert_eq!(
            app.world()
                .get::<Scrip>(player)
                .expect("player scrip")
                .get(),
            500 - buy_price(10, PriceMultiplier::default()) * 2
        );

        app.world_mut().entity_mut(merchant).insert(Dead);
        let scrip_before = *app.world().get::<Scrip>(player).expect("player scrip");
        app.world_mut().trigger(SellToMerchant {
            merchant,
            item: ItemKind::Scrap,
            quantity: 1,
        });
        assert_eq!(
            *app.world().get::<Scrip>(player).expect("player scrip"),
            scrip_before
        );
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .expect("player bag")
                .count(ItemKind::Scrap),
            2
        );
    }
}
