"""Unit, GraphQL, and git-fixture tests for release notes and save notices."""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Sequence
from pathlib import Path
from unittest.mock import patch

RELEASE_DIR = Path(__file__).resolve().parent
if str(RELEASE_DIR) not in sys.path:
    sys.path.insert(0, str(RELEASE_DIR))

import policy  # noqa: E402
import release_notes  # noqa: E402

SHA = 'a' * 40
REPO = 'Squidroot2/plutonian-rpg'


def _save_rs(version: int) -> str:
    lo = version & 0xFF
    hi = (version >> 8) & 0xFF
    return f'pub(super) const HEADER: &[u8; 8] = b"PLUT\\x{lo:02x}\\x{hi:02x}\\x00\\x00";\n'


def _cargo_toml(version: str) -> str:
    return f'[package]\nname = "plutonian-rpg"\nversion = "{version}"\nedition = "2024"\n'


def _cargo_lock(version: str) -> str:
    return f'version = 4\n\n[[package]]\nname = "plutonian-rpg"\nversion = "{version}"\n'


def _git(repo: Path, *args: str) -> str:
    return subprocess.check_output(
        ['git', *args],
        cwd=repo,
        text=True,
        encoding='utf-8',
    ).strip()


def _init_repo(repo: Path, version: str, save_version: int) -> str:
    _git(repo, 'init', '-q', '-b', 'master')
    _git(repo, 'config', 'user.name', 'Test User')
    _git(repo, 'config', 'user.email', 'test@example.com')
    (repo / 'Cargo.toml').write_text(_cargo_toml(version), encoding='utf-8')
    (repo / 'Cargo.lock').write_text(_cargo_lock(version), encoding='utf-8')
    save_path = repo / 'crates' / 'plutonian-game' / 'src' / 'save' / 'save.rs'
    save_path.parent.mkdir(parents=True, exist_ok=True)
    save_path.write_text(_save_rs(save_version), encoding='utf-8')
    _git(repo, 'add', '.')
    _git(repo, 'commit', '-q', '-m', f'Initial {version} save v{save_version}')
    return _git(repo, 'rev-parse', 'HEAD')


def _commit_change(
    repo: Path,
    filename: str,
    content: str,
    message: str,
    *,
    version: str | None = None,
    save_version: int | None = None,
) -> str:
    target = repo / filename
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(content, encoding='utf-8')
    if version is not None:
        (repo / 'Cargo.toml').write_text(_cargo_toml(version), encoding='utf-8')
        (repo / 'Cargo.lock').write_text(_cargo_lock(version), encoding='utf-8')
    if save_version is not None:
        save_path = repo / 'crates' / 'plutonian-game' / 'src' / 'save' / 'save.rs'
        save_path.write_text(_save_rs(save_version), encoding='utf-8')
    _git(repo, 'add', '.')
    _git(repo, 'commit', '-q', '-m', message)
    return _git(repo, 'rev-parse', 'HEAD')


def _release(
    tag: str,
    published_at: str | None,
    *,
    draft: bool = False,
    prerelease: bool = False,
    release_id: int = 1,
) -> dict[str, object]:
    return {
        'id': release_id,
        'tag_name': tag,
        'draft': draft,
        'prerelease': prerelease,
        'published_at': published_at,
        'html_url': f'https://github.com/{REPO}/releases/tag/{tag}',
    }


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
    base_ref: str = 'master',
    base_repo: str = REPO,
    merged_at: str | None = '2026-12-25T10:00:00Z',
    html_url: str | None = None,
    closing_issues: list[dict[str, object]] | None = None,
) -> dict[str, object]:
    pr: dict[str, object] = {
        'number': number,
        'title': title,
        'body': body,
        'html_url': html_url or f'https://github.com/{REPO}/pull/{number}',
        'labels': [{'name': name} for name in (labels or [])],
        'merge_commit_sha': merge_sha or f'{number:040x}',
        'merged_at': merged_at,
        'head': {'ref': head_ref},
        'base': {'ref': base_ref, 'repo': {'full_name': base_repo}},
    }
    if closing_issues is not None:
        pr['closingIssuesReferences'] = {'nodes': closing_issues}
    return pr


def _gql_pr(
    number: int,
    title: str,
    merge_sha: str,
    *,
    labels: Sequence[str] = (),
    body: str = '',
    head_ref: str = 'feat/example',
    base_ref: str = 'master',
    base_repo: str = REPO,
    merged: bool = True,
    closing_issues: list[dict[str, object]] | None = None,
    labels_page_info: dict[str, object] | None = None,
    closing_page_info: dict[str, object] | None = None,
) -> dict[str, object]:
    return {
        'number': number,
        'title': title,
        'body': body,
        'url': f'https://github.com/{REPO}/pull/{number}',
        'merged': merged,
        'mergedAt': '2026-12-25T10:00:00Z' if merged else None,
        'headRefName': head_ref,
        'baseRefName': base_ref,
        'baseRepository': {'nameWithOwner': base_repo},
        'mergeCommit': {'oid': merge_sha},
        'labels': {
            'pageInfo': labels_page_info or {'hasNextPage': False, 'endCursor': None},
            'nodes': [{'name': name} for name in labels],
        },
        'closingIssuesReferences': {
            'pageInfo': closing_page_info or {'hasNextPage': False, 'endCursor': None},
            'nodes': closing_issues or [],
        },
    }


def _run_cli(argv: list[str]) -> tuple[int, str, str]:
    out = io.StringIO()
    err = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = release_notes.main(argv)
    return code, out.getvalue(), err.getvalue()


class ReleaseNotesRenderingTests(unittest.TestCase):
    def test_initial_release_template_and_save_notices(self) -> None:
        initial = release_notes.render_release_notes(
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
        for token in (
            '# The Plutonian v0.1.0',
            '## Highlights',
            '## What to Playtest',
            '## Known Issues',
            '## Installation',
            '## Welcome',
            'the-plutonian-0.1.0-windows-x86_64.zip',
            'the-plutonian-0.1.0-windows-x86_64.zip.sha256',
            'the-plutonian-0.1.0-linux-x86_64.tar.gz',
            'the-plutonian-0.1.0-linux-x86_64.tar.gz.sha256',
            '## Save Compatibility',
            '`v5`',
        ):
            self.assertIn(token, initial)
        self.assertNotIn('## Changes Since', initial)
        self.assertNotIn('> **Warning:**', initial)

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

    def test_classification_and_linked_issue_matrix(self) -> None:
        issue_labels: dict[int, list[str]] = {
            101: ['type:enhancement'],
            102: ['type:bug'],
            103: ['type:tooling'],
            104: ['type:bug'],
            105: ['type:enhancement'],
            500: ['type:enhancement'],
            997: ['type:bug'],
            999: ['type:tooling'],
            22: ['type:tooling'],
        }
        cases: list[tuple[str, dict[str, object], str]] = [
            ('direct enhancement', _pr(1, 'A', labels=['type:enhancement']), 'features'),
            ('direct bug', _pr(2, 'B', labels=['type:bug']), 'fixes'),
            ('direct refactor', _pr(3, 'C', labels=['type:refactor']), 'internal'),
            ('direct tooling', _pr(4, 'D', labels=['type:tooling']), 'tooling'),
            (
                'conflicting PR labels override unambiguous issue',
                _pr(5, 'E', labels=['type:enhancement', 'type:bug'], body='Closes #101'),
                'other',
            ),
            (
                'non-type PR label falls back to linked issue',
                _pr(6, 'F', labels=['work:code'], body='Fixes #102'),
                'fixes',
            ),
            (
                'closingIssuesReferences ignores body noise',
                _pr(
                    7,
                    'G',
                    body='CI Smoke run #51799090397. Reflection: #997. Part of #22.',
                    closing_issues=[
                        {
                            'number': 101,
                            'repository': {'nameWithOwner': REPO},
                            'labels': {'nodes': [{'name': 'type:enhancement'}]},
                        }
                    ],
                ),
                'features',
            ),
            (
                'multiple linked issues same type stay in category',
                _pr(8, 'H', body='Closes #102 and #104'),
                'fixes',
            ),
            (
                'conflicting linked issues go to other',
                _pr(9, 'I', body='Fixes #102 and #103'),
                'other',
            ),
            (
                'repeated ref and self-reference deduplicated',
                _pr(14, 'Improve compass (#14)', body='Closes #101 and #101'),
                'features',
            ),
            (
                'cross-repo closing issue ignored',
                _pr(
                    15,
                    'K',
                    closing_issues=[
                        {
                            'number': 999,
                            'repository': {'nameWithOwner': 'other/repo'},
                            'labels': {'nodes': [{'name': 'type:tooling'}]},
                        }
                    ],
                    body='Closes #102',
                ),
                'fixes',
            ),
            (
                'code spans and foreign refs ignored with CRLF',
                _pr(
                    16,
                    'L',
                    body=(
                        '```\r\nFixes #999\r\n```\r\n'
                        'Also saw `Closes #999`, other/repo#999, '
                        'and https://github.com/other/repo/issues/999.\r\n'
                        'Fixes: #102'
                    ),
                ),
                'fixes',
            ),
            (
                'multi-PR issue part 1 via Part of and title',
                _pr(17, '#500: Part 1', body='Part of #500'),
                'features',
            ),
            (
                'multi-PR issue part 2 via Closes',
                _pr(18, 'Finish #500', body='Closes #500'),
                'features',
            ),
            (
                'unmatched PR without labels or refs',
                _pr(19, 'Unlabeled tweak', body='CI Smoke run #51799090397'),
                'other',
            ),
        ]
        for label, pr, expected in cases:
            with self.subTest(label):
                actual = release_notes._classify_pr(pr, issue_labels, repo_full_name=REPO)
                self.assertEqual(actual, expected)

    def test_filters_unmerged_wrong_base_foreign_repo_duplicates_and_bookkeeping(self) -> None:
        in_range = {f'{n:040x}' for n in (10, 11, 12, 13, 14)}
        prs = [
            _pr(10, 'Keep me', labels=['type:enhancement']),
            _pr(10, 'Keep me duplicate', labels=['type:enhancement']),
            _pr(11, 'Bookkeeping by PR number', head_ref='chore/release'),
            _pr(12, 'Bookkeeping by branch', head_ref='release/prepare-v0.1.1'),
            _pr(13, 'Wrong base', base_ref='dev'),
            _pr(14, 'Foreign repo', base_repo='fork/plutonian-rpg'),
            _pr(15, 'Out of range', merge_sha='f' * 40),
            _pr(16, 'Unmerged', merged_at=None, merge_sha=f'{10:040x}'),
        ]
        selected = release_notes._filter_in_range_prs(
            prs,
            in_range,
            exclude_pr_number=11,
            repo_full_name=REPO,
        )
        self.assertEqual([pr['number'] for pr in selected], [10])

    def test_untrusted_titles_and_metadata_are_escaped_and_bounded(self) -> None:
        cases = [
            ('close details and script', '</details><script>alert(1)</script>'),
            ('markdown link injection', '[click](https://evil.example)'),
            ('markdown image injection', '![img](https://evil.example/x.png)'),
            ('unclosed backtick', 'Break `code'),
            ('emphasis and strike', '*bold* snake_case ~~strike~~'),
            ('heading marker', '# Heading'),
            ('blockquote marker', '> Quote'),
            ('bullet marker', '- nested bullet'),
            ('ordered list marker', '1. ordered item'),
            ('embedded newline heading', '\n## Injected heading'),
            ('bidi and control chars', 'Safe\u202e\u200f\u200e\u061c\x85\x07Title'),
            ('bare url and www autolinks', 'Visit https://evil.example and www.evil.example'),
            ('whitespace only falls back', '   \t\n  '),
        ]
        prs = [
            _pr(
                idx,
                title,
                labels=['type:tooling' if idx % 2 == 0 else 'type:enhancement'],
                html_url='https://evil.example/fake)',
            )
            for idx, (_, title) in enumerate(cases, start=10)
        ]
        notes = release_notes.render_release_notes(
            request=_request(),
            candidate_sha=SHA,
            repo_full_name=REPO,
            merged_prs=prs,
        )
        self.assertEqual(notes.count('</details>'), 1)
        self.assertNotIn('<script>', notes)
        self.assertNotIn('evil.example/fake', notes)
        self.assertIn(r'\[click\](https\://evil.example)', notes)
        self.assertIn(r'!\[img\](https\://evil.example/x.png)', notes)
        self.assertIn(r'Visit https\://evil.example and www\.evil.example', notes)
        for char in ('\u202e', '\u200f', '\u200e', '\u061c', '\x85', '\x07'):
            self.assertNotIn(char, notes)
        self.assertNotIn('\n## Injected heading', notes)
        self.assertIn(f'PR #{10 + len(cases) - 1}', notes)
        for idx in range(10, 10 + len(cases)):
            self.assertIn(f'([#{idx}](https://github.com/{REPO}/pull/{idx}))', notes)
        # Collapsed details keeps blank lines around its Markdown body.
        self.assertIn('<details>\n<summary>Internal improvements and tooling</summary>\n\n', notes)
        self.assertIn('\n\n</details>\n', notes)

        with self.assertRaises(policy.ReleasePolicyError):
            release_notes.render_release_notes(
                request=_request(),
                candidate_sha=SHA,
                repo_full_name='invalid/repo/name',
            )
        with self.assertRaises(policy.ReleasePolicyError):
            release_notes.render_release_notes(
                request=_request(),
                candidate_sha='not-a-sha',
                repo_full_name=REPO,
            )


class ReleaseNotesGitFixturesTests(unittest.TestCase):
    def test_baseline_save_matrix_and_post_candidate_exclusion(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = root / 'repo'
            repo.mkdir()
            releases_file = root / 'releases.json'
            prs_file = root / 'prs.json'
            issues_file = root / 'issues.json'
            out_file = root / 'notes.md'

            # Initial 0.1.0 at save v48.
            _init_repo(repo, '0.1.0', 48)
            for label, releases_payload in (
                ('empty history', []),
                ('drafts only', [_release('v0.1.0', None, draft=True, release_id=1)]),
            ):
                with self.subTest(label):
                    releases_file.write_text(json.dumps(releases_payload), encoding='utf-8')
                    rc, _, err = _run_cli(
                        [
                            'generate',
                            '--repo-root',
                            str(repo),
                            '--releases-json',
                            str(releases_file),
                            '--candidate-ref',
                            'HEAD',
                            '--repo',
                            REPO,
                            '--out',
                            str(out_file),
                        ]
                    )
                    self.assertEqual(rc, 0, err)
                    notes = out_file.read_text(encoding='utf-8')
                    self.assertIn('# The Plutonian v0.1.0', notes)
                    self.assertIn('## Welcome', notes)
                    self.assertIn('`v48`', notes)
                    self.assertNotIn('## Changes Since', notes)
            _git(repo, 'tag', 'v0.1.0')

            # Compatible patch 0.1.1 (save v48 -> v48) and intervening draft v0.1.5.
            sha_patch = _commit_change(repo, 'a.txt', '1', 'Patch commit', version='0.1.1')
            # Save bumps v48 -> v49 -> v50 for 0.2.0.
            _commit_change(repo, 'b.txt', '2', 'Save bump 1', save_version=49)
            sha_minor = _commit_change(
                repo,
                'c.txt',
                '3',
                'Save bump 2',
                version='0.2.0',
                save_version=50,
            )
            # Pre-release v1.1.0 at save v49 after stable v1.0.0 at save v48.
            _git(repo, 'tag', 'v1.0.0', 'v0.1.0')
            sha_prerelease = _commit_change(
                repo, 'd.txt', '4', 'Pre-release commit', version='1.1.0', save_version=49
            )
            _git(repo, 'tag', 'v1.1.0', sha_prerelease)
            sha_after_pre = _commit_change(
                repo, 'e.txt', '5', 'Post pre-release', version='1.1.1', save_version=49
            )
            # Post-candidate merge must never leak into notes for sha_after_pre.
            sha_post_candidate = _commit_change(repo, 'f.txt', '6', 'Merged after candidate')

            issues_file.write_text(
                json.dumps({'201': ['type:enhancement'], '202': ['type:bug']}),
                encoding='utf-8',
            )
            prs_payload = [
                [_pr(1, 'Before baseline', labels=['type:enhancement'], merge_sha=sha_patch)],
                [
                    _pr(
                        2,
                        'Changed format feature',
                        labels=['type:enhancement'],
                        merge_sha=sha_minor,
                    ),
                    _pr(
                        2,
                        'Changed format feature',
                        labels=['type:enhancement'],
                        merge_sha=sha_minor,
                    ),
                    _pr(3, 'Fix after prerelease', body='Closes #202', merge_sha=sha_after_pre),
                ],
                [
                    _pr(
                        4,
                        'Post candidate change',
                        labels=['type:bug'],
                        merge_sha=sha_post_candidate,
                    ),
                    _pr(
                        5,
                        'Prepare release v1.1.1',
                        head_ref='release/prepare-v1.1.1',
                        merge_sha=sha_after_pre,
                    ),
                ],
            ]
            prs_file.write_text(json.dumps(prs_payload), encoding='utf-8')

            # Unchanged format patch against v0.1.0.
            releases_file.write_text(
                json.dumps([_release('v0.1.0', '2026-01-01T00:00:00Z', prerelease=True)]),
                encoding='utf-8',
            )
            rc, _, err = _run_cli(
                [
                    'generate',
                    '--repo-root',
                    str(repo),
                    '--releases-json',
                    str(releases_file),
                    '--candidate-ref',
                    sha_patch,
                    '--repo',
                    REPO,
                    '--prs-json',
                    str(prs_file),
                    '--issues-json',
                    str(issues_file),
                    '--out',
                    str(out_file),
                ]
            )
            self.assertEqual(rc, 0, err)
            patch_notes = out_file.read_text(encoding='utf-8')
            self.assertIn('`v0.1.0`', patch_notes)
            self.assertIn('`v48`', patch_notes)
            self.assertNotIn('> **Warning:**', patch_notes)
            self.assertEqual(patch_notes.count('[#1]'), 1)
            self.assertNotIn('[#2]', patch_notes)

            # Changed format 0.2.0 with intervening draft v0.1.5 ignored.
            releases_file.write_text(
                json.dumps(
                    [
                        [_release('v0.1.0', '2026-01-01T00:00:00Z', prerelease=True, release_id=1)],
                        [_release('v0.1.5', '2026-01-15T00:00:00Z', draft=True, release_id=2)],
                    ]
                ),
                encoding='utf-8',
            )
            rc, _, err = _run_cli(
                [
                    'generate',
                    '--repo-root',
                    str(repo),
                    '--releases-json',
                    str(releases_file),
                    '--candidate-ref',
                    sha_minor,
                    '--repo',
                    REPO,
                    '--prs-json',
                    str(prs_file),
                    '--issues-json',
                    str(issues_file),
                    '--out',
                    str(out_file),
                ]
            )
            self.assertEqual(rc, 0, err)
            minor_notes = out_file.read_text(encoding='utf-8')
            self.assertIn('> **Warning:**', minor_notes)
            self.assertIn('`v0.1.0`', minor_notes)
            self.assertIn('`v48`', minor_notes)
            self.assertIn('`v50`', minor_notes)
            self.assertNotIn('v0.1.5', minor_notes)
            self.assertEqual(minor_notes.count('[#2]'), 1)
            self.assertNotIn('[#4]', minor_notes)

            # Published pre-release v1.1.0 wins over older stable v1.0.0.
            releases_file.write_text(
                json.dumps(
                    [
                        _release('v1.0.0', '2026-01-01T00:00:00Z', prerelease=False, release_id=1),
                        _release('v1.1.0', '2026-02-01T00:00:00Z', prerelease=True, release_id=2),
                    ]
                ),
                encoding='utf-8',
            )
            rc, _, err = _run_cli(
                [
                    'generate',
                    '--repo-root',
                    str(repo),
                    '--releases-json',
                    str(releases_file),
                    '--candidate-ref',
                    sha_after_pre,
                    '--repo',
                    REPO,
                    '--prs-json',
                    str(prs_file),
                    '--issues-json',
                    str(issues_file),
                    '--out',
                    str(out_file),
                ]
            )
            self.assertEqual(rc, 0, err)
            pre_notes = out_file.read_text(encoding='utf-8')
            self.assertIn('`v1.1.0`', pre_notes)
            self.assertNotIn('`v1.0.0`', pre_notes)
            self.assertIn('`v49`', pre_notes)
            self.assertNotIn('> **Warning:**', pre_notes)
            self.assertIn('[#3]', pre_notes)
            self.assertNotIn('[#1]', pre_notes)
            self.assertNotIn('[#2]', pre_notes)
            self.assertNotIn('[#4]', pre_notes)
            self.assertNotIn('[#5]', pre_notes)

            # Reversing page order yields byte-identical output.
            prs_reversed = root / 'prs_reversed.json'
            prs_reversed.write_text(
                json.dumps([list(reversed(page)) for page in reversed(prs_payload)]),
                encoding='utf-8',
            )
            out_reversed = root / 'notes_reversed.md'
            rc, _, err = _run_cli(
                [
                    'generate',
                    '--repo-root',
                    str(repo),
                    '--releases-json',
                    str(releases_file),
                    '--candidate-ref',
                    sha_after_pre,
                    '--repo',
                    REPO,
                    '--prs-json',
                    str(prs_reversed),
                    '--issues-json',
                    str(issues_file),
                    '--out',
                    str(out_reversed),
                ]
            )
            self.assertEqual(rc, 0, err)
            self.assertEqual(pre_notes, out_reversed.read_text(encoding='utf-8'))

            # Stale --request-file is rejected when cross-checked against --releases-json.
            stale_req = root / 'stale.json'
            stale_req.write_text(
                policy.format_request(
                    _request(
                        version='1.1.1',
                        previous_tag='v1.0.0',
                        previous_save=48,
                        candidate_save=49,
                    )
                ),
                encoding='utf-8',
            )
            rc, _, err = _run_cli(
                [
                    'generate',
                    '--repo-root',
                    str(repo),
                    '--request-file',
                    str(stale_req),
                    '--releases-json',
                    str(releases_file),
                    '--candidate-ref',
                    sha_after_pre,
                    '--repo',
                    REPO,
                    '--out',
                    str(out_file),
                ]
            )
            self.assertEqual(rc, 1)
            self.assertIn('v1.1.0', err)

            # Standalone preview rejects a save-breaking patch bump and mismatched Cargo.lock.
            sha_bad_patch = _commit_change(
                repo,
                'g.txt',
                '7',
                'Save-breaking patch',
                version='1.1.2',
                save_version=50,
            )
            rc, _, err = _run_cli(
                [
                    'generate',
                    '--repo-root',
                    str(repo),
                    '--releases-json',
                    str(releases_file),
                    '--candidate-ref',
                    sha_bad_patch,
                    '--repo',
                    REPO,
                    '--out',
                    str(out_file),
                ]
            )
            self.assertEqual(rc, 1)
            self.assertIn('v49', err)
            self.assertIn('v50', err)

            (repo / 'Cargo.lock').write_text(_cargo_lock('1.1.1'), encoding='utf-8')
            _git(repo, 'add', 'Cargo.lock')
            _git(repo, 'commit', '-q', '-m', 'Mismatched lockfile')
            sha_bad_lock = _git(repo, 'rev-parse', 'HEAD')
            rc, _, err = _run_cli(
                [
                    'generate',
                    '--repo-root',
                    str(repo),
                    '--releases-json',
                    str(releases_file),
                    '--candidate-ref',
                    sha_bad_lock,
                    '--repo',
                    REPO,
                    '--out',
                    str(out_file),
                ]
            )
            self.assertEqual(rc, 1)
            self.assertIn('Cargo.lock', err)


class GraphQLAndFallbackTests(unittest.TestCase):
    def test_graphql_pagination_early_stop_and_inner_connections(self) -> None:
        sha1 = '1' * 40
        sha2 = '2' * 40
        calls: list[list[str]] = []

        def fake_gh_json(args: list[str]) -> dict[str, object]:
            calls.append(args)
            joined = ' '.join(args)
            if 'history(first: 100' in joined and 'cursor=page2' not in joined:
                return {
                    'data': {
                        'repository': {
                            'object': {
                                'history': {
                                    'pageInfo': {'hasNextPage': True, 'endCursor': 'page2'},
                                    'nodes': [
                                        {
                                            'oid': sha1,
                                            'associatedPullRequests': {
                                                'pageInfo': {
                                                    'hasNextPage': True,
                                                    'endCursor': 'pr_c2',
                                                },
                                                'nodes': [
                                                    _gql_pr(
                                                        10,
                                                        'First PR',
                                                        sha1,
                                                        labels=['work:code'],
                                                        labels_page_info={
                                                            'hasNextPage': True,
                                                            'endCursor': 'lbl_c2',
                                                        },
                                                        closing_issues=[
                                                            {
                                                                'number': 100,
                                                                'repository': {
                                                                    'nameWithOwner': REPO
                                                                },
                                                                'labels': {
                                                                    'pageInfo': {
                                                                        'hasNextPage': True,
                                                                        'endCursor': 'il_c2',
                                                                    },
                                                                    'nodes': [
                                                                        {'name': 'work:code'}
                                                                    ],
                                                                },
                                                            }
                                                        ],
                                                        closing_page_info={
                                                            'hasNextPage': True,
                                                            'endCursor': 'ci_c2',
                                                        },
                                                    )
                                                ],
                                            },
                                        }
                                    ],
                                }
                            }
                        }
                    }
                }
            if 'cursor=pr_c2' in joined:
                return {
                    'data': {
                        'repository': {
                            'object': {
                                'associatedPullRequests': {
                                    'pageInfo': {'hasNextPage': False, 'endCursor': None},
                                    'nodes': [_gql_pr(11, 'Second PR', sha1, labels=['type:bug'])],
                                }
                            }
                        }
                    }
                }
            if 'cursor=lbl_c2' in joined:
                return {
                    'data': {
                        'repository': {
                            'pullRequest': {
                                'labels': {
                                    'pageInfo': {'hasNextPage': False, 'endCursor': None},
                                    'nodes': [{'name': 'complexity:1-low'}],
                                }
                            }
                        }
                    }
                }
            if 'cursor=ci_c2' in joined:
                return {
                    'data': {
                        'repository': {
                            'pullRequest': {
                                'closingIssuesReferences': {
                                    'pageInfo': {'hasNextPage': False, 'endCursor': None},
                                    'nodes': [],
                                }
                            }
                        }
                    }
                }
            if 'cursor=il_c2' in joined:
                return {
                    'data': {
                        'repository': {
                            'issue': {
                                'labels': {
                                    'pageInfo': {'hasNextPage': False, 'endCursor': None},
                                    'nodes': [{'name': 'type:enhancement'}],
                                }
                            }
                        }
                    }
                }
            if 'cursor=page2' in joined:
                return {
                    'data': {
                        'repository': {
                            'object': {
                                'history': {
                                    # Still has page 3, but remaining is empty after sha2.
                                    'pageInfo': {'hasNextPage': True, 'endCursor': 'page3'},
                                    'nodes': [
                                        {
                                            'oid': sha2,
                                            'associatedPullRequests': {
                                                'pageInfo': {
                                                    'hasNextPage': False,
                                                    'endCursor': None,
                                                },
                                                'nodes': [
                                                    _gql_pr(
                                                        12,
                                                        'Third PR',
                                                        sha2,
                                                        labels=['type:tooling'],
                                                    )
                                                ],
                                            },
                                        }
                                    ],
                                }
                            }
                        }
                    }
                }
            raise AssertionError(f'Unexpected GraphQL call: {args}')

        with patch.object(release_notes, 'run_gh_json', side_effect=fake_gh_json):
            prs, inline_labels = release_notes._fetch_prs_graphql(REPO, sha1, {sha1, sha2})

        self.assertEqual([pr['number'] for pr in prs], [10, 11, 12])
        self.assertEqual(inline_labels[100], {'work:code', 'type:enhancement'})
        self.assertFalse(any('cursor=page3' in ' '.join(call) for call in calls))

        notes = release_notes.render_release_notes(
            request=_request(),
            candidate_sha=sha1,
            repo_full_name=REPO,
            merged_prs=prs,
            issue_labels_by_number=inline_labels,
            in_range_shas={sha1, sha2},
        )
        self.assertIn('### New Features and Improvements', notes)
        self.assertIn('First PR ([#10]', notes)
        self.assertIn('Second PR ([#11]', notes)
        self.assertIn('Third PR ([#12]', notes)

    def test_graphql_errors_and_stalled_cursor_raise(self) -> None:
        with (
            patch.object(
                release_notes,
                'run_gh_json',
                return_value={'errors': [{'message': 'boom'}]},
            ),
            self.assertRaisesRegex(policy.ReleasePolicyError, 'GraphQL query failed'),
        ):
            release_notes._fetch_prs_graphql(REPO, SHA, {SHA})

        with (
            patch.object(
                release_notes,
                'run_gh_json',
                return_value={
                    'data': {
                        'repository': {
                            'object': {
                                'history': {
                                    'pageInfo': {'hasNextPage': True, 'endCursor': None},
                                    'nodes': [],
                                }
                            }
                        }
                    }
                },
            ),
            self.assertRaisesRegex(policy.ReleasePolicyError, 'without advancing endCursor'),
        ):
            release_notes._fetch_prs_graphql(REPO, SHA, {SHA})

    def test_load_prs_payload_supports_graphql_pages(self) -> None:
        sha1 = '1' * 40
        pages = [
            {
                'data': {
                    'repository': {
                        'object': {
                            'history': {
                                'nodes': [
                                    {
                                        'oid': sha1,
                                        'associatedPullRequests': {
                                            'nodes': [
                                                _gql_pr(
                                                    20,
                                                    'From GraphQL',
                                                    sha1,
                                                    closing_issues=[
                                                        {
                                                            'number': 300,
                                                            'repository': {'nameWithOwner': REPO},
                                                            'labels': {
                                                                'nodes': [{'name': 'type:bug'}]
                                                            },
                                                        }
                                                    ],
                                                )
                                            ]
                                        },
                                    }
                                ]
                            }
                        }
                    }
                }
            }
        ]
        prs, inline = release_notes._load_prs_payload(pages, REPO)
        self.assertEqual([pr['number'] for pr in prs], [20])
        self.assertEqual(inline[300], {'type:bug'})

    def test_rest_fallback_issue_lookup_handles_404_pr_and_server_errors(self) -> None:
        prs = [
            _pr(30, 'Needs fallback', body='Closes #301, #302 and #303'),
            _pr(31, 'Already known', body='Closes #304'),
        ]

        def fake_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
            endpoint = cmd[-1]
            if endpoint.endswith('/301'):
                return subprocess.CompletedProcess(
                    cmd, returncode=1, stdout='', stderr='HTTP 404: Not Found'
                )
            if endpoint.endswith('/302'):
                return subprocess.CompletedProcess(
                    cmd,
                    returncode=0,
                    stdout=json.dumps({'pull_request': {}, 'labels': [{'name': 'type:bug'}]}),
                    stderr='',
                )
            if endpoint.endswith('/303'):
                return subprocess.CompletedProcess(
                    cmd,
                    returncode=0,
                    stdout=json.dumps({'labels': [{'name': 'type:enhancement'}]}),
                    stderr='',
                )
            raise AssertionError(f'Unexpected gh call: {cmd}')

        with patch.object(release_notes.subprocess, 'run', side_effect=fake_run):
            labels = release_notes._fetch_issue_labels(REPO, prs, known_issue_labels={304: set()})

        self.assertNotIn(301, labels)
        self.assertNotIn(302, labels)
        self.assertEqual(labels[303], ['type:enhancement'])
        self.assertEqual(labels[304], [])

        with (
            patch.object(
                release_notes.subprocess,
                'run',
                return_value=subprocess.CompletedProcess(
                    ['gh'], returncode=1, stdout='', stderr='HTTP 502: Bad Gateway'
                ),
            ),
            self.assertRaisesRegex(policy.ReleasePolicyError, '502'),
        ):
            release_notes._fetch_issue_labels(REPO, [_pr(40, 'Fail', body='Closes #401')])


if __name__ == '__main__':
    unittest.main()
