# Placing content in the world

Edit the [world placement catalog](../../data/world/catalog.placement.ron).
Give a pickup or encounter a stable ID in its own namespace,
choose the Area and supply the world position in meters.
For example, a new entry in `pickups` can look like this:

```ron
(id: "ridge_supply", area: NivalisBasin, position: (-12.5, 2.0, 30.0),
 stack: (item: "battery", quantity: 1)),
```

Check ground clearance in the game.
Keep the ID when adjusting the position.
Guard posts use their Nivalis Basin home and share the encounter ID namespace.
No placement needs a Region label.

## Verification

Run `cargo run --locked -p plutonian-validate` for catalog checks.
