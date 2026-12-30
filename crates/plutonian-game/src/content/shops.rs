use super::{ShopId, Shops};
use crate::trading::Merchant;
use std::collections::BTreeMap;

/// Materialize one independent runtime merchant from its authored baseline.
pub(crate) fn build_merchant(shops: &Shops, id: ShopId) -> Merchant {
    let shop = shops
        .get(id)
        .expect("shop IDs must be validated against the shop catalog");
    let stock: BTreeMap<_, _> = shop
        .stock()
        .iter()
        .map(|stack| (stack.item, stack.quantity))
        .collect();
    Merchant::new(id, stock, shop.purse())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::PriceMultiplier,
        content::ItemKind,
        inventory::Inventory,
        trading::{RESTOCK_DAYS, Scrip},
    };

    #[test]
    fn two_authored_merchants_keep_independent_restock_cycles() {
        let shops: Shops = ron::from_str(
            r#"[
                (id: "alpha", purse: 50, stock: [(item: "scrap", quantity: 2)]),
                (id: "beta", purse: 120, stock: [(item: "methane_ice", quantity: 4)]),
            ]"#,
        )
        .expect("shop fixture parses");
        let items = crate::content::test_items();
        shops.validate(items).expect("shop fixture validates");
        let alpha_id = ShopId::new("alpha");
        let beta_id = ShopId::new("beta");
        let mut alpha = build_merchant(&shops, alpha_id);
        let mut beta = build_merchant(&shops, beta_id);
        assert_eq!(alpha.id(), alpha_id);
        assert_eq!(beta.id(), beta_id);

        let mut inventory = Inventory::default();
        let mut scrip = Scrip(500);
        alpha
            .buy(
                ItemKind::Scrap,
                1,
                items,
                PriceMultiplier::default(),
                3,
                &mut inventory,
                &mut scrip,
            )
            .expect("alpha sells one scrap");
        assert_eq!(alpha.stock_of(ItemKind::Scrap), 1);
        assert_eq!(beta.stock_of(ItemKind::MethaneIce), 4);
        assert!(alpha.restock_if_due(3 + RESTOCK_DAYS));
        assert!(!beta.restock_if_due(3 + RESTOCK_DAYS));
        assert_eq!(alpha.stock_of(ItemKind::Scrap), 2);
        assert_eq!(beta.stock_of(ItemKind::MethaneIce), 4);
    }
}
