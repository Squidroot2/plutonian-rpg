# Persistence Ownership and Lifecycle Guide

This guide is the implementation map for adding or changing persisted gameplay state.
For player-visible rules and design doctrine, see [saves.md](../design/saves.md).
For bumping the binary format version and updating golden fixtures, see
[save_version_bump.md](save_version_bump.md) and [golden_saves.md](golden_saves.md).

## Architecture at a glance

Checkpoints use one four-section aggregate,
[`Checkpoint<P, G, A, W>`](../../crates/plutonian-game/src/save/sections/checkpoint.rs),
with two concrete aliases:

- `Snapshot` ([`snapshot.rs`](../../crates/plutonian-game/src/save/snapshot.rs)):
  typed runtime sections (`PlayerCheckpoint`, `GearCheckpoint`, `ActorCheckpoint`, `WorldCheckpoint`).
- `StoredCheckpoint` ([`checkpoint.rs`](../../crates/plutonian-game/src/save/sections/checkpoint.rs)):
  string-keyed wire sections (`StoredPlayer`, `StoredGear`, `StoredActors`, `StoredWorld`).

`bitcode` encodes `StoredCheckpoint` directly once into the file payload.
[`InspectorDocument`](../../crates/plutonian-game/src/save/io.rs) wraps the same `StoredCheckpoint`
with `format_version` and `#[serde(flatten)]`,
so the binary payload and JSON schema share one definition with no second schema to keep in step.

## Field ownership table

### Durable checkpoint sections

| Section | Owning module | Persisted fields |
| --- | --- | --- |
| **Player** | [`sections/player.rs`](../../crates/plutonian-game/src/save/sections/player.rs) | `player_name`, `checkpoint_bed`, `background`, `appearance` (`WireAppearance`), `order_rank`, `journal`, `progression`, `powers`, `recipes`, `meal`, `discovered_locations`, `visited_areas` |
| **Gear** | [`sections/gear.rs`](../../crates/plutonian-game/src/save/sections/gear.rs) | `inventory`, `equipment` (including per-slot `loaded` chambers), `chests`, `weapon_rack` (including per-slot `loaded` chambers), `scrip`, `equipped_consumable`, `lantern` |
| **Actors** | [`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs) | `encounters`, sparse consequential `corpse_loot` (item stacks and `scrip`), persistent `npcs` (including dead non-Nemi `corpse_loot`), `experience` (`player`, `npc_contributions`, `encounter_contributions`) |
| **World** | [`sections/world.rs`](../../crates/plutonian-game/src/save/sections/world.rs) | `dungeons`, `waystones`, loose `pickups`, `collected_pickups`, `merchants`, `world` (`hostile_groups`, `unlocked_shops`, `day`, `last_kill_days`, `gathered_pickup_days`, `auditor_meeting_day`) |

### Runtime-only absent-Area records

[`LiveAreaRecords`](../../crates/plutonian-game/src/save/live.rs) keeps in-memory state
for Areas that are not currently resident.
It is independent of `RunSave` and is replaced whenever a session starts or loads.

| Record | Owning type | Runtime-only fields not written to disk |
| --- | --- | --- |
| Absent encounter | `LiveEncounter` ([`live.rs`](../../crates/plutonian-game/src/save/live.rs)) | `ActorRecord::Captured` (`scale`, exact `health`, `maximum`, `recovery_wait`), disposable `corpse_loot`, `corpse_drop` fall progress |
| Absent NPC | `LiveNpc` ([`live.rs`](../../crates/plutonian-game/src/save/live.rs)) | `ActorRecord::Captured` (exact pose/scale/health/recovery delay), caravan `homebound` progress |
| Absent merchant | `Merchant` clone ([`live.rs`](../../crates/plutonian-game/src/save/live.rs)) | Full component baseline stock and purse so later restocks remain independent |
| Absent Area extras | `LiveAreaState` ([`live.rs`](../../crates/plutonian-game/src/save/live.rs)) | `caravan` convoy pose/state and Crossing `gate_elapsed` lift progress |

### Intentionally transient state

These values are never written to a checkpoint and are cleared or rebuilt on load and committed nights:

- Active UI state, input, dialogue, camera orbit, and notices
  (reset via `SessionReset` and [`reset_session`](../../crates/plutonian-game/src/save/systems.rs)).
- Temporary `ActorStatuses`, reservations, cooldowns, and `StatusEventLog`
  (cleared in `commit_sleep_effects`, `reset_session`, and `restore_actors`).
- Transient thrown bombs (`ClearTransientBombs`).
- Repeating `NpcRoute` patrol progress
  (calm living patrollers restart at their authored post on load and re-entry).
- Current player health, stamina, Uumma, and living actor health
  (restored living actors rebuild at full pools from confirmed ranks and catalog stats).
- Runtime entity IDs, asset handles, and live-only Area instance records.

## Lifecycle traces

### Resident → absent → checkpoint → disk → load → first visit

1. **Resident → absent**:
   [`capture_area_records`](../../crates/plutonian-game/src/save/live.rs) snapshots resident encounters,
   loose pickups, named NPCs, merchants, caravan state, and Crossing gate elapsed time into `LiveAreaRecords`
   and marks the Area absent.
   Tested by `equivalent_resident_and_absent_inputs_produce_identical_checkpoints`
   ([`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs))
   and `live_records_rebuild_absent_areas_without_awarding_credit`
   ([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs)).
2. **Absent + resident → checkpoint**:
   [`coordinate_rest`](../../crates/plutonian-game/src/save/rest.rs) prepares a `PreparedNight`
   without mutating live state.
   For `RestMode::SleepAndSave`, `save_prepared_night` calls
   [`assemble_bed_snapshot`](../../crates/plutonian-game/src/save/systems.rs).
   `LiveAreaRecords::project_absent_actors` runs first and
   [`project_resident_actors`](../../crates/plutonian-game/src/save/capture.rs) runs second
   inside [`ActorCheckpointBuilder`](../../crates/plutonian-game/src/save/sections/actors.rs),
   so resident records supersede absent ones by stable ID.
   [`WorldCheckpoint::capture`](../../crates/plutonian-game/src/save/sections/world.rs) merges
   absent and resident loose pickups and merchants using the same `Turnover`.
   Tested by `morning_matches_reloaded_checkpoint_across_resident_and_absent_areas`
   ([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs))
   and `saved_morning_live_morning_and_death_reload_match_across_domains`
   ([`tests/sleep_and_clock.rs`](../../crates/plutonian-game/src/save/tests/sleep_and_clock.rs)).
3. **Checkpoint → disk**:
   [`SaveSlot::save`](../../crates/plutonian-game/src/save/slot.rs) calls
   `Snapshot::check_bed_write` (running `apply_catalogs` on a clone),
   then [`write_save`](../../crates/plutonian-game/src/save/io.rs) encodes `StoredCheckpoint`
   with `bitcode`, prepends [`FileHeader`](../../crates/plutonian-game/src/save/header.rs),
   writes a unique `.tmp` file, calls `sync_all`, and atomically renames it into place.
   Only after a successful write does `SaveSlot::save` update `RunSave` and `SaveSlot::active`,
   and only then does `PreparedNight::commit` apply live morning turnover.
   Tested by `bed_save_merges_absent_records_and_failed_save_preserves_live_state`
   ([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs)),
   `failed_bed_save_leaves_state_and_files_unchanged`
   ([`tests/bed_target_and_errors.rs`](../../crates/plutonian-game/src/save/tests/bed_target_and_errors.rs)),
   and `a_bed_write_that_could_not_be_loaded_changes_nothing`
   ([`tests/resolution.rs`](../../crates/plutonian-game/src/save/tests/resolution.rs)).
4. **Disk → load**:
   Listing reads only headers through [`SaveFile::open`](../../crates/plutonian-game/src/save/io.rs)
   in [`SaveSlot::refresh`](../../crates/plutonian-game/src/save/slot.rs).
   Selection calls [`SaveSlot::load_into`](../../crates/plutonian-game/src/save/slot.rs) →
   `load_selected` → `SaveFile::decode` (checks preview matches payload and calls `Snapshot::is_valid`) →
   `Snapshot::resolve_for_load` (calls `apply_catalogs` before touching `RunSave`).
   On failure, `SaveSlot::error` is updated and the active save, rollback checkpoint, and world remain unchanged.
   Tested by `discovery_reads_the_header_and_nothing_more`
   ([`tests/file_format.rs`](../../crates/plutonian-game/src/save/tests/file_format.rs)),
   `loading_rejects_unknown_recipes_without_replacing_checkpoint`
   ([`tests/player_checkpoint.rs`](../../crates/plutonian-game/src/save/tests/player_checkpoint.rs)),
   and `bed_saves_coexist_and_loading_an_older_save_preserves_its_checkpoint`
   ([`tests/quests_and_session.rs`](../../crates/plutonian-game/src/save/tests/quests_and_session.rs)).
5. **Load → startup Area and first visit**:
   Entering `GameState::Loading` runs [`reset_session`](../../crates/plutonian-game/src/save/systems.rs),
   which clears transient state, seeds `RespawnClock`, `CollectedPickups`, chests, weapon rack,
   waystones, dungeon progress, and calls `LiveAreaRecords::for_new_session`
   to seed every absent Area with `ActorRecord::Checkpoint` records.
   Transitioning `Loading` → `Playing` runs `restore_actors` → `restore_checkpoint` →
   [`restore_checkpoint_actors`](../../crates/plutonian-game/src/save/live.rs).
   Subsequent Area visits call [`restore_area_records`](../../crates/plutonian-game/src/save/live.rs)
   with `LiveRestoreMode::Reentry`.
   Both paths decide actor pose, health, recovery wait, and loot replacement through
   [`encounter_restore`](../../crates/plutonian-game/src/save/sections/actor_restore.rs) and
   [`npc_restore`](../../crates/plutonian-game/src/save/sections/actor_restore.rs).
   Tested by `checkpoint_actors_rebuild_alike_on_startup_and_first_visit_until_recaptured`
   ([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs))
   and `first_entry_after_checkpoint_load_restores_absent_pickups`
   ([`area_instances.rs`](../../src/headless/area_instances.rs)).

### Failed transfer (exact recovery)

When an Area transfer fails after departure capture,
[`world/transfer.rs`](../../crates/plutonian-game/src/world/transfer.rs) rebuilds the departure Area
with `LiveRestoreMode::Recovery` instead of `LiveRestoreMode::Reentry`.
In `Recovery`, `encounter_restore` and `npc_restore` keep the captured pose, scale, exact wounded health,
and remaining `HealthRecovery` wait instead of applying re-entry resets or regenerating health.
Tested by `live_recovery_restores_exact_health_and_pose_without_reentry_resets`
and `failed_transfer_recovery_keeps_the_remaining_health_recovery_delay`
([`tests/live_records.rs`](../../crates/plutonian-game/src/save/tests/live_records.rs)),
and `a_wound_taken_after_a_checkpoint_first_visit_survives_a_failed_transfer_back`
([`area_instances.rs`](../../src/headless/area_instances.rs)).

### Death reload

`request_game_over` ([`player/player.rs`](../../crates/plutonian-game/src/player/player.rs))
transitions to `GameState::GameOver` before `coordinate_rest` runs,
so death takes priority over any queued bed request.
On Continue ([`death_screen.rs`](../../crates/plutonian-ui/src/death_screen.rs)),
the app transitions to `GameState::Loading`,
running `reset_session` and `restore_actors` from the active `RunSave` checkpoint
(or restarting fresh when no save has been made yet).
Tested by `death_takes_priority_over_a_bed_request`
([`tests/bed_target_and_errors.rs`](../../crates/plutonian-game/src/save/tests/bed_target_and_errors.rs)),
`fresh_run_death_before_first_save_reloads_at_the_starting_point`
([`inn.rs`](../../src/headless/crossing/inn.rs)),
and `transfer_sleep_save_load_loot_and_death_reload_keep_exact_remainder`
([`tests/corpse_loot.rs`](../../crates/plutonian-game/src/save/tests/corpse_loot.rs)).

## Key boundaries

### Preview versus commit

- **Preview** ([`RestPreviews`](../../crates/plutonian-game/src/save/rest.rs),
  `preview_rest`, `check_bed_eligibility`, `project_rest`):
  read-only.
  Checks combat, bed eligibility, and inn refusals,
  and projects quest XP, level-ups, and point balances on clones so the sleep menu and allocation draft
  can display the morning without mutating anything.
  A preview never authorizes a commit.
- **Commit** ([`coordinate_rest`](../../crates/plutonian-game/src/save/rest.rs)):
  drains all bed request messages (`RestRequest`, `SaveAtBed`, `SleepWithoutSaving`),
  revalidates state, combat, bed eligibility, and any confirmed allocation against a fresh projection,
  builds one owned `PreparedNight` (with one `Turnover`),
  writes and validates the file first for `SleepAndSave`,
  and consumes that same `PreparedNight` once in `PreparedNight::commit`.
  Both bed actions share this single path.
  Tested by `preview_refuses_exactly_what_the_coordinator_refuses` and
  `preview_projects_spendable_points_without_changing_anything`
  ([`tests/rest_preview.rs`](../../crates/plutonian-game/src/save/tests/rest_preview.rs)).

### Load adjustment versus strict fixture validation

`Snapshot::apply_catalogs` ([`snapshot.rs`](../../crates/plutonian-game/src/save/snapshot.rs))
is the single catalog-resolution pass, invoked differently by each entry point:

- **Inspect** (`read_document` / `plutonian-save inspect`):
  decodes and checks structure (`is_valid`) only;
  runs no catalog checks or adjustments, so it shows what is stored on disk.
- **Runtime load** (`Snapshot::resolve_for_load`):
  runs `apply_catalogs` directly, keeping permitted adjustments:
  unloading chambers that cannot hold a charge,
  unequipping gear that no longer fits its slot or confirmed ranks (`GearCheckpoint::apply_item_rules`),
  and pruning retired placement/cooldown entries (`prune_placements`).
- **Bed write** (`Snapshot::check_bed_write`):
  runs `apply_catalogs` on a clone so an unloadable morning writes no file,
  while preserving the prepared morning as written.
- **Fixture creation** (`Snapshot::check_fixture` / `plutonian-save create`):
  runs strict `validate_placements` on actors and world first (rejecting retired or non-renewing IDs
  instead of silently dropping them),
  then runs `check_bed_write` on a clone,
  and confirms the decoded JSON matches the input JSON exactly.

Tested by `entry_points_resolve_saved_references_under_their_own_rules`
([`tests/resolution.rs`](../../crates/plutonian-game/src/save/tests/resolution.rs)).

### Header changes and no migrations

[`FileHeader`](../../crates/plutonian-game/src/save/header.rs) is a fixed 128-byte uncompressed header
starting with `HEADER` (`b"PLUT"` plus a little-endian `u32` version in
[`save.rs`](../../crates/plutonian-game/src/save/save.rs)).
Within the #1338 consolidation series, **PR #1423** (`7df18cbc`, `#1340`) was the single PR
that changed the header by introducing `header.rs` and widening the format version to `u32`.

There are no migrations, legacy readers, or version shims.
Any save whose header version, codec, length, or preview disagrees with the current format
is rejected as unreadable and can be deleted from the picker.

## Worked examples

### Example 1: Remaining corpse scrip

Remaining corpse scrip (`SavedCorpseLoot::scrip`) lives inside the **Actors** section:

| Step | Where it lives |
| --- | --- |
| Live & wire type | `CorpseLoot` (gameplay component) and [`SavedCorpseLoot`](../../crates/plutonian-game/src/save/types.rs) (`stacks`, `scrip`, `is_empty`, `clear`, `try_map_items`, `from_live`, `apply_to`) |
| Capture & clearing | `ActorCheckpointBuilder::project_encounter` and `project_npc` ([`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs)) project whole `LootRef` values and clear stale entries by ID first; `apply_sleep` in [`live.rs`](../../crates/plutonian-game/src/save/live.rs) calls `record.corpse_loot.clear()` for dead disposables |
| Wire conversion | `wire_corpse_loot` and `parse_corpse_loot` ([`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs)) delegate to `SavedCorpseLoot::try_map_items` |
| Validation | `ActorCheckpoint::is_valid` and `validate_placements` ([`sections/actors.rs`](../../crates/plutonian-game/src/save/sections/actors.rs)) |
| Restore | `restore_encounter_entity` and `restore_npc_entity` ([`live.rs`](../../crates/plutonian-game/src/save/live.rs)) call `record.corpse_loot.apply_to(&mut loot)` when `ActorRestore::replace_loot` is true |

### Example 2: Loaded weapon chamber

Loaded weapon chambers (`Equipment::loaded`, `WeaponRackStorage::loaded`, `InventoryEntry::contents`)
live inside the **Gear** section:

| Step | Where it lives |
| --- | --- |
| Live & wire type | `Equipment`, `WeaponRackStorage`, and `Inventory`, each parameterized by item key type (`ItemKind` in runtime, `String` on wire) |
| Capture | `GearCheckpoint::capture` ([`sections/gear.rs`](../../crates/plutonian-game/src/save/sections/gear.rs)) clones the gear values directly |
| Wire conversion | `GearCheckpoint::to_stored` and `from_stored` ([`sections/gear.rs`](../../crates/plutonian-game/src/save/sections/gear.rs)) preserve `equipment.loaded`, `weapon_rack.loaded`, and `entry.contents` |
| Validation & repair | `GearCheckpoint::apply_item_rules` ([`sections/gear.rs`](../../crates/plutonian-game/src/save/sections/gear.rs)) unloads chambers on equipment and weapon rack slots that no longer hold a ranged weapon |
| Restore | `reset_session` restores `weapon_rack` directly ([`systems.rs`](../../crates/plutonian-game/src/save/systems.rs)); `Snapshot::player_loadout` supplies `inventory` and `equipment` to player loading |

### What stays untouched for a new leaf field

Adding a leaf field inside an existing section does **not** require changing:

- File framing or header layout ([`header.rs`](../../crates/plutonian-game/src/save/header.rs), [`io.rs`](../../crates/plutonian-game/src/save/io.rs)).
- Inspector assembly or schema generation ([`save_inspector.rs`](../../crates/plutonian-save/src/save_inspector.rs)).
- Bed orchestration, rest preview, or night commit ([`rest.rs`](../../crates/plutonian-game/src/save/rest.rs)).
- Generic Area traversal or transfer recovery ([`world/transfer.rs`](../../crates/plutonian-game/src/world/transfer.rs), [`sections/actor_restore.rs`](../../crates/plutonian-game/src/save/sections/actor_restore.rs)).
- Other sections' modules.
