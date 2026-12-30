# Persistence Ownership and Lifecycle Guide

This guide is the map for adding or changing persisted gameplay state.
It focuses on where each responsibility lives so you can extend one domain
without reading file framing, bed scheduling, or Area traversal code.

For player-visible rules and design doctrine, see [saves.md](../design/saves.md).
For format bumps and golden fixtures, see
[save_version_bump.md](save_version_bump.md) and [golden_saves.md](golden_saves.md).

## Architecture at a glance

Checkpoints are a single four-section record,
[`Checkpoint`](../../crates/plutonian-game/src/save/sections/checkpoint.rs),
shared by the runtime and the wire format:

- **`Snapshot`** ([`snapshot.rs`](../../crates/plutonian-game/src/save/snapshot.rs))
  holds typed gameplay sections in memory.
- **`StoredCheckpoint`** ([`checkpoint.rs`](../../crates/plutonian-game/src/save/sections/checkpoint.rs))
  holds the same four sections with stable string keys for disk storage.

The binary file encodes `StoredCheckpoint` directly once.
The JSON inspector ([`InspectorDocument`](../../crates/plutonian-game/src/save/io.rs))
wraps the same record with `format_version` and flattens the four sections,
so binary saves and JSON inspection share one schema.

## Ownership table

### Durable checkpoint sections

| Section | Owning module | Owns |
| --- | --- | --- |
| **Player** | [`sections/player.rs`](../../crates/plutonian-game/src/save/sections/player.rs) | Identity, checkpoint bed, background, appearance, Order rank, quest journal, progression, learned Powers and recipes, active meal, discovered locations, and visited Areas |
| **Gear** | [`sections/gear.rs`](../../crates/plutonian-game/src/save/sections/gear.rs) | Inventory, equipped items and ranged chambers, chests, weapon rack and chambers, scrip, equipped consumable, and lantern state |
| **Actors** | [`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs) | Encounter states, sparse remaining corpse loot for consequential kills (stacks and scrip), persistent NPCs (including dead non-Nemi corpse loot), and player/pending experience credit |
| **World** | [`sections/world.rs`](../../crates/plutonian-game/src/save/sections/world.rs) | Dungeons, repaired waystones, loose pickups, collected authored pickups, merchants, faction hostility, unlocked shops, day clock, and renewal/meeting timers |

### Runtime-only absent-Area records

[`LiveAreaRecords`](../../crates/plutonian-game/src/save/live.rs) holds in-memory state
for Areas that are not currently resident.
It is separate from the active checkpoint (`RunSave`) and resets whenever a session starts or loads.

- **Absent encounters & NPCs**: exact live pose, scale, health, recovery delay,
  disposable corpse loot, corpse-fall progress, and caravan homeward progress.
- **Absent merchants**: full component clones so later restocks keep each trader's own baseline.
- **Absent Area extras**: caravan convoy progress and Crossing gate lift progress.

### Intentionally transient state

Never saved; cleared or rebuilt on load and committed nights:

- UI, input, dialogue, camera orbit, and notices
  (reset via [`reset_session`](../../crates/plutonian-game/src/save/systems.rs)).
- Active status effects, reservations, cooldowns, status event logs, and transient thrown bombs.
- Repeating patrol route progress
  (calm living patrollers restart at their authored posts).
- Current health, stamina, Uumma, and living actor health
  (restored living actors rebuild at full pools).
- Runtime entity IDs, asset handles, and live-only Area instance records.

## Lifecycle traces

### Resident → absent → checkpoint → disk → load → first visit

| Transition | Entry point | Strongest test |
| --- | --- | --- |
| Resident → absent | [`capture_area_records`](../../crates/plutonian-game/src/save/live.rs) snapshots the departing Area into `LiveAreaRecords` and marks it absent | `equivalent_resident_and_absent_inputs_produce_identical_checkpoints` ([`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs)) |
| Absent + resident → checkpoint | [`coordinate_rest`](../../crates/plutonian-game/src/save/rest.rs) prepares a night and builds the snapshot via [`assemble_bed_snapshot`](../../crates/plutonian-game/src/save/systems.rs), projecting absent sources first so resident state wins by stable ID | `morning_matches_reloaded_checkpoint_across_resident_and_absent_areas` ([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs)) |
| Checkpoint → disk | [`SaveSlot::save`](../../crates/plutonian-game/src/save/slot.rs) validates on a copy, writes atomically via [`write_save`](../../crates/plutonian-game/src/save/io.rs), and only then updates `RunSave` so the night can commit | `bed_save_merges_absent_records_and_failed_save_preserves_live_state` ([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs)) |
| Disk → load | [`SaveSlot::refresh`](../../crates/plutonian-game/src/save/slot.rs) reads headers only; [`SaveSlot::load_into`](../../crates/plutonian-game/src/save/slot.rs) decodes and resolves the selected file before replacing `RunSave` | `loading_rejects_unknown_recipes_without_replacing_checkpoint` ([`tests/player_checkpoint.rs`](../../crates/plutonian-game/src/save/tests/player_checkpoint.rs)) |
| Load → startup & first visit | [`reset_session`](../../crates/plutonian-game/src/save/systems.rs) seeds absent Areas from the checkpoint; [`restore_checkpoint_actors`](../../crates/plutonian-game/src/save/live.rs) and [`restore_area_records`](../../crates/plutonian-game/src/save/live.rs) apply the same policy in [`actor_restore.rs`](../../crates/plutonian-game/src/save/sections/actor_restore.rs) | `checkpoint_actors_rebuild_alike_on_startup_and_first_visit_until_recaptured` ([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs)) |

### Failed transfer (exact recovery)

When an Area transfer fails after capturing the departure Area,
[`world/transfer.rs`](../../crates/plutonian-game/src/world/transfer.rs) rebuilds it
with `LiveRestoreMode::Recovery` instead of `LiveRestoreMode::Reentry`.
Recovery preserves the exact captured pose, scale, wounded health, and remaining recovery delay,
while normal re-entry applies post resets and natural regeneration.

Strongest tests:
`live_recovery_restores_exact_health_and_pose_without_reentry_resets`
([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs))
and `a_wound_taken_after_a_checkpoint_first_visit_survives_a_failed_transfer_back`
([`area_instances.rs`](../../src/headless/area_instances.rs)).

### Death reload

[`request_game_over`](../../crates/plutonian-game/src/player/player.rs) takes priority over queued bed requests.
Continuing from the death screen ([`death_screen.rs`](../../crates/plutonian-ui/src/death_screen.rs))
re-enters `GameState::Loading`, reloading the active `RunSave` checkpoint —
or restarting fresh if no save has been made yet.

Strongest tests:
`death_takes_priority_over_a_bed_request`
([`tests/bed_target_and_errors.rs`](../../crates/plutonian-game/src/save/tests/bed_target_and_errors.rs))
and `fresh_run_death_before_first_save_reloads_at_the_starting_point`
([`inn.rs`](../../src/headless/crossing/inn.rs)).

## Key boundaries

### Preview versus commit

- **Preview** ([`RestPreviews`](../../crates/plutonian-game/src/save/rest.rs)) is read-only.
  It runs the same combat, bed, and inn refusal rules as execution
  and projects the morning on copies so the sleep menu and allocation draft can show it safely.
- **Commit** ([`coordinate_rest`](../../crates/plutonian-game/src/save/rest.rs)) is the single path
  for both **Sleep** and **Sleep and Save**.
  It revalidates live state, prepares one owned morning outcome (`PreparedNight`),
  saves and validates first when saving, and consumes that same outcome once for live turnover.

Strongest test: `preview_refuses_exactly_what_the_coordinator_refuses`
([`tests/rest_preview.rs`](../../crates/plutonian-game/src/save/tests/rest_preview.rs)).

### Load adjustment versus strict fixture validation

One catalog-resolution pass ([`Snapshot::apply_catalogs`](../../crates/plutonian-game/src/save/snapshot.rs))
serves every entry point with explicit differences:

- **Inspect** checks structure only and shows what is stored on disk.
- **Runtime load** keeps permitted adjustments
  (unloading invalid chambers, returning incompatible gear to the bag, and pruning retired placement/cooldown entries).
- **Bed write** runs those same checks on a copy so an unloadable morning writes no file
  while preserving the prepared morning as written.
- **Fixture creation** rejects retired or non-renewing placements strictly before running the bed-write check,
  then verifies the decoded JSON matches the input verbatim.

Strongest test: `entry_points_resolve_saved_references_under_their_own_rules`
([`tests/resolution.rs`](../../crates/plutonian-game/src/save/tests/resolution.rs)).

### Header changes and no migrations

Save files start with a fixed 128-byte uncompressed header
([`header.rs`](../../crates/plutonian-game/src/save/header.rs))
holding the magic prefix, little-endian `u32` format version
([`save.rs`](../../crates/plutonian-game/src/save/save.rs)),
codec, lengths, and name/day preview.
Within the #1338 series, **PR #1423** (`7df18cbc`, `#1340`) was the single PR
that changed the header by introducing `header.rs` and widening the format version to `u32`.

There are no migrations or legacy readers:
any file whose header or version disagrees with the current format is listed as unreadable and can be deleted.

## Worked examples

Both examples show that changing a leaf field stays inside its owning domain.

### Remaining corpse scrip (Actors section)

| Responsibility | Owner |
| --- | --- |
| Live & saved shape | `CorpseLoot` and [`SavedCorpseLoot`](../../crates/plutonian-game/src/save/types.rs) |
| Capture & clearing | [`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs) projects whole loot values (clearing stale IDs first); [`live.rs`](../../crates/plutonian-game/src/save/live.rs) clears dead disposables on sleep |
| Wire conversion & validation | [`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs) |
| Restore | [`live.rs`](../../crates/plutonian-game/src/save/live.rs) applies saved corpse contents when restore policy asks to replace loot |

### Loaded weapon chamber (Gear section)

| Responsibility | Owner |
| --- | --- |
| Live & saved shape | `Equipment`, `WeaponRackStorage`, and `Inventory` (generic over item ID type) |
| Capture, wire conversion & repair | [`sections/gear.rs`](../../crates/plutonian-game/src/save/sections/gear.rs) (unloads chambers that no longer hold a ranged weapon) |
| Restore | [`systems.rs`](../../crates/plutonian-game/src/save/systems.rs) restores the rack; player loading reads inventory and equipment from `Snapshot` |

### What stays untouched for a new leaf

Adding a leaf field inside an existing section does **not** touch:

- File framing or headers ([`header.rs`](../../crates/plutonian-game/src/save/header.rs), [`io.rs`](../../crates/plutonian-game/src/save/io.rs)).
- Inspector assembly or schema output ([`save_inspector.rs`](../../crates/plutonian-save/src/save_inspector.rs)).
- Rest preview, bed orchestration, or night commit ([`rest.rs`](../../crates/plutonian-game/src/save/rest.rs)).
- Area traversal or transfer recovery ([`world/transfer.rs`](../../crates/plutonian-game/src/world/transfer.rs), [`actor_restore.rs`](../../crates/plutonian-game/src/save/sections/actor_restore.rs)).
- Any other section module.
