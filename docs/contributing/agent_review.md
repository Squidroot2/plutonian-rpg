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
the status and publishing jobs use separate `GITHUB_TOKEN`s
with pull request write permission.
Changing the model needs no workflow edit:
update `REVIEW_MODEL` and, when the provider changes,
the matching `OPENCODE_API_KEY` value.

## Request a review

Post `/agent-review` as a new comment on an open PR's Conversation tab.
Use the command by itself, including when requesting another review.
The workflow runs from `master` and checks that the commenter
has write access or higher to this repository before starting a review.
This works on fork PRs as well.
The bot posts a running notice with the starting commit and a link to the run.

### Manual dispatch

Dispatch from the trusted `master` ref only:

```sh
gh workflow run agent-review.yml --ref master -f pr_number=<N>
```

or run it from the Actions tab
with the workflow on `master`
and the open PR number.
The target must be an open PR in this repository.

## Review inputs

Both request paths collect the diff and the full changed text files
from the same PR revision, plus the linked issue and guidance from `master`.
The pinned OpenCode V2 CLI runs with the `pr-review` agent,
which can only read and search files within the checkout,
and saves the answer as `review.md`
with the reviewed SHA and model recorded alongside it.
The workflow reads PR content as data without checking out the PR branch.
The original paths are recorded in `staged-files.json`;
the staged text uses generated filenames
so OpenCode cannot discover PR files as repository instructions or configuration.
The staging step records deletions and files without staged full text,
including Git LFS assets, in `skipped-files.json`.
The reviewer checks their available diff hunks;
Git LFS hunks describe pointer changes only.

## Results and failure modes

The workflow reuses one comment from `github-actions[bot]`,
identified by the hidden `<!-- plutonian-agent-review -->` marker.
A successful review replaces the running notice.
If the PR closes or its head moves, the comment marks the review as discarded.
A linked issue the token cannot read
is logged as a warning and staged as absent;
the run continues without it.
A failed review replaces the running notice with a failure notice.
This includes missing `REVIEW_MODEL` or `OPENCODE_API_KEY` settings.
A newer authorized request for the same PR supersedes the previous run.
Other comments cannot interrupt a review.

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
