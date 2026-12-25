# Recognising Plutonians

Players should recognise a person approaching or walking away at normal third-person distance,
even in dim light and without a nameplate.
Give each person a distinctive outline and a second cue that remains visible in their usual kit.
Use the broad facets and restrained palette of the [art direction](art-style.md).
The player remains the neutral reference for one body source,
one skeleton and one animation library.

## A profile belongs to a person

Use the existing stable `NpcId` as the profile key in the [NPC catalog](../../data/npcs/catalog.npc.ron).
A profile is an authored combination of uniform visual scale,
build, growth style, body marking and optional tints for named surface roles.
An omitted profile or field inherits the neutral body at native scale,
no added growth or marking and the original materials.
Use those defaults for the player too.
Identity never depends on spawn order, area, random selection or a gender category.

Use stable semantic keys such as `broad` for a build,
`swept_fan` for a growth, `high_collar` for a marking and `cloak` for a tint role.
A shared registry maps these to build recipes,
registered model assets and exported material names respectively.
Keep paths, mesh indices, morph order and display names private to that mapping.
Changing how a build is produced must leave its key intact.

To add a named speaker, register their usual NPC ID and catalog entry,
then combine an existing build and growth with a marking or a contrasting cloak treatment.
Check the combination against the nearest lookalike in the review below.
If they are confused, change the combination first.
The new person needs neither a rig nor a full-body export.
Their armour and weapons still come from gameplay equipment.

## One collision radius

Every Plutonian has the same collision radius,
[`PLUTONIAN_COLLIDER_RADIUS_M`](../../src/player/movement.rs),
and the [`Humanoid` navigation mesh](navigation.md#size-classes) is generated for it,
so a path never runs closer to a wall than the walker fits.
It is not derived from appearance scale or build and not authored per person:
looks can change without changing what a doorway admits or what a weapon hits.
Each actor keeps its own collider height.

## From catalog to visible actor

1. Extend [NPC validation](../../src/content/npcs.rs) to reject unknown keys,
   duplicate definitions, non-finite or unsupported scales and invalid colour channels.
   Distinguish an omitted choice from a broken reference.
   Extend [offline asset checks](../../crates/plutonian-assets/src/asset_check/asset_check.rs) to resolve the registry against the exports,
   including required surfaces, growth scenes, attachment frames and build data.
   Retain the character clip, rig and gear checks.
2. [Loading](../../src/loading.rs) already waits for model dependencies and checks scenes,
   clips and named equipment bones before world spawn.
   Include referenced appearance assets in that gate.
   Report the offending profile and asset on failure before play.
   A loaded model still has no instance bones to attach to.
3. Give Nemi, guards, stationed speakers and caravan villagers the same visual binding.
   Move Nemi's scale and the [caravan's](../../src/crossing/caravan.rs) scales and coat colours into profiles,
   preserving seating, carried kit and foot contact.
   Apply scale once on the visual child relative to the authored ground anchor.
   Keep the actor transform, collision, reach and interaction distances independent of appearance.
4. On `WorldInstanceReady`, bind the instance alongside sole contact,
   animation and equipment while the scene descendants are available.
   Replace the villager-only cloak swap with a shared binder.
   For each requested role, clone the original material (for example, `Woven basalt cloak`),
   change only the intended colour and assign the new handle to matching instance meshes.
   Cache immutable variants by source handle and resolved tint for the asset lifetime.
   Always start from the source so rebinding cannot compound a tint or recolour a neighbour.
   Apply the same rule when a growth or worn scene becomes ready.
5. Keep required child scenes in the [area readiness](../../src/world/instances.rs) accounting.
   Reconcile the desired appearance whenever the instance, profile or worn visuals change,
   regardless of which observer ran first.
   Reuse matching children and remove obsolete ones with their owner.
   Exercise repeated readiness with two differently tinted NPCs beside the neutral player.

Checkpoint restoration rebuilds living NPC kit from the catalog.
[Live area restoration](../../src/save/live.rs) can restore a whole actor transform after spawning.
Derive the visual child from the same ID on each spawn and reconcile against the final restored kit.
Never multiply restored scale or reset inventory to apply a look.
Caravan arrival and auditor relocation follow the same rule.
No appearance state goes into saves.

## Crystals and helmets

Use the existing animated `head` bone as the sole growth mount.
Model against the shared skull in character rest space,
then convert through the inverse exported head rest transform using the same
[attachment frames](../../scripts/blender/assets.py) as worn helmets.
The growth origin, axes and units match that bone,
so an identity local transform places the rigid child correctly.
Keep the skull contact surface fixed across builds.

The growth is anatomy with no slot, stats or loot.
[Equipment](../../src/equipment.rs) owns the helmet.
When a helmet visual is requested, suppress the growth before showing the helmet.
Assume every pair conflicts unless explicitly cleared together in motion.
Restore the same growth after the helmet leaves,
including when equipment changes during loading.
Keep at most one growth child and none for the absent style.
Never hide the whole head or remove a helmet to make a profile legible.

A profile names its growth in the catalog, as in `growth: Some(swept_fan)`.
[The appearance binder](../../src/appearance.rs) mounts it and lists the cleared helmet pairs;
that list is empty until a pair has been checked in motion.

![Nemi's low cluster from the front and rear](images/head-growth-mounted.jpg)

## Markings

A marking is identifying dress, such as a band, stripe, collar or wrap,
mounted rigidly on the animated `spine` bone outside any body armour.
It exists because a helmet hides the growth and rigid armour hides most of the build,
which leaves two guards in the same kit with nothing else to tell them apart.
Like a growth it has no slot, stats or loot,
so recognition never changes what a person can take, wear or resist.
Changing a person's armour to make them recognisable would do all three.

A marking always shows.
Shape it to clear the arms, holsters and helmets through the idle, walk and run clips,
and make the direction of its main line the cue:
a level band against an upright stripe survives distance, darkness and the loss of hue.

Two markings meet the arms on purpose.
The shoulder band is a yoke over the shoulder armour that already encloses the upper arm,
and the waist wrap circles the body where the shared mantle itself passes through the hanging arms.
Narrowing either to avoid that would lose the shape people recognise.

Growths and markings carry a faint light of their own.
Pluto has no daylight, and unlit ground leaves pale cloth and crystal as dark as everything else.
Keep that light well below the eyes and horn lights,
so it draws an outline without reading as a lamp.

[The appearance binder](../../src/appearance.rs) mounts and reconciles both kinds of piece the same way.
The [marking sources](../../scripts/blender/markings.py) are authored on the shared body.

## Build choice and proof

Builds are modest glTF morph targets from shape keys on
[the shared body](../../art/plutonian.blend).
The proof below passed, so the shared-build fallback stays unused.
Expose tested presets rather than arbitrary mixtures.
Vary torso and shoulder volume within the fixed joint layout.
Keep soles, neck contact, grips, holsters and other socket landmarks stationary.
Uniform scale alone preserves proportions and cannot separate two similar silhouettes.

Give fitted skinned layers corresponding shapes driven by the same preset.
Mask permanently covered faces only where no pose or equipment swap exposes a hole.
Rigid plates and helmets follow bones and need clearance across the supported range.
Bound each affected mesh conservatively for deformation and animation,
including the widest clothed pose, and check separate attachments at the camera edge.

Morphs share base geometry, skin and textures across the roster,
but each target adds vertex deltas on every affected layer and instances need weights.
A small set of exported builds simplifies fitting and bounds,
but duplicates base vertex and skin data for each resident build and multiplies export checks.
Compare loaded mesh and target memory with the whole lineup resident,
including garments and repeated instances of one build.
Share materials, textures and clips in either path.

The registry beside the profile maps each build key to weighted target names,
and [the build binder](../../src/body_build.rs) gives each instance its own weights.
Loading rejects a key whose target is missing from the export.
Clips never carry weight tracks, because a sampled track would replace a person's build while it plays.

Bevy derives skinned bounds from the undeformed vertices,
which would cull a broader body while part of it is still on screen.
Loading therefore widens each joint's bounds to enclose every registered build.
That covers every pose of every clip without disabling culling.

The body's own layers stretch together: the woven mantle and the torso beneath it share one preset.
Worn body armour stays rigid and unmasked.
Its shells sit close to the neutral mantle, most tightly at the hem,
so a broad build gains its width in the chest, upper arms and thighs.
A slim build has no such limit and narrows the mantle too.
Rigid armour consequently hides most of the torso contrast:
an armoured pair still needs a second cue beyond build.

With two targets resident, morph data costs less than two more copies of the body would,
because a target stores only position, normal and tangent deltas
while a copy repeats every vertex, skin weight and index.
Each further actor adds only its weights.
Every target spans the whole joined body, including the unshaped head,
so prefer combining existing targets in a recipe to exporting many near-duplicates.

For any new build, prove contrasting extremes through Blender export, offline decoding and actual Bevy playback.
Check target names, counts, neutral defaults and independent weights on simultaneous actors.
Existing clip validation alone cannot prove deformation.
Inspect idle, walk, run, attack and death with and without gear.
Check grounding, grip, clipping, camera-edge disappearance and unchanged gameplay reach.
If target data or weights fail the round trip,
fit or bounds cannot be made reliable, or measured costs exceed the shared-build alternative without a useful visual gain,
record the failure and export a small reusable set of fitted builds from the same source.
Keep the same profile keys, skeleton, sockets and clips.
Repeat the same proof before accepting the fallback.

## Preview and recognition review

The [roster capture](../contributing/verification.md#recognition-review) stages every person from the catalog
in their usual kit and is the usual way to preview a profile.
To judge a new shape before export,
in a disposable Blender scene link the shared rig and body,
select the profile's preset and scale, and apply preview material copies.
Place the growth and actual worn kit in their bone frames,
then scrub the proof poses beside a neutral reference and the closest roster match.
Inspect front, side and rear silhouettes, hairline contact and helmet clearance.
Discard the assembly after review.
Use [targeted exports](../contributing/blender_workflow.md) for changed shared assets only.
Compare the exported result under game lighting using the
[guard preview](../contributing/previews/guard-armor.ron) as a socket reference.

The catalog owns the exact combinations behind these contrasts.
The [lineup under game lighting](images/plutonian-roster.jpg) shows them in table order.
The [guards, Nemi and the innkeeper at their posts](images/plutonian-encounters.jpg) show the same cues in play.
Each row needs a readable cue from both directions even when hue is lost.

| Person | Front and rear recognition cue | Review scene |
| --- | --- | --- |
| Sella | Broad armoured outline with a light shoulder band wrapping to the back | Beside Orren, both helmets on |
| Orren | Narrower, taller outline with dark shoulders and a light vertical centre stripe on both sides | Same polearm and armour, then helmets off and on |
| Nemi | Tall frame in a pale cloak with a low, wide crystal cluster | Approach and walk away near the player |
| Isera | Tall caravan silhouette with a swept fan | Seated and after arrival |
| Vey | Slim frame with a split crown | Beside Orla on and off the wagon |
| Tovan | Stocky frame with a low asymmetric ridge | Beside Isera during arrival |
| Orla | Short frame with a high central crest | Rear view leaving the wagon |
| Auditor | Upright narrow fan and contrasting high collar | Before and after relocation |
| Innkeeper | Broad low fan and a light wrap around the torso | Inn interior and doorway |

Show a reviewer a named reference lineup once.
Shuffle label-free views independently for lamplight and darkness,
front and rear, standing and moving at gameplay distance.
Include the lineup and ordinary encounters from the table.
Keep location, order and unique props from giving away the answer.
Record expected and guessed IDs by view and lighting.
Revise confused pairs and repeat the shuffled test until every person is identified in each condition.
Repeat the helmet sequence while walking and compare the same views after save/load and area re-entry.
A correct catalog lookup alone cannot establish recognition.
