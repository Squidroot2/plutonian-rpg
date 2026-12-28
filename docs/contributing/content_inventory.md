# What still needs Rust

[Authoring content](content_authoring.md) covers what the catalogs express today.
This inventory lists the story-specific code that remains
and whether each piece should move into data.
The quest actions are variants of `QuestAction` in [`quest.rs`](../../crates/plutonian-game/src/quest.rs),
which saves store by position.
Removing one changes the save format.

## Migrate next

These need no new mechanic, or unblock the most authoring.

| What | Why it matters | Change |
| --- | --- | --- |
| Isera's walk: `AcceptedIseraWalk`, `ReportedIseraWalk` | The last bespoke pair in the caravan conversations | Facts, as the other caravan quests use |
| Choices that only dialogue records: `ReportedArchiveHushcap`, `ReportedCavernHushcaps`, `DebriefedAuditor` | No code reads them outside quest data | Facts |
| Orren's drill: `AcceptedFindYourFooting`, `ReportedFindYourFooting` | Same shape | Facts, updating the drill's tips |
| Ilo's road: `AskedAboutWaystones`, `MentionedIlosLantern`, `AcceptedWaystoneRepair`, `ReportedWaystoneRepair` | Same shape | Facts |
| Defeating named encounters: the cavern hushcaps, the inn roaches | Authors can place an encounter but no quest can require its defeat | A quest condition naming placement keys, replacing `CAVERN_HUSHCAP_IDS`, its counter and the roach actions |

## Migrate later

These need a small mechanic first.

| What | Change |
| --- | --- |
| Inn hunt: `AskedAboutInfestation`, `AcceptedInnInfestation`, `ReportedInnInfestation`, and the bed's refusal notices | Facts, after the defeat condition, with authored refusal conditions |
| Discoveries: `DiscoveredInn`, `DiscoveredOverlook`, `DiscoveredWormNest` | A condition on a discovered [Location](../design/locations.md) |
| `AteBraisedWorm` | A condition naming the item used |
| `ReceivedCellarKey` | An item transfer effect, so the key is not special-cased on the keeper, the corpse and the console |
| `SpokeToAuditor`, `TalkedToNemi`, `ReturnedCore` | Facts, once the camera, Nemi and enemy readers have a data-facing hook |
| Guard hostility blocking *Find Your Footing* | A quest prerequisite any quest can declare |
| The required quest list and `QuestId` constants | Shrinks as the readers above move; keep only the quests a mechanic names |

## Keep in Rust

| What | Reason |
| --- | --- |
| Actions a mechanic confirms: the beacon core, relay hatch and gate, broodmother, waystones, drill movement, caravan arrival, resting | Each is the output of a bespoke mechanic with its own restoration rules |
| `HitQuestAction` | Deliberately closed, so a hit reaction cannot write arbitrary journal state |
| `NoticeId` | Every notice is raised by a specific line of code; the text is already data |
| Caravan convoy: villager seats, paths and homes, and the auditor's walk-in | One-off set piece; a second convoy would justify a catalog |
| `NpcId` constants and the NPC catalog's required hooks | Validation that each mechanic has the person it needs |
| Spawning the caravan, Nemi and the auditor | They arrive, greet or move by their own mechanics |
| World rule behaviors and routes | A new behavior is a new way of moving or changing, which needs collision and restoration rules |
| Nemi and guards cannot own shops | Their spawn paths attach no merchant; lift it when a story needs it |
