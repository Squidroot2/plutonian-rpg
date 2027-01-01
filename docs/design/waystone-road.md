# The Waystone Road

The road from the overlook turn to the [Crossing Inn](crossing.md) is the longest walk in Nivalis Basin,
and the player makes it more than once.
It should feel lonely without feeling unfinished.
Its lamps are failing, one person is trying to keep them lit,
and the player can put the road right.

## Pacing the road

Quiet is part of the Listening Flats, so the road is not filled evenly.
A player running it should always have something ahead worth reaching —
a lamp, a lit tent, a cave mouth, or the inn —
with long dark stretches between a few real stops.

The road itself stays safe, matching the marked trail north of Nivalis.
Danger sits off to the side, where the player chooses to meet it.

Repairs change the road permanently,
so later trips look different because of what the player did.

## Ilo, the waystone keeper

Ilo tends the waystones between the overlook turn and the inn.
Nemi keeps the beacon and Ilo keeps the road;
Nemi can mention him before the player leaves,
worried that he has not checked in.

He is old, meticulous, and embarrassed to need help.
He has counted his lamps every night for years, and that count is the one thing he trusts.

He lives in a small patched tent in the first wide basin, before the Sawjaw cave.
Its cloth glows amber from the lamp inside, making it the first warm shape after the turn.
The camp holds:

- **A crafting station**, so repairs never require a walk back to Nivalis.
- **A methane ice seam**, which regrows on its own gathered-day cooldown
  and keeps the repair independent of Tovan's shop, or of Tovan being alive.
- **His count book**, readable in the tent:
  years of nightly tallies in the same careful hand.
- **The travelers' cot**, kept made up for whoever the road brings in.
  Nobody has used it in a long time.

The first survey lamps promised shelter and someone waiting, and Ilo keeps both halves of that promise.
His nightly count is partly how he knows whether to expect a guest.

The cot is an ordinary [checkpoint bed](saves.md), open to the player from the start.
It asks for no quest or favor, because a shelter that must be earned is not a shelter,
and it stays open if Ilo dies.
It lets the player rest and save right before the Sawjaw cave,
while the inn bed remains the reward at the far end of the road.
Walking into the camp discovers it as a location on the map and compass,
so the player can always find the cot again.

![Ilo's lit tent visible from where the road enters the first wide basin](images/ilo-camp-approach.jpg)

Compare the [camp exterior](images/ilo-camp-overview.jpg),
the [tent interior with the cot and count book](images/ilo-camp-interior.jpg),
and the [methane ice seam behind the tent](images/ilo-camp-seam.jpg).

Ilo is a consequential NPC under the usual rules.
If he dies, his quest fails or is never offered and his recipe is lost,
but waystones still accept batteries.

## Why the lamps are failing

Waystone cells need a gullet membrane, and membranes wear out.
Ilo used to gather shed ones from the floor of the nearby cave.
Then the Sawjaws moved in.
He went in once, took the hanging colony for rock, dropped his lantern, and ran.
He has had no membranes since, and the lamps have been going out one by one.

The Sawjaws are too much for him, and he says so plainly.

## Repairing the waystones

Ilo explains the failure, hands over one working battery, and teaches the battery recipe.
The player lights the dead waystones and reports back.
Ilo's [quest](../../data/quests/waystone_road.quest.ron)
and [dialogue](../../data/dialogue/waystone_road.dialogue.ron) are authored in their own modules.

A battery is a small methane cell, and each ingredient has a source on this road:

| Ingredient | Role | Source on the road |
| --- | --- | --- |
| Scrap | Casing | The spent cell pulled from each dead waystone |
| Gullet membrane | Separator | Sawjaws in the cave |
| Methane ice | Fuel | The seam at Ilo's camp |

Dead waystones stand among working ones on the way to the inn,
so the road reads as failing rather than abandoned.

![A dead waystone by the track, with a working one glowing farther along the road](images/waystone-road-mixed.jpg)

Compare the same waystone [dead](images/waystone-dead.jpg) and [lit](images/waystone-lit.jpg).

- **The objective is to light the lamps, not to craft.**
  Batteries found elsewhere count, and a player who explored widely may need to craft few or none.
- **One visit is enough.**
  Ilo's battery and the membranes from the cave's first two chambers cover every dead waystone
  without waiting for renewal.
- **Order does not matter.**
  Waystones can be lit before meeting Ilo,
  and the [journal](quests.md) credits that work when he offers the quest.
- **Lit waystones stay lit.**
  They never drain, because upkeep would turn a repair into a chore.

Once the road is lit and Ilo has heard the report, he resumes his rounds,
walking between his camp and the nearby lamps so later trips can pass him on the road.

## The Sawjaw cave

The cave is large, dark, and more crowded than it first appears.
It has three chambers joined by bends that hide what comes next:

- **The mouth** keeps some crystal light and holds a lone Sawjaw.
  It teaches the player to look up.
- **The gallery** is longer and lower, with a single dim crystal.
  A small group roosts among rock columns that block sight and break up swoops.
- **The deep roost** is tall and nearly black, and holds the largest group.
  Shed membranes cover the floor, and Ilo's lantern lies among them.
  It is optional: the repair never needs it.

Each chamber wakes separately.
Entering one, or fighting in it, never brings down the whole cave,
so numbers build pressure without becoming a single unavoidable swarm.

### Darkness the player can read

Roosts carry no light of their own.
The amber glow on each Sawjaw's head is what gives it away,
so a player who looks up counts points of light before seeing bodies.

Darkness hides how many there are, never what they are doing.
A waking Sawjaw, its windup, and its swoop stay readable without a lantern,
and the floor stays visible enough to dodge across.
The cave has its own lighting mood, darker than other Nivalis Basin caverns.

![Three amber Sawjaw heads among the gallery columns](images/bat-cave.jpg)

Compare the [mouth](images/bat-cave-mouth.jpg) with the [deep roost](images/bat-cave-deep.jpg),
and the [raised wings during windup](images/bat-cave-windup.jpg) with the [low swoop](images/bat-cave-swoop.jpg).
The same attack is visible between the [gallery columns](images/bat-cave-gallery-attack.jpg)
and in the [unlit roost](images/bat-cave-deep-attack.jpg).

### Colony rewards

A larger colony that renews must not become the best repeatable income in the game.
Membrane value and Sawjaw XP are tuned for the whole colony per renewal,
under the goals in [respawning](respawning.md).

## Ilo's lantern

The lantern is the reward for clearing the deep roost, and the player's first light of his own.
It is found dead, and a single battery restores it for good.

It hangs from the belt and occupies neither a hand nor a gear slot,
because light should not cost a player his shield or his two-handed weapon.
One control turns it on and off.
It casts a small, warm pool that shows footing and nearby shapes
while leaving distance and tall ceilings dark.

![Ilo's lantern off and on in the deep roost, showing the warm pool on the floor](images/ilo-lantern-deep-roost.jpg)

Compare the same pool on the [open road](images/ilo-lantern-open-road.jpg),
and the [belt mount across armor and holstered weapon types](images/ilo-lantern-belt-fit.jpg).

- **Light is never punished.**
  The lantern does not wake enemies or change how far they see,
  so there is no reason to play in the dark once the player has earned it.
- **It is never required.**
  Later places may be much darker because it exists,
  but a player without it can still get through them.
- **It cannot be sold or lost.**
  There is only one.

### Learning to use it

A restored lantern stays dark until the player lights it,
so the first use is his own action and the change around him is obvious.
A [tutorial popup](tutorials.md) names the control once the lantern is restored and no fight is under way.
If it is missed, it returns the next time the player is somewhere dark,
and it stops for good once the lantern has been lit.

### Returning it

The lantern is the player's from the moment he picks it up.
Telling Ilo about it is a conversation, not a hand-in,
and nothing is missed if Ilo is dead or never told.

Ilo recognises it and refuses to take it back:
the player went all the way in for it, and he only ever ran out.
He adds that when he counts the lights from now on, he will know one of them is the player.

## Pointers

Terrain, the cave, and the camp belong to the Listening Flats model
(see the [Blender workflow](../contributing/blender_workflow.md)).
Quest, dialogue, recipe, item, enemy, location, and placement values live in their catalogs under `data/`.
Dead waystones and their repair live in `crates/plutonian-game/src/crossing/waystones.rs`,
their IDs and model node prefixes in `crates/plutonian-asset-contracts/src/crossing.rs`,
and `ROAD_WAYSTONES` in `scripts/blender/crossing.py` places both kinds.
Ilo's repeating rounds use the shared NPC route system in `crates/plutonian-game/src/npc_route.rs`.
Sawjaw behavior lives in `crates/plutonian-game/src/sawjaw.rs`,
Ilo's belt lantern lives in `crates/plutonian-game/src/lantern.rs`,
and lighting moods live in `crates/plutonian-game/src/world/lighting.rs`.
Lit waystones, Ilo's state, and the restored lantern persist through [bed checkpoints](saves.md).
