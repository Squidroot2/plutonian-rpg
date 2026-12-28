# Authoring content

This guide adds a character with a shop, a quest, an encounter
and a lasting change to the world, using catalog files alone.
[Content authoring](../design/content-authoring.md) explains why the catalogs work this way.
[What still needs Rust](content_inventory.md) lists the mechanics that authors cannot yet reach.

## File layout

Every catalog is [RON](https://github.com/ron-rs/ron) under `data/`.

| Content | File | Split into modules |
| --- | --- | --- |
| People, loadouts, hit reactions | `data/npcs/catalog.npc.ron` | No |
| Shops | `data/shops/catalog.shop.ron` | No |
| Conversations and notices | `data/dialogue/catalog.dialogue.ron` | Yes |
| Quests | `data/quests/catalog.quest.ron` | Yes |
| Facts | `data/facts/catalog.fact.ron` | Yes |
| NPC, encounter and pickup placements | `data/world/catalog.placement.ron` | No |
| World rules | `data/world/catalog.world.ron` | Yes |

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

## Keys

A key is 1–48 lowercase ASCII letters, digits or underscores, starting with a letter.
Each kind of content has its own namespace,
so an NPC and their shop can both be `brisa`.
Objective keys are local to their quest,
topic keys to their speaker
and outcome keys to their topic.

Saves refer to content by key.
Renaming a title or moving a definition to another module is safe.
Changing a key retires the old identity, so update every reference with it
and never reuse a retired key.
Name a fact for what happened, such as `accepted_brisa_stores`.

## Order

Modules compose in the order the manifest lists them,
and entries keep their order within a file.
The journal lists quests in that order.

A topic's `Outcomes` are tried from the top and the first match wins,
so put the unconditional fallback last.
Validation rejects anything listed after it.

A speaker's profile is one definition:
all of their topics stay in one module.

## Walkthrough: Brisa

[`content_example/`](content_example/) adds Brisa, who buys three Scrap,
opens a shop and asks the player to check back.
Each step below says where one example file goes.
A test performs the same steps on a copy of the shipped data and plays the result:

```sh
cargo test --locked -p plutonian-rpg --lib authoring_example
```

### 1. The person, the shop and the facts

Add the entry in [`npc.ron`](content_example/npc.ron) to the NPC catalog.
`shop` names her shop, which only a civilian can own, one owner per shop.
The [NPC hit behaviors](../design/content-authoring.md#hit-behaviors-in-the-npc-catalog)
explain `flight`, `interrupt_dialogue`, `protection` and `hit_quest_action`.

Add [`shop.ron`](content_example/shop.ron) to the shop catalog.
Every stock item needs a trade value.

Add [`fact.ron`](content_example/fact.ron) to the fact catalog.
A fact is something the journal can remember:
a choice made, a sale completed, a report given.
Facts must be declared before anything records or reads them.

### 2. The place and the encounter

Add [`npc_placement.ron`](content_example/npc_placement.ron) as `npc_placements`
and [`encounter.ron`](content_example/encounter.ron) to `encounters`,
both in the placement catalog.
The encounter is another instance of an existing enemy archetype with its own stable key.
See [Placing content in the world](world-placements.md)
for who can be placed this way and how to check the position.

### 3. The quest

Copy [`brisa.quest.ron`](content_example/brisa.quest.ron) into `data/quests/`
and list it in the manifest.

- `depends_on` names people the quest cannot do without;
  their death hides an unstarted quest and fails an active one.
- `outpost_only: true` keeps the quest out of layouts other than the campaign.
- `requires_beacon: true` holds it until the beacon is lit.
- `starts_when` starts the quest when any listed condition holds.
- Each transition advances to another objective, completes the quest or fails it with a reason.
  Completion awards `completion_xp` once.
- `carry_goal` shows a backpack counter in the journal.
  It does not advance anything; a transition does.

### 4. The conversation

Copy [`brisa.dialogue.ron`](content_example/brisa.dialogue.ron) into `data/dialogue/`
and list it in the manifest.
The catalog needs no entry for greetings:
a topic is offered while every condition in its `when` holds.

### 5. A change in the world

Merge the condition in [`world.ron`](content_example/world.ron)
into the rule of the same ID in the world rule catalog.
One rule owns each thing it changes,
so validation rejects a second rule for the auditor-room door;
combine conditions with `Any` or `All` instead.

## Cross-references and conditions

A reference names another catalog's key,
and validation checks the kind as well as the spelling.

Quests advance on:

| Condition | Meaning |
| --- | --- |
| `HasFact("key")` | The fact is recorded, now or earlier. |
| `QuestCompleted("key")`, `QuestFailed("key")` | Another quest ended that way. |
| `Event(Greeted("npc"))` | The player greets them now. |
| `Remembered(Greeted("npc"))` | The player has greeted them before. |
| `Crafted(item: "key", quantity: 3)` | Items crafted while this is the current objective. |
| `Action(Name)`, `Occurred(Name)` | A built-in gameplay action, now or earlier. |
| `SessionStart` | A new game begins. |

`Event` and `Action` only count while the quest is waiting for them.
To give credit for something done early, add a transition on the remembered form
(`HasFact`, `Remembered` or `Occurred`) with `credit_early: true`,
as the greeting quest does.

Dialogue topics and outcomes use `when` lists:

| Condition | Meaning |
| --- | --- |
| `CanStartOnFact(quest: "key", fact: "key")` | Recording the fact would start the quest now. |
| `ExpectsFact("key")` | An active quest is waiting for this fact. |
| `QuestActive("key")`, `QuestComplete("key")`, `HasFact("key")` | Quest and fact state. |
| `HasItem(item: "key", count: 3)`, `CanCarry(item: "key", count: 1)` | The backpack. |
| `CanTrade` | The speaker's shop is open. |
| `Not(...)`, `Any([...])`, `All([...])` | Combinations. |

Prefer `CanStartOnFact` and `ExpectsFact` to restating a quest's state.
They follow the quest's prerequisites,
so a topic never offers a quest that cannot start.

World rules use the quest and history conditions,
not the dialogue ones, because no speaker or backpack is involved.

## Effects

An outcome's `effects` apply in order and all together, or not at all.

| Effect | Result |
| --- | --- |
| `RecordFact("key")` | Remember the fact and advance waiting quests. |
| `Emit(Greeted("npc"))` | Count as greeting them. |
| `SellItem(item: "key", count: 3)` | Take the items and pay for them. |
| `TakeItem`, `GiveItem`, `EnsureItem` | Move items without payment. |
| `UnlockShop("key")` | Open the shop for trade. |
| `LearnRecipe("key")` | Teach a recipe. |

Facts and greetings are reusable events:
any number of quests, topics and world rules can read one,
and recording a fact again changes nothing.

A shop sells nothing until an outcome unlocks it.
Give its owner a topic with `reply: Trade`,
which is offered only once the shop is open.

## Validation

```sh
cargo run --locked -p plutonian-validate
```

It loads every catalog the way the game does
and names the file, entry and field of a broken reference.
It cannot tell whether the player can reach a speaker or finish a quest,
so play the path you added,
or cover it with a test like
[the walkthrough's](../../src/headless/authoring_example.rs).
