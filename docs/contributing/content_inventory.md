# What still needs Rust

[Authoring content](content_authoring.md) covers what the catalogs express today.
This inventory lists the story-specific code that remains
and whether each piece should move into data.
The quest actions are variants of `QuestAction` in [`quest_events.rs`](../../crates/plutonian-content/src/quest_events.rs),
which saves store by position.
Removing one changes the save format.

## Migrate later

These need a small mechanic first.

| What | Change |
| --- | --- |
| The required quest list and `QuestId` constants | Shrinks as story-specific readers move to facts; keep only the quests a mechanic names |

## Keep in Rust

| What | Reason |
| --- | --- |
| Actions a mechanic confirms: the beacon core, relay hatch and gate, broodmother, waystones, drill movement, caravan arrival, resting | Each is the output of a bespoke mechanic with its own restoration rules |
| `HitQuestAction` | Deliberately closed, so a hit reaction cannot write arbitrary journal state |
| Caravan convoy: villager seats, paths and homes, and the auditor's walk-in | One-off set piece; a second convoy would justify a catalog |
| `NoticeId` constants and the dialogue catalog's required notices | Validation that each mechanic has the notice it raises; the text and the inn bed's choice among notices are authored data (see [Authoring content](content_authoring.md)) |
| `NpcId` constants and the NPC catalog's required hooks | Validation that each mechanic has the person it needs |
| Spawning the caravan, Nemi and the auditor | They arrive, greet or move by their own mechanics |
| The auditor arrival camera shot, Nemi's opening greeting and the beacon-core notices | Bespoke readers of fact expectation versus history (`ExpectsFact`/`HasFact` on `spoke_to_auditor` and `talked_to_nemi`): pending and recorded are different timing questions the catalog does not compose, while the facts themselves are authored data |
| World rule behaviors | A new behavior is a new way of moving or changing, which needs collision and restoration rules; patrol routes themselves are data (typed route definitions in the placement catalog, assigned by world rules) |
| The guard alarm and its journal mirror | The alarm owner stays Rust; quests opt in by declaring `guard_hostility` in data (start blocked while hostile, active quest fails with the authored reason) |
| Nemi and guards cannot own shops | Their spawn paths attach no merchant; lift it when a story needs it |
