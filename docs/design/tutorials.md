# Contextual Tutorial Popups

A tutorial popup is a brief instruction shown at the moment
the player can try the move it describes, in a place where trying it is safe.
It teaches controls by letting the player act immediately
rather than front-loading a manual to memorize.
*Find Your Footing*, Orren's optional movement drill,
is the first lesson built on this system,
designed so later lessons can reuse the presentation without inheriting drill content.

The journal stays authoritative for all progress:
objectives, credited steps, outcomes, and rewards belong to the [quest system](quests.md).
A popup is purely transient presentation —
it grants no credit, blocks no input, pauses nothing, requires no dismissal,
and leaves no trace in a checkpoint.
Everything taught by a popup is also discoverable through dialogue,
journal directions, and experimentation,
so disabling tutorials loses only hints.

## In-place learning and safe retry

Control advice shown too early is forgotten,
and advice shown after a failure arrives too late.
Each lesson defines an active context wide enough to present its hint
before the player must execute the move,
placing exercises where misses are harmless and repeatable
(such as the catch floor beneath the training fissure).
If a tip times out while the player deliberates,
leaving and returning to the exercise context re-arms it
so a lesson never becomes a one-time missable prompt.

## Five separate guidance layers

Tutorial popups must not blur into the game's existing guidance layers:

- **Dialogue** is in-world speech and never names control keys (see [dialogue.md](dialogue.md)).
- **Journal directions** describe routes in world landmarks, never keys.
- **Tracked titles** show only quest and objective titles on the HUD (see [quests.md](quests.md)).
- **Interaction prompts** name the key for an immediate in-range world target.
- **Tutorial popups** appear compactly above the lower HUD only while a lesson is current.

Only interaction prompts and tutorial popups may name keys.
Popups resolve the player's current bindings at display time
(describing unbound actions without inventing a placeholder key)
and phrase toggles, holds, presses, and ordered sequences accurately.

## Feature vs presentation ownership

Lessons and presentation maintain a clean split:

- The **requesting feature** owns when an exercise is eligible,
  which action or recovery advice applies, and what actual gameplay outcome credits it.
- The **tutorial presentation** owns single-tip arbitration,
  suppression while menus, dialogue, loading, death, or level-up banners obscure play,
  display timing with a minimum unobscured reading hold and fade-out,
  re-arming, the on/off preference, and binding rendering.

Between competing current requests,
recovery advice that unblocks an action (such as walking to refill stamina)
outranks the instruction for the blocked action.
Hard interrupts — disabling tutorials, loading, death, or outpost hostility —
clear active tips immediately.

## Preference and persistence

Whether tutorials are enabled is a per-player [configuration](configuration.md) preference
(defaulting on, independent of quest auto-tracking, and stored outside saves).
Active tips are derived fresh from journal state, location, and player state
and are never saved; re-enabling tutorials shows only currently eligible help.

## Implementation

Tip arbitration, lifecycle, and timing constants live in
[`crates/plutonian-ui/src/tutorial.rs`](../../crates/plutonian-ui/src/tutorial.rs).
Panel layout, fade-out, and dynamic binding formatting live in
[`crates/plutonian-ui/src/tutorial_popup.rs`](../../crates/plutonian-ui/src/tutorial_popup.rs).
The movement drill's credit zones live in
[`crates/plutonian-game/src/footing_drill.rs`](../../crates/plutonian-game/src/footing_drill.rs),
and its tip requests live in
[`crates/plutonian-ui/src/footing_tips.rs`](../../crates/plutonian-ui/src/footing_tips.rs).
Ilo's belt lantern toggle tip lives in
[`crates/plutonian-ui/src/lantern_tips.rs`](../../crates/plutonian-ui/src/lantern_tips.rs).
