# Quest System

## Purpose

Quest definitions live in `data/quests/catalog.quest.ron`.
  The runtime loads
them as a Bevy asset, validates their structure, and uses a `QuestJournal`
resource to track each quest independently.
  The journal drives the Quest Log
and can also be queried by gameplay systems to gate interactions and world
progress.
  Quest objectives are presented in full in the journal;
  the system does not spawn objective markers.
  The HUD may remind the player of tracked quests with title pairs —
  the quest title with the current objective title beneath it —
  and nothing more: no directions, markers, or counters,
  so navigation still relies on exploration and quest text.

## Philosophy

The game relies on exploration rather than following quest markers. 
Quest text should be detailed enough that the user can find the next objective without assistance from quest markers.

## Runtime model

The asset catalog contains a list of `QuestDefinition`s.
  Each definition has a
stable quest ID, player-facing title, summary and completion text, completion
XP, activation conditions, a first objective, optional interrupts, and ordered
objective definitions.
  An objective has a stable ID, title, directions, and transitions.
Each transition matches a condition and selects a destination: another
objective, completion, or failure.

`QuestJournal` owns the loaded catalog, current world layout, progress keyed by
quest ID, and the set of actions that have occurred during the run.
  A quest is
absent from the journal until its activation rule matches.
  Once present, it is
active at one objective, completed, or failed.
  Several quests may be active at
once, and one recorded action may advance multiple quests.

The runtime processes a newly recorded action against the active objective of
each started quest.
  A matching interrupt fails that quest before its objective
transition is considered.
  It then repeatedly settles persistent conditions:
activation rules may start quests, and active objectives may advance when a
persistent condition is already true.
  This lets a quest activate after its
prerequisite happened earlier.
  Settling uses a snapshot of conditions on each
pass, so quest order in the catalog does not decide which quest can advance
from a newly satisfied persistent condition.
  If more than one transition on
the same objective can match, the first matching transition in that objective's
`transitions` list wins.
  Do not make persistent transitions cycle; the asset
validator rejects cycles.

## Conditions and transitions

The current condition forms are:

| Condition | Meaning |
| --- | --- |
| `SessionStart` | Matches when a fresh journal is created. Valid only in `starts_when`. |
| `Action(SomeAction)` | Matches the newly recorded action. It does not replay for actions that happened before this objective became current. |
| `Occurred(SomeAction)` | Matches whenever that action has occurred at least once in this run, including after a later quest activation. |
| `QuestCompleted("quest_id")` | Matches once the referenced quest is complete. |
| `QuestFailed("quest_id")` | Matches once the referenced quest has failed. |
| `Crafted(item: "item_id", quantity: n)` | Matches when successful crafts have produced at least `n` of the specified item while the objective is active. Valid only as an objective transition. |

`Action` is an event edge; `Occurred` and quest status conditions are persistent
state.
  The list of action variants is defined by `QuestAction` in
`src/quest.rs`.
  Gameplay code records these actions at the point where the
corresponding interaction or event succeeds.

An alternative quest solution can require a [confirmed perk rank](skill-trees.md#noncombat-and-content-access).
Use the shared `HasSkill` check when offering and accepting the relevant choice.
For example, Barter might let the player challenge a merchant's figures.
Only taking that option records the action.
Learning the perk alone leaves the objective unchanged.

`Crafted` counts the output of successful crafting operations, including bulk crafts.
Items obtained through trade, pickups, or any other source do not count.
An objective can have only one `Crafted` transition,
and its quantity must be positive.
Do not use `Crafted` in `starts_when`.

For a transition to another objective or to completion, `credit` defaults to
`true`: the objective being left is added to the completed-steps list.
  Set
`credit: false` when the transition should advance without claiming that
objective as completed.
  A transition to failure does not credit the current
objective. `credit_early`
supports nonlinear play: when an `Occurred` condition is already true, the
referenced objective can appear in completed steps without moving the current
objective.
  It is valid only with an `Occurred` condition, `credit: true`, and a
non-failure destination.
  This is useful when a player performs a later task
before receiving the quest, while the quest should still begin at its intended
first objective.

## Completion rewards

Set `completion_xp` to a positive whole number in every quest definition;
the values live in the quest catalog.
The two beacon routes pay the same:
  both restore the beacon,
  and neither is the XP route.
  Old Relay pays more for finding the survey log,
  so questing alone carries a character through the first few levels.
  The archive Hushcap makes reaching the log dangerous,
  but defeating it is optional and grants a separate combat reward.

## Dependencies and failure

A quest definition may declare the NPCs it depends on, and whether it is critical.
  The trigger is death, from any cause — the system does not ask who killed them.

An ordinary quest whose depended-on NPC dies while it is active moves to Failed in the journal.
  If the NPC dies before the quest is taken, the quest is simply never offered; there is no journal entry.

A critical quest carries the main thread.
  Its depended-on NPC dying fails it like an ordinary quest if it is active, and the player is told the thread has broken — the doom notice fires even if the quest has not been taken yet.
  The doom is narrative, not mechanical: there is no game over, and the world continues.
  How the main thread might be rejoined after such a break is a later decision.

## Rest Before the Relay

Restoring the beacon powers the Old Relay hatch and opens *Rest Before the Relay* alongside `old_relay`'s move toward entering the Relay, whichever beacon route restored the light.
It is a non-blocking side quest: nothing gates on its completion,
and the powered hatch is usable at once,
whether the player rests first, tracks the quest, or ignores it entirely.
The single objective's tracked title — *Rest at the cot in your starting tent* —
names the place on its own,
because the tracked HUD shows only the quest title
with the current objective title beneath it.
The journal directions are likewise complete without tracking or tutorial popups:
they send the player to the cot in the starting tent,
say why to rest before descending through the hatch northwest of the beacon tower
(healing before the unknown below),
and state the checkpoint distinction
without assuming which sleep choice comes next:
either choice completes the quest,
only Sleep and Save writes a checkpoint,
plain Sleep leaves any earlier checkpoint unchanged,
and a defeat returns the player to the latest bed checkpoint —
or starts the run over when there is none.
Any successful eligible sleep records `RestedAtBed` and counts,
including a plain Sleep at another bed,
while cancelling the sleep menu or a failed Sleep and Save write records nothing.
A Sleep and Save checkpoint therefore includes the quest's completion and its XP together,
while a plain Sleep completes the quest in the live run without writing a checkpoint,
so dying before any bed save still restarts the run.
The completion text repeats the checkpoint rule conditionally,
for whichever choice was made,
and notes the hatch was ready either way.
The completion XP lives in the quest catalog,
and is awarded once;
repeated sleeps grant nothing further.

## Contain the Hushcaps

Restoring the beacon and leaving through the Relay hatch after reading the survey log makes the Hushcap quest available.
  Nemi gives the briefing, and a warning in the log supplies it on the solo route.
  The journal credits combat defeat messages for distinct cavern Hushcaps after the quest activates.
  Defeats credited during the report step stay recorded while the report remains current.
  The fifth credited defeat opens the southwest gate for the caravan,
  but the quest stays active with a final objective to return to Nemi and report the five defeats.
  Completion — and the quest's catalog XP — lands at that report, not at the fifth defeat.
  On the solo route, where Nemi has been attacked or killed and cannot be spoken to,
  the return objective completes on its own as soon as it becomes current,
  following the same precedent as the archive report step.
  The quest asks only for the defeats and the report; it does not mention Mycelium.
  The Mycelium ask is Tovan's own follow-on quest, started by greeting him once the caravan arrives — see [Shops, Scrip, and Charm](shops.md).
  Tovan is a depended-on NPC for that follow-on quest: if he dies it cannot be completed, and there is no alternative examiner.

## Greet the Caravan

Reporting the five cavern defeats to Nemi completes *Contain the Hushcaps*
and starts *Greet the Caravan*.
Its objectives ask the player to choose the **Greetings** topic with each caravan member —
Isera, Vey, Tovan, and Orla, in any order —
once each has settled at home after the wagons park.
A greeting recorded before the quest starts is credited when it is accepted,
which matters for Tovan:
his greeting also starts *Mycelium for the Workshop*,
so a player who greeted him before reporting to Nemi is not asked to greet him twice.
Each member is a depended-on NPC:
their death before being greeted fails the quest with no doom notice,
and their death before acceptance prevents the quest from starting.
On the solo route the quest is never offered, because Nemi never gives it.
Saves from before this quest existed restore by quest and objective ID:
a completed *Contain the Hushcaps* stays completed,
and *Greet the Caravan* never starts retroactively.

## Learn to Cook

Tovan refers the player to Orla after *Learn to Craft*.
Orla offers *Learn to Cook* to Outpost players with a restored beacon
and teaches the braised worm recipe when they accept.
Only a successful craft at a cooking pot advances the first objective.
The next objective requires eating braised worm as the day's meal.
Players who have already eaten must sleep first.
Reporting to Orla awards the catalog XP and leaves any remaining dishes in the backpack.
Orla's death hides the quest before acceptance or fails it while active.
His death triggers no doom notice.
His closing dialogue hints at life beyond the outpost.

## The Second Light

After the caravan parks, Isera offers *The Second Light* by dialogue.
The journal does not show it before he is asked, and his death hides it before acceptance or fails it while active, with no doom notice.
Walking the road west of the gate and standing the overlook settles the first objective
when the overlook is discovered,
including when the overlook was discovered before the quest was accepted,
and pays the overlook's one-time discovery XP.
Reporting back to Isera awards the catalog XP and changes no other world state.
Isera's reply confirms a second light paced his crossing too.
Once the overlook has been stood, Nemi can be asked about what keeps pace on the Flats.
His framing leaves what the light is unexplained.

## The Traveler on the Overlook

Discovering the cliff or descending into its valley starts *The Traveler on the Overlook*,
whether or not Isera has offered *The Second Light*.
The player keeps control of the view and movement.
The light is visible on the approach.
Looking at it with a clear sightline after discovery starts the encounter.
It copies lateral movement with less delay each time the player reverses,
until it moves in step and then turns on its own.
The light also moves first if the player stands still or walks continuously,
so experimenting with it is optional.
The light retreats across the valley and up the far wall
so jumping down never lets the player catch it.

Only after the light moves independently does the auditor walk up from behind.
He approaches on the player's side of the drop,
even if the player jumped while watching the light.
Once he reaches speaking distance,
the camera turns toward him and his topic list opens automatically.
The light stays until the meeting is complete and the conversation closes.
The sightline, imitation and approach are handled by
[the overlook encounter](../../src/crossing/overlook.rs).

Speaking with the auditor completes the quest
and awards the catalog XP once;
repeated talks grant nothing further.
The auditor is an ordinary depended-on NPC, not critical:
his death while the quest is active fails it,
his death before it starts hides it,
and later legs that require its completion never start,
so the thread ends quietly with no doom notice.
The first reply apologizes for the startle,
introduces the Gelida Survey as heir to the first crews,
takes the player's account,
and names the inn down the crossing road
as the place to meet again tomorrow.
The [crossing inn](locations.md) is a discoverable stop beyond the overlook spur.

## Debrief at the Inn

Completing *The Traveler on the Overlook* starts *Debrief at the Inn* at once,
with no other prerequisite beyond the meeting itself.
The auditor's residency follows the meeting day, not the player's position:
when the meeting dialogue closes on the meeting day,
the auditor walks back from the overlook or valley floor along the road
to stand in front of Nemi in Nivalis,
conferring with him,
and from the next day on the auditor stands in his room at the inn,
after any sleep anywhere.
The meeting day is persisted in the checkpoint's world state,
so the placement survives reloads,
including a Sleep and Save checkpoint written on the meeting day itself.
The first objective, *Find the inn*,
settles when the inn Location is discovered,
including when the inn was found before the meeting happened.
The debrief itself stays gated on the day boundary:
the *Meet the auditor at the inn* objective settles only once the auditor
actually stands in his room,
so finding the inn early cannot open the debrief in the courtyard.
The final objective, *Debrief the auditor*,
completes through dialogue at the inn:
the player reports what kept pace with him,
and the auditor interprets it against the caravan's account,
entering it in the Gelida Survey's record.
That exchange is the standing briefing shape —
the player walks the ice and reports,
the auditor records and compares —
which future legs of the survey thread will reuse.
Completing the debrief awards the catalog XP once;
repeated talks grant nothing further.
The auditor is an ordinary depended-on NPC here as well, not critical:
his death fails an active debrief,
hides an unstarted one,
and no doom notice fires.
The in-world placement is ambient only:
neither Nemi's nor the caravan's own dialogue is changed by the auditor's arrival in Nivalis.

## Something in the Stores

The innkeeper offers *Something in the Stores* by dialogue.
The keeper knows the full extent of the infestation,
warns travelers against staying the night,
and explains the east storeroom and the locked cellar below it.
Hearing the briefing starts nothing — leaving the conversation is a refusal,
and the offer stays open.
Accepting hands over the single cellar key exactly once;
a pack too full for the key keeps the offer open instead of starting a job with no way below.
The keeper is an ordinary depended-on NPC, not critical:
their death hides the quest before acceptance,
fails it while active — even after the last kill, before the report —
and leaves a completed quest intact, with no doom notice.
Looting the key from the keeper's corpse still opens the cellar,
but it cannot restore the quest their death hid or failed.

Progress derives from the authored infestation roster in
`data/world/catalog.placement.ron` (`Placements::inn_infestation_roster`),
so composition and tuning change without rewriting the quest.
The single storeroom roach counts even when killed before the quest is accepted,
and every designated cellar defeat is required in any order.
Defeats are credited from persistent encounter facts —
the live journal's credited set during play,
rebuilt at session start from the resident corpses,
the absent-Area records, and the checkpoint's encounter records —
so travel between the Surface and `Area::InnCellar`,
sleep, and checkpoint rollback all agree on what has fallen.
No separate defeat set is saved.
The journal objectives give directions for the storeroom,
the staged cellar, and the return.
The last cellar defeat makes the return current;
only the report to the living keeper completes the quest,
awards the catalog XP once,
and turns the completion text into the standing offer of the open guest room, free of charge.
Both inn bed choices stay refused until that completion,
with a contextual notice naming the briefing,
the remaining roaches,
or the return conversation.
After completion both choices are free forever,
including after the keeper's death;
tent sleep, checkpoint restoration,
and the auditor's next-day arrival stay independent of the gate.
The keeper's sightings topic and the auditor's next-day visit stay available independently.

## Find Your Footing

*Find Your Footing* is Orren's optional watch drill:
a non-critical Outpost quest that depends on `orren` and starts only on explicit acceptance from him.
Hearing about the drill starts nothing,
and no beacon route depends on taking or finishing it.
Each of its seven objectives wants a fresh `Action` while it is current,
in catalog order:
run to the beacon from the Barracks,
sprint to the bullseye dummy southeast of the beacon,
dodge beside the dummy,
reach the training ground behind the Barracks,
jump the narrow end of the fissure,
follow the far bank and sprint-jump back across the wide end,
and report to Orren.
Actions recorded before acceptance, out of order, or twice never skip a step,
an early report pays nothing,
and only the valid report completes the quest and awards its catalog XP once.
Objective titles name their places on their own,
because the tracked HUD shows only quest and objective titles,
and the directions are complete without tracking or tutorial popups.
No journal text for this quest names keys or control instructions;
current bindings appear only in temporary contextual tips,
as [tutorials](tutorials.md) defines.
Movement crediting records each movement `QuestAction` only while its exercise is current,
on the campaign Surface,
and only when the exercise actually succeeds:
grounded travel at the taught gait over real distance inside the named practice zones around the beacon and the dummy
(toggling in place or pushing against a wall earns nothing,
while arriving already moving or retrying locally in the zone both credit),
one dodge hop that starts beside the dummy and covers real travel,
arrival on foot in the training yard behind the Barracks,
and each fissure crossing when a jump launched from the marked takeoff zone —
at a sprint for the wide return, held before takeoff —
first lands on the intended opposite bank.
An unfinished attempt,
jump or otherwise,
is dropped on a miss, a fall recovery, death, a transfer, a load,
or the guards turning hostile mid-jump,
and walking out and retrying keeps every completed objective.
The practice zones, crossings, and credit thresholds live as named values in
[`src/world/training_ground.rs`](../../src/world/training_ground.rs) and
[`src/footing_drill.rs`](../../src/footing_drill.rs);
crediting needs neither tutorial tips nor quest tracking,
so disabling popups or untracking the drill loses hints and nothing else.
The journal definition itself carries no hint or partial-jump state,
so nothing transient can become checkpoint progress.

Orren is an ordinary depended-on NPC, not critical:
his death hides the drill before acceptance,
fails it while active — even when only the report remains —
leaves a completed drill and its earned reward intact,
and fires no doom notice.
No main quest is gated or failed by that dependency.

Guard hostility ends the drill separately from Orren's death.
The trigger is the shared alarm, `OutpostSecurity.hostile` in `src/guard.rs`,
raised by `react_to_player_hit` when the player hits any protected character —
a guard or Nemi —
regardless of which one it was,
whether Orren lives,
or whether any guard is pursuing.
The journal reaction runs after NPC-death reactions and the guard reaction,
and before `BedSaveSet` captures a checkpoint,
so the failure is recorded in the journal before any checkpoint can carry the run.
Hostility at any active step,
including the final report,
fails the drill at once with its failure reason recorded,
removes it from tracking,
awards no completion XP,
and rejects later exercises and reports.
Repeated alarms change nothing further.
While hostile, the drill cannot be accepted;
after completion, hostility preserves the completed quest and its reward,
and the drill cannot be taken again for a second reward.
A hostile checkpoint therefore restores the failed drill and the hostile guards together:
loading re-derives the journal's hostility mirror from the checkpoint's saved world flag,
so the offer stays closed.
Rolling back to an earlier friendly checkpoint restores that snapshot's journal and guard state together —
an active drill is active again with its credited steps and tracking,
and clearing the flag never resurrects a drill a checkpoint already saved as failed.
Guards save as consequential encounters rather than checkpoint NPC records,
so loading also maps a defeated `guard_east` encounter back through the authored guard posts to Orren's death,
whatever order actor restoration runs in,
and the drill's availability follows the encounter Orren actually has in that checkpoint.

## The Worm Nest

Discovering the surface `worm_nest` cove activates `worm_nest` (`The Worm Nest`) in Outpost runs
with no Relay or beacon prerequisite,
and loading a checkpoint with `worm_nest` already in `DiscoveredLocations` activates the quest without re-awarding discovery XP.
It advances through three landmark-guided steps without quest markers:

1. **Enter the worm nest:** settles when the player descends through the live surface burrow into `Area::WormNest`
   (failed ground probes and rejected interactions do not credit it).
2. **Explore the worm nest:** settles via an unobstructed world-space Avian sightline from the player's eye height to the Broodmother inside `Area::WormNest`
   without requiring camera or player facing,
   or immediately on the first `ConfirmedHit` landed on the Broodmother in `Area::WormNest` before passive sighting fires.
3. **Defeat the worm queen:** settles when `ActorDefeated` fires for the Broodmother (`worm_nest_broodmother`),
   and never for worms, Centiworms, Gullet Moths, or perimeter drones.

Because hit credit runs before defeat completion and experience settlement,
even a single lethal hit settles exploration and defeat together and awards completion XP once.

## Reward lifecycle

`QuestJournal` queues the reward when an active quest transitions to `Complete`,
whether it follows a fresh action, reaches a craft goal, or settles a persistent condition.
  Activation, individual objectives, early credit, and
failure grant zero XP.
  A completed outcome is terminal, which prevents
repeated actions from awarding XP again.

The experience system drains the queued rewards after quest actions and
combat resolve.
  It combines them with any kill XP from the same update,
applies level gains, and displays the shared XP notice.
  Bed saves capture
the resulting XP and quest outcomes together.
  See [Experience and Leveling](experience.md).

## Loading, layout, and saves

During loading, the game requests `data://quests/catalog.quest.ron`.
  The
`QuestCatalogLoader` parses RON and validates the catalog before play begins.
Validation rejects missing or duplicate quest IDs and objective IDs, blank
IDs, empty activation/objective/transition lists, unknown objective targets,
invalid quest references, unknown NPC dependencies, missing or zero `completion_xp`, invalid
`credit_early` combinations, and cycles made
of persistent transitions.
The shipped catalog also requires the IDs `last_light`, `old_relay`, `relight_beacon`,
`contain_the_hushcaps`, `tovans_mycelium`, `tovans_crafting`, `learn_to_cook`, `worm_nest`,
`second_light`, `rest_before_the_relay`, `auditor_meeting`, `inn_debrief`, `greet_the_caravan`,
`inn_infestation`, and `find_your_footing`.
Keep these definitions unless the runtime's required-ID check is deliberately changed.

`outpost_only: true` prevents a quest from activating or settling outside the
Outpost layout.
  Omit it for quests that should also run in the arena.
  A fresh
game constructs a journal from the catalog and settles `SessionStart`.
  Loading
a bed checkpoint reconstructs progress from stable quest and objective IDs.
Snapshots store the active objective by ID, completed objective IDs, outcome,
occurred actions, the number of items crafted toward the active objective,
and the tracked quest IDs in tracking order — an empty list when nothing is tracked.
Loading restores exactly those tracked choices:
auto-tracking is not applied to quests already in the save,
so a quest the player unchecked stays unchecked.
The auto-tracking preference itself is not saved;
it is the player's current setting, applied outside the checkpoint.
The loader rejects a saved tracked list with a duplicate, unknown, or inactive
quest ID, or with more IDs than the tracked cap.
The loader rejects a nonzero count unless the saved active objective has a craft goal.
  Renaming or removing IDs used by saved progress makes
that checkpoint invalid; the loader rejects it and returns the player to the
title flow rather than silently remapping progress.
  Treat IDs as save data and
preserve them when editing quest prose or order.

Restored journals start with an empty reward queue.
  Completed quests in an
existing save keep their outcome and the player keeps their saved XP.
  If
combat death rolls a quest back to an active objective, reaching completion
again awards XP on that restored run.

## Journal UI

The Quest Log is the Quest tab in the player menu and is opened by the
rebindable Quest Log shortcut (default `L`).
  Entries are grouped into Active,
Completed, and Failed sections.
  Selecting an entry shows its summary, current
objective and directions, or its completion/failure text.
  Active and completed
entries show the configured completion XP.
  Completed objective
titles are listed as completed steps.
  The menu remains part of the live game:
opening it does not pause the world.

## Tracked quests

The journal keeps a short tracked list of active quests,
capped at a small number (`MAX_TRACKED_QUESTS` in `src/quest.rs`)
so the tracked set stays readable at a glance.
in the order they were tracked.
Tracking another quest evicts the earliest tracked quest,
whether the new one was checked by the player or tracked automatically.
Checking an already tracked quest changes nothing;
unchecking and rechecking makes it the newest.
Only active quests can be tracked:
completion, failure, and a depended-on NPC's death remove a quest
from the list,
and a freed slot is never backfilled with some other active quest.
Advancing a quest's objective never reorders the list
or tracks a quest that was not already tracked.

Active Quest Log rows carry a tracking checkbox
reflecting the journal's tracked list,
independently of which entry is selected for details.
Clicking a checkbox toggles tracking only,
while clicking the row title selects details
without changing tracking.
When a check evicts the earliest tracked quest,
the evicted and newly checked rows' checkboxes update together;
completed and failed rows have no checkbox.
The checkbox stays usable when auto-tracking is off.

A player preference, on by default,
controls whether newly started quests are tracked automatically.
Turning it on or off affects future activations only;
it never rewrites the current tracked list.
After an action settles,
quests that started during that action are added in catalog order
when they are still active.
A quest that starts and resolves within the same action is never tracked,
so it cannot evict a surviving quest.
The HUD shows tracked quests newest first as title pairs:
the quest title with its current objective title beneath it.
Directions stay in the Quest Log.

## Creating a quest

For a quest that can use existing quest conditions, add a definition to
`data/quests/catalog.quest.ron`:

1. Choose a stable, unique snake_case quest ID and stable objective IDs.
  IDs
   are persisted in bed saves; changing display text does not require changing
   IDs.
2. Write `title`, `summary`, and `completion` for the journal.
  Set a positive
   `completion_xp`, add `starts_when` conditions, and choose `first_objective`.
3. Add objectives with a player-facing `title`, actionable `directions`, and
   one or more transitions.
  Use `Action(...)` for a new event at the current
   step, `Occurred(...)` for an event that can be credited after the fact, and
   `QuestCompleted(...)` or `QuestFailed(...)` for quest dependencies.
   Use `Crafted(item: "item_id", quantity: n)` for a counted crafting objective.
4. Decide whether leaving an objective should credit it.
  The default is true;
   set `credit: false` when it should not be shown as completed.
  Use
   `credit_early: true` only for an `Occurred(...)` transition whose objective
   should be remembered without skipping the current objective.
5. Add `outpost_only: true` if the quest belongs only to the Outpost.
  Add an
   `interrupts` entry when an action should fail the quest with a reason.
6. Check that every objective has transitions, every objective destination
   exists, quest references point to another catalog quest, and persistent
   transitions cannot loop.
   Keep the [required shipped quest IDs](#loading-layout-and-saves) in the catalog.
7. Run the relevant smoke scenario and inspect the Quest Log through
   activation, progression, completion/failure, and any intended early-action
   path.
  Verify the directions against the world and check that completion
   awards the configured XP once.

Example of a minimal shape (replace the sample IDs and prose):

```ron
(
    id: "sample_signal",
    title: "A Signal in the Snow",
    summary: "Find the source of a distant signal.",
    completion_xp: 40,
    starts_when: [SessionStart],
    first_objective: "inspect_signal",
    objectives: [
        (
            id: "inspect_signal",
            title: "Inspect the signal",
            directions: "Follow the lights to the ridge and inspect the transmitter.",
            transitions: [(when: Action(ReadSurveyLog), to: Complete)],
        ),
    ],
    completion: "You found the source of the signal.",
)
```

The example uses `ReadSurveyLog` only to show the data shape; choose an action
that actually represents the objective.
  If no existing `QuestAction` matches
the desired gameplay event, add a variant in `src/quest.rs` and record it from
the system that owns that successful event.
  If the event needs to affect world
state or interaction availability, wire those checks into the owning gameplay
feature as well.
  Update or add quest progression tests and the relevant smoke
scenario for that new behavior.

## Current action producers

Actions are intentionally emitted by gameplay code,
not by quest assets.
The authoritative inventory of quest actions lives in [`QuestAction`](../../src/quest.rs),
each recorded where its gameplay interaction, zone transition, or combat outcome succeeds.
When creating a quest, follow the existing producer for the action you depend on
so the action is recorded only after the underlying event succeeds.

## Implementation map

- `src/quest.rs`: asset schema and validation, action types, journal
  progression, persistence, and beacon presentation effects.
- `data/quests/catalog.quest.ron`: shipped quest definitions.
- `src/loading.rs`: catalog asset request and fresh/save-backed journal setup.
- `src/ui/quest_ui.rs`, `src/ui/menu_ui.rs`, `src/controls.rs`: Quest Log display,
  menu tab, and shortcut.
- `src/interaction/interaction.rs`, `src/dungeon.rs`, `src/worm_nest.rs`, and `src/nemi/dialogue.rs` produce quest actions and handle quest-dependent interactions.
  See [NPC dialogue](dialogue.md) for topic authoring and quest handler registration.
- [`src/save/systems.rs`](../../src/save/systems.rs): bed-save snapshot and world restoration that consults journal history.
