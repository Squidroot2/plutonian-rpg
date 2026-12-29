use super::{Catalog, Items};
use crate::{inventory::Pickup, trading::Merchant};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

super::ids::catalog_id!(
    /// A merchant shop's stable identity. Membership comes from the shop
    /// catalog; there are no hardcoded shop booleans or registration lists.
    ShopId
);

/// Authored inventory and purse for one merchant shop.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShopDefinition {
    id: ShopId,
    purse: u64,
    #[serde(default)]
    stock: Vec<Pickup>,
}

impl ShopDefinition {
    pub const fn id(&self) -> ShopId {
        self.id
    }

    pub const fn purse(&self) -> u64 {
        self.purse
    }

    pub fn stock(&self) -> &[Pickup] {
        &self.stock
    }

    fn validate(&self, items: &Items) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for &stack in &self.stock {
            if !seen.insert(stack.item) {
                return Err(format!("duplicate stock item {}", stack.item));
            }
            items.validate_stack(stack)?;
            if items[stack.item].base_value().is_none() {
                return Err(format!(
                    "field stock item {} has no trade value",
                    stack.item
                ));
            }
        }
        Ok(())
    }

    fn build_merchant(&self) -> Merchant {
        let stock: BTreeMap<_, _> = self
            .stock
            .iter()
            .map(|stack| (stack.item, stack.quantity))
            .collect();
        Merchant::new(self.id, stock, self.purse)
    }
}

/// Validated merchant shop definitions loaded from `data/shops/catalog.shop.ron`.
#[derive(Asset, TypePath, Resource, Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct Shops(Vec<ShopDefinition>);

impl Catalog for Shops {
    const PATH: &'static str = "data://shops/catalog.shop.ron";
    const EXTENSION: &'static str = "shop.ron";
}

impl Shops {
    pub(crate) fn validate(&self, items: &Items) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for shop in &self.0 {
            let key = shop.id.key();
            if !seen.insert(shop.id) {
                return Err(format!("{}: duplicate shop {key}", Self::PATH));
            }
            shop.validate(items)
                .map_err(|error| format!("{} entry {key}: {error}", Self::PATH))?;
        }
        Ok(())
    }

    /// Every authored shop identity, in catalog order.
    pub fn ids(&self) -> impl Iterator<Item = ShopId> + '_ {
        self.0.iter().map(|shop| shop.id)
    }

    pub fn get(&self, id: ShopId) -> Option<&ShopDefinition> {
        self.0.iter().find(|shop| shop.id == id)
    }

    pub fn contains(&self, id: ShopId) -> bool {
        self.get(id).is_some()
    }

    pub(crate) fn require(&self, id: ShopId) -> Result<&ShopDefinition, String> {
        self.get(id)
            .ok_or_else(|| format!("unknown shop {}", id.key()))
    }

    /// Build a fresh [`Merchant`] component with this shop's baseline stock and purse.
    pub fn merchant(&self, id: ShopId) -> Merchant {
        self.get(id)
            .expect("shop IDs must be validated against the shop catalog")
            .build_merchant()
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_shops() -> &'static Shops {
    static SHOPS: std::sync::OnceLock<Shops> = std::sync::OnceLock::new();
    SHOPS.get_or_init(|| {
        let shops: Shops = ron::from_str(include_str!("../../../../data/shops/catalog.shop.ron"))
            .expect("shipped shop catalog parses");
        shops
            .validate(super::test_items())
            .expect("shipped shop catalog validates");
        shops
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{ItemKind, test_items};

    #[test]
    fn shop_catalog_rejects_duplicates_and_invalid_stock() {
        let items = test_items();
        let duplicate: Shops = ron::from_str(
            r#"[
                (id: "alpha", purse: 50, stock: [(item: "scrap", quantity: 1)]),
                (id: "alpha", purse: 75, stock: []),
            ]"#,
        )
        .expect("duplicate shops parse");
        let error = duplicate
            .validate(items)
            .expect_err("duplicate shop IDs must fail");
        assert!(error.contains("duplicate shop alpha"), "{error}");

        let duplicate_item: Shops = ron::from_str(
            r#"[
                (id: "alpha", purse: 50, stock: [
                    (item: "scrap", quantity: 1),
                    (item: "scrap", quantity: 2),
                ]),
            ]"#,
        )
        .expect("duplicate item parses");
        let error = duplicate_item
            .validate(items)
            .expect_err("duplicate stock items must fail");
        assert!(
            error.contains("alpha") && error.contains("duplicate stock item scrap"),
            "{error}"
        );

        let unique: Shops = ron::from_str(
            r#"[
                (id: "alpha", purse: 50, stock: [(item: "cellar_key", quantity: 1)]),
            ]"#,
        )
        .expect("unique item stock parses");
        let error = unique
            .validate(items)
            .expect_err("unique items must not ride in ordinary stacks");
        assert!(
            error.contains("Invalid ordinary item stack cellar_key"),
            "{error}"
        );

        let untradable: Shops = ron::from_str(
            r#"[
                (id: "alpha", purse: 50, stock: [(item: "battery", quantity: 1)]),
            ]"#,
        )
        .expect("non-tradable stock parses");
        let error = untradable
            .validate(items)
            .expect_err("non-tradable stock must fail");
        assert!(
            error.contains("alpha") && error.contains("battery") && error.contains("trade value"),
            "{error}"
        );
    }

    #[test]
    fn reversing_shop_order_preserves_lookup_and_merchants() {
        let items = test_items();
        let forward: Shops = ron::from_str(
            r#"[
                (id: "alpha", purse: 50, stock: [(item: "scrap", quantity: 2)]),
                (id: "beta", purse: 120, stock: [(item: "methane_ice", quantity: 4)]),
            ]"#,
        )
        .expect("forward shops parse");
        let reversed: Shops = ron::from_str(
            r#"[
                (id: "beta", purse: 120, stock: [(item: "methane_ice", quantity: 4)]),
                (id: "alpha", purse: 50, stock: [(item: "scrap", quantity: 2)]),
            ]"#,
        )
        .expect("reversed shops parse");
        forward.validate(items).expect("forward validates");
        reversed.validate(items).expect("reversed validates");
        assert_eq!(
            forward.merchant(ShopId::new("alpha")),
            reversed.merchant(ShopId::new("alpha"))
        );
        assert_eq!(
            forward.merchant(ShopId::new("beta")),
            reversed.merchant(ShopId::new("beta"))
        );
        assert_eq!(
            forward
                .merchant(ShopId::new("alpha"))
                .stock_of(ItemKind::Scrap),
            2
        );
    }
}
