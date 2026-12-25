# On-demand agent review

The `agent-review` workflow posts one advisory OpenCode review to an open PR's Conversation tab, following [review guidance](review_guidance.md).
It never approves, requests changes, or gates merging.

## Prerequisites

Configure these repository Actions settings:

- Variable `REVIEW_MODEL` — model in `provider/model` or `provider/model#variant` form (Settings → Secrets and variables → Actions → Variables).
- Secret `OPENCODE_API_KEY` — API key for that provider (Settings → Secrets and variables → Actions → Secrets).

Changing the model requires updating only `REVIEW_MODEL` (and `OPENCODE_API_KEY` if the provider changes).

## Request a review

Post `/agent-review` as a standalone comment on an open PR's Conversation tab (requires write access or higher; works on fork PRs).
A newer authorized request supersedes an in-progress run, and the bot updates a single comment with running, finished, discarded, or failure status.

To dispatch manually from `master`:

```sh
gh workflow run agent-review.yml --ref master -f pr_number=<N>
```

Or use **Actions → agent-review → Run workflow** on `master` with the open PR number.
See `.github/workflows/agent-review.yml` for staging, isolation, and agent configuration details.

## Offline replay

To test prompt or model changes without posting to a PR, save a diff with `gh pr diff <N> > /tmp/pr.patch` and run the `pr-review` agent against it locally.
Check both a known-buggy diff and a known-clean diff to verify it catches real defects without inventing false positives.
