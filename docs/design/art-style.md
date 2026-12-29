# Art style

## Direction

The Plutonian is an alien, dark, and mysterious exploration RPG on a fictional Pluto.
Its world should feel cold and ancient, yet inhabited:
small settlements and working equipment offer points of warmth within a much larger, unfamiliar landscape.
Favor an otherworldly sense of discovery over realistic space hardware or horror spectacle,
and let each place suggest a history without explaining every detail.

## Shape and construction

Use stylized geometry with visible, deliberate facets and clear silhouettes.
Give curved anatomy, joints, and mechanical collars enough planes to catch a narrow highlight as the camera moves,
while keeping larger, irregular facets on fractured rock.
Build forms from broad planes and simple volumes,
adding detail where it explains construction, scale, or function.
Avoid fine surface noise and photorealistic ornament that disappear at normal third-person camera distance.

Contrast angular terrain and crystalline features with the more ordered shapes of inhabited structures.
Nivalis uses compact, sheltered buildings with simple framed openings;
the Old Relay uses monumental, regular architectural forms and repeated luminous lines.
Equipment and vehicles should look practical and repairable,
built from plates, frames, fasteners, basalt ceramic, woven fabric, and salvaged alloy.
Avoid ordinary wooden construction or medieval silhouettes:
the setting is alien, not Earth's past.

## Color, materials, and light

Build the world around graphite, mineral gray, muted violet, and cold sea green,
keeping blue in deep ice and distant shadows.
Keep overhead light low enough for distant slopes to fall into shadow,
using a faint grazing light to separate silhouettes
while nearby fixtures reveal the color of stone, fabric, and skin.
Use restrained warm amber light for inhabited spaces and working machinery,
and cyan light for waystones and luminous features.
Keep these accents concentrated so they act as landmarks without washing out nearby shapes.

Vary ambient fill, distance fog, color grading, and bloom subtly by Area, Nivalis Basin region,
and shelter exposure so each space keeps its own mood:
amber shelter in the Crossing Inn (building across its doorway while the approach is lit by its fixtures),
silver-blue ice along open trails and Nivalis (where warmth comes from fixtures rather than a screen-wide shift),
teal fungi against violet shadow in Hushcap Caverns,
crisp cyan lines in the Old Relay,
deep blue darkness with concentrated brood amber in the Worm Nest,
thin, clear, colder air on the high ice around Clara Abbey,
where the spire reads from far down the ridge and low amber fills its rooms,
and darker, fractured ice on the Trapper's Ridge,
where camp amber, burrow red and the Clan's cold violet each mark one destination.
Blend atmosphere smoothly across walkable boundaries
and snap immediately during an Area transfer so no stale fog leaks across loads.
Use short contact shadows to ground boots and props in dim or flat light.

Favor simple, mostly matte material regions with readable value changes across facets.
Polished clasps and blades catch narrow highlights as the player turns,
while woven fabric and basalt scatter light.
Scoured ice gains depth through low, wind-rounded relief rather than a mirror finish:
smooth ice appears where boots and wagons pass,
and paler frost gathers against walls, waystones, and cliffs.
The [Nivalis and trail views](images/surface-roughness.jpg),
[shortsword views](images/shortsword-roughness.jpg),
and [scoured ice views](images/scoured-ice.jpg) illustrate these material contrasts.
Judge colors under actual in-game lighting rather than a neutral modeling viewport.

## Polar night and title backdrop

The sky draws the eye beyond the settlement:
stretches of near-black space between narrow green aurora curtains and a broken violet dust lane,
with bright stars and a distinct, cratered Charon catching the same light as the cliffs.
The same sky hangs over every open-sky Area, the high ice around Clara Abbey and the Trapper's Ridge as well as Nivalis Basin.
It stays clear of terrain fog and is gone when the player goes underground.
Low on the horizon, [distant backdrops](area-residency.md#suggesting-what-lies-beyond) suggest neighboring outdoor Areas
in the shadowed blues of far slopes, with at most one small accent light.
Use [filtered light from the panorama](../contributing/blender_workflow.md#polar-environment-maps)
to give exposed ice and armor a broad reflection outdoors,
dropping that contribution under solid roofs and in caves so shelter feels enclosed.

The title screen presents static title art layered with subtle shader atmosphere
that echoes the polar night without competing with the menu.
Its motion runs independently of audio playback so visual pacing never couples to music state.

## Ambient motion

Let still places breathe:
ice drifts low across open ground, spores rise from luminous fungi,
exhaust vents from working equipment, dust hangs under indoor lamps,
and amber growths in the Worm Nest slowly swell and dim.
The aurora shimmers gently while keeping stars, dust lane, and Charon fixed in place
(see [ambient motion views](images/ambient-motion.jpg)).

Keep every ambient effect quieter than a gameplay cue.
Motes are small, faint, and slow, never moving toward the player as a group,
and growths pulse too slowly to read as an attack windup.
Ambience casts no light, makes no sound, pauses cleanly when gameplay pauses,
and follows [Area residency](area-residency.md) by attaching to the scene nodes it decorates.
Wind belongs outdoors, weakens behind settlement walls, and dies away under roofs and in caves.

## Characters and creatures

Keep the Plutonians' compact, faceted proportions and prominent silhouettes legible from behind,
where players see them most often.
Gear should fit the body and remain identifiable by large shapes and material blocks in motion.
Give creatures and alien growths distinctive outlines and repeated anatomical or fungal forms
that preserve strong contrast against the terrain.

## Applying the style

Use the Blender sources in `art/` and runtime models in `assets/models/` as references,
comparing new work against existing architecture, gear, and creatures in their intended scenes.
Verify silhouettes at gameplay distance, material separation in shadow, and glow prominence.
Follow the [Blender workflow](../contributing/blender_workflow.md) for exporting and validating assets.
