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
  Its `profiles` list holds speaker names, refusals, and ordered topics.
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

### Gameplay topics

A topic's rules are authored beside its words, so a new quest conversation needs only the catalogue.
  Rust owns the vocabulary those rules are written in, not the conversations themselves.
  The alternative, a Rust handler per topic,
  spread one conversation across two files that had to agree on every topic and reply ID.

A topic's `when` list decides whether it is offered: every condition must hold.
  It works on any topic, including one with a plain `Text` reply.
  A topic with gameplay consequences replies with `Outcomes`, an ordered list.
  Choosing the topic picks the first outcome whose own `when` list holds,
  applies its `effects` in order, and shows its `text`.
  Conditions are all read before any effect applies,
  so an outcome that starts a quest can still be chosen because that quest had not started.

```ron
(
    id: "offer_lamp_oil",
    label: "I brought scrap for the lamps",
    when: [QuestComplete("last_light"), Not(GuardsHostile)],
    reply: Outcomes([
        (
            id: "scrap_sold",
            when: [HasItem(item: "scrap", count: 2)],
            effects: [SellItem(item: "scrap", count: 2)],
            text: "That will keep two of them burning.",
        ),
        (id: "scrap_needed", text: "Two pieces would do it."),
    ]),
),
```

The conditions and effects, with their exact meanings, are defined in
[`src/dialogue/rules.rs`](../../src/dialogue/rules.rs).
  Conditions cover quest progress, recorded actions, the backpack, trade access, and the guard alarm,
  and combine with `Not`, `Any`, and `All`.
  Effects record quest actions, teach recipes, move or sell items, and unlock shops.
  Quest actions use the same `QuestAction` names as the quest catalogue.
  Add a condition or effect when a conversation needs a rule that others could reuse,
  rather than one that names a particular speaker or quest.
  A new condition that reads more game state extends `DialogueContextRef`,
  and that state joins the UI's refresh gate
  (the journal gates on its revision counter, not on a change tick).

An outcome's `id` names it in validation errors and tests, and nothing in the game reads it.
  Topic IDs only need to be unique within their speaker.
  When two topics share a line, each carries its own copy,
  so rewording one conversation cannot silently change another.

Validation keeps a conversation from failing in play:

- The last outcome is unconditional and no earlier one is,
  so every choice gets a reply and no outcome is unreachable.
- An outcome that takes, sells, or hands over an item must be guarded, by its own or its topic's conditions,
  so that the item is certain to be carried or to fit.
- Quests, recipes, items, and skills must exist in their catalogues.
- `CanStart` and `Expects` must name an action that the quest catalogue actually starts or advances on,
  because a mismatch would hide the topic forever without an error.

`plutonian-validate` and the game's own loading run the same checks.
  An unknown condition, effect, action, or shop fails deserialization instead.

### Skill requirements

An option can require a confirmed [skill rank](skill-trees.md#noncombat-and-content-access).
Use the same deterministic `HasSkill` check as quests, recipes and world interactions.
Affected choices refresh when confirmed ranks change.
An allocation preview cannot reveal a topic or authorise its reply.
Author one as an optional topic field,
for example `requires_skill: Some((id: "barter", minimum_rank: 2))`.
Unlike a Charm minimum, an unmet skill requirement hides the option entirely,
and selecting it by keyboard, pointer, or a stale choice cannot invoke its reply.
Content validation and loading reject a requirement naming an unknown skill
or a rank the perk cannot reach.
A skill-gated choice must only ever offer an optional solution,
never the sole route to a required objective.

### Wording and IDs

Edit the `text` field to revise wording for an existing outcome or notice.
  A profile's RON `id` is an `NpcId` variant, not a free-form string:
  its authored key is the variant name in snake_case (for example `nemi`).
  Renaming a variant renames neither the RON `id` nor `NpcId::key()`,
  so update both when renaming,
  and a missed RON update fails deserialization at load, not at compile time.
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
  Loading rejects duplicate IDs and blank text.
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

## Presentation

A conversation takes a panel low on the screen with no dimming,
so the speaker and the setting stay part of the exchange.
World notices keep the centred, dimmed modal panel, since nobody is speaking.
The two layouts share one panel system, which respawns the panel when the kind changes.

Only the topic list or reply text gives up height in a short window or at a large UI scale,
so the speaker name and controls are never clipped.
A scrollbar appears when that area overflows.
Keyboard movement keeps the selected topic in view and scrolls a long reply.
Hover selects without scrolling, so the list never moves under the pointer.

The camera eases to a shot of the speaker and back again
([`src/camera/conversation.rs`](../../src/camera/conversation.rs)).
The shot is a temporary blend that never writes the player's orbit,
so dismissal cannot leave the view somewhere the player did not put it.
Candidate angles stand beside the player, level first and then raised to look over furniture,
and use the follow camera's collision probe.
A speaker who is missing, or obstructed from every angle, leaves the player's own view in place,
because a poor shot is worse than none.
The overlook arrival keeps the shot its script composes.
No speaker has a talking gesture, so their idle motion carries the conversation.

Topic effects apply before the journal's world effects, quest XP awards, and bed saving.
  The panel is hidden while paused and can resume with the same conversation after rechecking eligibility.
  Loading clears the dialogue and pending click.
  Quest effects use the existing journal and inventory save format, so no dialogue fields are required in a bed save.

## Verification

Renderer-free tests exercise definition and rule validation, repeatable topics, entry and dismissal input, and stale choices.
