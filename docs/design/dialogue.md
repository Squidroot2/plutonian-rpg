# NPC Dialogue

## Topic list and quest choices

Conversations open to a speaker's topic list,
with an optional opening line above the choices so a speaker can prompt the player before they reply.
Selecting a topic displays the reply and returns to the topic list,
letting players ask multiple questions, reread answers, or leave without replaying introductions.
If the selected outcome can no longer apply in full,
no effects are committed, the success reply is withheld,
and the conversation stays on the topic list with refreshed choices.

Quest choices appear only while their quest is in the matching state,
and only an explicit choice starts, advances, or completes a quest or hands over an item.
Opening a conversation or leaving never mutates the journal or backpack.
Reading lore or hearing a briefing never starts a quest or changes the backpack,
though a topic may record a lightweight meeting or briefing fact.
Follow-up topics can use facts such as `met_ilo` to remember that the player has met the speaker or heard the briefing.
See the [fact catalog](../../data/facts/catalog.fact.ron).
Completed or unavailable quest choices disappear automatically.

## Data-driven authoring

[Content authoring](content-authoring.md) explains how ordered outcomes, shared conditions
and atomic exchanges work together.

Speaker profiles, topics, refusals, and world notices (such as readable logs)
live in the modules that `data/dialogue/catalog.dialogue.ron` lists
(see [content authoring](content-authoring.md#one-catalog-view-for-the-game-and-tools)).
Gameplay rules sit directly beside the dialogue text so adding or revising a conversation
requires only catalog edits rather than per-topic Rust handlers.

A readable notice splits the same way:
the dialogue catalog owns the reusable text,
and the owning Area's definition places the site that shows it,
with its prompt and local anchor.
A new ordinary readable therefore needs a notice line and an Area record, and no Rust.
Reading one records nothing,
so it can be reread at once,
and each Area instance rebuilds its sites from the same records
across loading and re-entry.
Rust `NoticeId` constants name only notices that mechanics raise or gate,
which the catalog must still supply.
The survey log is the gated case:
its text is dialogue data like any notice,
but the Relay mechanic offers it only after its gate opens
and records that the log was read.
See [adding a readable notice](../contributing/content_authoring.md#adding-a-readable-notice).

Rust owns the reusable vocabulary of conditions and effects in `crates/plutonian-content/src/dialogue_rules.rs`,
where the game and the validator share its static checks.
The game evaluates and applies it in `crates/plutonian-game/src/dialogue/rules.rs`.
Shared predicates are validated in `crates/plutonian-content/src/quest_predicate.rs`
and evaluated in `crates/plutonian-game/src/quest/predicate.rs`.
The conversation systems in `crates/plutonian-game/src/dialogue/dialogue.rs`
gather the live inputs the remaining conditions read.
The [authoring guide](../contributing/content_authoring.md#worked-examples) shows examples.
Conditions inspect quest state, recorded actions, remembered events, narrative facts,
inventory, known Powers, Order rank, background,
trade access, and outpost hostility.
Quest state and history use the same `Predicate` checks as quests, world rules and the inn bed.
Effects emit quest events, record actions and facts, teach recipes, transfer or sell items, unlock shops, set Order rank, and raise defending-group alarms.
A topic evaluates its conditions before applying any effects,
picking the first matching outcome from an ordered list,
so a valid choice produces a reply only when its effects can all apply;
when they cannot, the exchange is refused whole and the topic list is refreshed instead.
New conditions or effects are added only when a rule is reusable across conversations.

## Skill-gated versus Charm-gated choices

Dialogue topics can require either Charm or a confirmed [skill rank](skill-trees.md).
Skill checks use the same deterministic check as quests and recipes:
only ranks confirmed at a rest or loaded from a checkpoint count, never allocation drafts.
Unlike a Charm gate, an unmet skill requirement hides the option entirely
and blocks selection through any input path.
A skill-gated option must only ever provide an alternative or bonus route,
never the sole path to a required quest objective.

## Presentation and camera

Conversations use a low screen panel without background dimming
so the speaker and surrounding environment remain visible during the exchange.
World notices use a centered, dimmed modal panel instead, since no speaker is present.
Long topic lists or replies scroll cleanly without clipping the speaker's name or controls,
and consecutive notices queue in order rather than overwriting each other.

During a conversation, the camera blends smoothly to a framing shot of the speaker
(`crates/plutonian-game/src/camera/conversation.rs`) chosen from collision-tested angles beside the player.
This blend is temporary and never overwrites the player's orbit camera.
If the speaker is missing or obstructed from every candidate angle,
the player's current camera view stays in place rather than forcing a poor shot.
Dialogue state is transient and never saved; quest and inventory effects persist through their own systems.
