# Recognising Plutonians

Players should recognise named Plutonians approaching or walking away
at normal third-person distance, even in dim light and without nameplates.
Each person needs a distinctive silhouette and a second cue
that stays readable in their usual kit,
within the broad facets and restrained palette of the [art direction](art-style.md).
The player serves as the neutral reference for one shared body,
one skeleton, and one animation library.

## Shared body and collision

Every Plutonian shares the same collision radius,
and the humanoid [navigation mesh](navigation.md) is generated for it.
Appearance never alters collision radius, reach, stats, or loot,
so a person's look can change without affecting doorway clearance or combat hitboxes.
Adding a new named speaker requires only a profile combination
rather than a new rig or full-body export.

## Profile layers

Each NPC's look is authored under its stable `NpcId`
in the [NPC catalog](../../data/npcs/catalog.npc.ron),
using semantic keys rather than asset paths or mesh indices.
Omitted fields inherit the neutral player body and default materials.
Identity never depends on spawn order, area, or random selection.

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
  Both growths and markings carry a faint self-illumination below eye-light brightness
  so their outlines survive Pluto's dark terrain even when hue is lost.
- **Role tints**: cloned per-role material tints applied from the original source material
  so rebinding never compounds tints or alters neighbours.

## Persistence and review

No appearance state is stored in saves.
On spawn, area re-entry, or checkpoint restoration,
the actor's visual child is rebuilt from its catalog profile
and reconciled against its restored equipment.

Profiles are verified visually using the
[recognition review](../contributing/verification.md#recognition-review)
roster capture under game lighting, checking front and rear silhouettes
in both lamplight and darkness.

## Implementation

Profile data lives in [`data/npcs/catalog.npc.ron`](../../data/npcs/catalog.npc.ron).
[`crates/plutonian-game/src/appearance.rs`](../../crates/plutonian-game/src/appearance.rs) binds profiles, growths, markings,
helmet suppression, and role tints,
while [`crates/plutonian-game/src/body_build.rs`](../../crates/plutonian-game/src/body_build.rs) applies morph-target build weights
and widens skinned bounds to prevent edge culling.
