# Coding Standards

How code is written in this repository:
the principles behind the patterns,
each with the reasoning that produced it.
`AGENTS.md` holds the hard gates
(commands, verification, the save rule);
this document holds the craft.

A principle earns its place here
when real work demonstrates it —
usually nominated by a pull request's
reflection and approved by Hayden.
When a principle becomes mechanically
checkable, it graduates to a lint
or a test and this entry shrinks
to a pointer at the tool.

## Shared state has one writer

Systems **read** shared state such as
`Equipment` and `Inventory`;
they do not write it.
A change is expressed as a named event,
and an **observer** applies it.

Why: Bevy's B0001 panic is a runtime
conflicting-access error —
a system whose queries overlap
on a component with a mutable access
panics when it runs.
The ranged firing cycle (PR #176)
needed to read gear state constantly
while causing gear changes,
and any direct-write arrangement
panicked or ordered badly.
Observers run at trigger time
with their own query access,
so conflicting views never coexist.
The discipline also makes every
mutation point enumerable:
gear state changes in observers,
in response to named events,
and nowhere else.

In practice: `DischargeChamber`
empties a fired weapon's chamber
and `FinishReload` consumes the pouch
and marks it loaded —
both observers in `src/ranged.rs`,
mirroring the equipment observers.

## Testable mechanics are pure functions

A mechanic that tests need to pin —
a spread roll, a cost curve,
a fraction along a track —
is factored as a deterministic pure
function of its inputs.
Tests pin the function;
live play feeds it sampled inputs.

Why: tests written through seeded
randomness flaked in PR #176
once hip spread became real.
`spread_direction` takes the base
direction, the spread, and two unit
samples explicitly,
so a test can assert an exact
deviation with no seed to manage.
Randomness lives at the call site,
never inside the mechanic.

## State lives on its owner

Put state on the entity that owns it,
including per-actor attack, movement,
and playback state.
Use resources for session-wide state
and shared configuration.
Query capabilities such as `Health`
or `HitReaction`,
and keep species-specific tuning
in enemy definitions,
not in systems.

## Systems are focused; dependencies are explicit

Give each system a focused
responsibility and query only
the data it needs.
Split work into systems when
the stages have clear data
dependencies;
use a helper for steps that need
to run together or share
a single query pass.

Damage flows one way:
attack systems emit `Hit`,
shared systems resolve damage,
emit `ConfirmedHit`,
and mark zero-health entities `Dead`.
Death animation, collider removal,
and corpse expiry are opt-in
through components.

Separate AI decisions,
`FixedUpdate` movement,
and presentation.
Schedule frame attacks
in `CombatSystems::Detect`
and reaction systems after
`CombatSystems::Resolve`.
Gate gameplay by state
and make dependencies between
systems explicit in the schedule.

## Bind at readiness; sync by change detection

Bind animation players
and equipment sockets when
the scene instance becomes ready,
and resolve playback through
the owning entity.
Use change detection to synchronize
equipment and UI,
and skip a component write
when the value is already current.

## Reuse before adding

Look for an existing helper,
component, bundle, or system
before adding a second
implementation.
Share behaviour where the rules
and lifecycle match,
such as scene readiness,
terrain probes, and modal layout.
Keep feature-specific decisions
with the feature that owns them.

## Tuning values are named data

Name gameplay tuning values
and thresholds with constants
or existing configuration fields —
catalog data where a catalog exists.
Include units in names when they
clarify a value, such as seconds,
meters, or animation frames.
Keep related tuning values together.

Avoid magic numbers.
Numeric literals should have
well-named constants, with units
if applicable.
There are reasonable exceptions
to this, like -1, 0, 1,
and 2 for halving.
Do not restate the value
(e.g. `const THOUSAND: u64 = 1000;`)
for the sake of following this rule.

## Comments carry contracts

Use `///` comments where callers
need to understand a contract,
invariant, or lifecycle.
Explain why ordering, thresholds,
or relationships matter when
the code alone does not make
that clear.
Handle expected failures explicitly,
and use `expect` to describe
the violated invariant.
