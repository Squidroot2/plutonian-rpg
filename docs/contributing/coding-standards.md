# Coding Standards

How code is written here.
`AGENTS.md` holds the hard gates;
this document holds the principles
behind the patterns, with the
reasoning needed to apply them
to cases the text does not name.
A principle graduates to a lint
or a test when it becomes
mechanically checkable.

## Write to the lint denies from the start

**The lint set is canonical in
`[workspace.lints.clippy]`
(root `Cargo.toml`) and
`clippy.toml`.
Read it before writing code
and write code that passes
on the first clippy run.
This summary loses to the
config on any disagreement.**

The denies that shape code:
no `as` casts and no
`.az`/`.cast` — checked casts
with an `expect` justification,
or total variants such as
`saturating_as`;
no `unwrap` — `expect` names
the violated invariant;
no function over 150 lines;
the `perf` group denied;
every `#[allow]` and `#[expect]`
carries a `reason` naming the
reader or the invariant, not
the lint name (`allow_attributes_without_reason`
denied).
Prefer `#[expect(..., reason = "...")]`
when a lint is expected to fire:
it warns if the suppression
stops being needed, so stale
exceptions cannot linger.
A reasoned `#[allow(..., reason = "...")]`
is still appropriate when a
suppression must cover configurations
in which the warning may
legitimately be absent, such
as test-only or feature-gated
code, where `#[expect]` would
become an unfulfilled expectation.
Both forms require a `reason`.
Meeting the lints only at
verification means rewriting
finished code to satisfy them;
knowing the set up front
is cheaper than the churn.

## Shared state has one writer

**Systems read shared state
(`Equipment`, `Inventory`);
they never write it.
Express a change as a named
event; an observer applies it.**

Bevy panics (B0001) when a
system's queries overlap
a component with a mutable
access, and writes from several
systems order badly besides.
Observers run at trigger time
with fresh query access,
and every mutation point
stays enumerable.
In code: the `DischargeChamber` observer in
[`src/ranged/ranged.rs`](../../src/ranged/ranged.rs)
and the `FinishChamber` observer in
[`src/ranged/handling.rs`](../../src/ranged/handling.rs),
mirroring the equipment observers.

## Gameplay does not import presentation or drivers

**Gameplay modules do not import from
`ui`, `smoke` or the app layer
(app construction, `shots`, `sim`
and the headless harness).
State and ordering that both sides need
belong to gameplay,
and the UI or driver imports them:
`PlayerMenu` in
[`src/player_menu.rs`](../../src/player_menu.rs),
`PauseInputSystems` in
[`src/pause.rs`](../../src/pause.rs),
`CursorGrabAllowed` in
[`src/camera/camera.rs`](../../src/camera/camera.rs).**

The layers are meant to become separate crates,
where an import in the wrong direction is a dependency cycle
([#1009](https://github.com/Squidroot2/plutonian-rpg/issues/1009)).
A dependency in one direction also lets gameplay
run headless and be tested without screens.
Some older imports of `ui` remain;
#1012, #1013 and #1014 remove them,
so do not add more.

## Testable mechanics are pure functions

**Factor a mechanic tests
must pin — spread, cost
curves, fractions — as
a deterministic pure function
of its inputs.
Randomness lives at the
call site, never inside it.**

Tests through seeded randomness
flaked once spread gained
real inputs.
`spread_direction` takes its
samples explicitly, so a test
asserts an exact deviation
with no seed to manage.

## State lives on its owner

**Put state on the entity
that owns it, including
per-actor attack, movement,
and playback state.
Resources hold session-wide
state and shared configuration.**

Query capabilities such as
`Health` or `HitReaction`;
keep species-specific tuning
in enemy definitions,
not in systems.

## Systems are focused; dependencies are explicit

**Give each system one
responsibility and only
the data it needs.
Split at clear data
dependencies; use a helper
when steps must run together
or share one query pass.**

Damage flows one way:
attack systems emit `Hit`,
shared systems resolve damage
and emit `ConfirmedHit`,
and zero-health entities
are marked `Dead`.
Death animation, collider
removal, and corpse expiry
are opt-in through components.
Separate AI decisions,
`FixedUpdate` movement,
and presentation;
schedule frame attacks
in `CombatSystems::Detect`
and reactions after
`CombatSystems::Resolve`,
with dependencies explicit
in the schedule.

## Bind at readiness; sync by change detection

**Bind animation players
and equipment sockets when
the scene instance becomes
ready, and resolve playback
through the owning entity.
Synchronize equipment and UI
by change detection,
and skip a component write
when the value is already
current.**

## Change-detection hygiene for per-frame systems

**A per-frame system must not take `&mut` on a shared
resource it does not mutate in that call.
Taking `&mut` — including passing `&mut res` to a helper
that takes `&mut T`, or any `DerefMut` of a `ResMut` —
bumps the resource's change tick
whether or not anything changed.
Every downstream `is_changed()` or `Changed<T>` gate
then reruns on idle frames.**

Spurious marking is not only wasted work.
UI gates keyed on `is_changed()`/`Changed<T>` refresh work
that may despawn and respawn entities,
so an idle frame can break picking identity
and scroll state, not just cost a rebuild.
The dialogue panel tests pin this:
idle award frames must leave the panel, its buttons,
and the journal's change tick untouched
([`src/ui/dialogue_ui.rs`](../../src/ui/dialogue_ui.rs)).

Prefer a semantic version over the change tick
where a gate decides rebuilds

## Reuse before adding

**Look for an existing helper,
component, bundle, or system
before adding a second
implementation.**

Share behaviour where the rules
and lifecycle match, such as
scene readiness, terrain probes,
and modal layout.
Keep feature-specific decisions
with the feature that owns them.

## Tuning values are named data

**Name tuning values and
thresholds as constants or
configuration/catalog fields,
with units in the name when
they clarify (seconds, meters,
animation frames).
Keep related values together.**

Avoid magic numbers beyond
trivial exceptions (-1, 0, 1,
and 2 for halving),
and do not restate a value
as a constant
(`const THOUSAND: u64 = 1000;`)
to satisfy the rule.

## Comments carry contracts

**Use `///` comments where
callers need a contract,
invariant, or lifecycle —
and why an ordering or
threshold matters when the
code alone does not show it.**

Handle expected failures
explicitly, and use `expect`
to describe the violated
invariant.

## Don't test exact values

**Tests should not be ensuring that particular constant 
or value from a catalog is a particular value**

The purpose of putting numbers in a catalog or a tunable constant 
is that they may change in the future. 
Tests shouldn't break during tuning.
Tests should only use catalog values if they read them from the catalog

Bad Test: Item requires strength 5
Good Test: Background has enough strength to equip starting weapon

Exact values include more than catalog numbers.
Layout pixels, gaps, and anchoring are presentation.
Colors, borders, and alpha are presentation.
Full label and prose sentences are presentation:
assert the state they carry, not their phrasing.
Animation clip names, frame numbers, and node identity
are asset internals.
Entity identity, internal indices, and file counts
are implementation details.

Bad Test: `node.bottom == px(10)`
Good Test: the stamina bar shows while spending
and hides at full stamina.

Bad Test: dialogue text contains the full authored sentence
Good Test: the reply id, notice id, or selected topic matches

Bad Test: health is exactly `58.0` at rank 50
Good Test: damage changes by the catalog-scaled amount,
read from the catalog in the test.

## Prefer Headless over Smoke Tests

**Only create a smoke test if it is the only way to test a behavior.**

Smoke tests either must run on a desktop with a GPU 
or in xvfb with software rendering.
xvfb is very slow, so normal CI does not run smoke tests.
Smoke tests should only be a fallback
when behavior cannot be tested [headless](../../src/headless/headless.rs).

Choose the cheapest layer that can observe the invariant:
pure function first,
then headless scenario,
then smoke only for pixels, real picking or layout,
window or focus behaviour, and render-target visibility.
A smoke step whose asserts run headless belongs headless;
the smoke step keeps only the rendering or picking part.
Screenshot captures are documentation or review artifacts.
Capture only what someone will inspect,
and never use a capture as a substitute
for a state assertion.
Do not chain unrelated checks into one long smoke scenario
where an early failure masks every later check.

## One canonical test per invariant

**Every invariant gets one canonical test
at one layer, through one entry point.**

Re-proving the same invariant through
another entry point or input modality
(keyboard and mouse, title and pause,
sleep and save and load and death rollback)
is duplication, not coverage,
when both paths funnel into the same handler.
Keep the strongest case,
which is usually the one that also exercises refresh,
persistence, or the real picking path,
and fold any unique phase into it.
The same applies across layers:
a flow gets one canonical integration test,
not a unit version, a headless version,
and a smoke version staging the same steps.

Before adding a test,
search for its invariant by name and by behaviour.
If a canonical test exists,
extend it with a phase or a table row
instead of cloning its setup.
A new test must be able to say
which behaviour it alone covers.
If it cannot,
it is a variant of the canonical test,
and belongs inside it.
A regression test for a bug fix names the bug class
it guards in its test name or a comment,
and merges into the canonical test
when it covers the same invariant.

## Permutations are tables, not test functions

**Cases over one guard, helper, or state machine
are rows in one table-driven test,
not one `#[test]` per row.**

Refused-while-blocked matrices,
cancel-via-each-action lists,
loader default and reject cases,
catalog validation mutations,
and death-by-quest-type matrices
all share one setup and one assertion shape.
Loop over the cases in one test,
building a fresh app or journal per case
where isolation matters.
Distinct code paths still each get a representative row:
table-driven does not mean one case total.
Parameterize the fixture over the differing values
(item, attribute, warning, phase)
instead of copying the whole test for each species,
item, or screen.

## Don't test trivial or internal behaviour

**Don't spend tests on what construction,
the type system, or a one-line pure function
already guarantees.**

That includes getters and field read-backs,
bool-to-enum mappings,
arg-parser flags setting their own field,
CLI help and required-argument reflection,
and constructor tests that assert
inserted values come back out.
Round-trip tests belong at the layer that owns the format:
one kitchen-sink save round-trip,
plus focused cases only for fields
with real edges (empty selection, unknown ids, loaded chambers).

Don't assert optimizations as if they were behaviour:
idle frames doing nothing,
entities or change ticks staying stable,
labels not being reformatted,
or a system not running on a frame.
Such a test is allowed only when it pins a named
regression mechanism —
for example spurious change-tick marking breaking
picking identity, as in
[Change-detection hygiene](#change-detection-hygiene-for-per-frame-systems) —
and the test comment names that mechanism.
Otherwise assert the user-visible outcome
on the frames where something does happen.

## Drive scenarios through the harness

**Build scenario apps through the shared test builders
and wait on conditions, not frame counts.**

Reuse the `test_app` and headless harness builders
and the per-species or per-item spawn helpers.
When a third test copies the same setup,
extract the builder instead of cloning it a third time.
Drive time with the harness's bounded condition helper
(`step_until`),
or with tick counts derived from the duration under test.
Fixed loops tuned to today's catalog values
(125 ticks for a 2.5 s reload)
and short physics-sync loops
break on tuning and schedule changes
without signalling a behaviour change.

Mutate parsed data in fixtures.
Never string-replace RON or TOML fixture text:
a replace that stops matching fails silently
and the test then proves nothing.
Assert on the state the seam exposes
(phase, selection, counts, saved fields),
not on internal indices, entity ids,
or helper-internal slices.

## Unfinished Work must be tracked

**Any use of unused code,`todo!` macro, or 'TODO' comments 
must have a documented issue number for follow-on work**

The lints are set up to produce warnings for unused code or the use of the "todo!" macro. 
These warnings are acceptable temporarily 
as long as there is known follow-on work to address those warnings. 
Same goes for TODO comments, which are not caught by the lints. 

The number for the open github issue that will address the TODO/unused should be captured in the `todo!` string or in a comment.
