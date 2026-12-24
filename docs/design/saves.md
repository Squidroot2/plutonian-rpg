# Save and Recovery Design

This document defines the multi-bed checkpoint design for bed saving,
title loading, and combat death recovery.
The existing single-bed implementation is owned by the [`save` module](../../src/save/mod.rs)
and [`src/loading.rs`](../../src/loading.rs).
The save system persists selected gameplay state and rebuilds the ECS session
from it; it does not serialize the live Bevy world.

## Goals and boundaries

- Every bed offers **Sleep** and **Sleep and Save**, including beds in interior Areas,
  except while the player is in combat,
  when interacting with a bed shows a notice and changes nothing.
  The crossing inn bed is the first additional checkpoint,
  offering both choices once the stores hand-in earns the guest room.
- **Sleep** changes the live day and world but leaves the checkpoint and files unchanged.
  Only a successful **Sleep and Save** replaces the checkpoint.
- Either choice may allocate banked [attribute points](attributes.md)
  and [skill points](skill-trees.md) in a shared draft.
  Only a successful sleep commits an allocation,
  and only **Sleep and Save** captures it in a checkpoint.
- Each bed save creates a separate file with no fixed save count.
- Starting a fresh run does not erase the existing disk save.
- Combat defeat rolls the current run back to the selected file's checkpoint
  or the latest successful bed save since loading it.
  The player returns to that checkpoint's bed.
- Falling recovery remains a separate path and preserves current progress.
- Both sleep choices restore every living actor in every area to full health.
- Combat recovery restores the player to full health.

`SaveSlot` owns the save directory, discovered files, active file, and any load error shown on the title screen.
`RunSave` owns the checkpoint for the current run.
Keeping these separate lets a fresh run leave an older disk save available,
while deaths in the new run still restart at its beginning until the player
saves at a bed.

## Checkpoint identity and decisions

Each file contains one complete checkpoint and the stable identity of the bed
where it was saved, not a separate snapshot for every bed.
This keeps rollback unambiguous and avoids duplicating world state;
older files remain independently loadable checkpoints.
The bed identity resolves through authored content to its Area and a safe,
grounded player arrival pose near that bed.
It is not a transient entity ID or the player's arbitrary position at save time.
The starting tent has its own stable identity;
a fresh run or death before the first save still starts at the usual starting point.

Loading a file and continuing after death use the same saved bed and world snapshot.
A failed save changes neither the checkpoint, its origin, nor the live sleep effects,
and it discards that night's projected rest completion and allocation draft
without touching the live character or quest.
Sleeping without saving cannot move the rollback target, even at a different bed.
If a saved bed identity is unknown or cannot be resolved,
the file is unreadable and cannot be loaded;
the game does not silently substitute another bed.
Stable identities must therefore survive content changes unless invalidating the save is intended.

The file-per-save layout and the title and pause load lists stay as they are:
no per-bed slots, checkpoint picker, or list redesign is needed.
The latest successful save is the rollback target,
not the latest bed visited or slept in without saving.
The existing one-checkpoint model is retained with an origin added,
rather than storing a checkpoint per bed.

## Snapshot contents

`Snapshot` records the data needed to reconstruct the supported game state:

- The checkpoint bed's stable identity, resolved to its Area and arrival pose on load.
- Quest journal state, encoded through stable quest and objective identifiers.
- Player inventory and equipment.
  Progression records the confirmed morning attribute and perk ranks,
  both stored unspent pools and the XP and level projected from any quest the rest completed.
  The skill pool is granted once per newly reached even level
  and spent on confirmed ranks, exactly like the attribute pool.
  Active status effects are omitted.
- Learned Powers, the active Power, and known recipe IDs.
- The equipped consumable kind, even when its bag stack is empty.
  Its quantity is stored only in the bag.
- The day's meal and its active pool bonuses.
  Bed saves record the morning after sleep, with the meal cleared.
- The background profession chosen at creation, shown on the Character tab.
- Storage chest contents, the weapon rack's two slots, and dungeon progress, including the Old Relay gate.
  The backpack and each chest save ordered entries with container-local keys.
  Stackable items share a counted entry per kind,
  as decided by [`ItemDefinition::stacks` in `src/content/items.rs`](../../src/content/items.rs);
  other items save one entry per copy, with chamber state on the individual ranged weapon.
  Removed keys are not reused, including after a checkpoint reload.
- Loose pickup stacks, their world positions, and their owning Area,
  plus IDs of collected RON pickups.
- Nemi's position, rotation, defeated state, and quest-related state.
- Each authored encounter's position, rotation, and defeated state.
  A placement marked `consequential: true` keeps this record even when its area is due for renewal;
  disposable placements in a due area are rebuilt instead.
- Remaining corpse loot stacks by encounter id,
  recorded only for dead consequential corpses with unlooted stacks.
  Consequential placements share this path with the outpost guards.
- The outpost guards' shared hostility.
- The current day, the most recent disposable kill day in each area,
  and the day the auditor meeting completed, which gates the auditor's residency post.
- Caravan residents’ defeated state, poses, and flee state after the wagons park, keyed by NPC ID.
- The auditor and innkeeper’s defeated state, pose, and flee state,
  keyed by NPC ID like the caravan residents and recorded from the start of the run.
  A defeated innkeeper’s remaining corpse stacks save with that record,
  including the cellar key until it is looted,
  and restore onto the corpse on load.
  Living NPCs save no corpse stacks;
  at most one cellar key copy may appear anywhere in a checkpoint.
- XP contribution credit for living consequential encounters and Nemi, keyed by stable encounter
  identifiers because world loading recreates those actors.
  Disposable placements never record contribution credit.

The checkpoint records whether each saved actor is dead.
Living actors load at their current maximum health, and defeated actors remain defeated.
The player is spawned at the saved bed's arrival pose, in its Area, with the saved
progression, inventory, equipment and experience restored as session state.
After the Loading-to-Playing transition,
the game restores defeated state, contribution credit and any saved corpse loot for Nemi, the auditor, the innkeeper and encounters.
It normally restores each actor’s saved pose.
  An undisturbed innkeeper loads at the current inn counter
  so a change to the road cannot strand the keeper at a former site.
  Defeated keepers and those with a flee history retain their saved poses.
  Living guards regroup at their authored posts so the restored player has room to leave the tent.
  After the caravan parks, their posts are outside the barracks.
  Peaceful caravan residents restore at their homes, and residents who were fleeing keep their saved position and return home when safe.
  Defeated guards retain their saved poses.
Quest journal reconstruction applies durable quest effects, and actor restore
removes the core pickup when the journal says it was already recovered.
A checkpoint also captures guard hostility's effect on *Find Your Footing* and the guards' shared hostility together,
because the journal reaction to the alarm runs before bed capture;
loading re-derives the journal's hostility mirror from the saved world flag,
so a hostile checkpoint restores the failed drill alongside the hostile guards,
while an earlier friendly checkpoint restores its own active drill and friendly flag.

Transient UI, input, dialogue, interaction targets, camera orbit and combat
messages are reset during loading instead of persisted.
Visuals, colliders and session entities are rebuilt from assets and feature
systems.

## Live Area records

The current run also keeps in-memory records for Areas that are not resident,
independent of the `RunSave` checkpoint in
[`src/save/live.rs`](../../src/save/live.rs).
Each record is keyed by stable encounter, NPC, or merchant ID and holds the
actor's exact health and pose, defeat state, remaining corpse loot,
contribution credit, flee state, full merchant state, the guards' shared
hostility, and the caravan's route progress.
Loose pickups are part of the records too:
each remaining stack is kept with its owning Area and position,
so an absent Area's drops survive a bed save in another Area
and return on re-entry.
Starting or loading a run replaces the records,
and combat-death rollback still restores only the checkpoint.

Restoration writes state directly onto freshly spawned entities,
without replaying kills, loot rolls, rewards, or journal events.
A successful re-entry refills living actors that recover health naturally
and leaves living enemies and guards at their freshly spawned,
terrain-grounded authored posts,
while recovery from a failed transfer restores the exact captured health
and pose with neither reset.
Restored corpses are marked as such,
so death animation and audio do not replay for them.
A dead flying actor whose fall was interrupted resumes that fall toward
the ground on its anchored floor,
while one that had already settled stays at its captured pose.
Records also carry each actor's scale,
the Crossing gate's elapsed lift,
and caravan residents' remaining homeward progress,
so rebuilding the Surface resumes the gate opening,
poses the wagons at the captured route distance,
and releases residents through the same settling path parking uses.

Both sleep choices apply the day turnover to absent records
as well as resident entities:
living records heal, disposable corpse loot sweeps,
due disposable encounter records drop,
renewing authored pickups are forgotten without spawning,
and absent merchants restock when due.
A bed save assembles its snapshot from resident capture
plus the checkpoint view of absent records,
so every absent Area still contributes its durable defeats,
consequential corpse loot, loose pickup stacks, and contribution credit.
For **Sleep and Save**, sleep effects commit to the live records
only after a bed write succeeds,
so a failed save leaves live state and the checkpoint untouched.
Plain **Sleep** commits the same turnover to the live records
as its own commit, without writing a checkpoint (below).

## File format

The file begins with the six-byte `PLUT` header and a little-endian schema
version, followed by a bitcode-encoded snapshot.
The current schema is the version defined by the save header in `src/save/save.rs`, and it is the only supported format.
It stores the player name in the snapshot and restores it when the run is loaded.
It encodes item, encounter, dungeon, pickup, NPC, and skill IDs as strings.
Persistent NPC state is stored alongside the snapshot payload.
The wire snapshot also carries the checkpoint bed's stable string ID;
the ID resolves to the authored Area and arrival pose on load.
Validation rejects missing, unknown, or unresolvable bed IDs.
The inspector JSON, creation tool, and schema expose the same required identity.

There is no backward compatibility.
When the schema changes,
bump the version byte in `src/save/save.rs`,
update the single decoder,
and follow the [Version bump](../contributing/save_version_bump.md) checklist;
saves written by any other version are rejected as unsupported
rather than migrated.
Do not add migrations or legacy decoders without an explicit request from
Hayden.

Reads are limited to 1 MiB plus one byte so oversized files can be rejected.
Unknown headers, malformed bitcode, unsupported versions, and invalid decoded contents make the affected entry unreadable and unloadable.
The game checks inventory and chest entry keys and quantities, corpse loot stacks, progression, experience, dungeon state, actor poses, pickup positions, and required encounter IDs.
It also checks that an active meal has at least one pool bonus
and that each bonus is positive and finite.
It validates saved item, Power, recipe, and skill IDs against their current catalogs when loading an entry.
Saved perk ranks are checked for known IDs, positive ranks within caps,
and a skill-point account that balances against the level's earned plus granted points.
Attribute minimums and connectivity are purchase rules and are not rechecked.
Invalid checkpoints are rejected without modifying the file or live run.
It rejects a checkpoint if its equipped consumable kind is missing from the item catalog
or is no longer defined as a consumable.
It also checks inventory and chest entry shapes against the item types
and rejects loaded chambers on items without a ranged weapon profile.
If an equipped item no longer meets its slot or Strength rules, the game returns it to the bag.
A missing item definition or lack of space to return gear produces an error and preserves the disk checkpoint.

Living actors use the maximum health derived from their current attributes or catalog definitions.
New encounter placements start fresh, and removed placements and their pending XP credit are omitted.
Authored pickups are reconstructed from the current placement catalog and the checkpoint’s set of collected IDs.
A pickup whose placement renews with its area is not kept as collected once that area renews,
so a gathered plant returns with its area's encounters.
A dropped item stays in the loose pickup snapshot after its original placement has been collected.
Starter chest stock is loaded for new runs.

The normal save directory is `$XDG_DATA_HOME/plutonian-rpg` when `XDG_DATA_HOME` is absolute.
Otherwise it is `~/.local/share/plutonian-rpg` when `HOME` is absolute.
Windows falls back to `%LOCALAPPDATA%\plutonian-rpg` when `LOCALAPPDATA` is absolute.
If no absolute directory resolves, file saving is unavailable.
Smoke runs use a unique temporary directory instead.
Saves written by the game are named `<player-name>-<unix-epoch-seconds>.save`.
If that name already exists, the game appends `-2`, `-3`, and so on before the extension.
The game discovers `.save` files by listing the directory.
The former `save.bin` is ignored.

## The order of a night at a bed

Choosing **Sleep** or **Sleep and Save** in the bed menu does not by itself
advance the day, complete a quest, allocate points, or write a file.
Every night follows the same order of validation, projection, allocation,
day-turnover determination, and capture or live commit,
so the allocation a player confirms is the allocation the morning
— live, and in the checkpoint where the choice saves — actually has.

1. **Validate the bed and the chosen action.**
   Selection still goes through the shared nearby and line-of-sight
   interaction rules.
   Plain **Sleep** requires a bed in the player's current Area;
   **Sleep and Save** additionally requires the bed's stable checkpoint
   identity to resolve to that Area.
   Both choices require a living player
   and a player who is not in combat (`CombatState::Engaged`);
   the save path also requires no pending state transition, as today.
   A combat-engaged bed request is refused the same way as the inn gate below —
   with no day, healing, rest record, checkpoint, or save-file change —
   and bed interaction shows a brief combat notice for it
   while gameplay continues uninterrupted.
   A refused bed offers no allocation screen and changes nothing.
   The crossing inn bed is refused the same way —
   with no day, healing, rest record, or checkpoint change —
   until the *Something in the Stores* hand-in completes;
   interaction shows a contextual notice for the refusal,
   and the sleep systems refuse the execution silently as well.
   Tent sleep, checkpoint restoration, and loadings at the inn bed
   are independent of the gate.
   The selected bed and action are preserved through the night
   and revalidated at commit.

2. **Project this rest.**
   On a journal clone, record the rest and apply any pending completion XP
   to copies of the player's experience and progression.
   This yields the projected quest outcome, level, surplus XP,
   and both unspent balances, including attribute points for each new level
   and a skill point for each new even level,
   without changing the live journal, XP, level,
   points, or ranks and without firing a celebration.
   Today the **Sleep and Save** snapshot already projects the rest this way;
   plain **Sleep** now projects it too, before committing anything live.

3. **Allocate, or proceed directly.**
   If either projected balance has points,
   present the one allocation screen for the chosen action
   with [Attributes](attributes.md) and [Skills](skill-trees.md) tabs.
   Skip the screen only when both balances are empty.
   **Cancel** discards the draft and the projection
   and returns to the bed choices with nothing changed.
   **Confirm** selects the proposed ranks and remaining balances on both tabs.
   **Spend Later** keeps the starting ranks and banks both projected balances in full.
   The screen is ordinary gameplay UI:
   tutorial tips being off never hides it.

4. **Determine day turnover.**
   Compute the next day and every effect that depends on it —
   due areas and renewals, absent-area records, merchant restocks,
   renewing pickups, the meal expiring, and the discovery anchor clearing —
   exactly as a sleep with no allocation would.
   Determination is not application:
   for **Sleep and Save** these values only shape the snapshot in step 5
   until its write succeeds.

5. **Capture or commit.**
   For **Sleep and Save**, assemble the snapshot from the projected quest,
   XP, and level, the confirmed ranks and remaining points,
   the cleared morning meal, and the determined turnover,
   then validate and write it atomically as today.
   Only after the write succeeds does the night commit live:
   the checkpoint in `RunSave`, the journal completion, the projected XP
   and level, and the confirmed ranks and banked remainder.
   Step 6 then applies the determined turnover to wake the player.
   For plain **Sleep** there is no file:
   that same projected and confirmed outcome commits live at this step,
   step 6 applies the turnover as part of the same night,
   and the checkpoint and save files are untouched.
   A failed validation or write, or a refusal on revalidation,
   discards the projection and draft:
   live character, day, quest, and the previous checkpoint are unchanged,
   the night does not proceed, and retrying at the bed
   reprojects and reallocates from the unchanged confirmed state
   so a later success still commits everything exactly once.

6. **Wake.**
   Apply the determined turnover live to resident entities and absent records.
   This completes the plain-**Sleep** commit from step 5,
   and for **Sleep and Save** it happens only after the successful write:
   the meal and active status effects clear and pools rederive from the confirmed ranks,
   every living actor including the player is restored to full health
   at those maxima, disposable corpses and due areas renew,
   and merchants restock when due.
   A rest-earned level celebrates at most once here,
   without directing the player to rest again for points
   that night already offered (see [experience](experience.md)).

Because step 5 captures the determined turnover and the confirmed allocation
from the same projected values that step 6 applies live,
every effect of a successful night that a checkpoint can represent
agrees with the resulting checkpoint:
same day, quest outcome, XP, level, ranks, and banked points;
same cleared meal and due-area, merchant, and pickup views.
Plain **Sleep** produces the same live morning
with none of it captured.
Draft choices are in neither morning nor checkpoint:
they existed only between steps 2 and 5.

### Tracing the outcomes

The same order covers the nights a player actually meets.
Checkpoint statements below assume **Sleep and Save**;
plain **Sleep** reaches the same live ranks, points, XP, and day
while leaving the checkpoint at its earlier state.

- **A first level, earned during play.**
  The banner and the read-only **Character** tab show the new points banked
  and direct the player to a bed; nothing can be spent in play.
  At the bed, choosing either sleep action presents both banked balances
  on the allocation screen and the chosen sleep commits the outcome.
- **A level earned by resting.**
  Step 2 projects *Rest Before the Relay*'s completion XP
  into the same night's budgets,
  so the player may allocate those points before the night completes.
  Step 5 commits the quest, XP, level, and allocation once;
  the checkpoint, when saving, is that same morning,
  and loading or rolling back to it replays neither XP nor celebration.
- **Several banked levels.**
  Step 3 presents accumulated attribute and skill points in separate balances
  on one screen, including any points earned that night.
- **Partial spending.**
  **Confirm** after some increases makes those ranks the morning's ranks
  (in the checkpoint, when saving) and banks the unspent remainder
  for a later bed.
  Death rollback returns to the checkpoint's ranks and banked remainder —
  that save's morning ranks when saving, the earlier checkpoint
  after a plain **Sleep** —
  while fall recovery keeps the live ones.
- **Spending nothing.**
  **Spend Later** — or confirming an unedited draft —
  leaves the starting ranks untouched and banks every projected point,
  then continues the chosen sleep.
  Repeated across nights, rests, saves, loads, and death continues,
  this is a complete no-spending run:
  points are never lost for being unspent.
- **A failed save, then a retry.**
  The allocation confirmed on screen is discarded with its draft:
  the write failure commits nothing live and no checkpoint,
  the rest quest stays active, and the day does not advance.
  Using the bed again revalidates, reprojects the same rest,
  and offers the same allocation from the same confirmed state;
  only the successful retry commits, once.
  **Cancel** reaches the same untouched state earlier and deliberately,
  by returning to the bed choices before any capture is attempted.

## Write lifecycle

Interaction selects the bed through the shared nearby and line-of-sight
interaction rules.
Choosing **Sleep and Save** there leads through the order above —
validation, projection, and any allocation —
before the confirmed request reaches the save system as `SaveAtBed`.
The save system accepts a valid bed request
with a living player who is not in combat,
in the bed's Area and with no pending state transition,
revalidating the selected bed at commit.
It captures the selected bed's stable identity with the snapshot.
This applies to interior beds as well as Surface beds:
world state belonging to absent Areas must come from their live records,
including Nemi when he is not resident.
It runs after interaction, combat resolution, the outpost and Nemi's reactions, and experience updates,
and after the night's allocation outcome,
so the checkpoint includes that frame's consequences and that morning's ranks.

The system captures a snapshot and validates it before touching the file.
It creates the parent directory, writes the header and bitcode payload to a
uniquely named temporary file beside the destination, calls `sync_all`, then
renames the temporary file to the new save filename.
On a failed write or rename it removes the temporary file where possible and
leaves prior disk files, the active save, and the `RunSave` checkpoint unchanged.
Only after the write succeeds does it update both in-memory save resources,
commit the projected rest completion, XP, level, and confirmed allocation live,
and apply sleep effects, including restoring living actors to full health.
A validation or write failure instead leaves the live character, quest, and day
exactly as they were before the allocation screen,
so the player can retry the same night at the bed.
The UI displays a short success or failure notice.

## Fresh runs, loading and recovery

On the title screen, **Start Game** clears `RunSave` and enters `Loading` without writing a file.
**Load Game** opens a scrollable list of saves ordered by last-modified time, newest first.
The pause menu opens the same list, and selecting a save there also replaces the current run.
Each entry shows its stored player name and modification time, or identifies an unreadable file.
A confirmation protects deletion, which removes only the selected file.
Selecting a readable entry validates it and makes it the active save and `RunSave` checkpoint.
Each successful bed save creates a new active file and replaces the current run's checkpoint.

Entering `Loading` first despawns entities marked as part of the prior session,
restores inventory, equipment, chests, weapon rack and dungeon resources from the current
checkpoint (or defaults for a fresh run), and clears transient session state.
The loader waits for assets and scene instances, then constructs a quest
journal from the checkpoint's stable IDs or creates a new journal.
World and feature plugins construct the checkpoint bed's Area,
spawn the player at its authored arrival pose, and rebuild the rest of the session.
Loading waits for that Area's scenes, colliders, grounding
and [navigation meshes](navigation.md#readiness) before play resumes;
actors, absent Area records and quest effects are restored from the same checkpoint.
Restoration installs the checkpoint's confirmed ranks,
rebuilds permanent capabilities and restores both balances without active statuses.
It offers no allocation screen, queues no rest XP again,
and replays no level celebration for the level that morning earned.

When the player becomes `Dead`, the shared death animation plays and the game enters `GameOver`,
leaving the player and world in view while the screen fades to black.
The **Continue** button appears at full black and requests `Loading` when clicked.
The selected save or latest successful bed save in the session remains the `RunSave` checkpoint,
so the loading lifecycle rebuilds the world and spawns at that checkpoint's bed.
The player returns with full health, and defeated actors, loot, inventory,
quest state and progression return to their saved values.
That includes ranks and banked points:
an allocation captured by **Sleep and Save** returns as saved morning progression,
while a plain-**Sleep** allocation — and any rest-earned XP or points
not yet captured by a bed save — rolls back to the checkpoint with the rest of that run.
With no checkpoint, loading uses fresh defaults, so death before the first bed
save restarts the run.
Out-of-bounds fall recovery does not use this death rollback path and preserves
live progress, including live confirmed allocations.

## Ownership and extension

[`src/save/mod.rs`](../../src/save/mod.rs) exposes the save module's API;
[`src/save/save.rs`](../../src/save/save.rs) defines the save header.
[`src/save/snapshot.rs`](../../src/save/snapshot.rs) defines and validates the runtime snapshot,
and [`src/save/content_ids.rs`](../../src/save/content_ids.rs) defines the wire representation.
[`src/save/io.rs`](../../src/save/io.rs) handles binary saves and validated JSON conversion,
[`plutonian-save`](../../crates/plutonian-save/src/save_inspector.rs) selects files and generates reports and schemas,
and [`src/save/slot.rs`](../../src/save/slot.rs) owns checkpoint and save-slot resources.
[`src/save/capture.rs`](../../src/save/capture.rs) captures saved state,
[`src/save/live.rs`](../../src/save/live.rs) captures and restores the live
records for absent Areas,
and [`src/save/systems.rs`](../../src/save/systems.rs) assembles the bed snapshot and resets the session when loading.
`src/ui/death_screen.rs` owns the combat death transition, fade and Continue action.
`src/ui/title/title.rs` chooses fresh or saved runs, and `src/loading.rs` rebuilds
the quest journal after assets load.
World, quest, dungeon, inventory, equipment and actor plugins own their parts
of spawning and restoration.

When adding persistent state, define its stable representation and validation,
capture it in the bed snapshot, and restore it in the owning feature's lifecycle.
When the schema changes, bump the save version and let older saves be
rejected; do not add migrations or legacy decoders without an explicit
request from Hayden.
Prefer stable IDs over entity IDs for anything whose entities are recreated.
Keep fall recovery distinct unless its gameplay contract is intentionally
changed.

## Save inspection and creation

Run `cargo run --locked --bin plutonian-save -- inspect [PATH]` to inspect a save as text,
or add `--json` to print JSON for diffing and tooling.
A path can name one save file or a directory;
a directory selects its newest `.save` by modification time.
Without a path, the tool uses the normal save directory.
The newest file is inspected even if it is unreadable.
The inspector uses the game's current-version decoder and validates the saved contents,
without applying catalog-dependent changes or modifying any file.

The JSON object is the shared representation for `inspect --json` and `create`.
Its top-level `format_version` is the binary save version.
The checkpoint bed's stable identity is the required top-level `checkpoint_bed` string.
The remaining top-level fields are `player_name`, `background`, `journal`, `inventory`, `equipment`, `chests`,
`weapon_rack`, `dungeons`, `pickups`, `collected_pickups`, `cavern_defeats`, `npcs`,
`encounters`, `corpse_loot`, `progression`, `experience`, `world`, `powers`, `equipped_consumable`, `recipes`, `meal`,
`scrip`, `merchants`, and `discovered_locations`.
Item, dungeon, encounter, pickup, and NPC IDs use their stable string keys.
Dungeon progress is keyed by dungeon ID; global flags live in `world`.
Quest progress is keyed by quest ID
and records its outcome, completed objective IDs, and the number of items crafted for its active objective.
The backpack and each chest contain an ordered `entries` array and a `next_key` counter.
Each entry has a container-local `key`, a catalog `item` ID,
and `contents` of either `{"Stack": {"quantity": n}}` or `{"Individual": {"loaded": boolean}}`.
Equipment maps slot names to item IDs.
`equipped_consumable` is a consumable item ID or `null` if none is equipped.
Pickups contain a stack, their owning Area, and a three-coordinate position.
Each encounter and persistent NPC records its position, quaternion rotation, and boolean `dead` flag,
plus the NPC's flee state where it has one.
A dead innkeeper's record also carries its remaining corpse stacks
(`corpse_loot`, empty for every other record),
including the cellar key until it is looted.
Dead consequential corpses with unlooted stacks add an entry
to the separate encounter-keyed corpse loot map.
The journal also records which quest actions occurred
and the tracked quest IDs in tracking order.
Progression records `ranks` (attribute ranks), `progress` (`level`,
the stored `unspent` attribute pool, the stored `skill_unspent` pool,
and the recorded `granted_skill_points` total),
and `skills` (confirmed perk ranks keyed by stable skill ID, with positive ranks only and absent perks at rank zero).
The skill balance is the stored pool, never recomputed from `level` and `skills`,
and drafts and active statuses are never serialized.
Loading validates those ranks against the catalog,
and the skill-point account (spent ranks plus banked pool against earned plus granted).
Attribute minimums and connected paths gate purchases only,
so console-bypassed builds load.
The `experience` object includes the player's XP and contribution credits.
The required `meal` field is `null` when the day's meal is still available.
An active meal means the day's meal is spent
and records the bonuses for `health`, `stamina`, and `uumma`,
with `null` for pools the meal does not affect.
`background` holds the chosen profession's stable key,
or null for runs that started without the creation flow.
Enums use serde's externally tagged representation,
so a unit state is a string and a state with data is an object keyed by its variant.
The separately stored `cavern_defeats` and `npcs` fields are included alongside the wire snapshot,
so the JSON captures the complete saved state.

Run `cargo run --locked --bin plutonian-save -- create fixture.json --output out.save`
to validate a fixture against the current save format and shipped gameplay catalogs,
then write a save using the game's atomic writer.
The command requires an explicit output path
and rejects invalid fixtures before writing.
The validated snapshot is written as provided,
so any load-time equipment adjustments happen when the game loads the save.
Use the values and array ordering emitted by `inspect --json`,
including the saved precision of positions and rotations.

The `schema` subcommand prints the JSON Schema for this inspection document.
The schema is generated on demand and is not committed;
generate it locally when needed, for example with
`cargo run --locked --bin plutonian-save -- schema > target/save.schema.json`.
Point an editor's JSON Schema setting for fixtures under `golden-saves/<scenario>/` at that local file
to get completion and structural errors while editing fixtures.
CI validates each golden save fixture against schema generated from the current binary in the same run.

### Inspector fixtures

The inspector and pause-menu tests share one committed source at
`tests/fixtures/inspector.json`:
the `inspect --json` representation of a current-version save,
tracked under a role-based name so a version bump changes its
contents, not its path.
The tests validate that JSON into a temporary binary with the
`create` command and run their existing assertions against the
generated save, so editing the JSON changes what they inspect.
`tests/fixtures/` holds only `inspector.json`.
The loader checks the version in the header before decoding the payload,
so the rejection tests change the header of a generated save to the previous version.
They verify that the loader rejects it
and the save list marks it as unreadable.
Follow [Version bump](../contributing/save_version_bump.md) when updating the save format.

## Golden saves

The [golden saves developer guide](../contributing/golden_saves.md) covers fixture capture,
build-only generation, launch, and fixture checks.

Commit one JSON fixture per scenario at `golden-saves/<scenario>/<scenario>.json`.
The `after-old-relay` fixture comes from a bed save after the survey log was read and the Old Relay quest was completed.
The `before-broodmother` fixture comes from a bed save with Defeat the worm queen active after the Broodmother was sighted.
The `after-broodmother` fixture comes from a bed save after the quest was completed and the nest renewed,
with the Broodmother dead and the disposable population alive.
The `caravan-arrived` fixture comes from a bed save after the caravan parked and Tovan's Mycelium quest was turned in,
with every named NPC alive.
To capture a new fixture, play to the desired state, save at the bed, and quit.
Run `cargo run --locked --bin plutonian-save -- inspect --json PATH > golden-saves/<scenario>/<scenario>.json`,
where `PATH` names the captured save.

Run `python3 scripts/saves/golden_saves.py` to build each fixture as `<scenario>.save`
directly under the disposable, Git-ignored `target/golden-saves/` directory.
The generator validates the complete new set before replacing its direct `.save` entries,
so a failed fixture leaves the previous successful set available.
Use `scripts/play_golden_saves.ps1` to build the set and launch the game with that directory;
its numbered scenario list matches the **Load Game** order.
The override applies to listing, loading, saving, and deletion.
Keep captures in a separate directory so rebuilding fixtures does not remove them.
Smoke scenarios use separate temporary directories.
The game logs the resolved directory at startup.

CI generates each fixture in a temporary directory
and checks that inspecting the resulting save reproduces the fixture's parsed JSON.
Existing golden fixtures and `tests/fixtures/inspector.json`
identify the tent bed;
update them on a version bump and run the version-bump checks.
Round-trip coverage for another bed,
including an interior bed,
lives in the headless tests rather than a golden fixture;
the golden fixtures remain tent checkpoints.
Update fixtures when a schema or catalog change invalidates them.


## Implementation implications

The starting tent bed and the crossing inn bed are checkpoint beds in shipped gameplay,
so every shipped bed offers both sleep choices once the inn bed's hand-in gate is earned
and the player is not in combat.
Plain **Sleep** at either open bed applies the normal sleep effects
— including its projected rest completion and any confirmed allocation —
while leaving the checkpoint and save files untouched.
No interior bed is exposed in the shipped world yet;
the Worm Nest test bed exists only in tests,
where it exercises the same choices in an interior Area.

Loading and death recovery build and ground the checkpoint bed's Area
and spawn the player at its arrival pose,
with the other Areas reconstructed as absent records from the checkpoint.
Both sleep systems accept a valid bed in the player's current Area
when the player is not in combat:
**Sleep and Save** requires the bed's stable identity to resolve to that Area,
and **Sleep** resolves the bed's Area from its identity or owning Area instance.
The crossing inn bed is the one shipped bed-gate exception
(the combat refusal above is a player-state refusal, not a bed refusal):
both systems refuse it until the infestation hand-in completes,
and accept both choices freely forever after,
including after the keeper's death.
A bed save merges resident capture with the checkpoint view of absent Area records,
including Nemi, guard hostility, and merchants when the Surface is absent,
and commits sleep effects to resident entities and absent records
only after the file write succeeds.
Both choices project the rest and carry any allocation as one outcome
with the quest, XP, and level it depends on:
plain **Sleep** commits that outcome live,
**Sleep and Save** captures it in the snapshot and commits it live
only after the write succeeds,
and cancel or failure commits none of it.
The [multi-checkpoint parent issue](https://github.com/Squidroot2/plutonian-rpg/issues/557)
tracks the multi-bed checkpoint design this implementation follows.
