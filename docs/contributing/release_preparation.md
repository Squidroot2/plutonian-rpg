# Release Preparation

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
and the save header comparison against `src/save/save.rs`.
`verify-pr` checks merged PR identity (same repository, bot author, `release/prepare-v<version>` branch,
and `release/request.json` added or modified).
