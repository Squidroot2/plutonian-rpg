# Title screen backdrop

The title screen plays the settlement beneath Charon with slow, atmospheric motion behind a still menu.
The backdrop's mood follows the cold, inhabited tone in [Art style](art-style.md):
drifting valley mist and a faint breathing of distant sky light,
with the warm windows and cyan beacon staying calm anchors in the scene.

## Decisions and reasoning

The backdrop layers a custom UI material over the static `title.png` artwork
instead of panning the camera or replacing the painting.
Moving the painting itself would shift the moon, peaks, and buildings out of their composed positions
and risk exposing unpainted edges at unusual window aspect ratios.
Layering translucent mist and sky light keeps the composition intact
while giving the scene slow movement that suits the cello and horns of *Ashes of the Old World*.

The animation runs on its own title-clock phase, never on music playback position or audio events.
It must feel alive whether the player is listening to the score, muted, or with music files still loading.

Motion belongs only to `Title`.
Title entities despawn on exit, so the backdrop layers are removed on leaving
and rebuilt once on return with no stacked duplicate layers.
The overlay sits between the still image and the existing left-to-right dark legibility gradient,
so the menu side of the screen keeps its contrast even where mist or aurora light drifts behind it.

## Implementation

[`src/ui/title/backdrop.rs`](../../src/ui/title/backdrop.rs) defines `TitleAmbienceMaterial`
and spawns its `MaterialNode` overlay inside the title screen root
immediately after `TitleBackdrop` and before the legibility gradient in
[`src/ui/title/title.rs`](../../src/ui/title/title.rs).
Both nodes share `backdrop_layout()` so shader UVs match the stretched artwork at every window size.
Every non-interactive backdrop layer, including the overlay, sets `Pickable::IGNORE`.

[`assets/shaders/title_ambience.wesl`](../../assets/shaders/title_ambience.wesl)
draws the aurora curtains, Charon's halo, and two valley mist banks from one normalized `phase` uniform in `[0, 1)`.
Every time-dependent term uses an integer harmonic of `TAU * phase`,
so the field at `phase = 1` is identical to `phase = 0` and the loop wraps with no jump.
The wave vectors set a slow unidirectional drift with enough spatial variation to billow rather than slide rigidly.

`TitlePlugin` adds `TitleBackdropAmbiencePlugin`, which runs `animate_ambience` in `Update`
gated on `GameState::Title`.
Because the entity and its material advance only in that state,
motion stops outside the title screen and resumes from the start of its cycle on re-entry.
