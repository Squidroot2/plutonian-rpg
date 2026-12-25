# Art style

## Direction

The Plutonian is an alien, dark and mysterious exploration RPG on a fictional Pluto.
Its world should feel cold and ancient, but inhabited: small settlements and working equipment offer points of warmth within a much larger, unfamiliar landscape.
Favor an otherworldly sense of discovery over realistic space hardware or horror spectacle.
Let a place suggest a history without explaining every detail.

## Shape and construction

Use stylized geometry with visible, deliberate facets and clear silhouettes.
Give curved anatomy, joints and mechanical collars enough planes to catch a narrow highlight as the camera moves.
Keep larger, irregular facets on fractured rock.
Build forms from broad planes and simple volumes, adding detail where it explains construction, scale, or function.
Avoid fine surface noise and photorealistic ornament that disappear at the normal third-person camera distance.
Keep characters, creatures, and interactable objects recognizable against their surroundings.

Contrast angular terrain and crystalline features with the more ordered shapes of inhabited structures.
Nivalis uses compact, sheltered buildings with simple framed openings; the Old Relay uses monumental, regular architectural forms and repeated luminous lines.
Give each location a recognizable silhouette and a small family of repeated shapes, while leaving enough variation to suggest use and age.

Equipment and vehicles should look practical in this setting.
Use plates, frames, fasteners, fabric-like coverings, stone and metal-like materials as appropriate to their purpose.
The crossing wagon's framed cover, paneled body and heavy wheels are a useful reference for a constructed, repairable object.
Avoid introducing ordinary wooden construction that feels out of place on Pluto.
Draw equipment from this world's materials and construction, not from Earth's medieval past: the setting is alien, not medieval.

## Color, materials and light

Build the world around graphite, mineral gray, muted violet and cold sea green.
Keep blue in deep ice and distant shadows.
Keep the overhead light low enough for distant slopes to fall into shadow.
Use a faint grazing light to separate silhouettes,
then let light from nearby fixtures reveal the color of stone, fabric and skin.
Use restrained warm amber light for inhabited spaces and machinery, and cyan light for waystones and other luminous features.
These accents provide landmarks and contrast against the dark environment; keep them concentrated so that they retain their meaning and do not wash out nearby shapes.
At ground level, let waystones cast small pools of teal on the ice
and let amber light reach the thresholds of occupied homes.
Attach these lights to the imported fixtures so the glow follows the glass when a model moves.
For broad window panes and ceiling strips such as the Crossing Inn's,
use one-sided rectangular area emitters matched to the fixture face
so light pools cleanly on the emitting side without leaking backward through solid walls,
and retain point lights where omnidirectional wash or route markers work better.
Keep their ranges short and reserve shadow maps for the main directional light.
Vary ambient fill, distance fog, colour grading, and bloom subtly by Area, Surface region,
shelter exposure, and settlement fixtures so each space keeps its own mood:
amber shelter inside the Crossing Inn
(its amber atmosphere builds across its doorway by position,
while the approach stays on trail lighting and takes its warmth from the windows and door lamp),
silver-blue ice along open trails and Nivalis
(warmth in Nivalis comes from nearby fixtures,
because a screen-wide colour shift at an unmarked boundary reads as a glitch),
teal fungi against violet shadow in Hushcap,
crisp cyan lines in the Old Relay,
and deep blue darkness with concentrated brood amber in the Worm Nest.
Blend atmosphere smoothly across walkable boundaries
and snap immediately before an Area transfer reveals its destination
so no flashes or stale fog leak across loads.
Use short screen-space contact shadows to ground boots and props under the key light.
Where sky fill washes out the player's footing,
use the camera depth buffer to darken visible surfaces close to each animated sole.
This keeps a planted foot readable without extending shadow rays past the boot.
Where a roof blocks the key,
choose a single local source such as the cellar hatch light
so overlapping fill lights do not multiply the shading cost.

Favor simple, mostly matte material regions and readable value changes across facets.
Let polished clasps and blades catch narrow highlights as the player turns,
while woven fabric and basalt scatter the light.
Exposed ice picks up the color of nearby lamps,
but frost breaks up the reflection so the trail stays readable.
The [Nivalis and trail views](images/surface-roughness.jpg) and [shortsword views](images/shortsword-roughness.jpg)
compare the original finish on the left with material-specific roughness on the right.

Give scoured ice depth through low, wind-rounded relief rather than a mirror finish.
Leave smooth ice exposed where boots and wagons pass,
and let rough, paler frost gather against walls, waystones and cliffs.
Shallow fractures break up the highlights between them.
The [scoured ice views](images/scoured-ice.jpg) compare the flat finish on the left with the relief on the right
at the courtyard, the waystones, the wagon road and the overlook.

Suggest wear through construction and selective color variation rather than covering every surface with scratches or texture.
Darkness should create atmosphere while preserving enough separation to read paths, obstacles, characters and gameplay cues.
Judge colors under the actual in-game lighting, not only in a neutral modeling viewport.

## Polar night

The sky should draw the eye beyond the settlement.
Leave stretches of near-black space between narrow green curtains and a broken violet dust lane.
Keep the stars bright against that darkness by adding them after the diffuse layers.
Keep the dark side of Charon distinct against the sky.
Its cratered surface catches the same light as the cliffs.

Bake the panorama into a single unlit mesh in the Surface scene.
Keep it and Charon clear of terrain fog and shadow casting,
so haze separates the ridgelines without erasing the sky.
The sky leaves with the Surface when the player goes underground.

Use [filtered light from the panorama](../contributing/blender_workflow.md#polar-environment-maps)
to give exposed ice and armour a broad reflection that shifts with the camera.
Reduce ambient fill outdoors so dark ground stays dark and fixtures remain the brightest accents.
The gameplay camera loses this contribution under solid roofs and in caves,
where the player should feel sheltered even within the Surface scene.

## Ambient motion

Let still places breathe.
Ice blows low across open ground, spores rise from luminous fungi,
exhaust leaves the vents of working equipment, dust hangs under underground and inn lamps,
and the amber growths in the Worm Nest swell and dim.
Each effect should say something about its setting: wind, machinery or local life.

Keep every effect quieter than a gameplay cue.
Motes are small, faint and slow, and they never travel toward the player as a group:
the wind crosses the northern trail so that drifting ice cannot be mistaken for incoming fire.
Growths pulse slowly and never flash like an attack windup.
Ambience casts no light and makes no sound.

Wind belongs outdoors.
It is weaker behind a settlement's walls,
and it dies away once the player is under a roof or in a cave.

The aurora shimmers without moving the sky.
Only the curtains brighten and fade, so the stars, dust lane and Charon stay where players learned them.
The change is small enough that the filtered reflections and terrain lights can remain fixed.
The [ambient motion views](images/ambient-motion.jpg) show the curtains ten seconds apart,
exhaust over an occupied home and spores in Hushcap Caverns.

Every effect follows one clock that runs only during play.
Ice, spores, exhaust and dust are fixed sets of motes placed by a shader,
the aurora is a sky shader that adds light over the baked panorama,
and each growth pulses by changing the glow of its own material.
Nothing spawns during play, pausing holds every effect in place, and long sessions cost no more than short ones.
Sources attach to the imported scene nodes they decorate,
so they follow placement edits and leave with [their Area](area-residency.md).
The node names, mote styles, wind and growth pulse live in [`src/world/ambient.rs`](../../src/world/ambient.rs).
How motes move and fade is in [`ambient_motes.wesl`](../../assets/shaders/ambient_motes.wesl),
and the curtains' shape and shimmer are in [`aurora_shimmer.wesl`](../../assets/shaders/aurora_shimmer.wesl).

## Characters and creatures

Keep the Plutonians' compact, faceted proportions and prominent silhouettes legible from behind, where players see them most often.
Gear should fit the body and remain identifiable by its large shapes and material blocks during movement.
For creatures and alien growth, use distinctive outlines and repeated anatomical or fungal forms that belong in the same faceted world.
Make threats readable before adding small details, and preserve contrast between their forms and the terrain.

## Applying the style

Use the existing Blender sources in `art/` and their corresponding runtime models in `assets/models/` as references.
Compare new work with the outpost, Old Relay, Plutonian, crossing wagon and nearby creatures in their intended scenes.
Check the silhouette at gameplay distance, material separation in shadow, and the prominence of any glow.
For animated or wearable assets, also inspect the shape in motion and where it attaches to the character.
Follow the [Blender workflow](../contributing/blender_workflow.md) for exporting and validating finished assets.
