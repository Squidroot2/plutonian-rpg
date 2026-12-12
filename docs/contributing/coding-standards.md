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

#610 shipped exactly this way, fixed by #612:
`award_experience` passed `&mut journal` to the discovery
syncs every frame,
so the quest journal marked changed
on every idle frame,
journal-gated refreshes reran,
and dialogue mouse input broke
while keyboard kept working.

So, per frame:

- take `&mut` only when the call actually mutates;
- if a helper mutates only sometimes,
  make "did it record" observable at the call site —
  return whether it recorded,
  or bump a semantic revision only on a real change;
- run such helpers under `bypass_change_detection()`,
  and, where consumers still key on the tick,
  call `set_changed()` only on a recorded change —
  never mark a resource that was merely probed,
  drained, or already current.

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
where a gate decides rebuilds:

- a revision counter compared against a `Local` copy —
  `QuestJournal::revision()` in
  [`src/quest.rs`](../../src/quest.rs)
  is bumped by `record()` only when progress changed,
  and `take_completion_xp()` deliberately never bumps it;
- or an availability signature compared for equality —
  `TopicsSignature` in
  [`src/ui/dialogue_ui.rs`](../../src/ui/dialogue_ui.rs)
  (dialogue revision, ordered available topics,
  trade availability, charm rank),
  where a signature-identical record leaves the panel,
  scroll pane, and buttons untouched.

The working precedents sit in `award_experience`
([`src/experience/experience.rs`](../../src/experience/experience.rs)):

- `journal.bypass_change_detection().take_completion_xp()` —
  draining the transient completion reward is not a change;
- the discovery syncs, called on the bypassed journal:
  `sync_discovery_quest` in
  [`src/worm_nest.rs`](../../src/worm_nest.rs)
  and `sync_crossing_discoveries` in
  [`src/crossing/caravan.rs`](../../src/crossing/caravan.rs).
  Both record only on first discovery,
  so `record()` — and the revision bump —
  fire exactly then,
  and idle frames record nothing.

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

## Prefer Headless over Smoke Tests

**Only create a smoke test if it is the only way to test a behavior.**

Smoke tests either must run on a desktop with a GPU 
or in xvfb with software rendering.
xvfb is very slow, so normal CI does not run smoke tests.
Smoke tests should only be a fallback 
when behavior cannot be tested [headless](../../src/headless/headless.rs).

## Unfinished Work must be tracked

**Any use of unused code,`todo!` macro, or 'TODO' comments 
must have a documented issue number for follow-on work**

The lints are set up to produce warnings for unused code or the use of the "todo!" macro. 
These warnings are acceptable temporarily 
as long as there is known follow-on work to address those warnings. 
Same goes for TODO comments, which are not caught by the lints. 

The number for the open github issue that will address the TODO/unused should be captured in the `todo!` string or in a comment.
