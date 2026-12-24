# NPC dialogue

## Topics and quest choices

A conversation starts with the speaker's topic list.
A topic can include an optional `opening` line from the speaker.
It appears above the choice while the topic is available,
so the speaker can ask a question before the player responds.
  Each answer returns to that list, so the player can ask another question, reread a reply, or leave.
  Repeatable topics suit short conversations about a person or a place without requiring the player to replay an introductory exchange.

Quest choices are offered only while their quest is in the state that choice belongs to,
and only the explicit choice records the quest action:
reading a lore topic, hearing a briefing, or leaving the conversation starts nothing.
A quest choice disappears once its quest is complete or can no longer start.
Opening a conversation and reading topics leave the journal and backpack unchanged
unless a chosen reply deliberately records an action or hands over an item.

## Authoring

The game loads `data/dialogue/catalog.dialogue.ron` from the same data source as the quest catalogue.
  Its `profiles` list holds speaker names, refusals, ordered topics, and replies.
  Its `notices` list holds text displayed by world interactions, including readable objects such as the survey log.
  Each notice ID is a `NoticeId` variant authored as its snake_case key, for example `old_relay_survey_log`.
  For example, add this entry to a speaker's `topics` list to offer another question.

```ron
(
    id: "crossing_lamps",
    label: "Ask about the crossing lamps",
    reply: Text("Look for two blue lights. One might be the ice looking back."),
),
```

For a new speaker, add an `NpcId` variant for the actor,
then add a profile whose `id` is that variant authored as its snake_case key, for example `id: nemi`,
plus a `name` and a `topics` list.
  Every `NpcId` variant needs exactly one profile:
  validation rejects a duplicate `NpcId` and fails clearly when one is missing,
  and an unknown or misspelled speaker ID fails deserialization while loading.
  Attach `Speaker::new(npc_id, area, interaction_height)` to the actor at spawn,
  passing the actor's own `NpcId`.
  Use the actor's behavior systems to set `Speaker::availability` when their willingness to talk changes.
  A refusing speaker can be approached when their profile supplies refusal text, for example `refusal: Some("Come back later.")`.

For a gameplay topic, use `reply: Quest` and register its `NpcId` profile and topic ID with `DialogueRegistry` in the feature's plugin.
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
  A profile's RON `id` is an `NpcId` variant, not a free-form string:
  its authored key is the variant name in snake_case (for example `nemi`).
  Renaming a variant renames neither the RON `id` nor `NpcId::key()`,
  so update both when renaming,
  and a missed RON update fails deserialization at load, not at compile time.
  The RON `id` must exactly match the string value used in Rust for registered quest topics and replies.
  Update both locations when renaming one of those IDs.
  To add a quest outcome, add an `(id: "outcome_id", text: "Reply text")` entry to the speaker's `replies` list and register that ID with the handler that can return it.
  A notice's RON `id` is a `NoticeId` variant, not a free-form string:
  its authored key is the variant name in snake_case (for example `old_relay_survey_log`).
  To add a notice, add a `NoticeId` variant,
  put its snake_case key and text in `notices`,
  and use that variant directly at the call site; no plugin registration is needed.
  Renaming a `NoticeId` variant requires updating its RON key and `NoticeId::key()` to match,
  and a missed RON update fails deserialization at load, not at compile time.
  An unknown or misspelled notice ID also fails deserialization while loading.
  Content validation requires every `NoticeId` variant to have exactly one `notices` entry with non-blank text,
  so `plutonian-validate` rejects a missing, duplicated, or blank notice offline, without booting plugins.
  Loading rejects duplicate IDs, blank text, and missing registered replies.
  The quest catalogue continues to define journal text, objectives, and transitions.

## Session and input

Interaction and dialogue share the same range, area, and line-of-sight rules.
  A conversation keeps the speaker entity and its current page in a transient resource.
  Before accepting a choice, the dialogue system verifies that the speaker is still present, alive, and able to talk.
  It checks the player's position and area again while the conversation is open.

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
