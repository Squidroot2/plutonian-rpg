# Versioned playtest releases

Friends and playtesters need a download they can keep using
and a version they can quote when reporting a bug.
A maintainer chooses when there is something worth testing
and publishes only after reviewing the downloads and explaining what to try.
Nightly smoke runs catch regressions between playtests.
They have no release request and never publish builds.

## From a request to one commit

**Release preparation** (#859) starts on demand from `master`.
It opens a same-repository PR with a small, machine-readable release request
that records the proposed game version and the previous published release, if any.
The request gives the first release a meaningful change to review
even though [Cargo.toml](../../Cargo.toml) already declares `0.1.0`.
It also keeps the PR on the full [CI path](../../.github/workflows/ci.yml),
which skips Rust checks for Markdown-only changes.
Later requests update the root package and [lockfile](../../Cargo.lock) together.
A repeated request for the same version points to the existing PR.

Only preparation needs permission to push its branch and open a PR.
With `GITHUB_TOKEN`, the repository must allow Actions to create PRs
and the job needs write access to contents and pull requests.
A maintainer with write access approves the resulting
[workflow runs](https://docs.github.com/en/actions/concepts/security/github_token#when-github_token-triggers-workflow-runs).
The bot cannot substitute its own approval for passing CI.

**Release orchestration** (#860) accepts a reviewed request only when the preparation bot's
same-repository PR changes that request, passes normal CI and merges into `master`.
An ordinary merge that carries an existing request forward has no release effect.
The resulting commit on `master` identifies the candidate.
Every check, archive, comparison and eventual tag uses that exact commit,
even if the branch advances during a build or before a retry.

## Version and save policy

The baseline is the game release most recently **published** on GitHub,
including pre-releases and excluding drafts and bare tags.
Publication time matters because testers may already be playing a pre-release.
An empty history permits the initial `0.1.0` without a compatibility comparison.
A failed lookup or an unreadable release tag cannot establish an empty history.

All subsequent versions must increase.
Preparation offers patch, minor, major and explicit versions under the same rules.
The [save system](saves.md) reads only its current format,
so a patch must preserve the save format of the previous published build.
Compare the [save header](../../src/save/save.rs) at the baseline tag and the candidate,
even if the format changed several times between releases.
A difference requires a higher minor version within the same major,
or a higher major version.
An unchanged header permits a patch and does not guarantee that every save will load.

Preparation checks the proposed change.
Orchestration repeats the check on the merged commit
and requires the request, game package and lockfile to agree.
This catches a save change that landed while the release PR was open.
If another release becomes the baseline before tagging,
the request needs a fresh comparison and review against that release.

## What must pass before tagging

The two native builds and the full desktop suite run in parallel.
The candidate must also pass the asset and catalog checks used by Rust CI.
Each job reports its revision so a passing result from another commit cannot qualify.

**Packaging** (#857) produces a Windows x86_64 ZIP and a Linux x86_64 tarball,
each with a SHA-256 checksum over the downloadable bytes.
One directory contains the release build of `plutonian-rpg`,
its sibling `assets/` and `data/` trees, licenses, credits and launch instructions.
The Linux executable retains its execute permission.
Every Actions checkout uses `lfs: true`.
Packaging verifies a known shipped GLB and rejects pointers anywhere in the runtime files
because a pointer has the right name but contains no usable game asset.
GitHub's automatic source archives keep pointers to avoid charging
[LFS bandwidth](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/managing-git-lfs-objects-in-archives-of-your-repository)
for every source download.
Source builders clone with Git LFS.

Each platform verifies the extracted contents and observes the player build reach the title screen
outside the checkout, without asset path overrides.
This matters because [desktop_roots](../../src/paths.rs) can find a developer's assets
in a parent directory and hide a broken package.

**Gameplay verification** (#858) runs the complete [desktop smoke suite](../../.github/workflows/smoke.yml)
on Linux with the same scenario definitions as manual and scheduled runs.
The suite exercises gameplay with the `smoke` feature enabled.
It cannot establish that the separately built player executable starts with the files players receive.
Both forms of verification are required.
The release run replaces the post-publication smoke trigger.
A failed, missing, skipped, cancelled or timed-out required check blocks the release.

## Draft and publication

**Release notes** (#861) use the same baseline and candidate to group merged PRs by change type,
with technical changes collapsed and each PR listed once.
The first release introduces the playtest without inventing a previous version.
Later notes name the previous release and report whether the save format changed.
When it changed, the notes tell players to start a new game.

The release workflow serializes writes and rechecks the baseline and archive checksums.
Only its final job can write release contents.
After all checks pass, that job creates `vX.Y.Z` at the verified commit,
creates a draft with the generated notes and attaches both archives and checksums.
Every `0.x` draft carries GitHub's pre-release flag.
The same workflow owns tagging and drafting,
so completion does not depend on a bot-created tag triggering another run.

A maintainer reviews the downloads, adds highlights, testing requests and known issues,
then publishes the draft manually.
Only publication makes it the next baseline.
The **title screen** (#862) displays the game package version and the save header's
`SAVE_FORMAT_VERSION` so testers can report both without inspecting files.
The **contributor and player guides** (#863) cover release operation and recovery,
download selection, installation, upgrades and bug reports.

## Release examples and recovery

| Situation | Outcome |
| --- | --- |
| First playtest | The request records `0.1.0` with no baseline. Passing checks allow `v0.1.0` and a pre-release draft. |
| Compatible patch | With `0.1.0` published and the same save format, `0.1.1` can proceed to verification. Only success permits its tag and draft. |
| Save-breaking patch | A changed format blocks `0.1.1` at preparation or revalidation. No tag or draft is created. A request for `0.2.0` can proceed. |
| Windows build fails | Even if Linux and smoke pass, no tag or draft exists for this attempt. Retry the same commit without another version bump. |
| Upload stops halfway | The tag and a partially populated draft may exist. Resume the matching draft and verify every attachment before publication. |

Recovery never moves a tag.
If tagging succeeded but draft creation failed,
a retry can reuse the tag only when it resolves to the verified commit.
For an existing draft, preserve the maintainer's edits,
reuse matching attachments and supply missing files from the verified build.
A conflicting tag or checksum stops recovery for investigation.
Published releases are never rewritten.
