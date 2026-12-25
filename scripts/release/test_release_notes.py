"""Unit tests for categorized playtest release notes and save notices."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

RELEASE_DIR = Path(__file__).resolve().parent
if str(RELEASE_DIR) not in sys.path:
    sys.path.insert(0, str(RELEASE_DIR))

import policy  # noqa: E402
import release_notes  # noqa: E402

SHA = 'a' * 40
REPO = 'Squidroot2/plutonian-rpg'


def _request(
    *,
    version: str = '0.1.1',
    is_initial: bool = False,
    previous_tag: str | None = 'v0.1.0',
    previous_save: int | None = 5,
    candidate_save: int = 5,
) -> policy.ReleaseRequest:
    semver = policy.parse_semver(version)
    prev_version = policy.parse_release_tag(previous_tag) if previous_tag else None
    changed = False if previous_save is None else previous_save != candidate_save
    return policy.ReleaseRequest(
        schema_version=policy.REQUEST_SCHEMA_VERSION,
        version=semver,
        tag=semver.tag,
        bump='initial' if is_initial else ('minor' if changed else 'patch'),
        is_initial=is_initial,
        is_prerelease=semver.is_prerelease,
        previous_tag=previous_tag,
        previous_version=prev_version,
        previous_save_format=previous_save,
        candidate_save_format=candidate_save,
        save_format_changed=changed,
    )


def _pr(
    number: int,
    title: str,
    *,
    labels: list[str] | None = None,
    body: str = '',
    merge_sha: str | None = None,
    head_ref: str = 'feat/example',
    merged_at: str | None = '2026-12-25T10:00:00Z',
) -> dict[str, object]:
    return {
        'number': number,
        'title': title,
        'body': body,
        'html_url': f'https://github.com/{REPO}/pull/{number}',
        'labels': [{'name': name} for name in (labels or [])],
        'merge_commit_sha': merge_sha or f'{number:040x}',
        'merged_at': merged_at,
        'head': {'ref': head_ref},
    }


class ReleaseNotesTests(unittest.TestCase):
    def test_initial_release_has_intro_and_editable_sections(self) -> None:
        notes = release_notes.render_release_notes(
            request=_request(
                version='0.1.0',
                is_initial=True,
                previous_tag=None,
                previous_save=None,
                candidate_save=5,
            ),
            candidate_sha=SHA,
            repo_full_name=REPO,
        )
        self.assertIn('# The Plutonian v0.1.0', notes)
        self.assertIn('## Highlights', notes)
        self.assertIn('## What to Playtest', notes)
        self.assertIn('## Known Issues', notes)
        self.assertIn('## Installation', notes)
        self.assertIn('the-plutonian-0.1.0-windows-x86_64.zip', notes)
        self.assertIn('the-plutonian-0.1.0-linux-x86_64.tar.gz', notes)
        self.assertIn('## Save Compatibility', notes)
        self.assertIn('`v5`', notes)
        self.assertNotIn('## Changes Since', notes)

    def test_save_notice_changed_vs_unchanged(self) -> None:
        unchanged = release_notes.render_release_notes(
            request=_request(previous_save=5, candidate_save=5),
            candidate_sha=SHA,
            repo_full_name=REPO,
        )
        self.assertIn('## Save Compatibility', unchanged)
        self.assertIn('`v0.1.0`', unchanged)
        self.assertIn('`v5`', unchanged)
        self.assertNotIn('> **Warning:**', unchanged)

        changed = release_notes.render_release_notes(
            request=_request(version='0.2.0', previous_save=5, candidate_save=6),
            candidate_sha=SHA,
            repo_full_name=REPO,
        )
        self.assertIn('## Save Compatibility', changed)
        self.assertIn('> **Warning:**', changed)
        self.assertIn('`v5`', changed)
        self.assertIn('`v6`', changed)
        self.assertIn('`v0.1.0`', changed)

    def test_categorization_deduplication_and_filtering(self) -> None:
        in_range = {f'{n:040x}' for n in (10, 11, 12, 13, 14, 15, 16, 17)}
        prs = [
            _pr(10, 'Add lantern glow', labels=['type:enhancement']),
            _pr(10, 'Add lantern glow', labels=['type:enhancement']),  # duplicate
            _pr(11, 'Fix door latch', labels=['type:bug']),
            _pr(12, 'Split save tests', labels=['type:refactor']),
            _pr(13, 'Add release notes tool', labels=['type:tooling']),
            _pr(14, 'Improve compass', body='Closes #101 and #101'),  # fallback + repeated ref
            _pr(15, 'Mixed change', labels=['type:enhancement', 'type:bug']),  # conflicting PR
            _pr(16, 'Ambiguous linked', body='Fixes #102 and #103'),  # conflicting linked issues
            _pr(17, 'Prepare release v0.1.1', head_ref='release/prepare-v0.1.1'),  # bookkeeping
            _pr(18, 'Later merge', labels=['type:bug'], merge_sha='f' * 40),  # out of range
            _pr(19, 'Unmerged PR', labels=['type:bug'], merged_at=None),  # unmerged
        ]
        issue_labels = {
            101: ['type:enhancement'],
            102: ['type:bug'],
            103: ['type:tooling'],
        }
        notes = release_notes.render_release_notes(
            request=_request(),
            candidate_sha=SHA,
            repo_full_name=REPO,
            merged_prs=prs,
            issue_labels_by_number=issue_labels,
            in_range_shas=in_range,
            exclude_pr_number=17,
        )
        self.assertEqual(notes.count('[#10]'), 1)
        self.assertIn('### New Features and Improvements', notes)
        self.assertIn('Add lantern glow ([#10]', notes)
        self.assertIn('Improve compass ([#14]', notes)
        self.assertIn('### Fixes', notes)
        self.assertIn('Fix door latch ([#11]', notes)
        self.assertIn('### Other Changes', notes)
        self.assertIn('Mixed change ([#15]', notes)
        self.assertIn('Ambiguous linked ([#16]', notes)
        self.assertIn('<details>', notes)
        self.assertIn('Split save tests ([#12]', notes)
        self.assertIn('Add release notes tool ([#13]', notes)
        self.assertNotIn('Prepare release v0.1.1', notes)
        self.assertNotIn('Later merge', notes)
        self.assertNotIn('Unmerged PR', notes)


if __name__ == '__main__':
    unittest.main()
