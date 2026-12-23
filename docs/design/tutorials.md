# Contextual Tutorial Popups

A tutorial popup is a brief instruction shown at the moment
the player can try the move it describes,
in the place where trying it is safe.
It teaches controls by letting the player act on them at once,
rather than by front-loading a manual the player must remember later.
*Find Your Footing*, Orren's optional movement drill,
is the first lesson built on this presentation.
Later lessons may request the same presentation
without inheriting the drill's content.

The journal stays authoritative for progress:
objectives, credited steps, outcomes, tracked titles,
and completion rewards are journal facts,
recorded and restored exactly as [the quest system](quests.md) defines them.
A popup is transient presentation only.
It grants no credit, blocks no input, pauses nothing,
requires no dismissal,
and leaves no trace in a checkpoint.
Everything a popup teaches is also available without it,
from in-world dialogue, journal directions, and tracked titles,
so a player who disables tutorials loses hints and nothing else.

## Why instruction appears in place

Control knowledge that arrives before its occasion is forgotten,
and control knowledge withheld until after the player already
crossed the threshold arrives too late.
Each lesson therefore defines an active context wide enough
to show the control hint before the player has to execute the move:
for *Find Your Footing*, that is anywhere on the campaign Surface
once the exercise objective is current;
for *Rest Before the Relay*, that is anywhere in Nivalis.
A player standing at the Barracks or crossing the courtyard
immediately sees what the drill asks for
before reaching the credit zone,
and a player who arrives at a practice approach
can test what the tip says and feel the result in the
[ballistic jump](movement.md) the takeoff produces.
Cause and effect stay adjacent at the crossing:
sprinting before takeoff,
and only before takeoff,
is what carries speed across a gap,
because sprint is ground effort
and holding sprint in the air never raises airborne speed.

Safe retry is part of the occasion.
Orren's crossings are built so a miss is harmless:
the player who falls short
walks back around or returns to the approach
and tries again with completed exercises intact,
including after an early sprint takeoff at the wide lip.
Instruction belongs in that loop:
if a drill tip times out while the player is travelling
or deliberating on the Surface,
entering the matching practice or takeoff zone re-arms it once,
never leaving the tip as a one-time gate the player can miss forever.
Where a miss would be punishing,
repeated hints alone would not make the lesson fair;
the drill goes where failure is cheap.

## Guidance layers, kept separate

The game already guides the player in persistent in-world layers,
and popups must not blur into any of them:

- **Dialogue** is spoken by a person in the world.
  Nemi's out-of-practice choice sends the player to Orren's drill,
  and Orren offers, explains, and takes the final report in conversation.
  Dialogue carries no control keys:
  who to see and why to practice are story facts,
  authored in the dialogue catalog
  as [dialogue](dialogue.md) defines.
- **Journal directions** are the durable record.
  Each *Find Your Footing* objective states its route in the Quest Log
  in world terms — places and landmarks, never keys —
  so the whole drill can be followed with popups disabled
  and nothing tracked.
- **Tracked titles** remind without directing.
  The tracked HUD shows the quest title
  with the current objective title beneath it,
  and nothing more,
  following the tracked-quests rule in [quests.md](quests.md):
  no directions, markers, or counters ride along.
- **Interaction prompts** name the key for an immediate world action
  when a target is in range,
  in the presentation `refresh_prompt` already owns
  in `src/ui/ui.rs`.
  A prompt answers "what does this target do now?",
  not "how is this move performed?".

The tutorial popup is the fifth, separate layer:
one compact, translucent panel
above the lower HUD,
shown only while its lesson is current.
It carries the player's current bindings
for the one action being taught,
and it is the only layer besides the interaction prompt
allowed to name keys at all.
It never carries unique progress information:
if a popup vanished mid-lesson,
the journal directions and the player's own experimentation
would still suffice to finish the drill.
Dialogue, directions, and tracked titles never mention bindings,
and popups never speak for a character or state a destination
the journal does not already state better.

## How a feature requests a tip

Other features request tips through the same split of ownership
the drill uses.
The requesting feature owns everything about the lesson:

- when its exercise has become possible,
- which action it teaches and in what shape —
  a press, a hold, a toggle, or a sequence in a stated order —
- what recovery advice applies when the action is currently impossible,
  and
- which success retires the request.

The tutorial presentation owns everything about the showing:

- arbitration, so at most one tip is visible at a time,
- suppression while gameplay is obscured,
- display timing, fade-out, and re-arming,
- the on/off preference, and
- rendering the action with the current bindings.

A request is identified by its owning lesson and exercise,
so repeated requests for the same tip —
from condition checks running every tick,
or from both a zone entering and an objective settling —
deduplicate into one tip
with one display opportunity,
rather than restarting its presentation forever.
Movement-specific conditions stay with the drill:
which gait, landing, or stamina state counts as success
is the drill's knowledge,
shared with the credit rules that exercise it,
not the presentation's.

This split is what lets a later lesson reuse the presentation
without inheriting the drill.
An attributes lesson, for instance,
could request a tip when its owning feature occasions one,
with the owning feature supplying the occasion
and the persistent explanation remaining where it already lives,
on the Character tab and the level-up banner.
The popup would only point at the opportunity;
the allocation rules themselves
would not move into a transient panel,
and the screen that spends points
stays available with tutorials disabled.
The presentation carries no drill content of its own.

## When a tip shows, waits, and retires

A tip's display timer runs only while the tip is visible.
A request that is waiting —
behind a competing tip,
or hidden while gameplay is obscured —
keeps its whole reading opportunity.
A visible tip also holds for a minimum unobscured display window
before yielding to completion, objective advancement, withdrawal,
or a higher-priority tip,
so acting quickly or triggering the next prompt does not snatch it away
before the player can read it.
Hard interrupts — disabling tutorials, loading, death,
and outpost hostility —
still clear tips immediately.
A visible tip that times out
fades without input
and stays retired for that visit to its exercise context,
so standing at an approach cannot be nagged in a loop.
It re-arms when the context genuinely recurs:
the player leaves the unfinished exercise
and returns to it,
or a failed attempt ends
and the player comes back to try again.
Success retires a tip for good,
because its objective has advanced
and the journal, not the popup, now carries the next step.

While gameplay is obscured the panel hides
and its timer pauses rather than resets or expires:
dialogue open,
any menu — player menu, pause, settings, sleep, trade, crafting —
loading and transferring states,
and the death and game-over flow all suppress tips.
An active level-up celebration banner also holds tips back until it finishes,
so the celebration and contextual guidance never compete for attention.
Suppression is a visibility rule only:
a tip never pauses the game,
and a tip does not follow the player into a panel.
When the obscuring layer closes,
the same tip resumes with its remaining opportunity
only if its exercise is still current and possible;
if the objective moved on meanwhile,
the request retires silently.

Duplicate and competing requests resolve by currency first.
A request whose objective is no longer current,
whose exercise can no longer be attempted in its active context,
or whose owning success or failure has happened
is obsolete.
Waiting tips, tips behind obscured gameplay, and hard interrupts
clear immediately;
a currently visible tip finishes its minimum unobscured hold
(with a smooth fade-out) before clearing.
Between two current requests,
the one that unblocks the other wins:
advice that makes the taught action possible
outranks the instruction for that action.

That priority decides the standing competition in the drill,
where a recovery tip can face a movement tip.
Suppose the player reaches the wide crossing
with the stamina pool nearly empty,
having sprinted to the dummy and through the yard.
The movement tip for this step would teach
holding sprint and jumping before leaving the ground.
Shown now, it asks for a sprint the pool cannot fund,
and for a jump the remaining pool may not pay for:
following it literally fails,
and the failure teaches nothing except frustration.
The recovery request therefore shows instead,
advising the player to walk until the pool recovers —
walking being both the recovery gait
and the way back around the fissure for another attempt.
Movement tips and the stamina markers on the lower HUD
read the same stamina pool and movement costs,
so the popup never contradicts the bar it sits above.
Once stamina funds the step again,
the recovery condition is gone,
its request retires (finishing its minimum hold if currently visible),
and the sprint-jump tip — still current, still waiting —
appears with its full opportunity intact.
Had the player arrived with a full pool,
no recovery request would exist
and the movement tip would show directly.
The journal credits nothing in either trace;
only the actual grounded sprint, takeoff, and landing do.

Leaving and returning is ordinary play, not an interruption to punish.
Leaving the lesson's active context (for *Find Your Footing*, leaving the Surface;
for *Rest Before the Relay*, leaving Nivalis) withdraws its tip
after any remaining minimum hold,
keeps every completed objective credited in the journal,
and changes nothing else.
Coming back after the re-arm cooldown re-derives the current step's tip
from the journal and shows it again in its context.
Inside the Surface, entering a practice or takeoff zone
also re-arms that step's tip if it already timed out.

## The preference and the transient presentation

Tutorials have a per-player on/off preference
in the shared configuration document,
following the precedent of auto-tracking new quests
in [configuration.md](configuration.md)
and the settings UI built on it.
It defaults on for fresh installations and configurations missing the setting,
applies immediately wherever it is changed,
and persists across launches and characters
through the existing config path.
It is not part of any save:
loading or rolling back a checkpoint does not change it,
just as the auto-tracking preference lives outside the checkpoint.

The boundary is deliberate:

- The **preference** answers a durable player question —
  "do I want contextual instruction at all?" —
  and is owned by configuration, shared by every character on the machine.
- The **presentation** answers a momentary question —
  "what is learnable right here, right now?" —
  and is derived fresh from journal state, place, and player state.
  It is never persisted, checkpointed, or replayed.

Turning tutorials off clears the visible and waiting tips at once
and suppresses new ones for as long as it stays off.
Turning them back on considers only currently relevant help:
no backlog of tips for finished objectives,
no replay of lessons the player has already passed,
only the tip for the exercise in front of the player now,
if one is eligible.
Neither change touches quest progress, tracked titles, rewards,
interaction prompts, keybindings, or any other setting.
The preference is independent of auto-tracking new quests
in both directions:
toggling one never rewrites the other's effect,
following the tracked-list rules in [quests.md](quests.md).

Disabling tutorials leaves the complete drill available:
Nemi's out-of-practice choice, Orren's offer and report,
journal directions for every step,
tracking, safe retries, and the completion reward
all work exactly as they do with hints on.
A player who never accepts the drill loses nothing either:
the plain briefing starts no quest,
neither beacon route depends on the drill,
and Orren's ordinary lore topics remain.

## Bindings in the popup

Bindings are resolved at display time
from the player's current key configuration,
never baked into tip text.
The popup names the first bound binding for its control —
the primary when one is set,
otherwise the secondary —
whether it is a keyboard key or a mouse button,
using the same label resolution ordinary menus already use
in `src/ui/menu_ui.rs`.
When a control has no binding at all,
the popup names the action without inventing a key to press:
it says what the game expects
and leaves the player to bind a key in Settings,
rather than display a placeholder that looks like an instruction.
A binding changed while its tip is eligible —
shown, waiting, or suppressed behind Settings —
is reflected when the tip shows or resumes,
without restarting the tip's display opportunity,
so a player who rebinds mid-lesson reads the new key
on the same lesson.

Wording carries the shape of the action,
because the gaits differ in kind:
running engages through its toggle
and then persists without being held;
sprinting is held while moving,
and only its held, grounded speed carries through a takeoff;
dodging and jumping are presses timed to movement and ground contact.
Multi-part lessons state their bindings in use order,
as sprint-before-jump does,
and never imply that pressing sprint mid-air
can rescue a jump begun too slowly.
Labels can be long — mouse buttons and secondary bindings included —
so the panel wraps within its compact bounds
instead of truncating a binding into a different instruction.
Resolution follows the configured bindings
exactly as movement input does,
so the key the popup names is the key that works;
practice zones and crossings credit actual movement,
not the reading of the tip.

## Find Your Footing, end to end

The drill is an optional watch exercise behind the Barracks,
reachable before or after meeting Nemi,
and only explicit acceptance starts it:
Orren's offer at his post,
or **I'm a little out of practice** in Nemi's dialogue.
The initial beacon briefing —
the first-meeting reply in Nemi's dialogue —
is plain directions to the cavern in every case:
it starts no quest, gates no beacon route,
and names no controls.
The out-of-practice choice, offered only while the lesson
is still available to take,
gives the direction to Orren at the Barracks in Nemi's words
and starts the drill in that exchange.
A player who meets Orren first
finds the same offer at his post,
and a player who declines or walks away
keeps both beacon routes and may return and accept later.

Once accepted, the journal carries the route
in objectives with in-world directions,
in the order the quest defines:

1. Run to the beacon from the Barracks.
2. Sprint to the bullseye dummy southeast of the beacon.
3. Dodge beside the dummy.
4. Reach the training ground behind the Barracks.
5. Jump the narrow end of the fissure.
6. Follow the far bank and sprint-jump back across the wide end.
7. Report to Orren.

Each step's tip appears anywhere on the campaign Surface
once that step is current,
and only in that step's order:
no later lesson is shown early,
however capable the player looks,
because the journal owns the sequence.
Crediting stays inside each step's authored practice or takeoff zone,
so seeing a hint early never grants early progress.
The run to the beacon teaches the run toggle where running is the task,
though a player already running is credited for running itself,
not for toggling again.
The sprint to the dummy teaches holding sprint while moving forward.
The dodge beside the dummy teaches a directional —
or stationary backward — dodge hop beside its target.
The narrow crossing teaches a plain jump
at the forgiving end of the fissure,
where an ordinary takeoff already suffices.
The wide return teaches the sprint jump:
hold sprint on the ground, jump before leaving it,
and let the carried speed do what no mid-air input can add,
as [movement.md](movement.md) sets out.
Throughout, the route back is walkable:
a missed crossing (walk, run, or early sprint takeoff falling short)
drops the player safely
onto the fissure's shallow catch floor,
from where walking up the south return slope
and back to the marked approach
permits another attempt
without damage, emergency respawn,
or losing completed exercises.

A failed wide jump traces the whole design in one pass.
The player approaches at a run,
or with sprint released before takeoff,
or exhausted, the pool unable to fund sprint at takeoff —
each loses the sprint jump for the reason movement gives,
and the flight falls short onto the catch floor.
The attempt is dropped,
the objective is unchanged,
and no credit is recorded for the partial flight.
If walking back to recover stamina is what the moment needs,
the recovery tip shows, as described above.
When the player returns to the takeoff slab
after a timeout or miss,
entering the slab re-arms the sprint-jump tip with both bindings in use order.
A delayed retry is equally supported:
standing at the approach deliberating lets the tip time out and fade,
the player who then steps off the slab
and back onto it receives it again,
and the player who simply jumps successfully
mid-fade or after it
is credited by the landing either way —
the popup never stands between the player and the move.

Interrupted lessons follow the suppression rules.
Talking to Orren mid-drill, opening the Quest Log to check directions,
or pausing to rebind a key hides the popup
and pauses its timer;
closing the panel resumes the lesson where it stood
if the step is still current.
Dying rolls the run back to the checkpoint:
the unfinished attempt, the spent stamina, and any live tip vanish,
and the restored journal state — credited steps included —
re-derives the current step and its tip from the checkpoint's place.
Loading a mid-drill checkpoint behaves the same way:
tracking and credited steps restore together,
temporary hints and partial jumps are never checkpoint progress,
and the current step's tip appears fresh
when the restored player stands in its context.

## Guard hostility ends the drill

If the guards become hostile,
*Find Your Footing* fails immediately at any active step,
including the final report.
Hostility is the shared flag `OutpostSecurity.hostile`
in `src/guard.rs`, raised by `react_to_player_hit`
when the player lands a hit on a protected character —
a guard or Nemi.
The journal consequence belongs to
the drill's quest progression rules:
the active drill fails with its failure recorded
before any checkpoint can capture the run,
completion XP is not granted,
and tracking is removed by the journal's own rules.
The tutorial consequence is narrower and absolute:
every current and waiting tip, recovery advice included, clears,
and no tip for this drill is derived again
while the journal stands failed or the guards stand hostile.
Landing a jump already in flight when hostility lands
credits nothing and reopens nothing.

The rule applies at every point of the lesson,
even with Orren alive and no guard pursuing:

- **Before acceptance** there is no entry to fail.
  The drill simply cannot be offered:
  Orren makes no offer and takes no report while hostile,
  and Nemi's out-of-practice choice is suppressed with it.
  Nothing is recorded,
  and nothing about the journal changes.
- **During practice**, at any step,
  hostility fails the active drill at once.
  Tips and tracking end with it,
  exercises already credited convert to no reward,
  and no completion XP follows from them.
- **Before reporting**, with every exercise done
  and only the return to Orren outstanding,
  hostility still fails the drill.
  The final lesson is the report,
  and a hostile Barracks cannot hear it:
  no report is accepted while hostile,
  and the completed movements convert to no reward.
- **After completion** hostility changes nothing about the drill.
  A completed quest and its earned reward stand,
  exactly as completed quests stand under the rules in
  [quests.md](quests.md),
  and the drill cannot be accepted again for a second reward.

Checkpoint rollback cuts across all four cases cleanly,
because journal state and the hostile flag
are captured in the same checkpoint
under the rules in [saves.md](saves.md).
A checkpoint written after the failure
restores the failed drill and hostile guards together:
the failure stays failed on every later load.
Rolling back to an earlier, friendly checkpoint
restores that snapshot's journal and guard state together:
a drill that was active then is active again,
a drill not yet accepted can be offered again,
and tips are re-derived from the restored state, never restored themselves.
What rollback can never do is resurrect a tip
for a journal state that is failed or hostile.

Hostility is a separate trigger from Orren's death,
and the two failure reasons stay distinct in the journal.
The ordinary death rule still applies to this quest
as a non-critical quest depending on Orren:
his death before acceptance hides the offer,
his death during the drill fails it,
his death after completion changes nothing,
and no doom notice fires for a non-critical quest.
Hostility, by contrast,
needs no death at all:
Orren may stand alive at his post
with no guard pursuing the player,
and the drill still fails the moment the alarm is raised:
the shared flag, not pursuit, is the trigger.
For this drill, completed quests and their rewards
survive hostile guards;
only the active drill is forfeit.

## Reconciled follow-up briefs

The popup briefs that follow this design
were written against its outline and are reconciled with it here,
so implementation starts from settled decisions:

- **Tip lifecycle (#725)** already agrees on one tip at a time,
  timeout without input, return on re-entry,
  clearing on success, failure, disabled tutorials, death,
  and session replacement,
  and on deriving availability after loading.
  This design settles what that brief left open:
  timers run only while visible,
  obscured tips pause rather than expire,
  re-arming happens on leaving and returning
  or after a failed attempt ends,
  and recovery advice outranks the blocked instruction it unblocks.
  Duplicate requests for one exercise deduplicate
  into a single display opportunity.
  Ordering relative to movement, quest changes, and HUD refresh
  remains that brief's to record in
  [system-schedules.md](system-schedules.md),
  beside the existing HUD ordering after combat, interaction, and bed saves.
- **Popup rendering (#726)** already agrees on the panel above the
  bottom HUD, current bindings resolved for display,
  and no empty panel when hidden.
  This design settles the binding cases that brief raised:
  the first bound binding is shown,
  mouse bindings are named as bound,
  an unbound control is described without a key,
  a mid-lesson rebind is reflected when the tip next shows,
  toggle, hold, and press are distinguished in words,
  and sequence bindings appear in use order.
  Competing instructions resolve to the recovery-first rule above,
  and dismissal is the fade-out on timeout or retirement,
  never a prompt awaiting input.
  Exact panel geometry and window-size behaviour
  remain that brief's rendering work,
  judged by the compact-viewport goal stated here:
  brief text, no collision with the interaction prompt,
  stamina markers, equipped icons, or experience notice.
- **Tutorial preference (#727)** already agrees on default-on,
  immediate effect, persistence through the existing config path,
  and leaving journal, tracking, prompts, and keybindings intact.
  This design settles the boundary that brief relies on:
  the preference holds no per-quest or per-character state,
  adds no save fields of its own,
  and re-enabling considers only currently eligible help.
  Its independence from auto-tracking new quests
  cuts both ways, as [quests.md](quests.md) describes for tracking itself.
- **Progression and hostility (#731)** already agrees that
  the journal owns the ordered steps, reward, and checkpoint behaviour,
  that temporary hints never become checkpoint progress,
  and that hostility fails the active drill immediately
  with its reason recorded before checkpoint capture.
  This design adds the presentation half of that rule:
  hostility clears current and waiting tips,
  suppresses the offer and the final report through dialogue,
  and bars re-derivation while hostile,
  whatever the checkpoint state.
  The reward amount, objective identifiers, and saved action set
  remain that brief's quest-catalogue work,
  including its save-version handling,
  which belongs to the journal's new actions
  and not to tutorial presentation.
- **Movement credit (#732) and dialogue integration (#733)**
  already agree that exercises credit actual movement and landings,
  that the alignment of successful moves and tip retirement
  follows the drill's credit rather than the popup,
  and that Nemi's plain briefing starts no quest,
  while the out-of-practice choice in the same dialogue starts it.
  This design settles their presentation edge:
  tips connect only after dialogue closes,
  rejected inputs neither credit nor retire a tip,
  and a mid-flight hostility failure discards the attempt whole.

What this document deliberately leaves to those briefs and their neighbours:
exact display durations and re-arm intervals,
which live as named constants in the implementing code;
panel metrics and compact-window layout;
practice-zone and crossing geometry and clearance,
owned with the training-ground and speed-tuning work;
and the completion reward's value,
which lives in the quest catalogue.
Changing any of those numbers
would tune the lesson, not redesign it.

## Implementation map

- `src/quest.rs` and `data/quests/catalog.quest.ron`:
  journal progress, tracking, and the drill's eventual definition —
  see [quests.md](quests.md).
- `src/nemi/dialogue.rs` and `data/dialogue/catalog.dialogue.ron`:
  the initial beacon briefing and out-of-practice wording —
  see [dialogue.md](dialogue.md).
- `src/player/movement.rs` and `src/attributes.rs`:
  gait selection, takeoff momentum, and the stamina costs
  tips describe without restating their values —
  see [movement.md](movement.md) and [attributes.md](attributes.md).
- `src/ui/ui.rs`: the interaction prompt and stamina threshold markers
  the popup must sit above without colliding with.
- `src/ui/menu_ui.rs`: `first_binding_label`, `binding_label`, and `binding_labels`
  for resolving current bindings at display time.
- `src/ui/tutorial_popup.rs`: translucent popup panel above the bottom HUD,
  word wrapping, fade-out, and display-time binding formatting
  via `first_binding_label` (never printing `"None"` for unbound controls).
- `src/ui/sleep.rs`: requests, withdraws, and retires the *Rest Before the Relay* tip
  while `rest_before_the_relay` is active on `sleep_at_cot` inside the `nivalis` region,
  formatted with the current `Control::Interact` binding in `src/ui/tutorial_popup.rs`.
- `src/footing_drill.rs`: requests, withdraws, and retires each *Find Your Footing*
  exercise tip while its objective is current anywhere on the campaign Surface,
  with recovery advice preempting while stamina cannot
  fund the exercise, and registers Orren's offer and report topics.
- `src/ui/power_hud.rs`: the existing separation of gameplay
  visibility from rendering that suppression follows.
- `src/ui/settings.rs` and `src/config.rs`:
  the live preference pattern and its durable home —
  see [configuration.md](configuration.md).
- `src/guard.rs`: `OutpostSecurity.hostile` and `react_to_player_hit`,
  the shared alarm this design keys failure and tip clearing on.
- `src/save/systems.rs` and the checkpoint snapshot:
  journal and hostility captured together —
  see [saves.md](saves.md) and [respawning.md](respawning.md)
  for consequential guard state surviving renewal.
- `docs/design/system-schedules.md`: HUD refresh ordering
  the lifecycle brief extends for tip updates.
