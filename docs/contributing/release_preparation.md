# Release Preparation

For the full end-to-end maintainer runbook (permissions, review, retries, and manual publication),
see [releasing.md](releasing.md).

Run the **Prepare Release** workflow (`.github/workflows/prepare-release.yml`) from `master`
to open a same-repository release PR into `master`.
It writes `release/request.json` for candidate identity and updates `Cargo.toml` and `Cargo.lock` together
when the version changes (the initial `0.1.0` keeps the existing Cargo version).
Preparation never creates tags, drafts, or published releases.

## Repository settings and CI approval

- Under **Settings -> Actions -> General -> Workflow permissions**, enable
  **Allow GitHub Actions to create and approve pull requests**.
- Because PRs opened with `GITHUB_TOKEN` do not automatically trigger `pull_request` workflows,
  a maintainer with write access must **close and reopen the PR**
  (or push a commit with user credentials) to trigger normal CI,
  and approve any pending run if prompted.
- Merge only after normal CI passes;
  `release/request.json` keeps the PR on the full Rust CI path.

## Reusable validation

`python3 scripts/release/prepare_release.py validate --candidate-ref <sha> --repo <owner/repo>`
rechecks `release/request.json`, `Cargo.toml`, `Cargo.lock`,
the latest published release baseline (including pre-releases, ignoring drafts and bare tags),
and the save header comparison against `crates/plutonian-game/src/save/save.rs`.
`verify-pr` checks merged PR identity (same repository, bot author, `release/prepare-v<version>` branch,
and `release/request.json` added or modified).

## Candidate build and draft release

Merging a verified release PR into `master` triggers the **Release Candidate** workflow
(`.github/workflows/release.yml`), pinned to the PR merge commit.
It verifies PR identity, passing **Rust CI**, the version/baseline/save-format policy,
assets, and gameplay catalogs,
then builds and verifies both native archives (`scripts/package_game.py`) in parallel with
the full desktop smoke suite (`.github/workflows/smoke.yml`).

Only when every gate passes does the final job create the `vX.Y.Z` tag
and a draft GitHub Release with both archives, SHA-256 checksums, and generated notes
(`scripts/release/release_notes.py`).
Draft publication stays manual.
To retry or resume an interrupted release, run **Release Candidate** via `workflow_dispatch`
from `master` with the merged PR number;
existing draft notes are preserved and already-uploaded matching assets are skipped.

## Release notes generation

`scripts/release/release_notes.py generate` builds deterministic draft release notes
from the latest published release (including pre-releases, ignoring drafts)
through the exact candidate commit.
It emits an introductory template for the first `0.1.0` release
and a save-compatibility notice for later releases
(warning players to start a new game whenever the save format changes).

Merged pull requests are grouped by `type:` labels
(`type:enhancement`, `type:bug`, `type:refactor`, `type:tooling`),
falling back to linked same-repo issues (preferring GitHub's `closingIssuesReferences`)
when a PR has no recognized `type:` labels.
Internal and tooling entries are collapsed under `<details>`,
conflicting or unmatched changes appear under **Other Changes**,
and PR titles and metadata are escaped as untrusted content.
In live mode, commit-scoped paginated GraphQL queries fetch associated PRs and linked issue labels;
to preview offline without API calls, pass `--releases-json`, `--prs-json`, and `--issues-json`
(omitting `--issues-json` still fetches labels for unresolved linked issues when the PR payload lacks inline `closingIssuesReferences`).
