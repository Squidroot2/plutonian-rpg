# Configuration Design

All user settings — keybinds, audio volumes, mouse sensitivity, display and graphics options,
quest auto-tracking, and tutorial popups — live in a single hand-editable TOML file
owned by `crates/plutonian-game/src/config.rs`.
Exact keys, defaults, valid values, and numeric bounds are defined in `crates/plutonian-game/src/config.rs`.

## Location and isolation

The game stores `config.toml` inside a `plutonian-rpg` folder under the standard OS config directory
(`$XDG_CONFIG_HOME` or `~/.config` on Linux, `%LOCALAPPDATA%` on Windows),
creating the directory on first write.
If no absolute config directory resolves, the game runs on defaults and persists nothing.

Launching with `--config-dir <dir>` redirects both loading and saving to `<dir>/config.toml`.
Smoke runs and automated tests always use isolated temporary files
and ignore `--config-dir` so they never touch a player's real configuration.

## Editing, loading, and saving

A single TOML document is used so players can inspect or edit settings by hand.
A missing file is treated as a first run and loads defaults.
Omitted keys retain their defaults (with shortcut defaults yielding cleanly if they conflict
with an existing binding), and unknown top-level tables are ignored and preserved on rewrite
so settings from other builds are never silently destroyed.

Changes made in the Settings menu apply live immediately without restarting
(including audio gain recomputed from original source levels, graphics toggles, and keybinds);
restoring default keybinds asks for confirmation before changing bindings or rewriting the file.
Rewrites are synchronous and atomic (written to a temporary file and renamed),
never deferred to exit, so a crash cannot lose a setting change.
Continuous sliders write on keyboard step, click, or drag release rather than on every drag frame.

## Fixed-key exceptions

Ordinary menus and prompts always use the player's configured bindings.
Two screens deliberately keep fixed keys:
the [developer console](../guide/controls.md#developer-console),
which captures text input and pauses play so typing commands cannot trigger gameplay actions,
and the character name-entry screen, which confirms with Enter so text keys remain typable.

## Failure contract

A broken configuration file panics at startup.
There is no recovery UI, automatic backup, or silent fallback:
a hand edit that produces malformed TOML, a wrong value type, an unknown control name,
or an unrecognized binding must fail loudly.
The error names the full file path, the specific problem,
and the remedy (fix the entry or delete the file to reset to defaults).

If the file becomes unreadable or malformed after startup,
a settings commit warns with the path and cause and leaves the file unchanged.
The setting remains applied live, and a later explicit commit reads the file again;
failed commits are not queued for replay.
