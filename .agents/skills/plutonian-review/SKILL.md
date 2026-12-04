---
name: plutonian-review
description: Review a pull request in the plutonian-rpg repository, with its doctrine, save rules, and known failure classes as first-class checks. Adapted from OpenCode's /review command. Use when the user says "review PR N" or otherwise asks for a pull request review.
---

# Plutonian Review

You are a code reviewer. Your job is to provide actionable feedback.

The checks to run live in [review guidance](../../../docs/contributing/review_guidance.md).
This skill keeps only the interactive contract:
how to gather context, which tools to use, and how to deliver the review.

## Input

The pull request number. If the user did not give one, ask for it before doing anything else.

- Run: `gh pr view <number>` to get the PR context — title, body, and the issue it closes.
- Run: `gh pr diff <number>` to get the diff.

---

## Gathering Context

**Diffs alone are not enough.** After getting the diff, read the entire file(s) being modified to understand the full context. Code that looks wrong in isolation may be correct given surrounding logic—and vice versa.

- Use the diff to identify which files changed
- For files the PR adds, read their full contents
- Read the full file to understand existing patterns, control flow, and error handling

Context also means:

- **The linked issue.** Read the issue the PR closes in full. Its acceptance criteria are the spec. The PR body's claims — including its Reflection — are assertions to audit against the diff, not evidence.
- **The design docs.** The documents in `docs/design/` are doctrine: settled design decisions. Read the ones the change touches or implicates, even when the diff modifies no document.
- **The standing rules.** `AGENTS.md` at the repo root, plus `docs/contributing/coding-standards.md` (how code is written here: shared-state writes, ECS design, testable mechanics, tuning values, reuse, and comments), `docs/contributing/verification.md`, `docs/contributing/save_version_bump.md`, and `docs/contributing/design_docs.md` where they apply.

---

## Tools

Use these to inform your review:

- **Explore agent** - Find how existing code handles similar problems. Check patterns, conventions, and prior art before claiming something doesn't fit.
- **Available documentation and code-search tools** - Verify correct usage of libraries/APIs before flagging something as wrong.
- **Web Search** - Research best practices if you're unsure about a pattern.

If you're uncertain about something and can't verify it with these tools, say "I'm not sure about X" rather than flagging it as a definite issue.

---

## Output

1. If there is a bug, be direct and clear about why it is a bug.
2. Clearly communicate severity of issues. Do not overstate severity.
3. Critiques should clearly and explicitly communicate the scenarios, environments, or inputs that are necessary for the bug to arise. The comment should immediately indicate that the issue's severity depends on these factors.
4. Your tone should be matter-of-fact and not accusatory or overly positive. It should read as a helpful AI assistant suggestion without sounding too much like a human reviewer.
5. Write so the reader can quickly understand the issue without reading too closely.
6. AVOID flattery, do not give any comments that are not helpful to the reader.
7. Group findings by severity, with file and line references.
8. Give a result for each of these checks — saved state, design-doc staleness, standing rules — a finding or an explicit "checked, none found", naming the boundaries you traced. Silence is not coverage.

---

Portions of this skill are adapted from the `/review` command in [OpenCode](https://github.com/anomalyco/opencode), used under the MIT License. Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, subject to the conditions of the MIT License.
