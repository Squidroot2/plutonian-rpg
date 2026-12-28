# Plutonian Appearance

Players should recognise named Plutonians approaching or walking away
at normal third-person distance, even in dim light and without nameplates.
Each person needs a distinctive silhouette and a second cue
that stays readable in their usual kit,
within the broad facets and restrained palette of the [art direction](art-style.md).
A neutral body is the reference every look is measured against,
with one shared body, one skeleton, and one animation library.
The player may choose their own look from the same traits as everyone else,
and wears the neutral one until they do.

## Shared body and collision

Every Plutonian shares the same collision radius,
and the humanoid [navigation mesh](navigation.md) is generated for it.
Appearance never alters collision radius, reach, stats, or loot,
so a person's look can change without affecting doorway clearance or combat hitboxes.
Adding a new named speaker requires only a profile combination
rather than a new rig or full-body export.

## Profile layers

Player and NPC looks share one profile, validation, and binding path,
so a trait added for one is available to the other.
Each NPC's look is authored under its stable `NpcId`
in the [NPC catalog](../../data/npcs/catalog.npc.ron),
using semantic keys rather than asset paths or mesh indices.
Omitted fields inherit the neutral body and default materials.
NPC profiles come only from the catalog, and identity never depends on spawn order, area, or random selection.

The player's profile comes from choices made for a new run.
Their height stays within a tighter range than the catalog permits,
because the camera and collider are tuned for the neutral body.

A profile layers four independent visual traits:

- **Scale and build**: uniform visual scale paired with tested morph-target presets
  on the shared body and fitted garments, keeping soles and equipment sockets stationary.
  Rigid body armour hides much of the torso silhouette,
  so armoured characters also rely on a secondary cue.
- **Head growths**: crystal anatomy mounted on the head bone with no slot, stats, or loot.
  Wearing a helmet suppresses the growth unless the pair is explicitly cleared in motion,
  and removing the helmet restores it automatically.
- **Markings**: identifying dress such as bands, stripes, collars, or wraps
  mounted outside body armour so they remain visible even under helmets and plate.
  The shoulder band and centre stripe are cloth that hangs close to the body,
  so each has a fit for the bare cloak and for every body garment,
  and shows the one made for what is worn.
  Both growths and markings carry a faint self-illumination below eye-light brightness
  so their outlines survive Pluto's dark terrain even when hue is lost.
- **Role tints**: cloned per-role material tints applied from the original source material
  so rebinding never compounds tints or alters neighbours,
  and removing a tint restores the original material.
  The roles are skin, phosphor, eyes, nacre ridge, cloak, growth, and marking.
  The cloak tint also colours the main weave of worn robes,
  which would otherwise hide it.
  A surface that glows is tinted in both its base colour and its light,
  keeping the light as strong as authored
  so a dark colour never costs a person their glow.
  Eye light must stay readable against every skin in lamplight and darkness.
  The nacre bands on the sensory horns and the scales on the back of the crown share one colour
  and keep a softer glow so the eyes stand out.

A changed profile updates a live character in place, without respawning its body,
so a look can be previewed while it is being chosen.

## Character creation

A new game begins with the look, before the name and the profession,
so the player meets their character before naming it.
The screen offers a few named heights spanning the player's range, every build, growth, and marking,
"none" for a growth or marking, and the curated swatches for each colour.
A growth or marking colour is unavailable while that piece is not worn,
and a colour kept for a piece that is no longer chosen is dropped on confirmation.
**Randomize** draws only from the offered choices, and **Reset** returns to the neutral look,
so accepting the defaults gives exactly the neutral player.
Backing out keeps the look and name one step at a time;
only the title menu forgets them, so the next new game starts neutral.
Loading a save never opens the screen, because the look is part of the saved identity.

The preview is the real character idling on a turntable,
dressed through the same binder as everyone in the world,
so the preview and the world cannot drift apart.
The camera frames the tallest choice rather than fitting each one, so heights compare.
The profession is not chosen yet, so the preview wears no starting gear.
The screen loads only the character itself,
leaving the rest of the game's assets to the loading screen,
and its stage, camera, lights, and render target go when it closes.

## Player swatches

Players pick each role's colour from a small curated set rather than a free colour picker,
so every choice stays within the [art direction](art-style.md)
and readable against dark terrain.
Each set opens with the authored colour, which is the absence of a tint,
followed by colours drawn from the world's mineral grays, muted violets,
cold sea greens, deep-ice blues, and restrained ambers.
Phosphor swatches are the most saturated because they are light sources,
and cyan remains the Plutonian default.
Swatches have stable semantic keys for menus to list,
while NPC tints stay free-form in the catalog.

## Persistence and review

The player's profile is part of their identity,
so [checkpoints](saves.md) save it under the same semantic keys
and a save naming an unknown or invalid trait is unreadable.
NPC looks are never saved.
On spawn, area re-entry, or checkpoint restoration,
an NPC's visual child is rebuilt from its catalog profile
and reconciled against its restored equipment.
The player's visual child is built the same way whenever a session starts:
from the checkpoint's profile when one exists,
and otherwise from the look chosen for the new run,
including when death restarts a run that was never saved.
Every growth and marking loads once when the game starts,
whether or not anyone wears it,
so character creation and the world share one set.
The loading screen waits for them and names a broken one,
and a character whose piece has not finished loading wears it as soon as it does.

Profiles are verified visually using the
[recognition review](../contributing/verification.md#recognition-review)
roster capture under game lighting, checking front and rear silhouettes
in both lamplight and darkness.
Player swatches have their own [swatch review](../contributing/verification.md#swatch-review)
under the same conditions,
with eye and nacre colours checked against every skin.

## Implementation

The shared profile and its style registries live in
[`crates/plutonian-game/src/content/plutonian_appearance.rs`](../../crates/plutonian-game/src/content/plutonian_appearance.rs),
and the player's choice in [`crates/plutonian-game/src/player/player.rs`](../../crates/plutonian-game/src/player/player.rs).
Player heights and swatches live in
[`crates/plutonian-game/src/content/appearance_swatches.rs`](../../crates/plutonian-game/src/content/appearance_swatches.rs).
The character creation screen lives in
[`crates/plutonian-ui/src/title/creation.rs`](../../crates/plutonian-ui/src/title/creation.rs),
with its preview in [`creation_preview.rs`](../../crates/plutonian-ui/src/title/creation_preview.rs).
NPC profile data lives in [`data/npcs/catalog.npc.ron`](../../data/npcs/catalog.npc.ron).
[`crates/plutonian-game/src/appearance.rs`](../../crates/plutonian-game/src/appearance.rs) binds profiles, growths, markings,
helmet suppression, and role tints,
while [`crates/plutonian-game/src/body_build.rs`](../../crates/plutonian-game/src/body_build.rs) applies morph-target build weights
and widens skinned bounds to prevent edge culling.
