# Authoring content

This guide covers adding a character with a shop, a quest, an encounter
and a lasting change to the world, using catalog files alone.
[Content authoring](../design/content-authoring.md) explains why the catalogs work this way.
[What still needs Rust](content_inventory.md) lists the mechanics that authors cannot yet reach.

## File layout

Every catalog is [RON](https://github.com/ron-rs/ron) under `data/`.

| Content | File | Split into modules |
| --- | --- | --- |
| People, loadouts, hit reactions | `data/npcs/catalog.npc.ron` | No |
| Shops | `data/shops/catalog.shop.ron` | No |
| Conversations, notices and the inn bed's refusals | `data/dialogue/catalog.dialogue.ron` | Yes |
| Quests | `data/quests/catalog.quest.ron` | Yes |
| Facts | `data/facts/catalog.fact.ron` | Yes |
| NPC, encounter and pickup placements | `data/world/catalog.placement.ron` | No |
| World rules | `data/world/catalog.world.ron` | Yes |
| Areas and transitions | `data/areas/catalog.area.ron` | No |

A catalog that splits either holds its entries directly
or lists its modules, which sit in the same folder:

```ron
Modules([
    "campaign.quest.ron",
    "caravan.quest.ron",
])
```

A module has the same shape as a whole catalog.
It cannot list further modules,
and a file that no manifest lists is ignored.

The [caravan quests](../../data/quests/caravan.quest.ron)
and [caravan conversations](../../data/dialogue/caravan.dialogue.ron)
are the worked example in the shipped game:
four greetings in any order, two teaching quests and a sale that opens a shop.
The beacon core handover, the cavern reports, the auditor's debrief,
Orren's drill and Ilo's waystone road are likewise recorded as facts
from their conversations;
what remains built in for those steps is what a mechanic confirms:
recovering and installing the core, walking the drill's exercises,
and lighting the waystones.
Defeating named encounters is authored instead:
a quest can require defeats of its own placed encounters,
as the cavern Hushcaps and the inn roaches do.
The first conversations with Nemi and the auditor are facts too
(`talked_to_nemi`, `spoke_to_auditor`),
read as pending while they are still owed
and as history once recorded.
[What still needs Rust](content_inventory.md) lists the rest.

## Keys

A key is 1–48 lowercase ASCII letters, digits or underscores, starting with a letter.
Each kind of content has its own namespace,
so an NPC and their shop can both be `tovan`.
Objective keys are local to their quest,
topic keys to their speaker
and outcome keys to their topic.

Saves refer to content by key.
Renaming a title or moving a definition to another module is safe.
Changing a key retires the old identity, so update every reference with it
and never reuse a retired key.
Name a fact for what happened, such as `accepted_tovan_mycelium`.
A readable site's key is local to its Area,
while the notice it shows keeps its own catalog-wide key:
see [adding a readable notice](#adding-a-readable-notice).

## Order

Modules compose in the order the manifest lists them,
and entries keep their order within a file.
The journal lists quests in that order.

A topic's `Outcomes` are tried from the top and the first match wins,
so put the unconditional fallback last.
Validation rejects anything listed after it.

A speaker's profile is one definition:
all of their topics stay in one module.

## Adding a character

Each step names a catalog and the shipped content to copy from.

### 1. The person, the shop and the facts

Add an entry to the NPC catalog.
`tovan` is a merchant:
`shop` names a shop, which only a civilian can own, one owner per shop.
The [NPC hit behaviors](../design/content-authoring.md#hit-behaviors-in-the-npc-catalog)
explain `flight`, `interrupt_dialogue`, `protection` and `hit_quest_action`.

Add the shop to the shop catalog.
Every stock item needs a trade value.

Declare the story's facts in the fact catalog.
A fact is something the journal can remember:
a choice made, a sale completed, a report given.
Facts must be declared before anything records or reads them.

### 2. The place and the encounter

Stand the person somewhere with an entry in `npc_placements` in the placement catalog.
The innkeeper and The Order are placed this way:

```ron
(id: "inn_counter", npc: "innkeeper", area: "nivalis_basin", position_local: (-105.0, -1.46, 507.0), facing_xz: (0.0, -1.0)),
```

`position_local` is in metres relative to the Area's `origin`,
for an outdoor Area exactly as for an interior.
Never add the `origin` yourself;
shared code resolves it once when the person is placed.
See the [nonzero-origin worked example](world-placements.md#worked-example-a-nonzero-origin)
for the same convention across fixtures, pickups, encounters and Locations.

For an enemy, add another instance of an existing archetype to `encounters`
with its own stable key.
A quest's `Defeated` condition then names that key,
so defeating an identical enemy at another placement never counts.
See [Placing content in the world](world-placements.md)
for who can be placed and how to check the position.

### 3. The quest

Add a quest module to `data/quests/` and list it in the manifest.
The [caravan quests](../../data/quests/caravan.quest.ron) show each part:

- `depends_on` names people the quest cannot do without;
  their death hides an unstarted quest and fails an active one.
- `outpost_only: true` keeps the quest out of layouts other than the campaign.
- `requires_beacon: true` holds it until the beacon is lit.
- `guard_hostility: Some("reason")` declares the guard-hostility policy:
  the quest cannot start while the guard alarm stands,
  and raising the alarm fails it with that reason while it is active.
  Clearing the alarm restores eligibility for a quest not yet taken
  and leaves a failed quest failed.
  Quests without the declaration are unaffected by hostility.
  Dialogue topics that offer or report such a quest should also carry `Not(GuardsHostile)`:
  it reads the live alarm,
  so the topic closes in the same frame the alarm rises,
  before the journal mirror has settled the failure.
- `starts_when` starts the quest when any listed condition holds.
- Each transition advances to another objective, completes the quest or fails it with a reason.
  Completion awards `completion_xp` once.
- `carry_goal` shows a backpack counter in the journal.
  It does not advance anything; a transition does.

### 4. The conversation

Add the speaker's profile to a dialogue module and list it in the manifest.
Tovan's profile in the [caravan conversations](../../data/dialogue/caravan.dialogue.ron)
offers quests, buys the samples, opens the shop and trades.
A greeting needs no registration:
a topic is offered while every condition in its `when` holds.
Do not hardcode `QUEST STARTED /`, `QUEST COMPLETE /`, `QUEST FAILED /`, or `RECIPE LEARNED /` banners in dialogue openings, replies, refusals, or notices;
the HUD generates quest and recipe banners automatically from `QuestJournal` and recipe unlock transitions,
and catalog validation rejects hardcoded banners.

### 5. A change in the world

The [world rule catalog](../../data/world/catalog.world.ron) can change two things:
whether the auditor-room door is open,
and whether an NPC walks a patrol route.
Each already has a rule, and one rule owns each thing it changes,
so validation rejects a second rule for the same door or NPC route.
To add a condition, edit the owning rule and combine conditions with `Any` or `All`.

A patrol route is a reusable definition in the placement catalog's `npc_routes`:
an id, the Area it walks in, an optional `start_stop`, and ordered stops.
Assign it with an `NpcRoute(npc: ..., route: ...)` rule.
The same definition can carry any placed civilian in its Area —
guards and people a dedicated mechanic spawns cannot patrol,
and an assignment in the wrong Area fails validation.
A stop is either `Home(pause_seconds: ...)`,
which resolves to the assigned NPC's own placement
(so moving their placement moves the return stop),
or `Point(position_local: (x, z), facing_xz: (x, z), pause_seconds: ...)`,
whose `position_local` is relative to the route Area's `origin`.
For example, a second person can patrol the shipped waystone rounds by rule alone:

```ron
(
    id: "ilo_waystone_rounds",
    area: "nivalis_basin",
    start_stop: 1,
    stops: [
        Home(pause_seconds: 20.0),
        Point(position_local: (-105.3, 132.5), facing_xz: (-1.0, 0.0), pause_seconds: 20.0),
        Point(position_local: (-79.4, 180.4), facing_xz: (0.7, -1.1), pause_seconds: 20.0),
    ],
),
```

```ron
(
    id: "someone_rounds_when_repaired",
    when: QuestCompleted("waystone_repair"),
    applies: NpcRoute(npc: "someone", route: "ilo_waystone_rounds"),
),
```

Validation checks the route reference, the Area match,
finite stop coordinates, nonzero facings, valid pauses, and a usable start stop.
It cannot check that every stop is reachable in the world:
authors must place stops on ground the navigation mesh covers
and confirm the walk in-game or headless,
since an unreachable stop only logs a warning at runtime and the walker waits there.
Movement, collision, interruption and route reconciliation stay in Rust;
a calm living patroller restarts at their placement post on load
because route progress is transient,
while corpses and mid-flight poses are preserved.
For example, this also opens the door once your quest is complete:

```ron
(
    id: "auditor_door_open_at_inn",
    when: Any([Occurred(AuditorAtInn), QuestCompleted("your_quest_id")]),
    applies: AuditorDoorOpen,
),
```

## Adding a readable notice

An ordinary readable at existing scenery,
a sign, ledger or book the player reads and nothing else happens,
is two data edits.
There is no Rust hook, spawn table or `NoticeId` constant for it:
shared code spawns every site an Area definition lists,
and the shared interaction path shows the named notice.

First, add the text to a dialogue module the manifest already lists.
[`catalog.dialogue.ron`](../../data/dialogue/catalog.dialogue.ron) lists
`campaign.dialogue.ron`, so no new module or manifest entry is needed:

```ron
notices: [
    (id: "trail_warning_text", text: "Mind the ice."),
]
```

Second, add the site to the owning Area's `readable_notices` in
[`catalog.area.ron`](../../data/areas/catalog.area.ron),
here the first list, Nivalis Basin:

```ron
(id: "trail_sign", name: "Trail sign", prompt: "Read the sign",
    anchor_local: (9.7, -0.4, -1.7), notice: "trail_warning_text"),
```

This is the example exercised by
[`a_new_note_authored_only_in_data_can_be_read`](../../src/headless/content.rs),
which copies the shipped data, makes exactly these two edits,
and reads the sign in the headless game.
Try it the same way, in a copied data root (see [Validation](#validation)).

The two keys are distinct on purpose.
`trail_sign` identifies the placed site and is unique only within its Area:
another Area may reuse the same site key for a different sign,
and one notice text may serve many sites in one Area or several.
`trail_warning_text` identifies the text and is unique across the dialogue catalog.
Shipped sites often share one spelling for both (`ilo_count_book`),
but nothing requires it.
Validation rejects a second site with the same key in the same Area,
naming the Area, the site and the `id` field.

`anchor_local` is the exact interaction point in the Area's local metres,
relative to its `origin`.
Its height is the height of the readable surface itself,
because the shared path measures reach from a point above the player's feet
([`INTERACT_HEIGHT` and `INTERACT_RANGE`](../../crates/plutonian-game/src/interaction/interaction.rs))
to that exact point, with no extra offset for readables.
The prompt is offered only while the player is in the site's own Area,
for the nearest candidate in reach whose line of sight is clear:
the check casts from the player toward the anchor,
so scenery between the player and the anchor suppresses the prompt
even inside reach.
Put the anchor on the face the player reads,
with open standing room in front of it.

The site is validated with the session catalogs when a session loads,
spawned by shared code for each Campaign Area instance,
removed with that instance when it is torn down,
and rebuilt unchanged on re-entry and checkpoint restore.
Reading changes nothing durable:
no quest, fact or save record is written,
so the same notice can be closed and read again at once.

### When a Rust hook is still appropriate

Add Rust only when the read does more than show text:
its availability depends on game state,
using it records a quest action or fact,
it is skill-gated,
or the fixture itself moves or changes state.
The Relay survey log is the shipped counterexample.
Its text, `old_relay_survey_log`, is ordinary dialogue data,
but no Area record places it:
the Relay mechanic owns the site,
offers it only once the archive gate is open,
and records `ReadSurveyLog` on use
([`dungeon.rs`](../../crates/plutonian-game/src/dungeon.rs)).
Turning it into a `readable_notices` record would lose both the gate and the credit,
so only its text stays in data.
A notice a mechanic raises or gates keeps a Rust `NoticeId` constant
that the catalog must supply;
an ordinary readable's text needs none.

### When the notice key is wrong

A site that refers to missing text and a malformed dialogue definition
fail in different files, at different stages.

If the site's `notice` names a key no listed module defines,
both files still parse and the dialogue catalog validates on its own;
the Area reference check then fails, owned by the Area file.
Change just the target above to `no_such_notice` in a copied data root
and the validator reports:

```text
areas/catalog.area.ron: Area nivalis_basin: readable_notices trail_sign: notice: unknown notice no_such_notice
```

In the game this is a session-load failure:
the boot catalogs are already published,
and the loader prefixes the same message with `Invalid session catalog:`.
Fix the site's `notice` key, or add the missing text.

A malformed notice definition fails earlier, while the dialogue catalog
assembles, and names the module that wrote the line.
Blank text, for example, reports:

```text
dialogue/campaign.dialogue.ron: Blank text for notices/trail_warning_text
```

A duplicate notice ID reports both modules that define it.
No Area reference is checked until the dialogue catalog itself is valid,
so correcting the site's key cannot fix these:
fix the dialogue module that authored the line.

## Cross-references and conditions

A reference names another catalog's key,
and validation checks the kind as well as the spelling.

Quests advance on:

| Condition | Meaning |
| --- | --- |
| `Predicate(HasFact("key"))` | The fact is recorded, now or earlier. |
| `Predicate(LocationDiscovered("key"))` | The player has discovered that catalog Location, now or earlier. |
| `Predicate(QuestCompleted("key"))`, `Predicate(QuestFailed("key"))` | Another quest ended that way. |
| `Event(Greeted("npc"))` | The player greets them now. |
| `Predicate(Remembered(Greeted("npc")))` | The player has greeted them before. |
| `Crafted(item: "key", quantity: 3)` | Items crafted while this is the current objective. |
| `Ate("key")` | That edible item is eaten while this is the current objective. |
| `LearnedPower("power")` | Studying a manual for that Power succeeds while this is the current objective. |
| `CastPower("power")` | The player completes casting that Power while this is the current objective. |
| `Defeated(placements: ["key"], count: 2, window: FromQuestStart)` | Distinct named encounter placements defeated; `count` may be omitted to require every placement. |
| `Action(Name)` | A built-in gameplay action happens now. |
| `Predicate(Occurred(Name))` | That action has happened, now or earlier. |
| `SessionStart` | A new game begins. |

`Event`, `Action`, `Ate`, `LearnedPower`, and `CastPower` only count while the quest is waiting for them and are never remembered.
`Predicate(...)` wraps every check of quest state or history,
and accepts the same checks as world rules, including `Not`, `Any` and `All` groups.
A quest reads another objective's earned defeats with
`Predicate(Defeated(quest: "key", objective: "key"))`.
`SessionStart` is only valid in `starts_when`,
while `Crafted`, `Ate`, `LearnedPower`, `CastPower` and a `Defeated(placements: ...)` goal
are only valid as objective transitions.
Validation rejects `LearnedPower` and `CastPower` with `credit_early: true`.
To give credit for something done early, add a transition on the remembered form
(a `Predicate` directly holding `HasFact`, `LocationDiscovered`, `Remembered` or `Occurred`,
or a `Defeated` requirement whose window is `Always` or `FromQuestStart`)
with `credit_early: true`,
as the greeting quest does.
A `Not`, `Any` or `All` group does not qualify,
and neither does a failure transition or one with `credit: false`.
The same direct form is what `CanStartOnFact` and `ExpectsFact` in dialogue look for.

A `Defeated` requirement's `window` declares when defeats qualify:

- `Always` counts defeats whenever they happen,
  even before the quest starts;
  the inn hunt uses this, so clearing the cellar early still counts.
- `FromQuestStart` counts defeats once the quest is active,
  in any of its objectives, but never defeats from before the quest started;
  *Contain the Hushcaps* uses this.
- `CurrentObjective` counts only defeats while the objective is current,
  and re-entering the objective starts the count over.

Each requirement earns its own credit,
so two quests can credit the same defeat independently,
while defeating a renewed placement again still counts once per requirement
and an identical enemy at another placement never counts.
The journal shows a defeated counter for the active objective,
and validation rejects unknown or duplicate placements,
an empty list, and a `count` above the number of placements.

Discovery is durable player state owned by the location system,
not a journal action.
`LocationDiscovered("key")` reads it wherever a shared predicate works:
in quests, in dialogue, and in world rules.
Known locations reconcile when a save loads,
so a quest introduced after the discovery still settles from it,
exactly once and without repeating completion XP.
`Ate("key")` is fresh like `Crafted`:
the food system emits it only after eating that item succeeds
while the objective is current,
and restoring never replays a meal.
Validation rejects unknown locations,
unknown items, and items that cannot be eaten.

Dialogue milestones are facts as well.
`talked_to_nemi` and `spoke_to_auditor` record first conversations,
and readers choose the pending or recorded question they mean:
`ExpectsFact` while the conversation is still owed,
`HasFact` once it has happened.
Recording settles waiting quests in the same outcome,
and a restored checkpoint brings the fact back with the journal,
so timing does not change across the migration.

Dialogue topics and outcomes use `when` lists.
Quest state and history go inside `Predicate(...)`, as in quests;
the other conditions read the conversation and are written directly:

| Condition | Meaning |
| --- | --- |
| `CanStartOnFact(quest: "key", fact: "key")` | Recording the fact would start the quest now. |
| `ExpectsFact("key")` | An active quest is waiting for this fact. |
| `Predicate(QuestActive("key"))`, `Predicate(QuestCompleted("key"))`, `Predicate(HasFact("key"))` | Quest and fact state. |
| `Predicate(LocationDiscovered("key"))` | The player has discovered that location. |
| `Predicate(Defeated(quest: "key", objective: "key"))` | That objective's defeat requirement is satisfied. |
| `HasItem(item: "key", count: 3)`, `CanCarry(item: "key", count: 1)` | The backpack. |
| `UniqueItemIssued("key")` | That item's single copy has been issued to the player (see the initial-holder items below). |
| `GuardsHostile` | The guard alarm currently stands, read live rather than from the journal mirror. |
| `CanTrade` | The speaker's shop is open. |
| `Not(...)`, `Any([...])`, `All([...])` | Combinations. |

Prefer `CanStartOnFact` and `ExpectsFact` to restating a quest's state.
They follow the quest's prerequisites,
so a topic never offers a quest that cannot start.

A group made only of shared checks goes inside one `Predicate`,
while a mixed group uses the dialogue `Not`, `Any` and `All`:

```ron
when: [
    Predicate(All([QuestActive("greet_the_caravan"), Not(Remembered(Greeted("tovan")))])),
    Any([CanTrade, Predicate(HasFact("met_ilo"))]),
]
```

World rules take a bare predicate, because no speaker or backpack is involved:

```ron
(id: "auditor_door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen)
```

An inn bed refusal wraps the same bare predicate in `Some(...)`,
since its condition is optional:

```ron
(id: "quest_completed", when: Some(QuestCompleted("inn_infestation")), outcome: Available)
```

### The inn bed

The crossing inn bed is the one bed with authored refusals.
The hunt's briefing, acceptance and report are facts,
recorded by the innkeeper's topics.
Its refusal list lives in the dialogue catalog,
beside the notices it raises:

```ron
bed_refusals: [
    (id: "quest_completed", when: Some(QuestCompleted("inn_infestation")), outcome: Available),
    (id: "keeper_gone", when: Some(Any([QuestFailed("inn_infestation"), NpcDead("innkeeper")])), outcome: Refuse("inn_bed_keeper_gone")),
    (id: "available", outcome: Available),
]
```

Entries are tried in order and the first match wins.
Each entry has an `id`, an optional `when` shared predicate and an `outcome`.
`Refuse("<notice>")` shuts the bed with that notice.
Notice IDs are quoted keys, so a new notice needs only a `notices` entry in any dialogue module.
Validation rejects a refusal naming a notice that no module defines,
and a catalog missing a notice that Rust raises.
`Available` leaves both sleep choices open.
Omitting `when` makes an entry unconditional.
The last entry must be an unconditional `Available` fallback.
Validation rejects entries after an unconditional entry,
a list without that fallback,
and predicates naming unknown quests, facts, NPCs or defeat objectives,
such as a `Defeated` objective with no defeat requirement.
Completion is listed first,
so a cleared hunt stays cleared even after the keeper dies.
Keeper death is the shared `NpcDead("innkeeper")` predicate,
also usable in world rules and `Predicate(...)` conditions.
Refusing changes nothing:
sleeping, saving and showing the notice keep their existing owners,
and interacting with the bed rechecks the decision at use,
so a change since the prompt was offered is honored.
Limit changes to this bed;
other beds stay open unless a mechanic refuses them in Rust.

## Worked examples

Each of these is taken from, or a small variation on, a shipped catalog.

A **fresh greeting** advances only while the quest waits for it,
and **remembered history** credits one made earlier.
*Greet the Caravan* lists both on the same objective:

```ron
transitions: [
    (when: Event(Greeted("isera")), to: Objective("greet_vey")),
    (when: Predicate(Remembered(Greeted("isera"))), to: Objective("greet_vey"), credit_early: true),
]
```

A **fact-based start** pairs a quest's `starts_when` with a topic that records the fact:

```ron
// quest
starts_when: [Predicate(HasFact("accepted_waystone_repair"))],
// topic
when: [CanStartOnFact(quest: "waystone_repair", fact: "accepted_waystone_repair")],
```

An **earned defeat goal** names placements,
and a **read of it** names the quest and objective that earn the credit:

```ron
// quest objective
(when: Defeated(placements: ["cave_first_west_hushcap", "cave_first_east_hushcap"], window: FromQuestStart), to: Objective("report_hushcaps"), credit_early: true)
// conversation
when: [Predicate(Defeated(quest: "contain_the_hushcaps", objective: "defeat_hushcaps"))],
```

The read never earns credit of its own,
so it stays false until the owning requirement is satisfied.

**Mixed dialogue eligibility** combines journal checks with checks of the conversation:

```ron
when: [
    Predicate(Not(HasFact("mentioned_ilos_lantern"))),
    HasItem(item: "ilos_lantern", count: 1),
]
```

A **direct world predicate** has no `Predicate` wrapper:

```ron
(id: "ilo_rounds_after_waystone_repair", when: QuestCompleted("waystone_repair"), applies: NpcRoute(npc: "ilo", route: "ilo_waystone_rounds"))
```

## When progress happens

**History and fresh triggers.**
`Record(Name)` and `Emit(Greeted("npc"))` add to history and then fire the matching fresh trigger,
`Action(Name)` or `Event(...)`, for quests waiting on it at that moment.
A quest that starts or reaches that objective later can read the history
through `Predicate(Occurred(...))` or `Predicate(Remembered(...))`,
but the fresh trigger is never replayed.

**Early credit.**
A `credit_early: true` transition whose history already holds
marks a later objective done before it becomes current.
The quest still walks its objectives in order,
and completion XP is paid once, when the quest completes.

**Effect ordering.**
The outcome is chosen, and every item move checked, before any effect applies.
The effects then apply in authored order,
and each recorded action, event or fact settles quests before the next effect runs.
A quest that starts and completes within one outcome announces only its completion.

**Restoring a checkpoint.**
The saved journal is rebuilt, not replayed:
no fresh trigger fires, no effect runs, no XP is paid and no banner is queued.
Guard hostility, NPC deaths, discovered Locations and `Always`-window defeats
are reconciled from the world's surviving records,
and world rules reapply from the restored journal.

## Effects

An outcome's `effects` apply in order and all together, or not at all.

| Effect | Result |
| --- | --- |
| `RecordFact("key")` | Remember the fact and advance waiting quests. |
| `Emit(Greeted("npc"))` | Count as greeting them. |
| `SellItem(item: "key", count: 3)` | Take the items and pay for them. |
| `TakeItem`, `GiveItem`, `EnsureItem` | Move items without payment. |
| `TransferUniqueItem(item: "key")` | Transfer that item's single copy from the speaker, recording its one-time issuance (see below). |
| `UnlockShop("key")` | Open the shop for trade. |
| `LearnRecipe("key")` | Teach a recipe. |
| `RaiseAlarm("group_id")` | Raise the registered defending group's alarm. |

Dialogue speaker profiles normally match an NPC ID in `data/npcs/catalog.npc.ron`,
but a consequential non-aggro Clan encounter may also declare `speaker: Some("id")` in `data/world/catalog.placement.ron`
to supply a confrontation speaker profile without adding a civilian NPC entry.

Facts and greetings are reusable events:
any number of quests, topics and world rules can read one,
and recording a fact again changes nothing.

A shop sells nothing until an outcome unlocks it.
Give its owner a topic with `reply: Trade`,
which is offered only once the shop is open.

### Unique items with an initial holder

An item that exists exactly once can name its starting holder in the item catalog:

```ron
(
    id: "cellar_key",
    initial_holder: Some("innkeeper"),
    kind: QuestItem,
),
```

The holder's NPC entry must carry exactly one copy,
no other NPC may carry it,
and the item must be a quest item.
The holder must also spawn as a stationed speaker,
the path that attaches corpse custody:
Nemi's separate keeper spawn,
the caravan villagers' convoy spawn,
and the guards' encounter posts cannot hold one,
and validation rejects them as holders.
Validation rejects a missing or uncatalogued holder,
a missing or doubled copy,
and a copy carried by anyone else.
A second such key needs only its item entry and that inventory stack;
no Rust names it.

Gameplay transfers the single copy to the player exactly once,
atomically from whoever currently holds it:
the holder's bag through a dialogue `TransferUniqueItem` effect,
the holder's corpse stacks through looting,
or either through the console's `give`.
Every path runs the same checks:
the item is uniquely transferable,
its copy has not been issued yet,
the current holder actually holds it,
and the backpack can carry it.
A failed transfer, including a full backpack,
changes neither inventory, the issuance record, nor quest state,
so making room and retrying succeeds once.
Dialogue authors guard the effect with `CanCarry`
and branch on `HasItem` for a player who already holds the issued copy.

Issuance is recorded in the journal separately from holding the item:
before issuance the copy sits with the holder (or the holder's corpse),
afterwards with the player,
and checkpoints keep exactly one copy accounted for.
A checkpoint that records a carried-but-unissued copy,
an issued copy left on a corpse or the ground,
or two copies anywhere is rejected before live state is replaced.

The unique quest items (the beacon core, the cellar key and Ilo's lantern)
and every item with an initial holder
also cannot be duplicated into a bag, dropped, sold or left as loose pickups:
they have no trade value, so no shop or `SellItem` outcome can take them,
and the backpack offers no drop move for them.
Recipes likewise cannot mint or consume them:
validation rejects a unique quest item as a recipe output
and a transferable item as an ingredient,
which keeps consumption policy separate from uniqueness custody.
No destroy action exists for bag items,
and a quest item is not a consumable, so there is no way to spend or destroy one.
Chest storage is still carrying:
custody counts the backpack and every chest together,
so a stored copy is accounted for exactly once,
but a door that needs a particular key reads only the backpack,
so a stored key opens nothing until it is retrieved,
while a carried key opens it
even when the quest behind it was never accepted or has failed.

## Changing a single catalog

1. Edit the RON file, or add a module and list it in that catalog's manifest.
2. Run the validator. It reads `data/` at run time,
   so a RON change needs no rebuild.
3. Fix the first error it reports and run it again until it passes.
4. Play the path you changed, or cover it with a test.

## Validation

```sh
cargo run --locked -p plutonian-validate
```

It loads every catalog the way the game does
and prints one `Validated <path>` line per catalog
only after every catalog and cross-reference has passed.
It builds without the game, so it needs no graphics or audio libraries.

To check a copy of the data without touching the shipped files,
point it at another data root:

```sh
cp -r data /tmp/my-data
cargo run --locked -p plutonian-validate -- --data-root /tmp/my-data
```

The root holds the whole layout in [File layout](#file-layout), not only the files you changed.

### Diagnostics

A failure prints no `Validated` lines at all:
the first error goes to stderr and the exit code is nonzero.
Later faults stay hidden until that one is fixed.
A line starting `warning:` does not fail the run.

An error starts with the file it belongs to, relative to the data root,
and names the entry and field.
For a split catalog that is the module that wrote the definition,
not the manifest.
A listed module that cannot be read is reported by its full path,
with the manifest that lists it.

### A worked reference check

The `greet_the_caravan` quest starts when a fact is recorded.
In a copied data root, change that reference in `quests/caravan.quest.ron`
to a fact that does not exist:

```ron
starts_when: [Predicate(HasFact("no_such_fact"))],
```

Validating that root fails with:

```text
quests/caravan.quest.ron: Quest greet_the_caravan field starts_when: HasFact: Unknown fact no_such_fact
```

Read it left to right: open `quests/caravan.quest.ron`,
find the quest `greet_the_caravan`, then its `starts_when` condition.
Either correct the key or declare the fact in a module listed by `facts/catalog.fact.ron`.

### What it cannot tell you

These checks are static.
They cannot tell whether the player can reach a speaker or finish a quest,
whether a route stop is walkable,
or whether a position has ground beneath it.
Models and rigs are checked separately by `cargo run --locked -p plutonian-assets`.
So play the path you added,
or cover it with a test like `data_only_merchant_quest_and_world_change_lifecycle`
in [the merchant tests](../../crates/plutonian-game/src/save/tests/merchants.rs),
which adds a placed merchant, a quest and a door condition from data,
then restores a save.

## Maintaining the validation pipeline

This section is for changing the rules in Rust, not for authoring content.

[`validation.rs`](../../crates/plutonian-content/src/validation.rs) owns every cross-catalog rule.
Rules are grouped into stages, and each stage's inputs name the catalogs it reads.

| Stage | Owns the rules of |
| --- | --- |
| `Common` | Areas, items, shops, enemies, placements, NPCs, powers, recipes, locations, backgrounds |
| `Skills` | The skill graph and the recipe and inspect requirements on it |
| `Statuses` | Statuses, against powers and items |
| `Story` | Quest references to other catalogs |
| `Dialogue` | Dialogue references |
| `WorldRules` | World rule references |

`CatalogSelection` is the set of stages a caller runs:

| Profile | Stages | Used by |
| --- | --- | --- |
| `ALL` | Every stage | `plutonian-validate` |
| `SAVE` | `Common`, `Skills` | What a checkpoint restore needs; only tests load it today |
| `SIM` | `Common`, `Story` | `plutonian-sim` |
| `FIXTURE` | `Common`, `Skills`, `Story` | `plutonian-save` creating a save from a JSON fixture |

The game loads its catalogs as Bevy assets
and calls the same stages through `validate_catalogs`, `validate_story_catalogs` and `validate_session_catalogs`.
Checks local to one assembled split catalog run during composition instead.

`plutonian-content` has a `bevy` feature that only adds derives,
`Asset`, `TypePath`, `Resource` and `Component` where applicable.
The game enables it.
Parsing and diagnostics never depend on it,
so no rule may be written behind that feature.

### Adding a rule

A new rule over catalogs a stage already reads needs no new wiring.
Call it once from that stage in
[`validation.rs`](../../crates/plutonian-content/src/validation.rs),
after the rules it relies on, since the first failure is the one reported.
Wrap a single-file rule in `owned_by::<T>`,
where `T` is the catalog the author has to edit,
even when the check is a method on another catalog's type.
The rule's message names the record, field and bad value, not the file:
`owned_by` adds the path.
A split catalog's rule names the defining module itself and takes no wrapper.
A rule that needs another catalog adds it to the stage's borrowed inputs.

### Adding a shared leaf

A shared leaf is a question about quest state or history,
usable in quests, dialogue, world rules and the inn bed.

1. Add the variant to `QuestPredicate` in
   [`quest_predicate.rs`](../../crates/plutonian-content/src/quest_predicate.rs)
   and check its references there.
   This is the one place a shared question is validated.
   If it reads durable history, add it to `is_history_leaf`.
2. Answer it in `holds` in
   [`quest/predicate.rs`](../../crates/plutonian-game/src/quest/predicate.rs),
   the one place it is evaluated.
3. If the journal does not hold the answer yet,
   the owner of the new ECS input writes it to the journal
   from [`quest/reactions.rs`](../../crates/plutonian-game/src/quest/reactions.rs),
   and [`persistence.rs`](../../crates/plutonian-game/src/quest/journal/persistence.rs)
   saves or reconciles it.

### Adding a live guard

A live guard asks about something the journal does not own,
such as the backpack or the guard alarm,
and is available to dialogue only.

1. Add the variant to `DialogueCondition` in
   [`dialogue_rules.rs`](../../crates/plutonian-content/src/dialogue_rules.rs)
   and validate its references there.
2. Answer it in `holds` in
   [`dialogue/rules.rs`](../../crates/plutonian-game/src/dialogue/rules.rs).
3. Pass any new input through `DialogueContextRef` and `DialogueContextMut` in
   [`dialogue/dialogue.rs`](../../crates/plutonian-game/src/dialogue/dialogue.rs),
   whose systems own the ECS reads.

### Adding a catalog

Follow `Locations`, a single-file catalog that every profile reads.

1. Define the type in [`locations.rs`](../../crates/plutonian-content/src/locations.rs).
   Implement `Catalog` with its `data://` `PATH` and its `EXTENSION`,
   derive `Deserialize`, gate `Asset`, `TypePath` and `Resource` behind the `bevy` feature,
   and export it from [`lib.rs`](../../crates/plutonian-content/src/lib.rs).
2. In [`validation.rs`](../../crates/plutonian-content/src/validation.rs),
   add a `CatalogKey` and an entry in `CATALOGS`, raising `CATALOG_COUNT`.
   The entry names the stage that brings the catalog in,
   and its position is its place in the validator's report.
3. In [`loading.rs`](../../crates/plutonian-content/src/loading.rs),
   add a field to `LoadedCatalogs` and read it with `read_catalog`,
   in the same position as in `CATALOGS`.
4. Back in `validation.rs`, add the borrowed input to the stage
   (`CommonCatalogs`), supply it from `validate_selected`,
   and add it to `ValidationCatalogs` so `validate_catalogs` can pass it on.
   Register each of its rules once, as [above](#adding-a-rule).
5. In the game's [`content.rs`](../../crates/plutonian-game/src/content/content.rs),
   call `register` in `ContentPlugin`, add the handle to `CatalogHandles`
   and request it in `request_catalogs`.
   Add its assets to `CatalogAssets`,
   then add it to `prepare_catalogs` in the failed-load list,
   the readiness check, the validation inputs and the `insert_resource` publication.

A catalog outside the `Common` stage is optional in `LoadedCatalogs`:
read it only when `selection.selects(CatalogKey::...)`, as `Skills` is.

A split catalog implements `ModularCatalog` instead,
with a `PATH` relative to the data root.
It is composed rather than read whole,
and the game registers it with `register_modular`.

A session catalog, such as dialogue or world rules,
is validated by `validate_session_catalogs`
and requested and checked in [`loading.rs`](../../crates/plutonian-game/src/loading.rs),
not during boot.

Then check two things in
[`validation_tests.rs`](../../crates/plutonian-content/src/validation_tests.rs):
that each `CatalogSelection` reads the catalog only if it runs its stage,
and that a broken record reports the one file the author has to edit.

### Keeping it engine-free

`plutonian-content` and `plutonian-validate` should not depend on the game or engine crates,
so authoring stays quick to build and needs no desktop libraries.
CI does not check this, so watch for it when reviewing changes to either `Cargo.toml`.
To test the two crates on their own:

```sh
cargo test --locked -p plutonian-content
cargo test --locked -p plutonian-validate
```
