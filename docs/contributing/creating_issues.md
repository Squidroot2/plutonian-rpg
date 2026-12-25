# Creating issues

An issue in this repo is a self-contained task specification for an agent with no further context.
These rules keep every issue in the same shape.

## Structure

- Sections in this order: **Context**, **Sequencing**, the specification, **Acceptance criteria**.
- Put **Sequencing** immediately after **Context**, near the top — never at the end, where tooling may truncate long bodies.
- When refreshing an issue, preserve the original request text verbatim at the top and place new material below it.
- Use semantic line breaks (one clause per line).

## Context

- Ground what exists today in the code: name the files, functions, and catalogs involved.
- Check what already exists before proposing anything; do not propose a replacement for an existing system.

## Sequencing

- State what must land before this issue, what it unblocks, and which sibling issues it relates to — only real relationships.
- Do not declare independence from unrelated issues; implementers only inspect issues named in the body.
- Cross-references between sibling issues use real GitHub issue numbers assigned at creation, never local draft numbers.

## The specification

- Acceptance criteria are behavioral: state what is observable when done.
  For animation and interaction work, require tests that play the whole sequence, not only the end state.
- Label numbers in an issue as starting values to tune later.
- If the change alters the save format, state the version bump relatively (one above the current version when it lands), never as a hardcoded number.
  Never include migrations or legacy save decoders without an explicit request.
- Write open questions as open questions.
  When a functional rule conflicts with how the code is grouped, surface the conflict for a decision rather than resolving it silently.
- Do not put agent-routing caveats in the body; labels carry that signal.

## Splitting

- One issue is one pull request.
  When work crosses subsystem boundaries (for example UI, save format, and smoke tests), split it into sub-issues under a parent issue.
- The parent keeps the original request text verbatim at the top and adds a **Breakdown** section listing the sub-issues.
- For a new system, design comes first: a design sub-issue and design document (see [design_docs.md](design_docs.md)) land before the implementation split is written.

## Labels

Every defined issue carries exactly one `type:`, one `complexity:`, and one `env:` label, plus `work:` labels as needed.
Always use the prefixed label names.

`type:` — what kind of work it is:

- `type:bug` — something is not working.
- `type:enhancement` — a new feature or content for the game.
- `type:refactor` — codebase quality rather than gameplay.
- `type:tooling` — tooling rather than the main game binary.

`work:` — where the major work sits (add multiple only for major work in more than one area):

- `work:art` — Blender work.
- `work:code` — Rust code.
- `work:documentation` — documents.
- `work:workflow` — GitHub workflow changes.

`complexity:` — scope of work:

- `complexity:0-trivial` — trivial scope, such as one-line changes.
- `complexity:1-low`
- `complexity:2-medium`
- `complexity:3-high`
- `complexity:4-multi-issue` — complex enough to break into sub-issues.

`env:` — runtime requirement:

- `env:headless` — can be completed without a visual window.
- `env:desktop` — requires a full desktop with GPU and a real window.

State flags (`x:` prefix, for sorting only):

- `x:underbaked` — needs more thought before specification; carries this label alone, with no facet labels.
- `x:stale` — defined, but needs a refresh before work (rides on top of facet labels).
- `x:backburner` — someday, maybe never (rides on top of facet labels).

## Readiness

An issue ready to be worked moves from Backlog to Todo;
refreshing an issue to ready state and moving it are one act.
