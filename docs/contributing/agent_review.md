# On-demand agent review

The `agent-review` workflow posts one advisory OpenCode review
to an open PR's Conversation tab.
The review never approves, requests changes, or gates merging.
The reviewer follows the shared [review guidance](review_guidance.md).

## Prerequisites

Set the Actions variable `REVIEW_MODEL`
to the model the reviewer runs with,
in `provider/model` or `provider/model#variant` form
(Settings → Secrets and variables → Actions → Variables).
Store the API key for that provider
in the Actions secret `OPENCODE_API_KEY`
(Settings → Secrets and variables → Actions → Secrets).
The secret reaches only the review step;
the publishing step posts with the built-in `GITHUB_TOKEN`.
Changing the model needs no workflow edit:
update `REVIEW_MODEL` and, when the provider changes,
the matching `OPENCODE_API_KEY` value.

## Manual dispatch

Dispatch from the trusted `master` ref only:

```sh
gh workflow run agent-review.yml --ref master -f pr_number=<N>
```

or run it from the Actions tab
with the workflow on `master`
and the open PR number.
The target must be an open PR in this repository.
The run records the PR head SHA,
collects the diff, the full changed text files,
the linked issue, and the repository guidance from `master`,
runs the pinned OpenCode V2 CLI
with the read-only `pr-review` agent
(edits, shell, subagents, skills, and network fetch denied),
and saves the answer as `review.md`
with the reviewed SHA and model recorded alongside it.
PR content is treated as input data:
the run never executes PR code
and never loads OpenCode configuration from the PR.
The staging step records deletions and files without staged full text,
including Git LFS assets, in `skipped-files.json`.
The reviewer checks their available diff hunks;
Git LFS hunks describe pointer changes only.

## Results and failure modes

A second successful run updates the same bot comment,
found by bot authorship
plus the hidden `<!-- plutonian-agent-review -->` marker,
instead of posting a new one;
unrelated comments are never touched.
The publish step re-checks the PR head first:
a run for an older SHA never replaces the comment
after a newer head is observed.
A linked issue the token cannot read
is logged as a warning and staged as absent;
the run continues without it.
A missing `REVIEW_MODEL` or `OPENCODE_API_KEY`,
or a failed model run,
fails the Actions run visibly
and leaves the existing comment in place.
Runs for the same PR share a concurrency group,
so a newer dispatch supersedes an older one.

## Checking review quality offline

Replay a known diff without posting to the closed PR:

```sh
gh pr diff 176 > /tmp/pr-176.patch
```

then review that patch with the same `pr-review` agent
and compare the findings against issue #357,
which documents the release-only weapon-rack regression
that diff introduced.
Sample a known-clean diff the same way
to confirm the reviewer returns no findings
instead of inventing any.
