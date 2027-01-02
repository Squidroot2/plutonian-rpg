# Blender workflow

Blender 5.3 was used for the editable `.blend` sources in `art/`.
Runtime GLBs are checked in under `assets/models/`,
so Blender is not needed to play.
All scripts run in a background Blender process;
no live MCP connection is required.

## Exporting and rebuilding

`scripts/blender/assets.py` is the single entry point for exporting and procedural rebuilds.
Running it with no script arguments, or `-- --help`, prints usage and exits without writing files.
List every registered flag, builder status, and export name without opening a scene:

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/assets.py -- --list
```

Re-export **hand-edited `.blend` sources** without regenerating them (append any per-asset flag from `--list`, such as `--outpost` or `--shortsword`, to limit scope):

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/assets.py -- --export
```

Rebuild **all source art and exports from the procedural designs**, overwriting every editable `.blend` source and GLB:

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/assets.py -- --rebuild-all
```

Targeted maintenance commands on existing sources:

- `-- --ground` — repair foundation placement and matching collision transforms on the inclined ice shelf (4 cm overlap), then rebake scoured ice.
- `-- --build-sky` — rebake the sky panorama in `firmament.py` into the existing outpost and export it without touching authored terrain or collision.
- `-- --build-ice` — rebake scoured ice and `Ice tint` vertex colors into the existing outpost and Listening Flats after moving buildings, cliffs, waystones, or tracks by hand.
- `blender --background -noaudio art/outpost.blend --python scripts/blender/render_title.py` — refresh the title-screen render after editing outpost scenery.

After exporting, always run the headless asset checker from the repository root:

```sh
cargo run --locked -p plutonian-assets
```

To repeat the full `Asset validation` CI job locally, run each command separately from the repository root so each package builds with its own features:

```sh
cargo test --locked -p plutonian-asset-contracts
cargo test --locked -p plutonian-assets
cargo run --locked -p plutonian-assets
```

It validates GLB structure, Blender source coverage, embedded resources, collision companions, rig clips, and gear/pickup bounds against `data/items/catalog.item.ron`, `data/gear/catalog.gear.ron`, and the runtime registries.
The checker builds no gameplay or engine code and needs no desktop dependencies,
but it still needs the full source tree with Git LFS assets present
because it reads the editable `.blend` sources under `art/`, the shipped GLBs under `assets/models/`, the catalogs under `data/`, and the GLB literals under `crates/plutonian-asset-contracts/src`.
In CI the shipped asset check runs once in the `Asset validation` job,
while gameplay catalog validation, golden save round trips, and the save schema check run in the `Content and save validation` job;
see [verification](verification.md#command-cheatsheet) for the commands each job runs.
Put a declaration in `crates/plutonian-asset-contracts` when gameplay and the checker must agree on it (model paths, rig bones, clips, timing),
in `crates/plutonian-assets` when only the checker enforces it (authored solids, tolerances, export requirements with no gameplay counterpart),
and keep behavior that loads, spawns, or plays the asset in `crates/plutonian-game`.

## Authoring, rig, and collision conventions

- **Coordinates and materials**: one Blender unit equals one meter; author with Z up and the character facing `-Y` (glTF export converts to Bevy's Y-up, facing `+Z`).
  Keep scale applied, use Principled BSDF (base color, roughness, metallic, emission), and export animations as sampled actions.
- **Preserved names**: keep animation clip names unchanged unless updating Rust in the same change.
  Keep `Polar night` and `Charon` intact so the renderer exempts them from terrain fog,
  and keep waystone lamp, overlook marker, and door-light mesh origins intact because the game binds `PointLight`s at imported node origins.
  A dead waystone's lamp is `Dead waystone glass <ID>` in the working glass material, with a `Spent cell <ID>` beside it;
  the game darkens the glass, and `plutonian-assets` checks both names against the repairable IDs.
  The sky shader in [aurora_shimmer.wesl](../../assets/shaders/aurora_shimmer.wesl) repeats the curtain shape from `sky_map`, so update it alongside `firmament.py`.
- **Skinned rigs**: `-- --export --character` and `-- --export --worm` join skinned parts in memory after saving the editable source, keeping material batches low while preserving bone weights.
- **Creature helpers**: `scripts/blender/creature_helpers.py` holds shared rigging, action keying,
  loop-seam and grounding checks (`assert_loop_seam`, `assert_grounded`),
  and surface-snap placement helpers (`snap_to_surface`, `surface_frame`, `place_on_surface`)
  for seating eyes, cheeks, crystal tufts, or markings flush on a sculpted mesh normal.
- **Equipment and pickups**: store worn equipment in its attachment frame (`spine` for body armor, `head` for helmets, `spear_grip` / `musket_grip` / wrist sockets for weapons, matching holster sockets on `spine` for stowed gear).
  `--export` writes the bone-local `_worn.glb` and centers a base-origin pickup export from the same source.
  Recheck fit after changing the character rig.
- **Marking fits**: `marking_shoulder_band` and `marking_centre_stripe` hold one `Fit <item>` node per body item, plus `Fit bare`,
  draped by `markings.py` over the shipped garment sources.
  After adding or reshaping a body garment, add it in `background_armor.py`
  (its `BODY_GARMENTS`, derived from `BONES` there, drives both these fits and `build_check.py`)
  and rebuild with `-- --markings`;
  `plutonian-assets` fails when a body item has no fit.
  In a preview recipe, set `fit: "<item>"` on the marking's effect to match the garment staged with it.
- **Body builds**: `Broad` and `Slim` shape keys on `art/plutonian.blend` (presets in `scripts/blender/builds.py`) export as glTF morph targets mapped by `BodyBuild` in `crates/plutonian-content/src/appearance.rs`.
  Leave keys at zero, never animate them, and keep feet, hands, cuffs, and the head unshaped.
  After editing a build or body armor, verify landmarks and armor clearance read-only:

  ```sh
  blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/build_check.py
  ```

- **Collision and grounding**: keep visible environment edits aligned with their `*_collision.blend` companions; `--export` does not regenerate collision from edited visual sources.
  Add collision meshes for solid additions (including `Waystone` pillar bodies; `-- --pillars` adds missing pillar bodies without touching other collision meshes).
  Check foundation contact and visual/collision alignment read-only with:

  ```sh
  blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/grounding.py
  ```

- **Scoured ice**: `firmament.py` bakes base color, normal, and gloss maps plus `Ice tint` vertex colors (cut into 2 m planar cells so collision is unaffected).
  At runtime, [relief.rs](../../crates/plutonian-game/src/world/relief.rs) generates mipmaps for normal-mapped materials.

## Polar environment maps

After exporting a changed sky, rebake the diffuse and specular environment cubes from the repository root with full Git LFS assets present, and commit both files under [assets/lighting](../../assets/lighting):

```sh
python -m pip install numpy==2.5.5 pillow==13.0.0
python scripts/polar_light.py
```

[polar_light.py](../../scripts/polar_light.py) reads the embedded Polar night PNG from `outpost.glb`, computes cosine-weighted diffuse irradiance and GGX-filtered specular mips (sRGB RGBA8 faces in `+X, -X, +Y, -Y, +Z, -Z` order), and writes byte streams embedded at compile time by [sky.rs](../../crates/plutonian-game/src/world/sky.rs).
Rebuild the game to pick up a new bake.

## Adding a named Plutonian

A new person needs no new art:

1. Add a `data/npcs/catalog.npc.ron` entry with a new `id` key and `name`, combining existing `scale`, `build`, `growth`, `marking`, and `tints` values (omit fields for neutral defaults; prefer a cue a helmet cannot hide if they wear one).
   Choose `flight`, `interrupt_dialogue`, `protection` and `hit_quest_action` in the same entry; see [hit behaviors](../design/content-authoring.md#hit-behaviors-in-the-npc-catalog).
   No Rust edit is needed for the identity.
2. Add a speaker profile under the same key in `data/dialogue/catalog.dialogue.ron`.
3. Run the [recognition review](verification.md#recognition-review) to stage every catalogued person and compare against their nearest lookalike.

## Staging and clearance checks

Use `scripts/blender/stage_check.py` to stage an actor `.blend` against a target `.blend` read-only and measure deformed-mesh clearance (`BVHTree`), foot grounding, collider clearance, bone stretch, and start/end pose drift before judging by eye.
Pass `-- --help` for the full flag reference (`--stance`, `--facing`, `--collider`, `--clearance`, `--rotate-target`, `--fail-on-penetration`, `--render`):

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/stage_check.py -- --help
```

`--render` produces neutral Eevee diagnostic views only;
use `plutonian-art-preview` below for review under real game lighting.

## In-engine equipment previews

Use `plutonian-art-preview` to capture equipment, actor poses, rack mounts, ground pickups, or standalone interiors under real outpost/game lighting directly from GLBs (no catalog or gameplay wiring required):

```sh
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/musket.ron drawn
```

The command opens a window, writes `plutonian-art-<shot>.png` to the system temp directory (or an optional output path), and exits.
If your display requires software Vulkan, prefix the command with the `xvfb-run` environment from [desktop smoke setups](verification.md#desktop-smoke-setups).
Browse existing recipes under `docs/contributing/previews/` (`musket.ron`, `scatter-pistol.ron`, `carapace-shield.ron`, `body-builds.ron`, `pet-vellik.ron`, `worm-nest-interior.ron`, and background gear/armor recipes) for `Socket`, `Actor`, `Rack`, `Ground`, `Interior`, `overlay`, `effects`, and `companions` examples.

### Batch capture, turnarounds, filmstrips, concept comparisons, and lighting

All multi-frame and multi-shot modes run in a single renderer boot:

```sh
# Capture multiple shots into a contact sheet (or pass --all, and optional --columns N)
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/sawjaw.ron roost flight bite death --sheet /tmp/sawjaw-sheet.png

# Capture multiple shots as separate files in one boot
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/ice-worm.ron --all --out-dir /tmp/ice-worm

# Capture a 2x2 turnaround (front, front 3/4, side, back)
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/sawjaw.ron flight --turnaround /tmp/sawjaw-turnaround.png

# Sample N evenly spaced animation frames into a horizontal filmstrip
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/ice-worm.ron bite --filmstrip 6 /tmp/ice-worm-bite-strip.png

# Composite concept art beside any render (--compare uses the recipe's `concept` field; --ref overrides with any PNG)
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/sawjaw.ron flight --turnaround --compare /tmp/sawjaw-compare.png

# Override lighting preset (`outpost`, `surface_trail`, `high_ice`, `fractured_ice`, `cavern`, `hushcap_caverns`, `worm_nest`, `neutral_studio`)
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/sawjaw.ron flight --lighting neutral_studio /tmp/sawjaw-studio.png
```

Recipes can also declare a top-level `concept: "art/concepts/<sheet>.png"`,
and shots can set `lighting: HighIce` (or any other preset) and `filmstrip: (frames: 6, start_frame: 0, end_frame: 24)`.

## In-engine creature previews

Creature recipes in `docs/contributing/previews/` (`ice-worm.ron`, `relay-roach.ron`, `charger-roach.ron`, `spitter-roach.ron`, `gullet-moth.ron`, `centiworm.ron`, `broodmother.ron`, `sawjaw.ron`) use `mount: Creature` to stage a standalone GLB in the Outpost courtyard at a named clip and zero-based 24 fps frame:

```sh
cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/ice-worm.ron bite
```

To preview an edited export, copy a recipe and point `model` at the GLB's path,
adjusting optional `framing` (`origin_height_m`, `target_height_m`, `distance_m`, `azimuth_degrees`, `elevation_degrees`, `fov_degrees`) as needed.
`azimuth_degrees` orbits around `+Y` from the creature's `+Z` front (`0.0` is direct face-on, `-45.0` is front 3/4, `-90.0` is side profile, `180.0` is back).
