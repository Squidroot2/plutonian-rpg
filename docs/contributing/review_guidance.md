# Review guidance

Shared rubric for every reviewer of the plutonian-rpg repository, human or automated.
Reviewer-specific files point here for the checks and keep only their own input, trust, and output contracts.

## Bugs

The primary focus: logic errors, off-by-one mistakes, missing or wrong guards, unreachable paths, edge cases, race conditions, security issues, and broken error handling that swallows failures or panics unexpectedly.

## Saved state

The highest-risk class of change.
If the diff touches saved state, sleep, or entity lifetime:
trace the full sequence across every persistence boundary the change touches —
Sleep, Sleep and Save, bed save, load, and death-reload —
including interleavings such as act, then sleep without saving, then save, then load.
A despawn, clear, or effects commit that writes no snapshot deletes from the saved record:
never assume state held only in memory survives a boundary.
Saved state is sparse:
prefer an id-keyed map holding only entities with something to record over a field stored on every entity.
A fix in this class needs a regression test that plays the whole interleaving and asserts the state after load,
not only right after the action.

## Design-doc staleness

Check in both directions:
sentences in the design documents that the diff makes false,
and document claims the diff contradicts.
A decision recorded in `docs/design/` is settled:
do not flag the decision itself;
flag code that diverges from it and cite the document.

## Standing rules

Violations are findings even when the code works:

- Code follows `docs/contributing/coding-standards.md`.
- Save version bumps are relative (one above the current version when the change lands) and never hardcoded in prose.
- No migrations or legacy save decoders without the repo owner's explicit request.
- If the save format changes, `docs/contributing/save_version_bump.md` is followed in full.
- For animation and interaction changes, tests play the full action sequence and assert state after each step, not only a steady-state end assertion.

## Structure and behavior

Check that new code fits existing patterns, reuses established abstractions instead of adding a second implementation, and flattens excessive nesting with early returns or extraction.
Raise behavioral changes, especially when possibly unintentional.

## Performance

A game runs against a frame budget, so per-frame cost is a defect here:

- Per-frame work scaling with entity or item counts when it could run on change, on an event, or be cached.
- Systems recomputing unchanged state every frame instead of using `Changed<T>`,
  or writing unchanged values that mark components changed and wake downstream systems.
- Frame-path allocations (`Vec`, `String`, `format!`, cloning collections) where a reused buffer, `Local` scratch value, or event would do.
- Structural changes in hot paths (spawning, despawning, inserting/removing components in a per-frame loop) that force archetype moves and command flushes;
  frequent short-lived entities want batching or pooling.
- Unnecessary `&mut` query access where `&` suffices, widening change tracking and blocking parallel scheduling.
- Blocking I/O, file access, or heavy logging on the frame path.
- Per-entity material or mesh duplication where a shared asset handle would batch, or mutating assets per frame.
- `O(n^2)` on unbounded data.

## Before flagging something

Be certain before calling something a bug, and investigate when unsure.
Only review the changes; do not review unmodified pre-existing code.
Do not invent hypothetical problems: when an edge case matters, explain the realistic scenario where it breaks.
Check the design documents and linked issue before calling a design decision a bug;
a recorded decision is settled doctrine, so flag divergences from it and cite the source.
Do not be a zealot about style: verify a convention is actually violated,
accept simpler deviations when justified (though excessive nesting remains a legitimate concern),
and leave formatting and lint feedback to the existing automated checks.
