# Developer console

The [console](../../src/ui/console/plugin.rs) is available in every desktop build
so testers can reproduce problems on the same build that exhibited them.
Opening it pauses gameplay and animations in a dedicated state.
This lets the player type commands without triggering attacks, movement or menu shortcuts.
The console takes precedence over gameplay bindings while open.
Backtick opens it from unobstructed play.
Escape or backtick returns to play.

Commands use the console's history and completion interface.
The [command definitions](../../src/ui/console/commands.rs) supply usage and argument suggestions.
The console indexes suggestions at startup before asynchronous catalog validation finishes.
Item suggestions therefore use a snapshot from the same data root.
The command observer resolves grants against the validated live catalog.

Separate [HUD readouts](../../src/ui/console/hud.rs) let testers monitor movement and placement
without leaving the console open.
The current area and player transform use catalog X, Y, Z order.
The height is the player's origin,
which can differ from a pickup's final height after grounding.

The `ssao` command toggles gameplay screen-space ambient occlusion on `FollowCamera` at runtime
so testers can compare visuals and GPU pass timings.
Settings owns the persisted preference for the same effect:
the command switches the shared runtime preference for this session only
and does not rewrite `config.toml`,
so Settings shows the console's choice while it lasts
and a later Settings change persists the then-current value.
When the GPU lacks the required storage textures,
the command reports that SSAO is unavailable and leaves the normal rendering path unchanged.

## Editing a character

God mode lets testers observe damage and recovery
while remaining able to act at zero health.
Combat checks for defeat separately from an empty health pool.
Disabling protection at zero therefore triggers normal death.
The flag belongs to the live player and is absent from checkpoints.

Rank edits change base attributes within the same bounds accepted by saves.
They bypass point spending so testers can compare builds at the same level.
The normal attribute systems recalculate derived capabilities.
The item listing follows catalog order and shows the ID alongside the name
so newly authored items are available without a UI change.
Grants use the normal inventory rules for stacks and unique items.
Both ranks and items persist through normal saves.

## Editing perks

Testers need to compare builds at a fixed level,
try one perk and play with the whole catalog mastered.
The `skill.*` commands edit the player's confirmed ranks and the shared skill-point pool,
never level or attribute points,
so an edited build behaves exactly like an earned one
and its effects apply when play resumes.

Points stay accounted for.
`skill.grant` adds to the pool and to the recorded granted total.
`skill.set` and `skill.max_all` spend from the pool
and grant whatever it lacks,
so a low-level character can reach any build.
Lowering a rank or running `skill.clear` refunds into the pool.
Granted points are ordinary pool points:
the sleep screen spends them and checkpoints keep them.

Two independent switches let `skill.set` skip attribute minimums or path connectivity.
They are developer overrides only:
purchase checks in the sleep screen never read them,
and they reset on load and title.
`skill.max_all` ignores both rules without them,
because a low-level character meets few attribute minimums.
Turning a switch off keeps the existing ranks and their effects
and only gates later increases.
With `ignore_paths` off,
a removal that would disconnect other learned perks is refused as a whole,
matching the sleep screen's undo rule.

Exceptional builds persist.
Attribute minimums and connectivity gate buying a rank,
so checkpoints, loading and the sleep screen do not recheck confirmed ranks against them;
they still reject unknown perks, ranks above the cap and an unbalanced point account.
Keeping the strict checks for unedited saves would have needed a marker in the save format.
The cost is that a build made illegal by a bug or a hand-edited save loads too.

The commands live in [`skills.rs`](../../src/ui/console/skills.rs)
beside the other console commands
and reuse the purchase rules in [`src/skills.rs`](../../src/skills.rs).
Each command edits a copy of the build,
so a rejected command changes nothing.

## Movement tuning trials

The console lets a tester compare the shipped gait speeds,
stamina pool, sprint drain and recovery values
with the candidate settings measured by the balance simulator,
without rebuilding the game.
The preset command selects among the shipped settings
and the three simulator reference trials:
speeds only,
a raised flat sprint drain,
and sprint efficiency with flatter pool growth
and Endurance-discounted sprint cost.
The efficiency trial is free at maximum Endurance,
while the other trials keep a constant drain at every rank.
Adjusting any speed, drain or recovery value
turns the active trial into a custom trial
until the values match a named preset again.
Speeds step by 0.5 m/s,
sprint drain by 1 stamina/s,
and recovery by half a second of refill time.
A positive step always raises recovery,
so it shortens the walking or standing refill time.
Direct edits reject values outside the supported ranges,
while steps clamp to those limits.
An observer applies validated edits to the living player,
and a step past a limit leaves the candidate unchanged.
The gait command sets whether matching movement begins at walk or run,
and the reset command returns every value,
including the start gait, to shipped tuning.

The tuning values live in the shared travel candidate
used by the simulator report,
so a trial selected at matching Endurance ranks
reproduces the report's pool, drain, recovery and gait speeds.
Only the player's speeds, sprint drain and stamina pool follow the trial.
Health, Uumma, NPC movement, aiming and blocking speeds,
burden limits and every grounding and airborne rule stay shipped,
and a meal's stamina bonus is set aside while a trial is active
because the simulator cases assume no bonuses.
Switching trials preserves the current stamina balance up to the new maximum
and never grants a free refill.
Free sprinting is shown as FREE in the live readout
and remains available on an empty bar;
leaving a free trial on an empty bar exhausts sprinting again
until the sprint input is freshly pressed.
The readout shows the active trial,
actual horizontal speed,
current gait,
current and maximum stamina,
effective sprint drain,
and walking and standing recovery rates with units,
while the panel stays at the screen edge with movement live.

Overrides survive closing the console,
so a tester can play unobstructed with a trial running.
Resetting movement,
starting a fresh run,
loading a checkpoint,
or returning to the title screen clears them.
They are never written to a save or to player configuration,
while ordinary rank and item edits keep their normal save behaviour.
Animation playback and footstep cadence follow the tuned gait speeds
for the player alone,
so foot sliding during a trial reflects the trial speeds
rather than the shipped animation rates.

See the [controls guide](../guide/controls.md#developer-console) for commands.
