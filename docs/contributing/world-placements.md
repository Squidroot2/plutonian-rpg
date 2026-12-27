# Placing content without Cell IDs

Edit the [world placement catalog](../../data/world/catalog.placement.ron).
Give a pickup or encounter a stable ID in its own namespace,
choose the Area and supply the world position in meters.
For example, a new entry in `pickups` can look like this:

```ron
(id: "ridge_supply", area: Surface, position: (-12.5, 2.0, 30.0),
 stack: (item: "battery", quantity: 1)),
```

Check ground clearance in the game.
Keep the ID when adjusting the position.
Guard posts use their Surface home and share the encounter ID namespace.
No placement needs a Region label or a Cell coordinate.

## Terrain pairs

The outpost and South Basin each have one [SurfaceScene](../../crates/plutonian-game/src/content/placements.rs)
shared by their visual and collision roots and descendants.
Omit a scene from `scene_bounds` to keep it for the Area lifetime.
For a bounded scene, add one entry using the scene key and a conservative world-space XZ rectangle.
Include all visual overhangs and collision geometry.
Both minima must be strictly below the corresponding maxima.
The rectangle includes its upper edges, so a neighboring Cell touching that edge can retain the scene.
Overlapping scenes retain separate owners.

For another terrain pair, register the model paths and tag both spawned roots with its scene key.
These pairs currently spawn at the Surface origin.
Account for any new root transform in the asset bounds check before supporting other origins.
Unmodeled fixtures continue to use ordinary Area ownership.

## Verification

Run `cargo run --locked -p plutonian-validate` for catalog checks
and `cargo run --locked -p plutonian-assets` to check the bounds against both GLBs.
The [manifest](../../crates/plutonian-game/src/world/cells.rs) describes authored spawn positions,
including placements currently collected or defeated.
Its coverage is independent of live movement and save eligibility.
The game still builds the whole Area.
See [Cells](../design/cells.md) for the planned streaming lifecycle.
