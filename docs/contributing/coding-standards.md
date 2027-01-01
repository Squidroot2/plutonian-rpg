# Coding Standards

How code is written here.
`AGENTS.md` holds the hard gates;
this document holds the principles behind the patterns and the reasoning needed to apply them to new cases.
A principle graduates to a lint or test when it becomes mechanically checkable.

## Write to the lint denies from the start

The canonical Clippy denies and thresholds live in `[workspace.lints.clippy]` (root `Cargo.toml`) and `clippy.toml`;
read them before writing code so it passes on the first run.
Prefer `#[expect(..., reason = "...")]` over `#[allow(..., reason = "...")]` when a lint is expected to fire so stale suppressions cannot linger;
use reasoned `#[allow]` only when a suppression spans configurations where the lint may legitimately be absent (such as feature-gated or test-only code).

## Shared state has one writer

Systems read shared state (`Equipment`, `Inventory`);
they never write it.
Express a change as a named event and apply it in an observer.
Observers avoid Bevy's B0001 mutable-query overlap panics, keep mutation order explicit, and keep every write site enumerable (for example `DischargeChamber` in [`crates/plutonian-game/src/ranged/ranged.rs`](../../crates/plutonian-game/src/ranged/ranged.rs) and `FinishChamber` in [`crates/plutonian-game/src/ranged/handling.rs`](../../crates/plutonian-game/src/ranged/handling.rs)).

## Gameplay does not import presentation or drivers

Gameplay (`plutonian-game`) must not depend on presentation (`plutonian-ui`), `smoke`, or the app layer (app construction, `shots`, `sim`, and the headless harness).
Shared state and ordering belong in gameplay so UI and drivers import from gameplay (`PlayerMenu` in [`crates/plutonian-game/src/player_menu.rs`](../../crates/plutonian-game/src/player_menu.rs), `PauseInputSystems` in [`crates/plutonian-game/src/pause.rs`](../../crates/plutonian-game/src/pause.rs), `CursorGrabAllowed` in [`crates/plutonian-game/src/camera/camera.rs`](../../crates/plutonian-game/src/camera/camera.rs)).
This one-way crate boundary lets gameplay compile and test headless without UI or driver crates;
do not add dependencies from `plutonian-game` to `plutonian-ui` or the root app crate.

## Testable mechanics are pure functions

Factor mechanics that tests must pin — spread, cost curves, fractions — as deterministic pure functions of their inputs.
Keep randomness at the call site, never inside the mechanic,
so tests assert exact behavior without managing seeds (for example `spread_direction`).

## State lives on its owner

Put per-actor state (attack, movement, playback) on the entity that owns it;
use resources for session-wide state and shared configuration.
Query capabilities such as `Health` or `HitReaction`,
and keep species-specific tuning in enemy definitions rather than in systems.

## Systems are focused; dependencies are explicit

Give each system one responsibility and only the data it needs.
Split at clear data dependencies, or use a helper when steps must share one query pass.
Damage flows one way: attack systems emit `Hit`, shared systems resolve damage and emit `ConfirmedHit`, and zero-health entities receive `Dead`;
death animation, collider removal, and corpse expiry are opt-in components.
Separate AI decisions, `FixedUpdate` movement, and presentation;
schedule frame attacks in `CombatSystems::Detect` and gameplay hit and death reactions in `CombatSystems::React` (after `Resolve`, before `Engagement`) with explicit schedule dependencies;
order reaction consumers on `CombatSystems::React` rather than naming individual reaction systems.

## Bind at readiness; sync by change detection

Bind animation players and equipment sockets when the scene instance becomes ready, and resolve playback through the owning entity.
Synchronize equipment and UI by change detection, and skip component writes when the value is already current.

## Change-detection hygiene for per-frame systems

A per-frame system must not take `&mut` on a shared resource it does not mutate in that call.
Any `DerefMut` on `ResMut` bumps the change tick even when nothing changed, waking every downstream `is_changed()` or `Changed<T>` gate on idle frames.
Spurious marking does more than waste work: UI rebuilds can despawn and respawn entities, breaking picking identity and scroll state (pinned by [`crates/plutonian-ui/src/dialogue_ui.rs`](../../crates/plutonian-ui/src/dialogue_ui.rs)).
Prefer a semantic version counter over change ticks where a gate drives rebuilds.

## Reuse before adding

Look for an existing helper, component, bundle, or system before adding a second implementation.
Share behavior where rules and lifecycles match (scene readiness, terrain probes, modal layout),
while keeping feature-specific decisions with the feature that owns them.

## Tuning values are named data

See [world placements](world-placements.md) for authored positions.

Name tuning values and thresholds as constants or catalog fields, with units in the name when they clarify (seconds, meters, frames), and keep related values together.
Avoid magic numbers beyond trivial exceptions (`-1`, `0`, `1`, and `2` for halving),
and do not restate a literal as a meaningless constant (`const THOUSAND: u64 = 1000;`).

## Comments carry contracts

Use `///` comments where callers need a contract, invariant, or lifecycle,
and explain why an ordering or threshold matters when the code alone does not show it.
Handle expected failures explicitly, and use `expect` to name the violated invariant.

## Unfinished work must be tracked

Any unused code, `todo!()`, or `TODO` comment must cite an open GitHub issue number in the `todo!` string or adjacent comment so follow-on work is tracked.

# Test Standards

## Don't test exact values

Tests must not assert that a tunable constant or catalog field equals a hardcoded value;
read catalog values from the catalog when a test needs them so tuning does not break tests.
Exact values also include presentation and asset internals:
layout pixels, colors, prose sentences, animation clip names, frame numbers, entity identity, and internal indices.

- Bad: "Item requires strength 5" / `node.bottom == px(10)` / full dialogue sentence / "health is `58.0` at rank 50".
- Good: "Background has enough strength to equip starting weapon" / stamina bar shows while spending and hides when full / reply or topic ID matches / damage scales by the catalog-defined amount.

When refactoring, it may be helpful to write tests for exact values. 
Use this only as a temporary check to know that a specific change did not change functionality. 
Do not commit these temporary tests. 
Remove or rework them before committing. 

## Prefer headless over smoke tests

Choose the cheapest layer that can observe the invariant:
pure function first, then headless scenario (`src/headless/headless.rs`),
then desktop smoke only for pixels, real picking or layout, window/focus behavior, or render-target visibility.
Move any smoke assertion that can run headless into headless tests.
Screenshots are review or documentation artifacts, never substitutes for state assertions.
Do not chain unrelated checks into one long smoke scenario where an early failure masks later checks.

## One canonical test per invariant

Every invariant gets one canonical test at one layer, through one entry point.
Do not re-prove the same invariant across multiple input modalities, menus, or layers when they funnel into the same handler;
keep the strongest case and fold unique phases into it.
Before adding a test, search for its invariant by name and behavior and extend an existing canonical test rather than cloning its setup.
A regression test names the bug class it guards and merges into the canonical test when it covers the same invariant.

## Permutations are tables, not test functions

Cases over one guard, helper, or state machine belong as rows in one table-driven test, not one `#[test]` per row.
Loop over cases in a single test (building a fresh app or journal per case when isolation matters),
keeping one representative row per distinct code path and parameterizing fixtures over differing items, species, or phases.

## Don't test trivial or internal behavior

Do not spend tests on guarantees already provided by construction, the type system, or one-line pure functions
(getters, bool-to-enum mappings, arg-parser field reflection, constructor read-backs).
Round-trip tests belong at the layer that owns the format: one kitchen-sink save round-trip plus focused edge cases (empty selection, unknown IDs, loaded chambers).
Do not assert optimizations (idle frames doing nothing, unchanged ticks, skipped reformats).

## Load shipped data at runtime in tests

Do not compile shipped RON catalogs into test builds with `include_str!` or `include_bytes!`.
Read shipped single-file catalogs at runtime through `plutonian_content::test_support::read_shipped` (or `read_shipped_text` when patching raw text),
and modular catalogs through `plutonian_game::content::composition::shipped`,
which resolve from the manifest-relative repository `data/` root regardless of the shell working directory.
Reuse the lazy `OnceLock` caches such as `test_items()` and `test_locations()` for read-only lookups,
and clone into owned local values when a test mutates catalog data.
Keep `TempDataRoot` for tests that need custom roots or file-failure paths.

## Drive scenarios through the harness

Build scenario apps through the shared `test_app` and headless harness builders and spawn helpers;
extract a shared builder when a third test would copy the same setup.
Advance time with bounded conditions (`step_until`) or tick counts derived from the duration under test,
never hardcoded frame counts tuned to current catalog numbers.
Mutate parsed data in fixtures — never string-replace RON or TOML text, which fails silently if the text changes.
Assert on state exposed by the seam (phase, selection, counts, saved fields), not internal indices or entity IDs.
For new scenario setup, default to typed Rust records or edits to parsed catalogs across catalog families;
construct a single record directly when that is all the function consumes.
Keep RON when the behavior under test is parsing, rejection, catalog loading, or adding authored content without Rust registration;
a short standalone predicate or condition may stay in RON when clearer than the Rust equivalent,
but that exception does not extend to surrounding catalog records.
Convert existing non-placement setup opportunistically when working on the relevant tests;
leave other catalog families alone in a scoped conversion, even in files touched there.

## Bad Tests are worse than no tests

Every single test we write needs to be compiled and executed during CI. 
We also need to update tests when the invariants, or assumptions about invariants, change. 
Because of this, be mindful when writing tests and do not write tests just for the sake of it. 

Following the [testing guidance](#test-standards) will keep tests to a high quality. 
If you can't write a high quality test, do not write a low quality test. 

Do not write a test that is more likely to break from an intended change than catch an actual bug. 
Not every function needs a test and its OK to lack coverage when the alternative is to write a fragile test. 

Do not be afraid to delete tests that broke during your implementation. 
Even its easy to fix, if it has to be changed frequently and never catches any bugs, its not worth keeping. 
Always remove a test whose only claim repeats shipped data, implementation details, or another test.

