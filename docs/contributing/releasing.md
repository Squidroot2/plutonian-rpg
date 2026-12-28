# Releasing Playtest Builds

This runbook covers preparing, verifying, reviewing, and publishing versioned playtest releases.
For the script CLI reference and policy rules, see [release_preparation.md](release_preparation.md).
For player installation and update instructions, see [playtest-builds.md](../guide/playtest-builds.md).

## Source archives and Git LFS

GitHub's automatic source archives (`Source code (zip)` / `(tar.gz)`) keep Git LFS pointers
to avoid LFS download bandwidth costs for every source archive request.
Direct source builders to clone with Git LFS (`git lfs install` before cloning,
or `git lfs install && git lfs pull` to repair an existing checkout),
and direct playtesters to the packaged release archives.

## Baseline and version rules

- The **baseline** is the most recently **published** GitHub Release,
  including pre-releases (`0.x`), and excluding drafts and bare git tags.
- **Initial release (`0.1.0`):** run with bump `initial` when no published release exists.
  It keeps the existing `Cargo.toml` and `Cargo.lock` version (`0.1.0`)
  and writes `release/request.json` with no baseline comparison.
- **Later releases:** choose `patch`, `minor`, `major`, or `explicit`.
  Every subsequent version must strictly increase above both the baseline and `Cargo.toml`.
- **Save compatibility:** the game only loads its current `SAVE_FORMAT_VERSION`
  from `crates/plutonian-game/src/save/save.rs`.
  If the save format changed since the baseline tag (even across multiple intermediate bumps),
  a `patch` bump is rejected and at least a `minor` (or `major`) bump is required.
  Revalidation runs again on the merged commit, so a save change that lands after preparation still blocks the release.
- Every `0.x` release is marked as a GitHub **pre-release**.

## One-time repository permissions

1. Under **Settings -> Actions -> General -> Workflow permissions**,
   enable **Allow GitHub Actions to create and approve pull requests**.
2. Keep `lfs: true` on every GitHub Actions checkout that reads assets or builds archives.

## Step 1: Prepare the release PR

1. Open the **Actions** tab and run **Prepare Release** (`.github/workflows/prepare-release.yml`) from `master`.
2. Pick the bump (`initial`, `patch`, `minor`, `major`, or `explicit` with a strict `X.Y.Z` version).
3. The workflow validates the baseline, save format, and tag availability,
   then opens a same-repository PR on `release/prepare-v<version>` containing `release/request.json`
   (and updated `Cargo.toml` / `Cargo.lock` when the version changes).
   Preparation never creates tags, drafts, or published releases.
4. Because PRs opened with `GITHUB_TOKEN` do not automatically trigger `pull_request` workflows,
   **close and reopen the PR** (or push a commit with user credentials) to trigger **Rust CI**,
   and approve any pending run if prompted.

## Step 2: Review and merge the release PR

Before merging, verify:

- The proposed version, baseline tag, and save-format comparison in the PR description match expectations.
- `release/request.json`, `Cargo.toml`, and `Cargo.lock` agree.
- **Rust CI** passed on the PR head commit (`release/request.json` keeps the PR off the Markdown-only path).
- Only the intended release files were modified.

Merging this PR creates the exact candidate commit (`merge_commit_sha`) on `master`.
Every verification job, archive, comparison, and eventual tag uses that exact commit,
even if `master` advances afterward.

## Step 3: Monitor validation gates

Merging triggers **Release Candidate** (`.github/workflows/release.yml`).
All of the following must succeed before a tag or draft is created:

1. **Verify release candidate (`verify_candidate`):**
   checks merged PR identity, passing **Rust CI** on the PR head SHA,
   version/baseline/save-format revalidation, `plutonian-assets`, and `plutonian-validate`.
2. **Package Linux archive (`package_linux`)** and **Package Windows archive (`package_windows`):**
   build, generate and verify prebuilt navigation meshes for every Area on each platform,
   package, verify checksums and contents, and launch each extracted player binary
   outside the checkout until title readiness using `scripts/package_game.py`.
3. **Full desktop smoke suite (`smoke`):**
   runs `.github/workflows/smoke.yml` on the exact pinned candidate SHA.
4. **Tag and create draft release (`draft_release`):**
   the only job with `contents: write`.
   Revalidates the baseline, verifies all four downloaded artifacts and SHA-256 checksums,
   generates categorized release notes with `scripts/release/release_notes.py`,
   creates the `vX.Y.Z` tag at the candidate commit,
   and creates (or safely resumes) a draft GitHub Release.

## Finding a failed check and retrying safely

- Open the failed **Release Candidate** run in **Actions** and inspect the failing job:
  - A failure in `verify_candidate`, `package_linux`, `package_windows`, or `smoke`
    prevents any tag or draft from being created.
  - A failure in `draft_release` after tagging or partway through uploading
    may leave the `vX.Y.Z` tag or a partial draft.
- Fix the underlying problem (if a save change or newer baseline invalidated the candidate,
  close the attempt and prepare a fresh release PR with the required version bump).
- For transient failures or interrupted uploads on the same verified commit,
  run **Release Candidate** via `workflow_dispatch` from `master`
  and enter the merged release PR number:
  - Existing tags are **never** moved; recovery succeeds only if the tag points to the verified candidate SHA.
  - Matching already-uploaded assets are skipped, and missing or truncated assets are replaced.
  - Manually edited draft notes are preserved on retry.
  - Published releases are never modified.

## Step 4: Verify downloads, edit notes, and publish manually

Before clicking **Publish release** on the draft:

1. Download both archives and `.sha256` files from the draft release.
2. Verify each SHA-256 checksum, extract each archive into a clean directory outside a checkout,
   and launch the executable to confirm it reaches the title screen with real assets.
3. Confirm the title screen reads `Version <version> · Save format <save_format>` matching the release notes.
4. Edit the draft release notes to fill in:
   - **Highlights** — key player-facing changes worth calling out.
   - **What to Playtest** — specific quests, areas, or mechanics to focus on.
   - **Known Issues** — current bugs or workarounds.
5. Verify the **Save Compatibility** notice accurately describes whether older saves can load,
   and confirm the **Pre-release** checkbox is enabled for every `0.x` release.
6. Publish the draft manually when satisfied.
   Only publication makes the release the baseline for the next release.
