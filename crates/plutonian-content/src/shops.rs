use crate::{Catalog, Items, Pickup};
use serde::Deserialize;
use std::collections::BTreeSet;

crate::catalog_id!(
    /// A merchant shop's stable identity. Membership comes from the shop catalog.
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
}

/// Validated merchant shop definitions loaded from data/shops/catalog.shop.ron.
#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct Shops(Vec<ShopDefinition>);

impl Catalog for Shops {
    const PATH: &'static str = "data://shops/catalog.shop.ron";
    const EXTENSION: &'static str = "shop.ron";
}

impl Shops {
    pub fn validate(&self, items: &Items) -> Result<(), String> {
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

    pub fn require(&self, id: ShopId) -> Result<&ShopDefinition, String> {
        self.get(id)
            .ok_or_else(|| format!("unknown shop {}", id.key()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ItemKind, test_support::test_items};

    #[test]
    fn rejects_duplicate_shops_stock_and_unsellable_items() {
        let items = test_items();
        let cases = [
            (
                r#"[
                    (id: "alpha", purse: 50, stock: [(item: "scrap", quantity: 1)]),
                    (id: "alpha", purse: 75, stock: []),
                ]"#,
                "duplicate shop alpha",
            ),
            (
                r#"[
                    (id: "alpha", purse: 50, stock: [
                        (item: "scrap", quantity: 1),
                        (item: "scrap", quantity: 2),
                    ]),
                ]"#,
                "duplicate stock item scrap",
            ),
            (
                r#"[
                    (id: "alpha", purse: 50, stock: [(item: "cellar_key", quantity: 1)]),
                ]"#,
                "Invalid ordinary item stack cellar_key",
            ),
            (
                r#"[
                    (id: "alpha", purse: 50, stock: [(item: "battery", quantity: 1)]),
                ]"#,
                "battery has no trade value",
            ),
        ];
        for (ron, expected) in cases {
            let shops: Shops = ron::from_str(ron).expect("shop fixture parses");
            let error = shops.validate(items).expect_err("invalid shop fixture");
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn preserves_catalog_order_and_independent_shop_identity_and_stock() {
        let shops: Shops = ron::from_str(
            r#"[
                (id: "alpha", purse: 50, stock: [(item: "scrap", quantity: 2)]),
                (id: "beta", purse: 120, stock: [(item: "methane_ice", quantity: 4)]),
            ]"#,
        )
        .expect("shop fixture parses");
        shops
            .validate(test_items())
            .expect("shop fixture validates");
        let ids: Vec<_> = shops.ids().collect();
        assert_eq!(ids, [ShopId::new("alpha"), ShopId::new("beta")]);
        let alpha = shops.get(ids[0]).expect("first shop");
        let beta = shops.get(ids[1]).expect("second shop");
        assert_eq!(alpha.purse(), 50);
        assert_eq!(alpha.stock()[0].item, ItemKind::Scrap);
        assert_eq!(alpha.stock()[0].quantity, 2);
        assert_eq!(beta.purse(), 120);
        assert_eq!(beta.stock()[0].item, ItemKind::MethaneIce);
        assert_eq!(beta.stock()[0].quantity, 4);
    }
}
