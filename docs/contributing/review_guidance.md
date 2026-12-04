# Review guidance

Shared rubric for every reviewer of the plutonian-rpg repository,
human or automated.
Reviewer-specific files point here for the checks
and keep only their own input, trust, and output contracts.

## Bugs

The primary focus.
Logic errors, off-by-one mistakes, incorrect conditionals.
If-else guards: missing guards, incorrect branching, unreachable code paths.
Edge cases: null, empty, or undefined inputs, error conditions, race conditions.
Security issues: injection, auth bypass, data exposure.
Broken error handling that swallows failures,
throws unexpectedly,
or returns error types that are not caught.

## Saved state

The highest-risk class of change. If the diff touches saved state,
sleep, or entity lifetime:
trace the full sequence across every persistence boundary the change touches,
Sleep, Sleep and Save, bed save, load, and death-reload,
including interleavings such as act, then sleep without saving,
then save, then load.
A despawn, clear, or effects commit that writes no snapshot
deletes from the saved record:
never assume state held only in memory survives a boundary.
Saved state is sparse:
prefer an id-keyed map holding only entities with something to record,
over a field stored on every entity.
A fix in this class needs a regression test
that plays the whole interleaving and asserts the state after load,
not only right after the action.

## Design-doc staleness

Check in both directions.
Sentences in the design documents that the diff makes false.
Document claims the diff contradicts.
A decision recorded in `docs/design/` is settled:
do not flag the decision itself;
flag code that diverges from it, and cite the document.

## Standing rules

Violations are findings even when the code works.
Code follows all rules from `docs/contributing/coding-standards.md`.
Save version bumps are relative,
one above the version current when the change lands,
and are never hardcoded in prose.
No migrations or legacy save decoders
without the repo owner's explicit request.
If the save format changes,
the checklist in `docs/contributing/save_version_bump.md`
is followed in full.

## Tests

For animation and interaction changes,
tests play the full action sequence
and assert the state after each step,
not only a steady-state end assertion.

## Structure

Does the code fit the codebase?
It follows existing patterns and conventions.
It uses the established abstractions instead of adding a second implementation.
Excessive nesting is flattened with early returns or extraction.

## Performance

A game runs everything against a frame budget,
so per-frame cost is a defect here
in a way it is not in most applications.
Work in a per-frame system that scales with entity or item counts
when it could run on change, on an event, or be cached,
and systems that recompute unchanged state every frame
instead of using change detection (`Changed<T>`),
or guarding their writes so an unchanged value
does not mark a component changed and wake downstream systems.
Allocations on the frame path:
building `Vec`s or `String`s, `format!`,
or cloning collections inside systems that run every frame,
where a reused buffer, a `Local` scratch value, or an event would do.
Structural changes in hot paths:
spawning, despawning, or inserting and removing components
in a per-frame loop forces archetype moves and command flushes.
Frequent short-lived entities want batching or pooling.
Unnecessary mutable query access,
`&mut` where `&` suffices:
it widens change tracking
and blocks the scheduler from running other systems in parallel.
Blocking I/O, file access, or heavy logging on the frame path.
Per-entity material or mesh duplication
where a shared asset handle would batch,
and mutating assets per frame.
`O(n^2)` on unbounded data.

## Behavior changes

If a behavioral change is introduced, raise it,
especially when it is possibly unintentional.

## Before flagging something

Be certain.
To call something a bug, be confident it actually is one.
Only review the changes;
do not review pre-existing code that was not modified.
Do not flag something as a bug when unsure;
investigate first.
Do not invent hypothetical problems.
When an edge case matters,
explain the realistic scenario where it breaks.
When more context is needed to be sure, get it.
Check the design documents and the linked issue
before calling a design decision a bug;
a recorded decision is settled doctrine,
so flag a divergence from it and cite the source.
Do not be a zealot about style.
When checking code against conventions,
verify the code is actually in violation.
Some apparent violations are acceptable
when they are the simplest option.
Excessive nesting is a legitimate concern
regardless of other style choices.
Leave style, formatting, and lint feedback
to the existing checks;
do not report them as findings.
