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
the status and publishing steps post with the built-in `GITHUB_TOKEN`.
Changing the model needs no workflow edit:
update `REVIEW_MODEL` and, when the provider changes,
the matching `OPENCODE_API_KEY` value.

## Request a review

Add `agent-review:requested` to an open PR.
The workflow replaces it with `agent-review:running`
and posts a comment with the starting commit and a link to the run.
To request another review, remove `agent-review:done` or `agent-review:failed`
if present, then add `agent-review:requested` again.

### Manual dispatch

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

Every run updates the same bot comment,
identified by bot authorship and the hidden `<!-- plutonian-agent-review -->` marker.
A successful review replaces the running notice and sets `agent-review:done`.
If the publish step finds that the PR closed or its head moved,
it clears `agent-review:running` and marks the review as discarded in the comment.
A linked issue the token cannot read
is logged as a warning and staged as absent;
the run continues without it.
A failed run on an open PR replaces the running notice with a failure notice
and sets `agent-review:failed`.
This includes missing `REVIEW_MODEL` or `OPENCODE_API_KEY` settings.
A newer review request for the same PR supersedes the previous run.
Adding unrelated labels does not interrupt a review.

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
