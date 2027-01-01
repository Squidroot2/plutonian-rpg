# Quest System

The game relies on exploration rather than quest markers.
Quest text in the journal must be detailed enough
for players to find objectives on their own.
The HUD may display only tracked quest title pairs —
the quest title with its current objective title beneath it —
with no compass markers, directions, or progress counters.

See [content authoring](content-authoring.md) for how a quest identifies its subjects
and distinguishes a fresh event from remembered progress.

## Progression and nonlinearity

Quests are data-driven definitions loaded and validated before play.
Each quest moves independently through active objectives
toward completion or failure,
and multiple quests may advance from a single player action.
Actions are emitted by gameplay systems and dialogue outcomes
only after the underlying interaction or event actually succeeds.

To support nonlinear exploration,
quests can distinguish fresh events from persistent run history.
If a player completes a later task before formally taking a quest,
the journal can settle persistent conditions or grant early credit
without forcing the player to repeat work they already did.
Alternative quest solutions may also require a confirmed [perk rank](skill-trees.md),
checked when offering and accepting the choice;
learning a perk alone never advances an objective.

Restoring a checkpoint rebuilds that history without replaying it:
no reward, notification or conversation effect happens a second time.

## Dependencies and failure

Quests may declare NPCs they depend on,
and whether the quest is critical to the main thread.
Death from any cause triggers dependency checks.

- **Ordinary quests**: if a depended-on NPC dies while the quest is active,
  the quest fails in the journal.
  If the NPC dies before the quest is taken, it is simply never offered.
- **Critical quests**: a depended-on NPC's death fails an active quest
  and fires a narrative doom notice even if the quest was not yet taken.
  The doom is narrative rather than mechanical —
  there is no game over, and the world continues.

## Rewards

Every quest grants XP only upon reaching completion.
Activation, individual objectives, early credit, and failure award nothing,
and completion is terminal so rewards can never be claimed twice.
Queued quest XP drains alongside combat XP through the shared
[experience system](experience.md) and is persisted together in bed checkpoints.

## Journal and tracking

The Quest Log groups quests into Active, Completed, and Failed sections,
showing summaries, current directions, completed steps, and completion XP
without pausing the live world.
Players may track a small capped set of active quests in order;
tracking past the cap evicts the oldest tracked entry,
and completed or failed quests leave the list without backfilling.
An optional player preference (not stored in checkpoints)
automatically tracks newly started quests that remain active after settling.

## Implementation

Shipped quest definitions and completion XP values live in the modules that
[`data/quests/catalog.quest.ron`](../../data/quests/catalog.quest.ron) lists
(see [content authoring](content-authoring.md#one-catalog-view-for-the-game-and-tools)).
Quest definitions and their validation live in
[`crates/plutonian-content/src/quests.rs`](../../crates/plutonian-content/src/quests.rs).
Journal state and reads live in
[`crates/plutonian-game/src/quest/journal/journal.rs`](../../crates/plutonian-game/src/quest/journal/journal.rs),
its saved form, checkpoint checks and reconstruction in
[`crates/plutonian-game/src/quest/journal/persistence.rs`](../../crates/plutonian-game/src/quest/journal/persistence.rs),
fresh inputs, settlement and failures in
[`crates/plutonian-game/src/quest/journal/progression.rs`](../../crates/plutonian-game/src/quest/journal/progression.rs),
tracking and its cap in
[`crates/plutonian-game/src/quest/journal/tracking.rs`](../../crates/plutonian-game/src/quest/journal/tracking.rs),
lifecycle notifications in
[`crates/plutonian-game/src/quest/journal/transitions.rs`](../../crates/plutonian-game/src/quest/journal/transitions.rs),
shared predicates are evaluated in
[`crates/plutonian-game/src/quest/predicate.rs`](../../crates/plutonian-game/src/quest/predicate.rs),
earned defeat credit lives in
[`crates/plutonian-game/src/quest/journal/defeat.rs`](../../crates/plutonian-game/src/quest/journal/defeat.rs),
combat, crafting and other ECS inputs reach the journal through
[`crates/plutonian-game/src/quest/reactions.rs`](../../crates/plutonian-game/src/quest/reactions.rs),
banners are drawn by
[`crates/plutonian-ui/src/quest_banner.rs`](../../crates/plutonian-ui/src/quest_banner.rs),
the beacon's visuals belong to
[`crates/plutonian-game/src/world/beacon.rs`](../../crates/plutonian-game/src/world/beacon.rs),
with dialogue-driven actions authored in [dialogue.md](dialogue.md).
