# Creating issues

An issue in this repo is a task specification for an agent.
It is read by whoever implements it, often with no further context,
so it must stand on its own.
These rules keep every issue in the same shape,
no matter which agent wrote it.

## Structure

- Sections in this order:
  Context, Sequencing, the specification, Acceptance criteria.
- Sequencing goes immediately after Context, near the top — never at the end.
  Issue bodies are consumed by tooling that truncates from the tail,
  so anything placed at the end can be lost.
- When an issue is refreshed,
  the original request text is preserved verbatim at the top of the body;
  new material goes below it.
- Use semantic line breaks, as in the other Markdown files in this repo.

## Context

- State what exists today, grounded in the code:
  name the files, functions, and catalogs involved.
- Check what exists before proposing anything.
  Do not propose a replacement for a system the game already has.

## Sequencing

- State what must land before this issue,
  what this issue unblocks,
  and which sibling issues it relates to — only real relationships.
- Do not declare independence from unrelated issues.
  An implementer only goes looking at the issues the body names.
- Cross-references between sibling issues use the GitHub issue numbers
  assigned at creation, never local draft numbers.
  When creating a batch, create the issues first,
  then write the real numbers into the bodies.

## The specification

- Acceptance criteria are behavioural:
  state what can be observed when the work is done.
  For animation and interaction work,
  require tests that play the whole sequence,
  not assertions on the end state alone.
- Numbers in an issue are starting values to tune later,
  and are labelled as such.
- If the change alters the save format,
  state the version bump relatively —
  one above the version current when the change lands —
  never as a hardcoded number.
  Migrations and legacy save decoders are never part of a specification
  without an explicit request.
- Open questions are written as open questions.
  When a functional rule conflicts with how the code happens to be grouped,
  surface the conflict in the issue for a decision;
  do not resolve it silently in the specification.
- Do not write agent-routing caveats in the body —
  which tool or person will implement it.
  The labels carry that signal.

## Splitting

- One issue is one pull request.
  When a change crosses subsystem boundaries —
  for example UI plus save format plus smoke tests —
  split it into sub-issues under a parent issue.
- The parent keeps the original request text verbatim at the top
  and gains a Breakdown section listing the sub-issues.
- For a new system, design comes first:
  a design sub-issue and a design document
  (see `design_docs.md`) land before the implementation split is written.

## Labels

Every defined issue carries exactly one `type:`,
one `complexity:`, and one `env:` label,
plus `work:` labels as described below.
Use the prefixed label names, never the plain GitHub names.

`type:` — what kind of work it is:

- `type:bug` — something is not working.
- `type:enhancement` — a new feature or content for the game.
- `type:refactor` — codebase quality, rather than the game itself.
- `type:tooling` — tooling, rather than the main game binary.

`work:` — where the major work sits:

- `work:art` — Blender work.
- `work:code` — Rust code.
- `work:documentation` — documents.
- `work:workflow` — GitHub workflow changes.

Multiple `work:` labels only when there is major work in more than one area.
A minor touch-up in a second area does not earn its label.

`complexity:` — how large the work is:
 
- `complexity:0-trivial` — trivial scope, such as one-line changes.
- `complexity:1-low`
- `complexity:2-medium`
- `complexity:3-high`
- `complexity:4-multi-issue` — complex enough to be broken into sub-issues.

`env:` — what the work needs:

- `env:headless` — can be completed without a visual window.
- `env:desktop` — requires a full desktop with GPU and a real window.

State flags carry an `x:` prefix, purely for sorting:

- `x:underbaked` — the idea needs more thought before it can be specified.
  An underbaked issue carries this label alone, with no facet labels.
- `x:stale` — defined, but needs a refresh before work.
  Rides on top of the full facet labels.
- `x:backburner` — someday, maybe never; kept so it is not forgotten.
  Rides on top of the full facet labels.

## Readiness

An issue whose description is ready to be worked
moves from Backlog to Todo (the issue Status).
Refreshing an issue to a ready state and moving it are one act.
