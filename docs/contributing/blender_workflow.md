# Blender workflow

Pass `-- --relay` to the asset command to regenerate the Old Relay source and collision files.
The paired GLBs are `old_relay` and `old_relay_collision`.

Pass `-- --worm` to the asset command to regenerate the ice worm source and its four animation clips.
Pass `-- --roach` to regenerate the relay roach source and animations.
Pass `-- --charger-roach` to regenerate the Bellows Charger roach source and its five animation clips.
Pass `-- --spitter-roach` to regenerate the Fan Spitter roach source and its five animation clips.
Pass `-- --hushcap` to regenerate the Hushcap and Mycelium sources and exports.
Pass `-- --gullet-moth` to regenerate the Gullet Moth source and its four animation clips.
Pass `-- --centiworm` to regenerate the Centiworm and Centiworm chitin sources and exports.
Pass `-- --broodmother` to regenerate the Broodmother source and its four animation clips.
Pass `-- --sawjaw` to regenerate the Sawjaw source and its five animation clips.
Use `-- --export --charger-roach`, `-- --export --spitter-roach`, `-- --export --hushcap`, `-- --export --gullet-moth`, `-- --export --centiworm`, `-- --export --broodmother`, `-- --export --sawjaw`, or `-- --export --relay` after editing those Blender sources by hand.
Pass `-- --south-basin` to regenerate the basin and cave sources and exports.
Use `-- --export --south-basin` to re-export their edited Blender sources.
Pass `-- --worm-nest-interior` to regenerate the underground Worm Nest interior source and collision files.
Use `-- --export --worm-nest-interior` to re-export their edited Blender sources.
Pass `-- --inn-cellar` to regenerate the Crossing Inn cellar source and collision files.
Use `-- --export --inn-cellar` to re-export their edited Blender sources.
Use `-- --build-worm-nest` to regenerate the surface Worm Nest cove, descent burrow, and mounds in `outpost` and `outpost_collision`.
Use `-- --build-training-ground` to regenerate the watch training ground escarpment moves and fixtures behind the Barracks in `outpost` and `outpost_collision`.
Use `-- --build-crossing` to generate the Listening Flats, the moving gate, the vellik, and the crossing wagon.
Use `-- --listening-flats` to rebuild only the Flats terrain, crossing inn, and their collision pair.
Use `-- --export --listening-flats` to re-export those two sources.
Use `-- --export --crossing` to re-export their edited Blender sources.
Use `-- --build-wagon` to regenerate just the crossing wagon.
Use `-- --export --wagon` to re-export its edited Blender source.

The outpost and Listening Flats builders make their collision scenes before adding the visual finishes.
The generators in [firmament.py](../../scripts/blender/firmament.py) use Blender’s bundled NumPy to bake the panorama, Charon, wind-scoured ice and layered cliff materials.
The shader in [aurora_shimmer.wesl](../../assets/shaders/aurora_shimmer.wesl) repeats the curtain shape from `sky_map` to brighten it in place,
so change the two together.
These images are packed into the Blender source and embedded in the GLB.
Keep the object names `Polar night` and `Charon` intact so the renderer can exempt them from terrain fog.

Use `-- --export --character` or `-- --export --worm` to export the respective rig.
The exporter joins their skinned parts in memory after the editable source is saved.
This lets plates that share a material render as one primitive while retaining the individual bone weights.
The worm’s jaws and inner glow stay separate for the attack and death effects.
Use the in-engine previews below to check a moving pose after changing either rig.

Use `-- --build-sky` to rebake just the panorama into the existing outpost and export it.
This preserves the authored terrain, sky mesh, Charon and collision scene.
Keep the names and mesh origins of the waystone lamps, overlook markers and door lights intact.
The game places their light at the imported node origin,
including Blender’s numbered copies.

Use `-- --build-ice` to rebake the scoured ice into the existing outpost and Listening Flats.
This preserves the authored terrain, objects and collision scenes.
Run it after moving a building, cliff, waystone or wagon track by hand,
because the bake traces them to place sheltered frost and worn routes.
The commands that regenerate parts of the outpost, including `--ground`, rebake its ice themselves.
See [Scoured ice](#scoured-ice) for the maps it writes.

The title screen uses a render of the outpost.
To refresh it after editing the scenery, run `blender --background -noaudio art/outpost.blend --python scripts/blender/render_title.py`.

Blender 5.3 was used for the included editable sources in `art/`.
Runtime exports are checked in under `assets/models/`, so Blender is not needed to play.

| Source / export | Purpose |
| --- | --- |
| `plutonian` | Shared skinned character with locomotion, melee and ranged weapon actions, and `PlutonianDeath` |
| `outpost` | Ice shelf, furnished village huts, waystones, cavern, beacon tower, perimeter cliffs and gate, distant sky details |
| `outpost_collision` | Simplified static geometry, hidden at runtime |
| `core` | Collectible beacon power core |
| `battery`, `scrap`, `methane_pouch` | Ground-based material pickups |
| `power_manual` | Shared pickup model for Power manuals |
| `large_boulder`, `practice_dummy` | Carrying-limit test pickup and weapon practice target |
| `ice_worm`, `relay_roach` | Animated enemies with idle, crawl, bite, and death clips |
| `charger_roach` | Bellows Charger roach variant with three overlapping armour plates and idle, crawl, charge, recovery, and belly-up death clips |
| `spitter_roach` | Fan Spitter roach variant with a folding luminous frill and idle, crawl, spit, recovery, and belly-up death clips |
| `hushcap` | Rooted enemy with idle, spit, and collapse clips |
| `gullet_moth` | Flying Worm Nest ice-worm caste with hover, flight, swoop-attack, and grounded death clips |
| `centiworm` | Many-legged Worm Nest ambush caste with idle, skitter, attack, and grounded death clips |
| `broodmother` | Giant Worm Nest queen with idle, shift, rear-and-slam attack, and collapse death clips |
| `sawjaw` | Ceiling-roosting beetle-bat with roost, release, flight, swoop-bite attack, and grounded death clips |
| `old_relay`, `old_relay_collision` | Old Relay scenery and its hidden collision geometry |
| `south_basin`, `south_basin_collision` | South Basin and Hushcap Caverns scenery and collision geometry |
| `worm_nest_interior`, `worm_nest_interior_collision` | Four-stage underground Worm Nest interior scenery and its hidden collision geometry |
| `inn_cellar`, `inn_cellar_collision` | Alien Crossing Inn cellar scenery and its hidden collision geometry |
| `listening_flats`, `listening_flats_collision` | Crossing road, valley, and perimeter collision |
| `nivalis_gate`, `vellik`, `crossing_wagon` | Moving gate leaf and caravan models |
| `worm_meat`, `roach_meat`, `mycelium`, `centiworm_chitin`, `gullet_membrane` | Corpse loot pickup models |
| `tuber_plant` | South Basin tuber plant gatherable, used as the Tuber pickup model |
| `field_armor`, `reinforced_armor`, `field_helmet`, `reinforced_helmet` | Equipment sources, each exporting pickup and `_worn` GLBs |
| `field_spear`, `trident` | Weapons sharing the spear animations, each exporting pickup and `_worn` GLBs |
| `hushcap_staff` | Cut cavern stalk with a flat pickup and a two-handed `_worn` export |
| `shortsword` | One-handed weapon with pickup and `_worn` GLBs for either hand |
| `methane_musket` | Barracks two-handed weapon with pickup and `_worn` GLBs |
| `methane_slug`, `methane_muzzle_flash` | Musket projectile and animated ignition/exhaust |
| `scatter_pistol`, `scatter_shard` | Mirrored one-handed weapon with pickup and `_worn` GLBs, plus its instanced crystal projectile |
| `carapace_shield` | Hushcap crown offcut with a base-origin pickup and a shared hand/back `_worn` GLB |
| `dagger`, `longsword`, `pickaxe` | One-handed background weapons sharing the sword grip and clips, each exporting pickup and `_worn` GLBs |
| `halberd` | Guard polearm sharing the spear grip and clips, with a flat pickup and `_worn` GLB |
| `heavy_shield`, `light_shield` | Background shields sharing the blocking clips and `shield_holster` back mount, each exporting pickup and `_worn` GLBs |
| `heavy_armor`, `heavy_helmet`, `mining_gear`, `miner_helmet`, `guard_armor`, `guard_helmet`, `common_clothes`, `explorer_hat`, `robes`, `fine_clothes` | Background weight-class armor and headgear sources mounted on `spine` or `head`, each exporting pickup and `_worn` GLBs |
| `growth_low_cluster`, `growth_swept_fan`, `growth_tall_crest`, `growth_split_crown`, `growth_asymmetric_ridge`, `growth_narrow_fan`, `growth_broad_fan` | Reusable crystalline head growths authored in the `head` bone rest frame with tintable facets |
| `marking_shoulder_band`, `marking_centre_stripe`, `marking_high_collar`, `marking_torso_wrap` | Reusable body markings authored in the `spine` bone rest frame with a tintable surface |
| `heal_glow` | Animated bio-phosphor aura for Heal completion |
| `crystal_bolt`, `crystal_bolt_flash` | Crystal Bolt projectile and animated hand-release flash |

To re-export **your edited `.blend` sources** without regenerating them:

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/assets.py -- --export
```

Run the headless validator after exporting.

```sh
cargo run --locked -p plutonian-assets
```

Append `--outpost` to export just the outpost and its collision scene.
Append `--shortsword` to export just the player rig and the two shortsword models.

Use `-- --build-perimeter` to regenerate the cliffs, walls, and gate frame in the existing outpost and outpost_collision sources and exports.
After hand-editing the perimeter, use `-- --export --outpost` to export both sources.
See [Nivalis perimeter](../design/nivalis-perimeter.md) for the design and collision details.

Use `-- --build-village` to regenerate the resident huts in both existing outpost sources and exports.
Hut footprints, entrance directions, furnishings, and cot counts are defined in `scripts/blender/village.py`.
Run `cargo test --locked headless::crossing` after moving an entrance,
since that also changes the walking route.

Keep personal effects on the rear cabinets and repairs on the inspection bench.
The Crossing Inn uses the common table and bench for travel gear,
and the Old Relay carries a broken conduit above the maintenance switch.
These visual details share the existing furniture and wall footprints.
Compare the [village interiors](../images/daily-use-rooms.jpg)
and [approaches and common room](../images/daily-use-routes.jpg) under game lighting.
The [Blender views](../images/daily-use-details.jpg) show the exported geometry without the player in front.
Each pair shows the original scene on the left and the dressed scene on the right.

To rebuild only the procedural outpost and its collision scene, including their editable `.blend` sources and GLB exports:

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/assets.py -- --build-outpost
```

To **rebuild all source art and exports from the procedural designs**, overwriting the editable `.blend` sources and every GLB export, pass `-- --rebuild-all` as the only script argument:

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/assets.py -- --rebuild-all
```

Running the asset command with no script arguments, or with `-- --help`, prints usage and exits without opening a scene or writing any files.

To regenerate only the three material models without replacing existing world or character art, pass `-- --items` to the asset command.
This overwrites the material sources and exports.
Pickup models use a base origin at zero height; material models use a 0.62 m square placement footprint and 0.6 m height.
The validator reads per-item pickup dimensions from `data/items/catalog.item.ron`.
It checks the equipment and small loot exports against those dimensions.

Pass `-- --meat` to regenerate the two meat pickup models.

Pass `-- --tuber` to regenerate the tuber plant source and export.
Use `-- --export --tuber` to re-export its edited Blender source.

Pass `-- --power-manual` to regenerate the shared Power manual source and export.

Pass `-- --locomotion` to regenerate the player's backpedal, strafe, and diagonal actions in `art/plutonian.blend` and re-export `assets/models/plutonian.glb`.

Pass `-- --list` to print the registered asset flags, builder status, and export names without building or opening a Blender scene.
An unrecognized asset flag exits with an error naming that flag instead of building anything.

To regenerate only equipment, pass `-- --equipment`.
This overwrites equipment sources and exports while preserving character and map art.
Each equipment `.blend` stores geometry in its attachment frame.
Armor uses `spine`, helmets use `head`, polearms use `spear_grip`, and one-handed weapons use matching wrist sockets.
The generator derives these frames from the exported character rig. `--export` produces the bone-local `_worn.glb` and automatically centers a second, base-origin pickup export from the same source geometry.
Recheck fit after changing the character rig.
Keep worn sources in their attachment frame.

Pass `-- --spear` to regenerate the field spear, trident, practice dummy, and the character's spear carry and `SpearThrust` actions.
Both weapons attach to `spear_grip` on the spine and use the same two grip points.
When holstered, field spear, trident, and halberd attach to the authored `polearm_holster` child of `spine`.
The spear pose generator bends the upper arm and forearm around each elbow, with blended weights at the joint.
Export the pickups flat on the ground using the same sources, and keep the action's contact at frame 6 and recovery at frame 16 (24 fps).

Pass `-- --shortsword` to regenerate the shortsword source, wrist sockets, and sword carry and slash actions.
The slashes contact at frame 5 and recover at frame 12 (24 fps).
Shortsword, dagger, longsword, and pickaxe use the authored `right_hip_holster` and `left_hip_holster` children of `spine` at the rear hips,
rolled behind the torso clear of the swinging arms when holstered.
Scatter pistols use their separate `pistol_holster_right` and `pistol_holster_left` children of `spine` at the rear hips,
tucked behind the torso clear of the swinging arms.

Pass `-- --hushcap-staff` to rebuild the staff and its actions on the existing rig,
or `-- --export --hushcap-staff` to re-export the edited sources.
Mount `hushcap_staff_worn` on `spear_grip` while drawn and `staff_holster` while holstered.
The eleven `Staff` locomotion clips use the same suffixes and durations as the `Spear` family.
`StaffSweep` starts in the drawn carry,
winds up at frame 4,
crosses straight ahead at contact frame 8,
follows through at frame 11,
and recovers at frame 20 (zero-based, 24 fps).
The [staff preview recipe](previews/hushcap-staff.ron) reproduces the
[drawn and swing poses](../design/images/hushcap-staff-poses.jpg) in outpost lighting.

Pass `-- --musket` to regenerate the musket actions on the existing character rig,
the musket equipment source, and the slug and flash sources.
Use `-- --export --musket` to re-export the edited sources.
Frame numbers below are zero-based at 24 fps.

| Action on `plutonian` | Frames | Art contract |
| --- | ---: | --- |
| `MusketIdle` | 0–48 (2 s) | Seamless drawn, low-ready hold with both hands on their grips. |
| `MusketAim` | 0–24 (1 s) | Seamless shouldered aim with the bore level. |
| `MusketFire` | 0–12 (0.5 s) | Shot and ignition at frame 1, peak recoil at frame 3, back to aim at frame 12. |
| `MusketReload` | 0–60 (2.5 s) | Left hand fetches the pouch at frame 20, seats it at frame 39, presses the breech at frame 44, returns to the fore-end at frame 54, and completes at frame 60. |

The musket attaches to `musket_grip` when drawn and `musket_holster` when slung across the back.
Both sockets follow `spine`.
At runtime the musket actions control both arms and the grip socket,
while the locomotion clip moves the rest of the rig.
The worn export uses the trigger grip as its origin and `+Z` downrange,
so it also fits the existing upright rack mount.
The flat pickup fits a `0.22 × 0.38 × 1.46 m` (X, Y, Z) clearance.
Spawn the shot and effect at the worn model's `MusketMuzzle` node
(`0, 0.165, 1.06 m` relative to the grip in glTF/Bevy coordinates).
The slug points along `+Z`;
its tapered wake is part of the model so the silhouette reads at the design's 60 m/s speed.
Play `MethaneMuzzleFlash` once, starting at the shot:
teal-blue ignition peaks at frame 1 and is gone by frame 2;
the cold exhaust expands, rises, and dissipates by frame 10 (0.417 s).

See the [pose comparisons](../design/images/musket-poses.jpg)
and [rack and shot comparisons](../design/images/musket-rack-and-shot.jpg).

Pass `-- --scatter-pistol` to regenerate the pistol actions on the existing character rig,
the pistol equipment source, and the crystal shard.
Use `-- --export --scatter-pistol` to re-export the edited sources.
Frame numbers are zero-based at 24 fps.

| Action on `plutonian` | Frames | Art contract |
| --- | ---: | --- |
| `PistolIdle` | 0–48 (2 s) | Seamless low-ready hold authored on both arms; mask to equipped wrists. |
| `PistolMainAim`, `PistolOffAim` | 0–24 (1 s) | Seamless supported two-handed aim hold with the bore level. |
| `PistolMainFire`, `PistolOffFire` | 0–12 (0.5 s) | Supported two-handed hold at discharge and ignition (frame 1), peak recoil (frame 3), and recovery (frame 12); support arm masked out for hip fire. |
| `PistolMainReload`, `PistolOffReload` | 0–36 (1.5 s) | Same-hand pouch contact at frame 15, seat at frame 20, latch check at frame 24, back to low-ready at frame 36, with deliberate support-arm motion while aiming. |

`Main` animates the right firing arm (with the left arm supporting)
and `Off` animates the left firing arm (with the right arm supporting).
At runtime,
the aim hold and aimed fire or reload states own both arms,
keeping the support hand on the weapon through the aimed shot
and deliberately posed through an aimed reload.
Hip fire,
unaimed reloads,
dual wields,
and pistol-plus-melee mask the action to the firing hand's upper arm, forearm, and wrist,
so the locomotion clip continues to drive any free arm
and the other hand can hold or animate independently.
Releasing aim mid-shot or mid-reload returns the support arm to locomotion immediately.
The reload indexes at the holster-side hip without needing the other hand,
and the design only permits the aim hold when wielding one weapon.

Mount `scatter_pistol_worn` on `sword_grip_right` or `sword_grip_left` while drawn,
and on `pistol_holster_right` or `pistol_holster_left` while holstered.
The same worn model serves both hands and the upright rack mount without a negative scale.
The flat pickup fits a `0.36 × 0.22 × 0.54 m` (X, Y, Z) clearance.
Spawn each `scatter_shard` from `PistolMuzzle`
(`0, 0.145, 0.438 m` from the wrist in glTF/Bevy coordinates)
and orient its `+Z` along its flight direction.
At discharge, reuse `methane_muzzle_flash` and its `MethaneMuzzleFlash` clip at uniform scale `0.55`
for a shorter flash and smaller exhaust puff.

See the [pose comparisons](../design/images/scatter-pistol-poses.jpg),
the [two-handed aim comparisons](../design/images/scatter-pistol-two-handed-aim.jpg),
and [dual-wield, rack, and shot comparisons](../design/images/scatter-pistol-rack-and-shot.jpg).
The [scatter pistol preview recipe](previews/scatter-pistol.ron) recreates these views.

Pass `-- --carapace-shield` to regenerate the shield source and the blocking actions on the existing character rig.
Use `-- --export --carapace-shield` to re-export the edited sources.
Frame numbers below are zero-based at 24 fps.

| Action on `plutonian` | Frames | Art contract |
| --- | ---: | --- |
| `ShieldRaise` | 0–6 (0.250 s) | Starts low in the off hand. Guard is fully raised at frame 6. |
| `ShieldLower` | 0–5 (0.208 s) | Starts in guard. Returns to the low hold at frame 5. |
| `ShieldBlockIdle` | 0–24 (1 s) | Seamless raised hold with a small breathing motion. |
| `ShieldBlockedHit` | 0–6 (0.250 s) | Start on confirmed contact at frame 0. The jolt shows at frame 1, peaks at frame 2, and returns to guard at frame 6. |

Mount `carapace_shield_worn` on `sword_grip_left` while drawn.
Use frame 0 of `ShieldRaise` or frame 5 of `ShieldLower` for the drawn low hold.
Mask the shield poses to `arm1`, `forearm1`, and `sword_grip_left`.
Layer them over the existing locomotion so the body, legs, and main hand can animate independently.
When holstered, mount the same worn GLB on `shield_holster`,
a spine socket that carries the shield face-out at a slight angle across the back.
The shell-side-up pickup uses `carapace_shield`
and fits a `0.74 × 0.44 × 0.86 m` (X, Y, Z) clearance.
The validator's gear expectations — model paths, character clips, required nodes, and that clearance —
live in `data/gear/catalog.gear.ron`, alongside the musket and scatter pistol entries.
Edit the data to change them; the per-item constants are gone from `crates/plutonian-assets/src/asset_check/`.

See the [in-engine shield poses](../design/images/carapace-shield-poses.jpg)
and the [ground and layered previews](../design/images/art-preview-ground-layered.jpg).
The [shield preview recipe](previews/carapace-shield.ron) can reproduce these shot types.

Pass `-- --background-gear` to regenerate the six background weapons and shields
(`dagger`, `longsword`, `halberd`, `pickaxe`, `heavy_shield`, and `light_shield`),
or `-- --export --background-gear` to re-export their edited `.blend` sources.
None of them add new clips to `plutonian.glb`:
the dagger, longsword, and pickaxe mount on `sword_grip_right` or `sword_grip_left` and reuse the sword clips;
the halberd mounts on `spear_grip` and reuses the spear clips (its pickup rotates flat onto the ice during export);
and the heavy and light shields mount on `sword_grip_left` when drawn and `shield_holster` when stowed,
reusing the shared blocking clips.
Their expectations live in `data/gear/catalog.gear.ron` with `clips: []`.
See the [background weapon poses](../design/images/background-weapons-poses.jpg)
and [background shield poses](../design/images/background-shields-poses.jpg),
reproduced by the recipes in `docs/contributing/previews/`
(`dagger.ron`, `longsword.ron`, `halberd.ron`, `pickaxe.ron`, `heavy-shield.ron`, and `light-shield.ron`).

Pass `-- --background-armor` to regenerate the ten background armor and headgear pieces
(`heavy_armor`, `heavy_helmet`, `mining_gear`, `miner_helmet`, `guard_armor`, `guard_helmet`,
`common_clothes`, `explorer_hat`, `robes`, and `fine_clothes`),
or `-- --export --background-armor` to re-export their edited `.blend` sources.
Body pieces mount on `spine` and helmets/hats mount on `head`,
keeping the Plutonian's eyes and sensory horns clear,
with no new clips added to `plutonian.glb`.
Their definitions live in `data/items/catalog.item.ron`
and their validator expectations live in `data/gear/catalog.gear.ron`.
See the [heavy and medium armor sets](../design/images/background-armor-heavy-medium.jpg)
and [light and very light sets](../design/images/background-armor-light-sets.jpg),
reproduced by the recipes in `docs/contributing/previews/`
(`heavy-armor.ron`, `mining-gear.ron`, `guard-armor.ron`, `common-clothes.ron`, `robes.ron`, and `fine-clothes.ron`).

Pass `-- --growths` to regenerate the seven reusable crystalline head growths
(`growth_low_cluster`, `growth_swept_fan`, `growth_tall_crest`,
`growth_split_crown`, `growth_asymmetric_ridge`, `growth_narrow_fan`, and `growth_broad_fan`),
or `-- --export --growths` to re-export their edited `.blend` sources.
Each growth is authored against the shared cranium in character rest space
and converted through the inverse exported `head` rest frame,
so an identity local transform places it on the animated `head` bone
while keeping the eyes and sensory horns clear.
The primary outer facets use the tintable `Crystalline growth` material
validated by `plutonian-assets` against the stable `GrowthStyle` registry.
See the [cluster, swept fan, and tall crest views](../design/images/crystalline-growths-1.jpg)
and the [split crown, asymmetric ridge, and narrow fan views](../design/images/crystalline-growths-2.jpg),
reproduced by the [crystalline growths preview recipe](previews/crystalline-growths.ron).

## Body markings

Pass `-- --markings` to regenerate the marking models
(`marking_shoulder_band`, `marking_centre_stripe`, `marking_high_collar`, and `marking_torso_wrap`),
or `-- --export --markings` to re-export their edited `.blend` sources.
Each is authored over the shared body in character rest space
and converted through the inverse exported `spine` rest frame.
The main surface uses the tintable `Identity marking` material.
`plutonian-assets` checks that material and the bounds of every marking in the `MarkingStyle` registry.
Check clearance over the armour, growth and a running pose
with the [body markings preview recipe](previews/body-markings.ron).

## Adding a named Plutonian

A new person needs no new art:

1. Add their `NpcId` in `src/content/npcs.rs`.
2. Add a `data/npcs/catalog.npc.ron` entry whose `appearance` combines existing choices:

   ```ron
   appearance: (
       scale: 1.05,
       build: slim,
       growth: Some(split_crown),
       marking: Some(high_collar),
       tints: [(role: cloak, color: (0.22, 0.37, 0.37))],
   ),
   ```

   Omit any field to keep the neutral default.
   The registries beside `NpcId` list every build, growth, marking and tint role.
3. Run the [recognition review](verification.md#recognition-review),
   which stages every catalogued person,
   and compare them with their nearest lookalike.

Prefer a cue that a helmet cannot hide if they wear one.

## Body builds

Pass `-- --body-shapes` to regenerate the `Broad` and `Slim` shape keys on the existing character,
or `-- --export --body-shapes` to re-export hand-edited keys from `art/plutonian.blend`.
The presets live in `scripts/blender/builds.py`.
Each key exports as a glTF morph target,
and the stable `BodyBuild` registry in `src/content/npcs.rs` maps a catalog `build` to those target names.
Leave every key at zero in the source, keep the names intact, and do not animate them.
Keep feet, hands, cuffs, and the head unshaped so grips, holsters, helmets, and ground contact hold.

After changing a build or a body armor, check the landmarks and armor fit.
The command only reads the sources:

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/build_check.py
```

It fails when a build moves a hand, a foot, or the lowest point of a sampled pose,
or pushes the torso or mantle through armor that covers the neutral body.
Review the arms and legs by eye with the [body builds preview recipe](previews/body-builds.ron),
which stages slim, neutral, and broad actors side by side with and without gear.
See the [bare](../design/images/body-builds-bare.jpg) and [geared](../design/images/body-builds-geared.jpg) lineups.

## Scoured ice

The `Scoured ice` material covers the outpost shelf, the Trail rise,
the Listening Flats floor, its wagon tracks and the overlook.
One set of procedural fields in [firmament.py](../../scripts/blender/firmament.py)
drives its color, relief and gloss, so a fracture or frost patch lines up in all three.

| Map | glTF channel | UV layer | Size |
| --- | --- | --- | --- |
| `Scoured ice` | Base color, sRGB | `UVMap`, repeating every 17 m | 1024 × 1024 |
| `Scoured ice normal` | Normal, linear | `UVMap`, repeating every 17 m | 1024 × 1024 |
| `Scoured ice gloss` | Roughness in green and metalness in blue, linear | `Region`, covering the whole region once | 1024 × 1024 for the outpost, 1024 × 2048 for the Flats |

The gloss map adds broad weathering, frost beside foundations and wear along the routes.
The `Ice tint` vertex colors carry the same broad changes into the base color.
The bake cuts each floor into 2 m cells to hold that tint.
The cuts stay in the plane of the floor, so the collision scenes do not change.
Tracks take a colder tint so their edges stay visible.

Tune the constants at the top of `firmament.py`, then rebake.
Outpost routes come from the waystone pairs and the `COURTYARD_ROUTES` points,
while Flats routes follow the wagon track meshes.

GLB images carry only their full-size level.
The game builds the smaller levels when it first spawns a material with a normal map,
in [relief.rs](../../src/world/relief.rs).
Without them, the relief would shimmer on distant ground.
At runtime the ice textures take about 16 MiB in the outpost and 21 MiB in the Flats.

## Polar environment maps

After exporting a changed sky,
run these commands from the repository root with the full Git LFS assets present.

```sh
python -m pip install numpy==2.5.5 pillow==13.0.0
python scripts/polar_light.py
```

Commit both files under [assets/lighting](../../assets/lighting) with the updated outpost.
The [baker](../../scripts/polar_light.py) reads the embedded Polar night PNG from the outpost GLB.
It averages stars in linear light,
extends the upper edge above 60° and leaves directions below −12° black.
Cosine weighting gives diffuse irradiance divided by π.
GGX filtering broadens the specular reflection with increasing roughness,
with a minimum width to keep stars from competing with lamps.

Panorama longitude starts at world −Z and turns toward +X with +Y up.
Bevy reverses Z when sampling,
so the start lies on the +Z cube face.
Each mip stores sRGB RGBA8 faces in +X, −X, +Y, −Y, +Z, −Z order.
The diffuse cube has one 8×8 level and the specular cube runs from 32×32 through 1×1.
[Surface lighting](../../src/world/sky.rs) embeds both byte streams at compile time,
creates cube images at startup and retains the handles across transfers.
Rebuild the game to pick up a new bake.

## Watch Training Ground

Use `-- --build-training-ground` to update the Barracks training site in `art/outpost.blend` and `art/outpost_collision.blend` from `scripts/blender/training_ground.py`,
or `-- --export --outpost` to re-export edited `.blend` sources.
All positions below are Bevy world coordinates in metres on the Surface `Ice shelf`
(`Y(Z) = -0.980 - 0.015 * Z`, level east-to-west).

- **Approach from the courtyard and Orren**:
  rounds the north flank of the Barracks (`Z = -13.71`) between the warm amber entry lamp at `(-4.8, -14.6)` and the north entry bollard at `(-7.2, -20.2)`,
  then runs straight west along `Z = -16.5` from `X = -5.5` to `X = -23.5`
  (`18 m` straight run-up over flush ceramic slabs).
- **Cleared training yard envelope**:
  `X = -44.5` to `-13.5`, `Z = -36.5` to `-6.5` (`31 m × 31 m`),
  framed by repositioned ice escarpments on the south (`Z >= -5.4`), north (`Z <= -37.6`), and west cliff backing (`X <= -45.5`)
  without encroaching on the Barracks, Family home, Workshop, caravan road, North Trail, or Worm Nest south ridge.
  Orren's drill also credits grounded practice zones around the beacon tower and the practice dummy,
  plus arrival in this yard;
  those are separate named rects in the same Rust module as the crossing bounds,
  [`src/world/training_ground.rs`](../../src/world/training_ground.rs),
  not Blender-authored fixtures.
- **Widening ice fissure** (carved cleanly out of both top and bottom faces of `Ice shelf` in `art/outpost.blend` and `art/outpost_collision.blend`, with vertical two-strata walls `2.55 m` deep and a flat catch floor from `Z = -30.0` to `-15.6`):
  shared Rust crossing bounds live in [`src/world/training_ground.rs`](../../src/world/training_ground.rs).
  - **Narrow crossing (south, westbound, `NARROW_CROSSING`)**:
    uniform `3.0 m` open span (`X = -27.0` to `-24.0`, `Z = -18.5` to `-14.5`, centerline `Z = -16.5`),
    tuned so a walking jump clears comfortably with timing margin;
    takeoff threshold pad at `(-22.6, -16.5)` (`takeoff` zone `X = -24.0` to `-20.5`),
    broad west landing pad at `(-28.4, -16.5)` (`landing` zone `X = -36.0` to `-27.0`, `Z = -18.5` to `-14.5`).
  - **Far-bank route**:
    northbound corridor `X = -35.0` to `-43.5`, `Z = -16.5` to `-26.5` (flush stepping slabs along `X = -39.5`),
    turning east into a `10.1 m` straight sprint run-up (`X = -43.5` to `-33.4` along `Z = -26.5`).
  - **Wide crossing (north, eastbound return, `WIDE_CROSSING`)**:
    uniform `10.8 m` open span (`X = -33.4` to `-22.6`, `Z = -28.5` to `-24.5`, centerline `Z = -26.5`),
    tuned so ordinary run jumps fall short onto the catch floor
    while forward sprint jumps clear onto the east return bank;
    takeoff threshold pad at `(-34.8, -26.5)` (`takeoff` zone `X = -38.5` to `-33.4`),
    broad east return landing pad at `(-21.2, -26.5)` (`landing` zone `X = -22.6` to `-13.5`, `Z = -28.5` to `-24.5`),
    with return slabs angling southeast straight back to Orren at `(-4.22, -11.23)`.
  - **Walkable south return slope (`FISSURE_RETURN_SLOPE`)**:
    rises smoothly along `X = -26.8` to `-24.2` from the catch floor at `Z = -15.6` (`-2.55 m`)
    to shelf height at `Z = -10.5` (`5.1 m` run, `~26.6°`, `normal.y ≈ 0.894`, `1.0 m` north of the south bypass),
    allowing a harmless walk back after missing either crossing without damage or emergency respawn.
- **Walkable bypasses around the exercise**:
  south bypass along `Z = -9.5` (`X = -15.5` to `-39.5`, passing behind the Barracks gear bench at `(-12.95, -10.15)`),
  and north bypass along `Z = -33.5` (`X = -15.5` to `-39.5`).
- **Watch lighting and ceramic markers**:
  eight restrained amber lamp fixtures named `Training trim watch lamp`
  at `(-4.8, -14.6)`, `(-23.1, -13.7)`, `(-29.2, -19.4)`, `(-42.8, -22.0)`, `(-34.3, -23.6)`, `(-21.7, -29.4)`, `(-27.8, -10.9)`, and `(-14.8, -31.1)`
  bind runtime `PointLight`s in `fixture_light` (`src/world/world.rs`),
  paired with five worn ceramic guide posts flanking the opposite edges of both crossings and the return slope mouth
  plus non-solid fractured ice lips and shoulder slabs.

See the [approach views](../design/images/watch-training-ground-approach.jpg),
[yard space and south bypass views](../design/images/watch-training-ground-space.jpg),
[far-bank run-up and return views](../design/images/watch-training-ground-return.jpg),
[fissure crossing views](../design/images/watch-training-ground-fissure-crossings.jpg),
and [fissure widening and return slope views](../design/images/watch-training-ground-fissure-recovery.jpg).

## Listening Flats Bat Cave

Use the targeted `--listening-flats` commands above.
The chamber shares the Surface shelf and its collision floor.
All positions below are Bevy world coordinates in metres.

- Leave the wagon track near `(-53, -1.46, 205)`
  and enter at `(-35, -1.46, 200)`.
  The approach, chamber and corpse landing floor stay at Y = −1.46.
- The level undersides of the three roosts have foot anchors at
  `(-19, 6, 196)`, `(-13, 6, 203)` and `(-10, 6, 196)`.
  Subtract [the Sawjaw foot offset](../../src/sawjaw.rs) to place each root at Y = 5.26.
  Drop clear of the hold before banking.
  The placement catalog stores these foot anchors directly;
  the shared spawn path subtracts the offset at load and again at renewal,
  so neither path may store pre-converted roots.
- Keep the high flight volume clear for roots within X = −20 to −10,
  Y = −0.9 to 4.7 and Z = 195 to 205.
  The [crossing probes](../../src/headless/crossing/geometry.rs) reserve another 1.5 m on each horizontal side,
  0.3 m below and 0.8 m above for the wingbeat.
  Low pursuit extends to the chamber limits at X = −27 to −4 and Z = 188 to 212.
  Leave a clear approach at hover height from the roosts to the entrance,
  including the line along Z = 200.
  Use the ground offset from the same model contract after landing.

## Crossing Inn Storeroom

Use the targeted `--listening-flats` commands above.
Local coordinates inside `inn()` in `scripts/blender/crossing.py` offset from `(-109, -1.46, 500)` in Bevy world coordinates (`world_x = -109 + x`, `world_y = -1.46 + y`, `world_z = 500 + z`).
All positions below are Bevy world coordinates in metres.

- The storeroom occupies `X = -98.25` to `-87.25`, `Z = 500.75` to `514.75`,
  sharing the `Y = -1.46` floor with a solid ceiling underside at `Y = 2.54` (`y = 4.0`).
  Downward landing or ground probes inside the storeroom must start below `Y = 2.54` (for example `+ 2.6 m` above `Y = -1.46`) so they do not strike the roof.
- An open doorway at `(-98.5, -1.46, 502.6)` (`Z = 501.2` to `504.0`, `3.2 m` clear height) links the common room directly to the storeroom north of the keeper's counter.
- Keep the central fight floor clear within `X = -96.4` to `-88.9`,
  `Z = 502.4` to `510.5`,
  and reserve `(-90.8, -1.46, 506.8)` (adding the Relay roach ground offset) for the single ordinary roach,
  which keeps it beyond sight range and behind solid walls from the keeper and all three bedrooms.
- The framed sealed cellar hatch sits at `INN_CELLAR_HATCH` (`(-92.5, -1.46, 512.2)` in [the crossing module](../../src/crossing/crossing.rs)),
  with `INN_CELLAR_HATCH_RETURN` at `(-92.5, -1.46, 509.8)` facing north (`yaw = 0.0`) on the clear floor `2.4 m` in front of the hatch and `1.2 m` aisles passing both sides of the coaming.

## Crossing Inn Cellar

Use `-- --inn-cellar` to rebuild `art/inn_cellar.blend`, `art/inn_cellar_collision.blend`,
and their GLB exports from `scripts/blender/inn_cellar.py`,
or `-- --export --inn-cellar` to re-export edited Blender sources.
Local coordinates offset from `ORIGIN` (`(-92.5, -10.0, 510.0)` in [the inn cellar module](../../src/inn_cellar.rs)),
so `ORIGIN + HATCH_EXIT_LOCAL` (`(-92.5, -10.0, 512.2)`) sits directly beneath `INN_CELLAR_HATCH` and stays inside `WorldLayout::Campaign` recovery bounds.

- **Hatch landing and upper storage vestibule** (`X = -5.5` to `+5.5`, `Z = -2.0` to `+3.5`, floor `Y = 0.0`, ceiling `Y = 3.8`):
  `HATCH_LANDING_LOCAL` sits at `(0.0, 0.0, 1.0)` at the north rim of the overhead hatch collar facing north (`-Z`) down the ramp,
  with `HATCH_EXIT_LOCAL` at `(0.0, 0.0, 2.2)` directly beneath the overhead hatch collar and return ladder stanchions.
  Downward ground probes on the upper floor must start below the `Y = 3.8` ceiling.
- **Walkable descent ramp** (`X = -3.0` to `+3.0`, `Z = -2.0` to `-6.5`):
  descends smoothly from `Y = 0.0` to `LOWER_FLOOR_Y_LOCAL` (`Y = -1.2`).
- **Split-seal charge lane** (`X = -4.6` to `+4.6`, `Z = -6.5` to `-17.5`, floor `Y = -1.2`, ceiling `Y = 2.8`):
  keeps a clear `5.6 m` central rush lane (`X = -2.8` to `+2.8`) flanked by breached ceramic cradles,
  with `CHARGER_ANCHOR_LOCAL` at `(0.0, -1.2, -15.0)`.
- **Cold storage fin gallery** (`X = -7.0` to `+7.0`, `Z = -17.5` to `-26.5`, floor `Y = -1.2`, ceiling `Y = 3.4`):
  three staggered solid fins (`Cold fin west-south`, `Cold fin east-mid`, `Cold fin west-north`, `Y = -1.2` to `+1.8`) block spit while leaving `~2.56 m` diagonal weave gaps and `3.2–3.6 m` lateral flank lanes,
  with `SPITTER_ANCHOR_LOCAL` at `(-2.0, -1.2, -26.4)`.
- **Overgrown infestation vault** (`X = -7.5` to `+7.5`, `Z = -26.5` to `-36.5`, floor `Y = -1.2`, ceiling `Y = 3.8`):
  two solid mid-room cover bulkheads (`Vault cover west`, `Vault cover east`, `Y = -1.2` to `+1.0`) frame `MIXED_FIGHT_CENTER_LOCAL` (`(0.0, -1.2, -31.5)`),
  `MIXED_CHARGER_ANCHOR_LOCAL` (`(-4.5, -1.2, -33.5)`),
  `MIXED_SPITTER_ANCHOR_LOCAL` (`(4.5, -1.2, -34.0)`),
  and `MIXED_ROACH_ANCHOR_LOCAL` (`(0.0, -1.2, -33.5)`).
  Translucent egg clusters, shed plates, and wall burrows are non-solid visual trim so low decoration cannot snag movement.

## Power casting

Pass `-- --powers` to regenerate the shared cast gesture on the existing character rig
and the Heal and Crystal Bolt effect sources.
Use `-- --export --powers` to re-export the edited sources.
Frame numbers below are zero-based at 24 fps.

| Action on `plutonian` | Frames | Art contract |
| --- | ---: | --- |
| `PowerCast` | 0–24 (1.0 s) | Arms rise to channel stance by frame 6, reach mid-cast peak at frame 12, coil at frame 16, extend right hand level along `+Z` with left hand open in counterbalance at release frame 18, follow through at frame 20, and recover to low-ready at frame 24. |

Mask `PowerCast` to both arms and wrists (`arm-1`, `forearm-1`, `sword_grip_right`, `arm1`, `forearm1`, `sword_grip_left`),
layered over locomotion so walking continues undisturbed while casting.

- **Heal glow**: mount `heal_glow` on `root` at the caster origin (`Transform::IDENTITY`) on completion
  and play `HealGlow` once (0–18 frames, 0.750 s;
  aura veil, tilted bands, and rising motes peak at frame 4 and dissipate by frame 18).
- **Crystal Bolt projectile**: `crystal_bolt` launches to the caster's right
  with its `+Z` oriented along the flight direction.
  The game uses [`CRYSTAL_BOLT_RELEASE_OFFSET_M`](../../src/ranged/ranged.rs) for its player-relative release point
  and the [Powers catalog](../../data/powers/catalog.power.ron) for its flight speed.
- **Crystal Bolt flash**: mount `crystal_bolt_flash` on `sword_grip_right` at `(0, 0, 0.14 m)` on release
  and play `CrystalBoltFlash` once (0–8 frames, 0.333 s;
  the core flash peaks at frame 1 and vanishes by frame 4,
  while the crystal sparks clear by frame 8).

See the [power casting comparisons](../design/images/power-casting-preview.jpg).
The [powers preview recipe](previews/powers.ron) recreates these views.

## Unarmed fists

Pass `-- --fists` to regenerate the drawn-fist guard locomotion and per-hand punch actions on the existing character rig.
Use `-- --export --fists` (or `-- --export --character`) to re-export `art/plutonian.blend`.
Use the existing neutral locomotion block
(`Idle`, `Walk`, `Run`, `Jump`, `WalkBack`, `StrafeLeft`, `StrafeRight`,
`WalkForwardLeft`, `WalkForwardRight`, `WalkBackLeft`, and `WalkBackRight`)
for the holstered empty-handed state.
Use the eleven-clip drawn-fist locomotion block
(`FistIdle`, `FistWalk`, `FistRun`, `FistJump`, `FistWalkBack`, `FistStrafeLeft`, `FistStrafeRight`,
`FistWalkForwardLeft`, `FistWalkForwardRight`, `FistWalkBackLeft`, and `FistWalkBackRight`)
for the drawn empty-handed guard,
matching the one-handed combat gait block's coverage and durations.
Frame numbers below are zero-based at 24 fps.

| Action on `plutonian` | Frames | Art contract |
| --- | ---: | --- |
| `FistMainPunch` | 0–12 (0.500 s) | Starts in drawn-fist guard, pulls back into windup at frame 3 (`0.125 s`), snaps forward to contact at frame 5 (`0.208 s`), follows through at frame 7 (`0.292 s`), and returns to guard at frame 12 (`0.500 s`). |
| `FistOffPunch` | 0–12 (0.500 s) | Mirrored off-hand punch with windup at frame 3 (`0.125 s`), contact at frame 5 (`0.208 s`), follow-through at frame 7 (`0.292 s`), and recovery to guard at frame 12 (`0.500 s`). |

`FistMainPunch` owns only the main-hand arm tracks (`arm-1`, `forearm-1`, `sword_grip_right`),
and `FistOffPunch` owns only the off-hand arm tracks (`arm1`, `forearm1`, `sword_grip_left`).
Mask each punch to its own arm (`Arm(Main)` or `Arm(Off)`)
over the `Fist*` base locomotion so either punch or both punches simultaneously
play without overriding the opposite arm, legs, or spine.
The [fists preview recipe](previews/fists.ron) samples the guard, walk, windup, impact, and layered punch poses.

## Petting a caravan Vellik

Pass `-- --pet-vellik` to regenerate the full-body petting action on the existing character rig.
Use `-- --export --pet-vellik` (or `-- --export --character`) to re-export `art/plutonian.blend`.
Frame numbers below are zero-based at 24 fps,
and positions use Bevy coordinates in metres (`Y` up, Vellik facing `+Z`, right `-X`).
Validation (`crates/plutonian-assets/src/asset_check/rig/pet_vellik.rs`) reads this contract from
[`PET_VELLIK`](../../src/player/animation/animation.rs) and [`VELLIK_COLLIDER_SIZE`](../../src/crossing/caravan.rs),
so runtime playback and Vellik reaction in #771 can share the same named data.

| Action on `plutonian` | Frames | Art contract |
| --- | ---: | --- |
| `PetVellik` | 0–54 (2.250 s) | Starts in relaxed holstered `Idle` with `root` and legs stationary, leans in and turns the head while lifting the right hand without windup to meet the Vellik's lowered shield head at frame 15 (`0.625 s`), gently strokes across the front below the amber sensory slit and forked crown through frame 27 (`1.125 s`) and back to frame 39 (`1.625 s`), then withdraws and recovers to exact `Idle` at frame 54 (`2.250 s`). |

- **Player ground stance relative to Vellik**: `(0.0, 0.0, 2.25)` m in Vellik-local coordinates,
  clearing the parked Vellik collider (`Z = 1.55 m`) and `PLUTONIAN_COLLIDER_RADIUS_M` (`0.32 m`) by `0.38 m`
  and leaving over `0.30 m` between the leaning player head and a forward-leaning `Vellik Crown`.
- **Player facing relative to Vellik**: `(0.0, 0.0, -1.0)` (facing straight toward the Vellik's head).
- **Hand contact point relative to Vellik**: `(0.0, 1.24, 1.52)` m on the front face of `Lowered shield head`,
  below `Amber sensory slit` (`Y = 1.362..1.438 m`) and `Vellik Crown` (`Y = 1.48 m` pivot).
- **Stroke interval**: frames 15–39 (`0.625 s` to `1.625 s`), sweeping across `X = +0.21` to `-0.11` m in Vellik space
  with the right hand surface staying clear of penetration while gliding along the front shield contour.
- **Recovery end**: frame 54 (`2.250 s`), returning `spine`, `head`, and both arms cleanly to `Idle` while `root`, `leg-1`, and `leg1` remain planted throughout.

Use `-- --export --plutonian-death` to rebuild the collapse action on the existing shared character rig.
This mode rewrites `art/plutonian.blend` and exports only `assets/models/plutonian.glb`.

The scripts run in a separate background Blender process; a live MCP connection is not required.
One Blender unit equals one meter.
Author with Z up and the character facing -Y; glTF export converts to Bevy's Y-up coordinates, with the character facing +Z.
Keep scale applied and keep the animation names unchanged.
Materials use Principled BSDF base color, roughness, metallic, and emission.
Animation is exported as sampled actions.
Keep visible environment edits and `outpost_collision.blend` aligned; collision does not regenerate from edited outpost sources during `--export`.

Trail pillar bodies (the `Waystone` meshes) are included in the hidden collision scene; their glowing lamps remain decorative.
To add missing pillar bodies to an existing collision source without replacing other collision meshes, run the asset command with `-- --pillars`.
Full procedural generation includes them automatically.

The authored environment contains the tower; Bevy owns its switchable lens and light, NPC/player placement, and collectible placement.
At the end of loading, the world plugin aligns the player and keeper to the collision surface and rests the core on its plinth.
The beacon lens follows the authored spindle.
Add collision meshes to `outpost_collision.blend` for solid additions.
The loader waits for scene instantiation and collider construction, and reports missing assets, animation names, or load timeout on screen.

Foundations follow the inclined ice shelf, with a 4 cm overlap to avoid gaps along sloping ground.
To repair placements in existing outpost sources, run the asset command above with `-- --ground` instead of `-- --export`.
This preserves meshes and materials, apart from rebaking the [scoured ice](#scoured-ice) around the moved objects.
This moves attached details and matching collision objects together.
Full procedural generation applies the same grounding automatically.

To check foundation contact and matching visual/collision transforms without changing sources:

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/grounding.py
```

## Staging and clearance checks

Use `scripts/blender/stage_check.py` to stage an actor `.blend` against a target `.blend` read-only
and measure deformed-mesh contact before judging an interaction by eye.
The target stays at the origin and the actor is placed relative to it.
Sources are appended into a throwaway scene and never saved,
so no `.blend` source is modified.
All staging inputs use Bevy coordinates (Y up, `+Z` forward),
converted internally to Blender's frame (Z up, `-Y` forward):
`--stance <x,y,z>` is the actor placement relative to the target,
and `--facing <x,y,z>` is its horizontal facing in target space.

```sh
blender --background -noaudio --factory-startup --python-exit-code 1 --python scripts/blender/stage_check.py -- --target art/vellik.blend --actor art/plutonian.blend --action PetVellik --stance 0,0,2.25 --facing 0,0,-1 --ref-action Idle:1 --collider 1.95,2.2,3.1 --clearance "Hand:Lowered shield head" --clearance "Hand:Amber sensory slit" --clearance "Cranium:Vellik Crown" --rotate-target "Vellik Crown:25,0,0"
```

Per frame and in a summary, the script reports:

- the minimum signed distance for each `--clearance <actor_mesh>:<target_mesh>` pair,
  measured on evaluated deformed meshes with `BVHTree` (negative means penetration);
- actor foot grounding (`min Z`) and the horizontal clearance of the feet outside
  the optional `--collider <wx,wy,wz>` box (centered at `(0, wy/2, 0)` in Bevy coordinates),
  expanded by `--actor-radius` (default `0.32` m, the `PLUTONIAN_COLLIDER_RADIUS_M` in [`src/player/movement.rs`](../../src/player/movement.rs));
- the maximum bone scale, so arm stretch above `1.0` is visible;
- the start and end pose difference against `--ref-action <clip>:<frame>` (for example `Idle:1`).

The sampled range defaults to the full `--action` clip;
`--start`, `--end`, and `--step` narrow it.
A clearance target may name a node with mesh descendants instead of a single mesh,
as with the `Vellik Crown` empty above.
Use `--rotate-target <node>:<rx,ry,rz>` (degrees, Bevy axes)
to apply an articulated target reaction while checking.
Pass `--fail-on-penetration` to exit non-zero,
naming the penetrating mesh pair and frame (or the collider),
when any clearance is negative or the feet enter the collider.
Pass `--render <dir>` with `--frames <f0,f1,...>` for quick headless Eevee diagnostic shots
(`frame-000-three-quarter.png`, `frame-000-side.png`, `frame-000-behind.png`):
a three-quarter view, a close-up contact side view, and a behind-actor gameplay view.
These renders use neutral diagnostic lighting only;
use the `plutonian-art-preview` shots below for review under real game lighting.

## In-engine equipment previews

Use `plutonian-art-preview` for an art issue's in-engine screenshots.
It displays the pickup on the ice or the worn export on the player rig or Barracks weapon rack
using the shipped outpost and game lighting.
It reads GLBs directly,
so the art can be reviewed before the catalog entry or gameplay integration exists.

Run from the repository root on a desktop:

```sh
cargo run --locked -p plutonian-art-preview -- \
  docs/contributing/previews/musket.ron drawn
```

The preview opens a window,
saves `plutonian-art-drawn.png` in the system temporary directory,
and exits.
Pass a third argument to choose another PNG path with an existing parent directory.
If the local display needs software Vulkan,
use the environment and `xvfb-run` prefix from [desktop smoke setups](verification.md#desktop-smoke-setups)
with the preview command in place of `pwsh scripts/smoke.ps1`.

The [musket recipe](previews/musket.ron) recreates the review views for #163.
To capture the comparisons and detail shots:

```sh
for shot in before-drawn drawn before-aim aim before-holstered holstered \
  before-rack rack before-shot shot smoke reload; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/musket.ron "$shot" || break
done
```

For a new model,
write a small RON recipe such as:

```ron
(
    model: "shortsword_worn",
    pickup_model: Some("shortsword"),
    shots: {
        "pickup": (mount: Ground),
        "in-hand": (mount: Socket("sword_grip_right")),
        "racked": (mount: Rack),
    },
)
```

- Use the exported registry stem without `.glb`,
  an asset path such as `models/shortsword_worn.glb` or `assets/models/shortsword_worn.glb`,
  or a local GLB path relative to the working directory or absolute.
- `Actor` omits `model` and stages only the character rig,
  mounting `effects` directly on actor sockets such as `root` or `sword_grip_right`.
- `Socket("…")` looks up the named node on `plutonian.glb`.
  Use the rig's hand, body, helmet, or holster socket that matches the worn export.
- `Rack` uses the existing first rack slot.
- `Ground` uses `pickup_model`, a base-origin export,
  and places it on the Outpost collision floor without spawning an actor.
  `pickup_model` can be omitted for recipes without ground shots.
- `Interior` stages only the recipe's `model` at the identity,
  with no Outpost visuals, collision floor, actor, or surface lights.
  Its `interior` block names a scene-local camera
  (`eye` and `look_at` in Bevy metres, Y up, in the model's own frame)
  and an optional `fov_degrees` (default `55.0`).
  See [in-engine interior previews](#in-engine-interior-previews) below.
- Omit `pose` for the rig's rest pose,
  or use `pose: Some((clip: "SwordMainSlash", frame: 5))` to sample a named clip at a zero-based 24 fps frame.
  As in the musket recipe,
  `#![enable(implicit_some)]` lets you omit the `Some(…)` wrapper.
- To sample a weapon or cast pose over a gait, add an `overlay` inside the actor pose:
  `pose: Some((clip: "Walk", frame: 18, overlay: Some((clip: "ShieldBlockIdle", frame: 12))))`.
  Both frame numbers are sampled independently.
  Shield clips use the off-hand mask,
  `PowerCast` and pistol aim clips use the two-arm mask,
  and musket and per-hand pistol fire or reload overlays use their gameplay masks.
  A clip without an unambiguous overlay mask, such as `PistolIdle`, still works as a single pose.
- The default view is `Front` for `Actor`, `Hand` for a socket, `Rack` for the rack, and `Ground` for a grounded pickup.
  Override it with `view: Some(Front)`, `Shoulder`, `Back`, `Wide`, `Detail`, `Muzzle`, `Hip`, or `Cone`.
- `hide_model: true` captures the same view without the gear for before/after comparisons.
- For socket shots,
  `extra_sockets` mounts more copies of the worn model on the same rig.
- Optional `effects` mount other GLBs on named nodes of the selected export (or on actor sockets for `Actor`),
  with a socket-local offset in Bevy coordinates and an optional sampled clip.
  Supply `direction` to turn an effect's local `+Z` in socket space,
  or `scale` to adjust its uniform size.
- `build: broad` (or `slim`) gives the staged character that body build;
  a companion takes its own `build`, and its own `effects` for worn gear.
- An `Actor` shot can also stage world-rooted `companions` beside the rig,
  for multi-actor poses under the same outpost lighting:

  ```ron
  companions: [(
      model: "vellik",
      offset: (0.0, 0.0, 2.25),
      yaw_degrees: 180.0,
      node_rotations: {"Vellik Crown": (15.0, 0.0, 0.0)},
  )]
  ```

  Each companion resolves `model` like a recipe model
  (a registry stem, an asset path, or a local GLB path).
  `offset` is required and places the companion relative to the actor origin in Bevy metres (`Y` up).
  `yaw_degrees` is optional (default `0.0`)
  and rotates the companion's local `+Z` around `Y`.
  An optional `pose` samples one named clip at a zero-based 24 fps frame,
  applied through the same sampled-pose path as an effect pose.
  Optional `node_rotations` maps a node name to Euler degrees (`XYZ`, `[x, y, z]`)
  and replaces that node's local rotation once the scene is ready,
  for procedural parts that have no clip of their own,
  such as leaning `Vellik Crown` forward with a positive `X` rotation toward local `+Z`.
  Companions require an `Actor` mount
  and finite offsets, yaws, poses, and node rotations;
  other mounts and non-finite fields are rejected when the recipe is read.
  An `Actor` shot can also name its own `camera` block instead of a preset `view`,
  to frame the actor and its companions together:

  ```ron
  camera: (eye: (-5.3, 2.4, -1.0), look_at: (0.0, 1.1, 1.1))
  ```

  `eye` and `look_at` are required
  and are Bevy metres (`Y` up) relative to the actor origin,
  like a companion's `offset`.
  `fov_degrees` is optional (default `35.0`, the `Front` preset's field of view)
  and must be positive and finite and below `180`;
  `eye` and `look_at` must be finite and must not coincide.
  The `camera` block requires an `Actor` mount
  and cannot be combined with a preset `view`;
  other mounts and invalid fields are rejected when the recipe is read.
  The [pet-vellik recipe](previews/pet-vellik.ron) stages `plutonian` playing `PetVellik`
  beside a `vellik` at the `PET_VELLIK` stance offset and facing,
  with the crown leaned forward on the contact shot.
  Run it with
  `cargo run --locked -p plutonian-art-preview -- docs/contributing/previews/pet-vellik.ron contact`.
  See the [contact shot](../design/images/pet-vellik-contact.jpg),
  with the player's hand on the lowered shield head and the crown leaned forward.

## In-engine creature previews

The [ice worm recipe](previews/ice-worm.ron) captures the shipped rig's idle and bite silhouettes
at the default gameplay camera distance.
Run both ice worm shots from the repository root on a desktop:

```sh
for shot in idle bite; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/ice-worm.ron "$shot" || break
done
```

The [Relay Roach recipe](previews/relay-roach.ron) reproduces the
[idle, mid-roll and belly-up poses](../design/images/roach-death.jpg).
Use the shot names `idle`, `roll` and `death` with the preview command above.

The [Charger Roach recipe](previews/charger-roach.ron) reproduces the
[Charger pose sheet](../design/images/charger-roach-poses.jpg)
(idle, crawl, compressed bellows brace, low-silhouette rush, separated-plate recovery, belly-up death, and gameplay-distance brace):

```sh
for shot in idle crawl brace rush recovery death distance-brace; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/charger-roach.ron "$shot" || break
done
```

The [Spitter Roach recipe](previews/spitter-roach.ron) reproduces the
[Spitter pose sheet](../design/images/spitter-roach-poses.jpg)
(folded idle, folded crawl, fan-spreading windup, full-fan spit release, dim-and-fold recovery, belly-up death, and gameplay-distance spit):

```sh
for shot in idle crawl windup spit recovery death distance-spit; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/spitter-roach.ron "$shot" || break
done
```

The [gullet moth recipe](previews/gullet-moth.ron) samples its hover, flight, swoop-attack, and collapsed death poses:

```sh
for shot in idle flight windup swoop recovery death; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/gullet-moth.ron "$shot" || break
done
```

The [centiworm recipe](previews/centiworm.ron) samples its idle, skitter, windup, strike, recovery, and collapsed death poses:

```sh
for shot in idle skitter windup strike recovery death; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/centiworm.ron "$shot" || break
done
```

The [broodmother recipe](previews/broodmother.ron) samples her idle, chamber shift, rear-up tell, jaw slam, grounded recovery, and collapse death poses:

```sh
for shot in idle shift windup slam recovery death; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/broodmother.ron "$shot" || break
done
```

The [sawjaw recipe](previews/sawjaw.ron) samples its hanging roost, release unfold, looping flight, jaw-opening windup, swooping bite, recovery, and collapsed death poses:

```sh
for shot in roost release flight windup bite recovery death; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/sawjaw.ron "$shot" || break
done
```

`mount: Creature` stages the recipe's `model` by itself in the Outpost courtyard.
Set `pose` to a named clip from that GLB and a zero-based frame at 24 fps.
To preview an edited export,
copy the recipe and replace `model: "ice_worm"` with the export's absolute path
or a path relative to your working directory.

Use the optional per-shot `framing` fields (all in meters) to adjust the three-quarter view:

- `origin_height_m` places the model origin above the courtyard floor (default `0`).
  Set it to the model's ground offset for a centered rig like the ice worm,
  or raise it further to preview a hovering creature.
- `target_height_m` moves the camera's aim up or down relative to the model origin (default `0.5`).
  Aim higher to center a tall creature.
- `distance_m` sets the camera's positive distance from that aim point (default: the gameplay follow-camera distance).
  Move closer for a larger image of the same pose,
  or farther away to fit a queen-sized body.

For example,
`framing: (origin_height_m: 3.0, target_height_m: 1.0, distance_m: 12.0)`
raises the model and pulls back for a large hovering creature.
In a recipe without `#![enable(implicit_some)]`,
wrap both `pose` and `framing` values in `Some(…)`.

## In-engine interior previews

Use `mount: Interior` to inspect a standalone interior GLB
under the real Bevy renderer
before any gameplay `Area` residency or transfer wiring exists.
The shot loads only the recipe's `model` at `Transform::IDENTITY`:
it does not load the Outpost scene or its collision model,
spawn the Outpost or surface lights,
or use the preset `view` cameras.
Instead,
a dim underground ambient fills the scene
and `configure_scene_lighting` still binds the real runtime
`PointLight`s to imported luminous fixture meshes
(such as `Inn hall lamp`, `Cave spar glow`, and `Roost glow`),
so their spill matches gameplay.

For example,
a cellar recipe with two opposing views:

```ron
(
    model: "inn_cellar",
    shots: {
        "cellar-north": (
            mount: Interior,
            interior: (eye: (0.0, 1.6, 4.0), look_at: (0.0, 1.2, -4.0)),
        ),
        "cellar-south": (
            mount: Interior,
            interior: (
                eye: (0.0, 1.6, -4.0),
                look_at: (0.0, 1.2, 4.0),
                fov_degrees: 55.0,
            ),
        ),
    },
)
```

- `interior.eye` and `interior.look_at` are scene-local Bevy coordinates
  in metres (Y up) in the model's own frame,
  the same frame the GLB is authored and placed in at runtime.
  Write each coordinate as an `(x, y, z)` triple in RON,
  like an effect `offset`.
- `fov_degrees` is optional, must be positive and finite (and below 180),
  and defaults to `55.0`, a gameplay-scale field of view.
- An `Interior` shot requires a `model` and its `interior` camera block,
  and rejects a coincident `eye`/`look_at`,
  non-finite coordinates, and actor-only fields
  (`pose`, `view`, `hide_model`, `extra_sockets`, and `effects`).

The [worm nest interior recipe](previews/worm-nest-interior.ron)
captures two opposing views of the shipped burrow gallery
in `worm_nest_interior`.
Run both shots from the repository root on a desktop:

```sh
for shot in gallery-north gallery-south; do
  cargo run --locked -p plutonian-art-preview -- \
    docs/contributing/previews/worm-nest-interior.ron "$shot" || break
done
```
