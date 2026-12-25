# Configuration Design

This document describes the general configuration file owned by `src/config.rs`,
its location rule, its TOML format, and its failure contract.
Keybinds, master volume, music volume, effects volume, VSync, anti-aliasing, SSAO, bloom, directional shadows, auto-tracking new quests, tutorials, and mouse sensitivity share the same document.

## Location

The config file is `config.toml` inside a `plutonian-rpg` directory under the config home.
`config_path()` in `src/config.rs` resolves it as
`$XDG_CONFIG_HOME/plutonian-rpg/config.toml` when `XDG_CONFIG_HOME` is absolute,
else `~/.config/plutonian-rpg/config.toml` when `HOME` is absolute,
else `%LOCALAPPDATA%\plutonian-rpg\config.toml` on Windows when `LOCALAPPDATA` is absolute,
else configuration is unavailable.
This mirrors how saves resolve in [`src/paths.rs`](../../src/paths.rs) under `$XDG_DATA_HOME`,
with the same absolute-path posture:
when no directory resolves, the game runs on defaults and persists nothing.
The parent directory is created on the first write.
Smoke runs and tests use isolated temporary files
so they never touch the player's real configuration.
Launching with `--config-dir <dir>` points both loading and saving
at `<dir>/config.toml` instead of the XDG path,
the same relationship `--save-dir` has to the saves inside it.
The precedence is smoke isolation first, then `--config-dir`, then XDG:
a smoke run ignores `--config-dir`,
just as smoke save runs ignore the player's save directory.

## Format

The file is one TOML document, chosen because it is easy to edit by hand.
The top-level `master_volume` number is a linear level from `0.0` (mute)
to `1.0` (full volume), defaulting to `1.0` when absent.
The top-level `music_volume` and `effects_volume` numbers are linear levels on the same scale,
each defaulting to `1.0` when absent,
so a mix saved before these keys existed loads unchanged.
Every sound is categorized as Music or Effects when it starts:
all one-shot effects are Effects,
and the looping music tracks are Music.
Its audible gain is its authored source gain multiplied by its category level
and then by Master,
with each factor applied exactly once.
The authored source gain is retained on the playing sound,
so changing a level, muting Master, and restoring it
recomputes the gain from the original value
instead of scaling an already-scaled one,
and sounds started afterwards begin at the current levels.
Level changes apply to sounds already playing without restarting them.
Spatial sounds keep their emitter placement and spatial settings;
only their sink volume is scaled,
so distance attenuation is preserved.
The Sound page offers one slider per level,
all driven by the shared widget in [`src/ui/settings/slider.rs`](../../src/ui/settings/slider.rs),
in steps of `0.05` from the keyboard.
A Music edit is inaudible when nothing is playing,
so the page then notes that the level is saved for future playback.
It decides this from whether any Music-categorized sound exists,
not from the game state,
so it stays correct as the soundtrack changes.
The top-level `mouse_sensitivity` number is a multiplier on mouse look,
defaulting to `1.0` when absent,
which leaves the tuned turn rate unchanged.
It scales horizontal and vertical motion equally,
before the pitch limits,
so the limits themselves never move.
Camera zoom and the menu pointer are unaffected.
Settings offers `0.1` to `3.0` in steps of `0.05`;
the bounds are named constants in [`src/config.rs`](../../src/config.rs).
The top-level `vsync` boolean paces presented frames to the display refresh when `true`
and uncaps frame pacing when `false`,
defaulting to `true` when absent.
Window creation takes its present mode from this key,
and toggling it in Settings applies the change to the open window immediately
and rewrites the file at once, like the other settings.
The top-level `anti_aliasing` string selects the gameplay camera's anti-aliasing mode:
`"off"`, `"msaa_4x"`, `"smaa"` (SMAA High preset), or `"taa"`.
It defaults to `"msaa_4x"` when absent,
applies immediately to `FollowCamera` without restarting,
and rewrites the file at once when changed in Settings.
While SSAO is active on `FollowCamera`,
a saved `"msaa_4x"` preference temporarily resolves to SMAA High without overwriting the saved key,
so turning SSAO off restores MSAA 4× unless the player explicitly selects another mode;
explicit `"off"`, `"smaa"`, and `"taa"` selections are preserved unchanged,
and an unavailable SSAO effect never forces a fallback.
The top-level `ssao` boolean enables screen-space ambient occlusion on `FollowCamera` when `true`
and disables it when `false`,
defaulting to the renderer's default state when absent.
Toggling it in Settings applies immediately from Title or Pause without restarting
and rewrites the file at once, like the other settings,
and the choice is kept across menu reopening, Area transfers, loading, and new games.
On hardware without the storage-texture support SSAO requires,
Settings reports the effect as unavailable,
never as active,
and toggling it leaves the saved preference unchanged;
the developer console command remains a session-only runtime toggle
and does not rewrite the file.
The top-level `bloom` string selects the gameplay camera's bloom quality:
`"off"`, `"low"`, or `"high"`.
It defaults to `"high"` when absent,
which is the tuned world appearance.
`"low"` keeps the same intensity
but caps the largest bloom mip dimension at `256`,
reducing the resolution of the glow around bright objects.
`"off"` skips the bloom pass entirely.
Changing it in Settings applies immediately to `FollowCamera` without restarting
and rewrites the file at once,
without disturbing anti-aliasing or the other effects.
The bloom pass is also skipped in the Boot, Title, Loading, and Failed states regardless of this choice,
but the saved choice is retained and still shown in Settings,
so leaving a suppressed state renders the chosen quality
and never re-enables an `"off"` choice.
The top-level `directional_shadows` string selects the surface key light's shadow quality:
`"off"`, `"low"`, or `"high"`.
It defaults to `"high"` when absent,
which is the default cascade configuration with contact shadows enabled.
`"low"` keeps contact shadows
but shortens the distance at which sunlight casts shadows and uses fewer cascades,
giving up distant shadows to lower the rendering cost while keeping those near the player.
The exact values are named constants beside `cascade_for_quality` in
[`src/world/world.rs`](../../src/world/world.rs).
`"off"` disables both shadow maps and contact shadows on the key light
while keeping its illumination unchanged.
Changing it in Settings applies immediately to the active surface key light
and to each key light as it spawns,
so a choice made indoors takes effect on returning to the surface,
and rewrites the file at once,
without disturbing the aurora fill, local lights, interior lighting, or the art preview.
The top-level `auto_track_new_quests` boolean checks a quest automatically when it starts
when `true`,
and leaves newly started quests unchecked when `false`,
defaulting to `true` when absent.
It is a preference about future starts only:
toggling it in Settings never rewrites the current tracked list,
a fresh run applies it before its first quests start,
and a loaded journal adopts it after load-time reconciliation settles,
so quests started while restoring a save stay unchecked
and only activations after loading honor it.
The top-level `tutorials` boolean shows contextual tutorial popups when `true`
and suppresses them when `false`,
defaulting to `true` when absent.
Toggling it in Settings applies immediately
and rewrites the file at once,
persisting across launches and characters without touching saves:
turning it off clears active and waiting tips,
and turning it back on considers only currently relevant help,
leaving quest progress, tracking, rewards, interaction prompts, keybindings, and unrelated settings untouched.
Keybinds live in a `[keybinds]` table mapping each `Control` to its binding.
A control with only a primary binding maps to a single string;
a control with a secondary maps to an array of two strings.
The string `none` denotes an empty slot in either position.
When both slots are empty the value is `"none"`;
when only the primary is empty the value is `["none", "<secondary>"]`.
Omitted controls normally retain their defaults.
The written file carries a comment header saying it is safe to edit by hand,
that deleting the file resets everything to defaults,
and that an invalid file stops the game with an error naming the problem.

Control keys are stable snake-case names such as `forward` and `off_hand_attack`,
defined by `Control::config_key`, not display labels.
Binding strings are stable human-readable names:
keyboard keys use their `KeyCode` variant names such as `KeyW` and `Space`,
and mouse buttons use `MouseLeft`, `MouseRight`, `MouseMiddle`,
`MouseBack`, `MouseForward`, and `MouseOther(N)` for auxiliary buttons.
Every binding the settings capture flow can produce round-trips exactly,
including the mouse-bound attack controls and secondary bindings.

## Loading

`SettingsPlugin` loads the bindings once at startup,
so every consumer reads the configured bindings from the first frame.
A missing file is a first run, not an error, and loads defaults.
Omitted controls normally keep their defaults,
so hand edits and new controls stay forgiving.
The Equipment, Character, and Powers shortcuts,
and Use consumable stay unbound
if they are omitted and their default key would conflict with an existing binding.
Menu Action's slots yield independently:
an omitted entry whose default E conflicts loses only its primary,
leaving Enter bound,
and one whose default Enter conflicts loses only its secondary,
leaving E bound.
Explicit entries load as written.
Two screens deliberately use fixed keys.
The [developer console](developer-console.md) takes keyboard focus and pauses play
so typing commands cannot activate gameplay bindings.
Ordinary menus must use configured bindings for both input and prompts.

The name-entry screen also handles input directly.
It confirms on Enter itself, whatever Menu Action is bound to,
because it is text entry:
Menu Action's default primary (E) has to stay typable,
and a stored config without the Enter secondary must still be able to proceed.
No keybind is consumed on that screen,
so the hard-coded Enter conflicts with nothing.
An out-of-range master, music, or effects volume is clamped to `0.0`–`1.0`.
An entry that is not a number is a broken config,
for the music and effects levels just as for master.
An out-of-range `mouse_sensitivity` is clamped to the Settings range,
and an entry that is not a number, `nan` included, is a broken config.
`nan` is a broken config for the volume levels too.
A `vsync` entry that is not a boolean is a broken config too.
An `anti_aliasing` entry that is not a string or does not name `"off"`, `"msaa_4x"`, `"smaa"`, or `"taa"` is a broken config too.
An `ssao` entry that is not a boolean is a broken config too.
A `bloom` entry that is not a string or does not name `"off"`, `"low"`, or `"high"` is a broken config too.
A `directional_shadows` entry that is not a string or does not name `"off"`, `"low"`, or `"high"` is a broken config too.
An `auto_track_new_quests` entry that is not a boolean is a broken config too.
A `tutorials` entry that is not a boolean is a broken config too.
Unknown top-level tables are ignored:
sections this build does not know are not this build's business.
Anything else is a broken config and panics:
malformed TOML, a `[keybinds]` value that is not a string or binding array,
an unknown control name, or a binding string naming no key or mouse button.

## Saving

When a binding changes through the settings UI,
a successful `Keybinds::assign` from the capture flow,
clearing either slot with Delete, or a confirmed Reset Bindings,
the file is rewritten immediately with the full current `[keybinds]` table.
Choosing Reset Bindings only opens a confirmation prompt
and rewrites nothing;
the file is rewritten once the reset is confirmed in the prompt.
The write is synchronous, never deferred to exit,
so a crash right after a rebind cannot lose it.
The volume and mouse sensitivity sliders write on each keyboard step, click and drag release,
not on every frame of a drag.
Rewriting any one setting preserves the others and any other top-level tables,
and writes through a temporary file plus rename like game saves.
Code paths that build `Keybinds` directly in tests and headless runs
never touch the file.

## Failure contract

A broken config panics during startup load.
There is no recovery UI, no backup, and no silent fallback:
a hand edit that breaks the file must be loud, not hidden.
The panic message names the config file's full path,
the specific problem (the TOML parse error, the unknown control name,
or the unrecognized binding string and the control it was assigned to),
and the remedy: fix the entry, or delete the file to reset to defaults.
