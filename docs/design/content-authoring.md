# Authoring gameplay content

Authors should be able to give a new character a shop, a quest and a patrol
by combining mechanics the game already understands.
Rust defines what a sale means, how a quest advances and how a character follows a route.
The catalogs choose who sells what, which choices advance the story and when the patrol begins.

This design guides the incremental conversion of the existing RON catalogs.
The examples describe gameplay decisions.
For syntax supported today, follow the [authoring guide](../contributing/content_authoring.md).
The caravan families are the first story whose choices and progress are declared facts:
see their [quests](../../data/quests/caravan.quest.ron)
and [conversations](../../data/dialogue/caravan.dialogue.ron).
The [inventory](../contributing/content_inventory.md) tracks what remains in code.

## Adding a quest giver and an encounter

Suppose a new quartermaster asks the player to clear a roach nest.

1. Give the quartermaster an NPC key, a speaker profile, a loadout and a world placement.
   Select existing civilian reactions and attach a shop if the character trades.
   A shop has its own identity so another shopkeeper can stock the same items without sharing sales or unlocks.
2. Place an existing roach archetype at the nest.
   Give this encounter a stable placement key and choose its [renewal policy](respawning.md).
   The objective refers to this encounter so defeating an identical roach elsewhere cannot count.
3. Define the quest, its dependency on the quartermaster and the dialogue choices for accepting and reporting it.
   If clearing the nest first should count, allow remembered defeat of that placement to satisfy the objective.
   If the player must hunt after acceptance, require a fresh defeat and ensure another opportunity exists.
4. Make the report available after the objective is satisfied.
   Have the successful exchange unlock the shop and record the report.
   The journal awards completion XP once.
   If the quartermaster should begin making rounds, bind an existing route to quest completion while the NPC lives.

A new route through existing terrain is content.
A new way of moving, such as burrowing through that terrain, needs a Rust mechanic
with collision, interruption and restoration rules before authors can select it.
Equipment slots and attack modes with distinct execution rules remain closed mechanical choices.
NPCs, notices, shops and individual story milestones can grow without extending those choices.

## Typed identifiers

NPCs and quests were the first families converted.
`NpcId` and `QuestId` wrap the stable key,
and the catalog decides which keys exist.
Rust names constants only for the people and quests its mechanics single out,
and catalog validation requires each of them.
Areas and notices follow the same pattern:
`AreaId` and `NoticeId` wrap their keys,
with constants only for Areas a mechanic singles out
and notices a mechanic raises or gates.
A readable site instead carries a plain key scoped to its Area.

An NPC entry states the facts a mechanic reads about them:
`name`, `area` (Nivalis Basin unless stated) and `role`.
A `civilian` persists in checkpoints as an NPC record.
Every `guard` holds exactly one guard post in Nivalis Basin,
persists as that encounter
and needs a melee weapon.
Creating a person in the catalog does not place them;
placement comes from `npc_placements` in `data/world/catalog.placement.ron` for civilian (and merchant) NPCs,
from guard posts for guards,
or from the dedicated mechanic that spawns them.

### Hit behaviors in the NPC catalog

A confirmed player hit can do four independent things to an NPC.
The catalog entry chooses each one,
and spawn assembles the chosen components from that entry alone.
Dynamic state stays in gameplay:
captured home, flee mood and alarm records are saved state,
never catalog fields.

- `flight` picks the flee profile:
  `civilian` flees, returns home and talks again;
  `refusing` follows the same flight and return,
  then refuses dialogue.
  Every fleeing actor's origin is at its feet,
  so flight needs no per-person ground configuration.
  Omitting the field gives a civilian the civilian profile and a guard none,
  so a new person loads with no flight field at all.
  An explicit `none` on a civilian fails validation,
  as does either fleeing profile on a guard, who holds their post instead,
  naming the NPC and the `flight` field.
- `interrupt_dialogue: true` closes the actor's open conversation on hit.
  It defaults to false.
- `protection: Some("<group>")` makes a hit provoke the named defending group.
  The key names a registered group,
  today the nivalis outpost and the Clan camps in `crates/plutonian-game/src/clan.rs`;
  spawn resolves it to that group's faction and alarm lifetime,
  while validation rejects unknown keys,
  naming the NPC and the `protection` field.
  It defaults to no protection.
- `hit_quest_action: Some(attacked_nemi)` records that quest fact on hit.
  The supported actions are a closed set in code,
  so a new hit-triggered journal effect lands as a mechanic first,
  and authoring can never record arbitrary journal facts.
  It defaults to none.

Combinations reuse freely where validation allows them:
Nemi combines refusing flight, interruption, outpost protection and quest credit;
a guard combines outpost protection with no flight, interruption or credit;
an ordinary civilian flees and interrupts with neither protection nor credit.
Caravan villagers assemble the same components when the convoy parks,
not while riding,
and restored actors are ensured the same components around their saved state,
across spawn, Area return and checkpoint restore.
Character-specific greetings stay in code.

To convert another family:

1. Declare its ID with the `catalog_id!` macro from
   [id.rs](../../crates/plutonian-content/src/id.rs).
2. Type the catalog's `id` field and every field that refers to it.
3. Check each cross-catalog reference in `validate_references`,
   naming the referring record and field.
4. Keep saved keys as strings,
   and resolve them against the catalog before replacing the live session.
5. Replace Rust lists of members with catalog fields or iteration,
   keeping constants only for story hooks.
6. Test that reversing the catalog changes no lookup.

## Area definitions

Each [Area](area-residency.md) has one definition in a RON catalog.
The facts that make one Area different from another are choices rather than mechanics,
and the game, validator and asset checks all need to read the same ones.
A Rust table would keep those choices in code and require a rebuild to adjust them.

An Area has a stable key and a typed ID, following the [NPC and quest pattern](#typed-identifiers).
The catalog decides which Areas exist.
Rust names constants only for Areas that a particular mechanic singles out.
Checkpoints and per-Area state use the key, never a position in a list.

A definition holds:

- its key, fallback HUD label, and whether it is outdoor or interior;
- for an interior, the Area that holds its main entrance;
- the world origin for its visual and collision scenes, including any backdrop;
- the lighting profile it uses by default, plus authored point lights;
- checkpoint beds and crafting stations at local fixture coordinates;
- readable notice sites at local fixture coordinates;
- whether it has a map sheet, which an outdoor Area always does.

A transition is one record in the same catalog that names both of its ends.
Each end gives the Area the player stands in, the mouth there,
and the landing probe and arrival heading in the other end's Area.
Its local fixture coordinates are resolved against the owning Area's origin.
Every mouth is a generic `PortalMouth` fixture described by its record;
appearance is independent of permission,
and what a gate requires is decided in Rust.
Writing both ends together means a border cannot lead out without leading back.

Authoring and simulation deliberately use different frames.
Outdoor Areas share one world frame for borders, compass and map,
so a neighbor stands where the terrain would run on to.
Within that shared world, each Area's content is authored in metres
local to that Area's origin, outdoors exactly as indoors,
and resolved against the origin once at the world boundary —
when it spawns, is discovered, labels a Region, or builds navigation.
Authors never pre-add an origin,
so moving one Area's origin moves its terrain and content together
while its neighbors' authored coordinates stay put.
A transition landing is the deliberate exception that proves the ownership:
it is authored in the destination Area, because it is a probe
for ground there, not a fixture at the mouth.
The contributor guides carry the worked example and its ownership rules.

Other catalogs keep their own content and refer to an Area by key:
Locations, Landmarks and Regions, placements, and NPC homes.
Quiet-day renewal applies to every Area, so a definition does not mention it.

Shared code builds and owns the catalog's terrain, beds, stations, point lights,
readable notice sites, portal mouths, and sky for each Area instance.
Rust keeps behavior: how a transfer works, what a lighting profile looks like
and how it blends at a doorway, locked entrances, moving fixtures, and encounters
with their own logic.
A definition selects one of these by name and never describes its steps.
An ordinary readable notice is a shared fixture:
the Area record places the site and names its prompt and anchor,
the dialogue catalog owns the reusable text,
and reading it changes no durable state,
so loading, re-entry and rebuilds all restore the same offer.
Add an Area-specific observer only for behavior that does not fit a shared fixture,
such as a stateful world prop,
or a read whose availability or effect is bespoke.
The Relay survey log is that case:
its text stays in dialogue data,
while the Relay mechanic offers it only once its gate opens
and records that the log was read.
The [Area guide](../contributing/adding-an-area.md) includes a data-only outdoor example,
and [adding a readable notice](../contributing/content_authoring.md#adding-a-readable-notice)
gives the readable worked example.

Validation rejects a missing or unknown fact and names the Area and the field.
It also rejects an outdoor Area with no transition
and an interior whose entrance chain never reaches an outdoor Area.
Asset checks confirm that each landing has ground beneath it and room to stand.

## Identity survives editing

The reference field determines the namespace.
For example, the NPC and shop keys can both read `tovan`.
A shop reference resolves only against shops, even when a matching character exists.
Use the spelling rules of [ContentId](../../crates/plutonian-content/src/id.rs)
and domain types following the [ItemKind](../../crates/plutonian-content/src/items.rs) pattern.
Authors write the key in RON.
A reference that can target several kinds must also name its kind.

NPCs, shops, items, quests, facts, notices, speaker profiles and encounter definitions
each have a catalog-wide namespace.
Objectives belong to a quest, topics to a profile and outcomes to a topic.
References outside a local scope carry the enclosing keys.
A placed occurrence has its own stable key within its placement kind across Areas.
An encounter definition can therefore supply many placements with independent histories.
Moving a placement across a [Region](locations.md) preserves its identity.

A readable site is the scoped exception:
its key is unique only within its owning Area,
so its full identity is the Area together with the site key,
and the same site key in another Area is a different site.
The notice it shows resolves separately, catalog-wide in dialogue,
and one notice text can serve many sites.
Rust names a `NoticeId` constant only for a notice a mechanic itself raises or gates;
an ordinary readable's text needs no constant.

A unique Rust story hook can name the few typed keys it needs alongside the mechanic.
Declare those dependencies for the same validation as authored references,
including the expected kind and any required capability.
A missing dependency names the hook in the error.
The catalog remains the source of membership.
A new user of an existing mechanic needs no entry in a Rust list of known characters.

Changing display names, source paths or list positions preserves identity.
Changing list positions can still change which eligible option wins.
Keep the key when renaming a character in the story.
Changing the key retires the old identity and creates a new one.
Update all authored references and hook dependencies together,
and never recycle a retired key for unrelated content.

[Checkpoints](saves.md) identify content by stable keys in their domain,
including the owner of a local key and the subject of a remembered event.
Catalog offsets, enum positions, runtime entities and streaming coordinates cannot identify authored content in a save.
Resolve required references before replacing the live session.
If a required quest, objective, item, NPC or fact is missing,
reject the checkpoint with the unresolved kind and key and leave the live session intact.
Discard an obsolete record only where the owning save rules explicitly allow it,
such as disposable encounter records excluded by renewal.
Never infer a replacement from a matching label or nearby position.

## One catalog view for the game and tools

Each catalog declares its ordered source files.
Compose them in that order, preserving sequence order within each file.
Filesystem enumeration and asynchronous completion order have no influence.
Keep each definition whole.
A duplicate key in the same scope is an error even when both definitions agree.
Moving a definition between files must preserve its position wherever order affects play.

Quest and dialogue catalogs can be split today.
Their entry files, [`catalog.quest.ron`](../../data/quests/catalog.quest.ron)
and [`catalog.dialogue.ron`](../../data/dialogue/catalog.dialogue.ron),
either hold the whole catalog or list its modules in composition order:

```ron
Modules([
    "campaign.quest.ron",
    "caravan.quest.ron",
    "frontier.quest.ron",
    "waystone_road.quest.ron",
])
```

Each module sits in the entry's folder and has the same shape as a whole catalog.
A quest module is a list of quests.
A dialogue module holds `profiles`, `notices` or both.
A module cannot list further modules,
and a file beside the entry that it does not list is ignored.
A speaker's profile is one definition, so all of its topics stay in one module.

For first-match lists such as dialogue outcomes and [Region labels](locations.md),
the earlier eligible entry wins, including intentional overlap.
Keep the unconditional dialogue fallback last.
Reject unreachable entries after a fallback.
For unordered rules that could assign different routes to the same actor,
require a single ordered choice or mutually exclusive cases.
Reject ambiguous writers instead of relying on system execution order.

The game and [offline validator](../../crates/plutonian-validate/src/main.rs) use the same composition and validation rules.
[`plutonian-content`](../../crates/plutonian-content/src/validation.rs) owns them,
so the validator builds without the game or its engine.
Tools selecting only part of the data must include the dependencies needed to resolve it.
Collect definitions before checking references so forward references work.
Check kinds, ownership, capabilities, condition contexts and effect guards before publishing the catalog.
Reject missing sources, dangling references and impossible effects.
Within each quest, check for disconnected objectives and paths with no legal exit.
Account for early credit, failure outcomes and branches that require a fresh event.
A dynamic trigger alone warrants no warning.

Content authors are responsible for making progression work across systems.
For example, the validator checks that a quest names an existing speaker.
The author checks that the player can meet that speaker before the quest requires their help.
Use playtesting and focused gameplay tests for important paths
so those checks exercise the actual dialogue, spawning and quest rules.

Identify the source path, owning key, field and offending value in diagnostics.
Include a source location when available and both definitions for conflicts.
For example, a missing nest target should identify the quest file, quest, objective,
defeat condition and unknown placement key.
A failed load never exposes a partially assembled catalog.

## Who changes the world?

### Events and facts

The gameplay system that confirms an action emits the event.
Only a successful defeat or a chosen greeting can produce its respective event.
The [journal](quests.md) processes fresh events for the current action
and retains declared history for later checks.
A remembered fact can also describe a conversation milestone such as having heard a briefing.
Declaring a fact makes its meaning and valid references explicit.
Recording it again leaves it true without replaying the original event.

Defeating named encounters follows the same split.
The encounter record owns whether the placement currently lives,
renews, or restores as a corpse;
the journal owns the credit each authored requirement has earned,
keyed by the placement's stable key.
A requirement declares its window:
defeats always count, defeats since the quest started count,
or only defeats during the current objective count.
Restoring reconciles the always-counted history from the surviving
encounter records,
without retroactively crediting earlier windows.

Recording an event can therefore populate history
for a quest that will only read it later,
while the fresh trigger it fired is never replayed.

In the caravan quest, each greeting has the same meaning with a different NPC key.
Greeting Orla before Vey can leave the current objective unchanged.
When the player catches up, the journal checks remembered greetings and credits Orla without another conversation.
Tovan's greeting can also start his mycelium quest.
Settle all eligible quests from the successful choice before presenting the next options.
Restoring history never emits fresh greetings or awards completion XP again.

### Read-only conditions and one-shot effects

[Dialogue](dialogue.md), quests and world rules share predicates for facts and quest state.
Each context supplies only the information it owns.
A speaker's trading availability belongs in a conversation,
while a fresh defeat belongs in event handling.
Reject a condition that needs unavailable context.
Opening a topic list, evaluating a condition or previewing a sale cannot mutate gameplay state.

On selection, check current eligibility again and choose the first matching outcome before applying any effects.
The exchange must succeed as a whole.
Check the cumulative changes in authored order, including capacity after earlier transfers.
Inventory, [trade](shops.md), recipe and journal owners commit their own changes together.
If the selection is stale or a precondition fails, leave all state unchanged,
refresh the available choices and withhold the success reply.
Reject invalid effect definitions during validation even if the branch is rarely taken.

For Tovan, the greeting and the sale are separate choices.
The sale takes the mycelium, pays the Charm-adjusted price, unlocks Tovan's shop and records the handoff.
If the player lacks the goods, none of those changes happen.
Once the journal advances past the handoff, the topic is no longer offered.
Ordinary repeatable purchases still require a new successful transaction each time.

### Ongoing world state

A world rule describes what should be true now.
The owner of the affected behavior reconciles it when its inputs change
and when the actor or fixture is [reconstructed](area-residency.md).
It leaves an already correct behavior alone.

Ilo's [rounds](waystone-road.md) require a living Ilo and a completed repair quest.
Lighting the last waystone can satisfy an objective before the report completes the quest.
Starting the patrol on the lighting event would start it too soon
and miss a later reconstruction when that event no longer fires.
The route owner starts the patrol once eligible, preserves progress on repeated checks
and stops it on death.
Loading an earlier checkpoint restores the earlier eligibility without undoing or replaying a transaction by hand.

The shipped rules live in [`catalog.world.ron`](../../data/world/catalog.world.ron).
Each rule names a shared predicate and one existing behavior.
Ilo's rounds are the `NpcRoute` rule for Ilo,
active while `waystone_repair` is completed,
walking the `ilo_waystone_rounds` patrol definition from the placement catalog,
whose home stop resolves from Ilo's placement.
The auditor-room door at the Crossing Inn is the `AuditorDoorOpen` fixture rule,
active once the auditor is recorded at the inn.
Spawns start routes absent and doors closed;
the owner reconciles both on journal changes and on reconstruction,
so a restored checkpoint gets the state its journal describes.

One rule owns each behavior slot.
Validation rejects a second rule for the same slot,
naming both rules,
even when their conditions might not overlap.
Merge such conditions with `Any` or `All` in the owning rule instead.
Route behavior carries an ownership marker on the actor naming the rule that currently owns its slot,
so reconciliation stops only routes a rule started
and never restarts a route another mechanic owns.
Replacing the catalog takes over marked routes by slot:
a renamed rule refreshes the marker in place and keeps route progress,
while a rule whose predicate stops holding removes its route.
Reconciliation stays with each behavior's feature,
with its own queries and scheduling:
route rules reconcile in the world-rules system,
and the door reconciles in Crossing's arrival chain,
after the placement that records its predicate's fact,
so the door moves on the same tick that fact lands.

To extend the pattern:

- **Fixtures.**
  Add a behavior variant naming the fixture's slot
  and apply its desired state (position, visibility, light) in the owning feature's reconciler,
  with that feature's own queries and scheduling,
  starting from the neutral state at spawn.
  The auditor door is the example:
  its spawn is closed and Crossing's door reconciler moves it.
- **Shop stock.**
  Keep the `Merchant` as the stock owner.
  A rule would reconcile which stock lines are offered,
  adding authored lines the predicate makes eligible
  and withdrawing them when it stops holding,
  while purchases, prices and purse changes stay transactions in trade code.
  Dialogue predicates already gate topics the same way.
- **Encounter availability.**
  Apply the rule at reconstruction:
  the encounter spawner consults the predicate before placing a gated encounter,
  so Area re-entry and checkpoint restores agree,
  and a journal change alone never despawns or duplicates a live encounter mid-Area.
  Renewal eligibility is the spawner's to reconcile on the same occasions.

A new behavior is Rust work:
a variant, its slot, and its application.
Authors then select it in RON alone,
as the fixture rules in the engine tests do for a door predicate the shipped catalog does not use.
A new patrol path is data work:
authors define its stops in the placement catalog
and a rule names the route for an NPC.
Movement between stops, collision, interruption and reconciliation stay Rust;
authors describe where the patrol pauses, never how it walks.
