# Save and Recovery

The save system persists selected gameplay state as bed checkpoints
and rebuilds the ECS session from it rather than serializing the live world.
Each checkpoint records the stable identity of the bed where it was saved,
resolving through authored content to that bed's Area and a safe arrival pose.
A save naming a bed the content no longer has still lists,
but loading it is refused with the missing key.

[Content authoring](content-authoring.md) defines how checkpoints refer to authored content
and how to handle missing identities.

## Multi-bed checkpoint model

- Every open bed offers **Sleep** and **Sleep and Save**,
  except while the player is in combat, when bed interaction refuses both choices
  and changes nothing.
- **Sleep** advances the day, heals living actors, and commits live progression,
  but leaves the active checkpoint and save files untouched.
- **Sleep and Save** creates a new save file and updates the run's rollback checkpoint.
  There is no fixed save slot cap, and starting a fresh run does not erase disk saves.
- Combat death rolls back to the loaded file or the latest successful bed save,
  returning the player to that checkpoint bed at full health.
  Death before the first save restarts the fresh run.
- Out-of-bounds fall recovery is a separate path that preserves live progress.

## The transactional night

Every night at a bed follows the same atomic sequence
so live morning state and saved checkpoints always agree:

1. **Validate** the bed, area, living state, combat state, and any bed gate
   (such as the crossing inn room unlock).
2. **Project** the rest on a copy of the journal and progression
   to compute any rest-completed quest XP, levels, and newly earned attribute or skill points.
3. **Allocate** banked [attribute](attributes.md) and [skill](skill-trees.md) points
   on a single screen if either balance is non-empty;
   cancelling discards the draft and changes nothing,
   while spending later banks the full balance.
4. **Determine** the next day's turnover
   (area renewals, renewing pickups, merchant restocks, meal expiry).
5. **Commit atomically**:
   for **Sleep and Save**, validate and atomically write the snapshot first,
   committing live progression and turnover only after the write succeeds;
   a failed write leaves live state and the prior checkpoint untouched for retry.
   Plain **Sleep** commits the same projected outcome live without touching files.
6. **Wake** by applying day turnover to resident entities and absent-area records,
   clearing active status effects and the previous day's meal,
   and healing all living actors to full health.

## What persists, what resets, and absent Areas

Checkpoints persist durable run state by stable content IDs:
checkpoint bed, player identity, look, and background, quest journal and tracked list,
progression ranks and unspent pools, learned Powers and recipes,
standing in [The Order of The Creator](mystic-order.md),
inventory, equipment, individual ranged weapon chamber states, chests, weapon rack,
scrip, dungeon state, world day and respawn timers, merchant state,
loose pickups and collected authored pickups,
repaired [waystones](waystone-road.md),
Ilo's belt lantern state (owned, restored, ever lit, lit),
defeated states and remaining corpse loot (stacks and scrip) for consequential actors,
guard hostility, and pending contribution credit.

Transient state — UI, input, dialogue, camera orbit, active status effects,
and current health/stamina/Uumma — is not saved;
restored living actors load at full pools.
An Area first visited after a load applies the same rules as the Area the run starts in:
living guards and Sawjaws stay at their posts,
and every living actor keeps the loot it spawned with.
NPC visuals rebuild from their catalog profiles,
and the player's from the [look](plutonian-appearance.md) saved with their identity.

While the player is in one Area, the run keeps in-memory live records
for absent Areas (exact actor health, poses, loot, merchants, pickups,
and caravan/homeward progress).
Repeating `NpcRoute` progress is transient and not recorded;
a calm, living NPC a world rule assigns a patrol route resets to their placement post on re-entry,
while corpses and mid-flight poses are preserved.
Normal area transitions refill naturally recovering actors on re-entry,
day turnover applies to both resident entities and absent records,
and bed saves merge resident state with the checkpoint view of absent records.

## Checkpoint file

A save is a small fixed-size header followed by one payload.

The payload is the whole checkpoint, encoded once, in four sections named for the domain that owns them:
player, gear, actors, and world.
The JSON inspector shows the same record with the sections flattened into one object,
so there is no second schema to keep in step.

The header carries the format version, the payload codec and lengths,
and a preview of the player name and day.
It exists so listing saves costs the same however large a checkpoint grows:
saves accumulate every night without a slot limit,
so the picker reads only headers and keeps no cache, index, or sidecar file.
The preview is derived from the checkpoint being written, and the checkpoint stays authoritative.
The exact layout lives in
[`header.rs`](../../crates/plutonian-game/src/save/header.rs).

Errors are reported as early as the bytes read can show them:

- A save with a malformed or unsupported header, or a length that disagrees with its file,
  is listed as unreadable and can be deleted.
- A readable preview does not promise that the save loads.
  Choosing it reopens that one file, decodes its payload,
  and checks it against the preview and every load rule.
- A failed load explains itself and changes nothing:
  the picker stays open, and the active save, rollback checkpoint, and paused world are kept.
- The picker identifies a save by its file path, never by its row,
  so a selection, queued action, or delete confirmation cannot move to another file when the list changes.
  An action whose file has left the list is dropped.

Load checks cover every required saved reference, the quest journal included,
and all of them pass before the checkpoint replaces the run.
A bed save runs the same checks before it writes,
so a morning that could not be loaded writes no file and the night stays unfinished.
The checks repair gear and drop retired records only on a copy during a bed save:
the file holds the morning as prepared.
The JSON inspector checks structure alone and shows what is stored.

## No backward compatibility

The save format has no backward compatibility and no migrations.
When persistent data changes, bump the format version,
update the single decoder, and reject saves from any other version as unreadable.
Invalid or oversized files are rejected without modifying the file or the live run.

## Implementation

Save capture, validation, atomic I/O, and live absent-area records live in
[`crates/plutonian-game/src/save/`](../../crates/plutonian-game/src/save/mod.rs),
with session reconstruction in [`crates/plutonian-game/src/loading.rs`](../../crates/plutonian-game/src/loading.rs)
and offline inspection/creation tools in [`crates/plutonian-save/`](../../crates/plutonian-save/src/save_inspector.rs).
For schema updates and test fixtures, see
[save_version_bump.md](../contributing/save_version_bump.md) and
[golden_saves.md](../contributing/golden_saves.md).
For the implementation map and field ownership table, see
[persistence.md](../contributing/persistence.md).
