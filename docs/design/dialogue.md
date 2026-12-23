# NPC dialogue

## Topics and quest choices

A conversation starts with the speaker's topic list.
  Each answer returns to that list, so the player can ask another question, reread a reply, or leave.
  Repeatable topics suit short conversations about a person, a place, or a quest without requiring the player to replay an introductory exchange.

Nemi offers two baseline repeatable lore topics,
an optional repeatable survey topic gated on **Surveyor** rank 1,
and conversational choices for the beacon, the Old Relay, and the Hushcaps.
  Quest choices reflect the current objective and the contents of the backpack.
  The offer to help gives way to an offer to hand over the core when it is carried.
  The Hushcap report gives way to directions to the caverns or the caravan,
  and once the five cavern defeats are recorded,
  a further topic reports them back to Nemi,
  completing *Contain the Hushcaps* and starting *Greet the Caravan*.
  Isera, Vey, Tovan, and Orla each offer a **Greetings** topic while *Greet the Caravan* is active
  and that member has not yet been greeted;
  choosing it records the greeting and the topic then disappears.
  Tovan's greeting, once he reaches his workshop, also starts his Mycelium quest,
  and still counts as his caravan greeting after that quest has turned in,
  and he examines five samples once they are brought to him.
  Isera offers the walk west of the gate once the caravan has parked,
  and takes the report after the overlook has been stood.
  Once the overlook has been stood, Nemi can be asked about footsteps returning from ahead.
After the player sees the second light and hears their steps return,
the auditor walks up from behind.
The camera turns to them and their topics open automatically,
with the question about the encounter selected.
The first conversation sits at the bottom of the view
so the player can see who walked up.
Asking it completes the meeting.
The auditor stays in reach until the player closes the conversation.
They then stand in the Nivalis courtyard for the rest of the meeting day
and at the inn from the next day on,
where their debrief topic completes *Debrief at the Inn*
once the inn has been found and a day has turned;
their remaining topic is a repeatable account of the watch.
The innkeeper keeps their repeatable sightings topic throughout.
Asking what has been moving in the stores and cellar gives the full briefing —
the storeroom roach, the locked cellar, and why no traveler should stay —
but starts nothing by itself:
leaving the conversation is a refusal, and the offer can be taken later.
Only the follow-on acceptance choice starts *Something in the Stores*,
and it hands over the cellar key in the same exchange;
with a full pack the keeper keeps the offer open and no quest starts.
While the job is active, the report choice answers with directions to what remains —
the storeroom first, then the cellar —
and only at the final objective does it hand in,
completing the quest and naming the open guest room as the keeper's standing free offer.
Repeated talks issue no second key and pay no second reward,
and the auditor's debrief at the inn proceeds independently of all of it.
  Isera, Vey, and Orla also have repeatable topics about the crossing, velliks, and home.
  Nemi also offers an optional Gelida Survey topic once **Surveyor** rank 1 is confirmed,
  and Tovan offers an optional batch-conservation topic once **Batch Work** rank 2 is confirmed;
  neither gates any required objective.
  Each quest's choices disappear when that quest is complete.
  Opening the conversation and reading lore leave the journal and backpack as they were.
  Telling Nemi you found the core on a first visit records the meeting and hands over the core in the same exchange.
  Either successful hand-in — on that first visit or a later one —
  acknowledges the effort,
  recommends resting a night at the cot in the player's starting tent,
  and only then gives the powered hatch's direction and the survey log it may hold.
  Installing the core solo carries the same recommendation in the beacon restoration notice,
  so the guidance never depends on speaking to Nemi.
  On a first meeting that has not yet returned the core,
  the beacon briefing is plain directions to the cavern in every case:
  it neither recommends the drill nor starts it,
  whatever state Orren's drill is in,
  and it gates no beacon route.
  Answering **I'm a little out of practice** in the same conversation
  sends the player to Orren in Nemi's words
  and starts *Find Your Footing* in that exchange,
  while the drill can still be taken:
  a player who already took the drill,
  or faces a dead Orren or hostile guards,
  sees no such choice.
  Meeting Orren first and declining changes nothing:
  the drill is still available at his post and through Nemi's choice,
  the early-core replies keep their existing outcomes,
  and repeat visits give plain core directions.
  Orren makes the same offer at his own post,
  so a player who meets him first needs no introduction from Nemi.
  Only an explicit acceptance — Orren's drill topic,
  or Nemi's out-of-practice choice — accepts *Find Your Footing*:
  reading his lore topics, asking about the trail,
  or leaving the conversation alone starts nothing,
  and the player may decline and return later.
  Accepting explains the route in character —
  the beacon run, the dummy sprint and dodge,
  and both fissure crossings behind the Barracks —
  with no control instructions in the dialogue.
  The report topic appears only once the journal expects the report,
  and Orren takes it then for the quest's one-time reward.
  His two lore topics stay available throughout,
  in every phase of the drill.
  While the guards are hostile,
  Nemi's out-of-practice choice, Orren's offer,
  and the report are all suppressed,
  and hostility fails an active drill through the journal rules
  in [quests.md](quests.md),
  clearing its contextual tips as [tutorials.md](tutorials.md) defines.
  Orren's death closes the same topics the same way,
  through the quest's dependency on him.
  The current exercise's tip connects only after the conversation closes,
  so accepting or reporting in dialogue never shows a popup mid-talk.
  The out-of-practice choice stays in-world advice with no controls or menu instructions,
  and it gates nothing:
  *Rest Before the Relay* remains a non-blocking side quest,
  and the powered hatch opens whether or not the player rests first
  (see [quests.md](quests.md)).
  The missing-core and stored-core replies stay referrals back to bringing the carried core,
  completing nothing and teaching no rest yet.

The Old Relay topic appears when the player discovers the sealed hatch or restores the beacon.
  Nemi gives advice for the current objective.
  The player progresses the quest at the corresponding world interactions.

## Authoring

The game loads `data/dialogue/catalog.dialogue.ron` from the same data source as the quest catalogue.
  Its `profiles` list holds speaker names, refusals, ordered topics, and replies.
  Its `notices` list holds text displayed by world interactions, including readable objects such as the survey log.
  Each notice has a namespaced ID, for example `old_relay.survey_log`.
  For example, add this entry to a speaker's `topics` list to offer another question.

```ron
(
    id: "crossing_lamps",
    label: "Ask about the crossing lamps",
    reply: Text("Look for two blue lights. One might be the ice looking back."),
),
```

For a new speaker, add a profile with a unique `id`, a `name`, and a `topics` list.
  Attach `Speaker::new(profile_id, area, interaction_height)` to the actor at spawn.
  Use the actor's behavior systems to set `Speaker::availability` when their willingness to talk changes.
  A refusing speaker can be approached when their profile supplies refusal text, for example `refusal: Some("Come back later.")`.

For a gameplay topic, use `reply: Quest` and register its profile and topic IDs with `DialogueRegistry` in the feature's plugin.
  Availability functions take `&DialogueContextRef<'_>` and decide which choices appear.
  Reply functions take `&mut DialogueContextMut<'_>`, apply gameplay effects, and return a `ReplyId` from the set declared at registration.
  Both forms of `DialogueContext` borrow the live journal and player inventory.
  To make more game state available to handlers, extend the context and supply the new field when opening, processing, and rendering dialogue.
  If the field affects topic visibility, include it in the UI's refresh gate
  (the journal gates on its revision counter, not on a change tick).
  Choices that share an outcome can reuse the same reply ID and wording from the profile's `replies` list.

An option can require a confirmed [skill rank](skill-trees.md#noncombat-and-content-access).
Use the same deterministic `HasSkill` check as quests, recipes and world interactions.
Supply confirmed ranks to both availability and reply handling,
and refresh affected choices when those ranks change.
An allocation preview cannot reveal a topic or authorise its reply.
Author one as an optional topic field,
for example `requires_skill: Some((id: "barter", minimum_rank: 2))`.
Unlike a Charm minimum, an unmet skill requirement hides the option entirely,
and selecting it by keyboard, pointer, or a stale choice cannot invoke its reply.
Content validation and loading reject a requirement naming an unknown skill
or a rank the perk cannot reach.
A skill-gated choice must only ever offer an optional solution,
never the sole route to a required objective.

Edit the `text` field to revise wording for an existing outcome or notice.
  The RON `id` must exactly match the string value used in Rust for speaker profiles, registered quest topics, replies, and notices.
  Update both locations when renaming an ID.
  To add a quest outcome, add an `(id: "outcome_id", text: "Reply text")` entry to the speaker's `replies` list and register that ID with the handler that can return it.
  To add a notice, put its ID and text in `notices` and register the ID with `require_notices` in the feature's plugin.
  Loading rejects duplicate IDs, blank text, and missing registered replies or notices.
  The quest catalogue continues to define journal text, objectives, and transitions.

## Session and input

Interaction and dialogue share the same range, area, and line-of-sight rules.
  A conversation keeps the speaker entity and its current page in a transient resource.
  Before accepting a choice, the dialogue system verifies that the speaker is still present, alive, and able to talk.
  It checks the player's position and area again while the conversation is open.
  A confirmed player hit on Nemi closes that conversation, and Nemi's existing flee and refusal behavior determines whether he can be approached again.

The dialogue input system runs at the start of the interaction chain.
  Opening a conversation later in that chain keeps the opening press from also selecting a topic.
  Pointer clicks carry a page revision, and keyboard focus tracks a topic ID.
  The system rechecks availability before accepting a choice, so a disappearing row cannot redirect Menu Action to another action.
  Menu Up and Menu Down move among topics, Menu Action selects the highlighted row, and a primary click selects a row directly.
  Moving the pointer over a topic row highlights it and moves the same selection,
  while a stationary pointer leaves later keyboard navigation in charge.
   Menu Action continues past a reply, refusal, or world notice.
  A notice raised while another notice is showing waits in a queue
  and appears when the showing notice is dismissed,
  so back-to-back beats keep their order.
  Goodbye and Escape end the conversation.
  Dismissal takes effect in `Last` so the closing input stays captured for the rest of the frame.
  The panel spawns once when a screen opens and persists across pages,
  syncing the speaker name, body text, and footer in place,
  so a pointer press and release stay on the same entities across refreshes
  and the scroll position survives until fresh page content replaces it.
  Only the topic rows rebuild,
  when the dialogue revision or the available-topic signature changes.

Topic handlers run before the journal's world effects, quest XP awards, and bed saving.
  The panel is hidden while paused and can resume with the same conversation after rechecking eligibility.
  Loading clears the dialogue and pending click.
  Quest effects use the existing journal and inventory save format, so no dialogue fields are required in a bed save.

## Verification

Renderer-free tests exercise definition validation, repeatable topics, entry and dismissal input, and stale choices.
  The arena smoke follows The Last Light through the topic list.
  The shipped-world smoke walks from the starting tent into the courtyard,
  checks the collapse through the Game Over fade,
  and clicks **Continue** to return to the starting spawn.
  It then levels up in Nivalis, inspects progression read-only,
  exercises joint attribute and skill allocation across several tent-bed nights,
  selects Nemi's skill-gated survey topic through the topic list,
  and clicks **Continue** through two further collapses
  to check plain-Sleep rollback and Sleep-and-Save checkpoint recovery.
  Nemi dialogue and Old Relay progression run in `cargo test --locked`.
  The Nemi smoke verifies refusal and the solo beacon route after an attack.
