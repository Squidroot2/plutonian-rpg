"""Unit and git-fixture tests for release preparation and save-version policy."""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

RELEASE_DIR = Path(__file__).resolve().parent
if str(RELEASE_DIR) not in sys.path:
    sys.path.insert(0, str(RELEASE_DIR))

import policy  # noqa: E402
import prepare_release  # noqa: E402


def _save_rs(version: int) -> str:
    lo = version & 0xFF
    hi = (version >> 8) & 0xFF
    return f'pub(super) const HEADER: &[u8; 8] = b"PLUT\\x{lo:02x}\\x{hi:02x}\\x00\\x00";\n'


def _cargo_toml(version: str) -> str:
    return (
        '[package]\n'
        'name = "plutonian-rpg"\n'
        f'version = "{version}"\n'
        'edition = "2024"\n\n'
        '[dependencies]\n'
        'serde = { version = "1", features = ["derive"] }\n'
    )


def _cargo_lock(version: str) -> str:
    return (
        'version = 4\n\n'
        '[[package]]\n'
        'name = "other-dep"\n'
        'version = "0.1.0"\n\n'
        '[[package]]\n'
        'name = "plutonian-rpg"\n'
        f'version = "{version}"\n'
        'dependencies = [\n'
        ' "other-dep",\n'
        ']\n\n'
        '[[package]]\n'
        'name = "plutonian-save"\n'
        'version = "0.1.0"\n'
        'dependencies = [\n'
        ' "plutonian-rpg",\n'
        ']\n'
    )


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
        'html_url': f'https://github.com/org/repo/releases/tag/{tag}',
    }


def _git(repo: Path, *args: str) -> str:
    return subprocess.check_output(
        ['git', *args],
        cwd=repo,
        text=True,
        encoding='utf-8',
    ).strip()


def _init_repo(repo: Path, version: str, save_version: int) -> None:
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


def _commit_save_version(repo: Path, save_version: int, msg: str) -> str:
    (repo / 'crates' / 'plutonian-game' / 'src' / 'save' / 'save.rs').write_text(
        _save_rs(save_version), encoding='utf-8'
    )
    _git(repo, 'add', 'crates/plutonian-game/src/save/save.rs')
    _git(repo, 'commit', '-q', '-m', msg)
    return _git(repo, 'rev-parse', 'HEAD')


def _pr_payload(
    *,
    merged: bool = True,
    base_ref: str = 'master',
    base_repo: str = 'org/repo',
    head_ref: str = 'release/prepare-v0.1.1',
    head_repo: str | None = 'org/repo',
    author: str = 'github-actions[bot]',
    merge_sha: str = 'a' * 40,
) -> dict[str, object]:
    return {
        'merged': merged,
        'merge_commit_sha': merge_sha,
        'base': {'ref': base_ref, 'repo': {'full_name': base_repo}},
        'head': {
            'ref': head_ref,
            'repo': {'full_name': head_repo} if head_repo is not None else None,
        },
        'user': {'login': author},
    }


class BaselineSelectionTests(unittest.TestCase):
    def test_baseline_selection_cases(self) -> None:
        cases = [
            ('empty history', [], None),
            (
                'ignores draft and picks latest published',
                [
                    _release('v0.1.0', '2026-01-01T00:00:00Z', release_id=1),
                    _release('v0.2.0', None, draft=True, release_id=2),
                    _release('v0.3.0', '2026-05-01T00:00:00Z', draft=True, release_id=3),
                ],
                'v0.1.0',
            ),
            (
                'published pre-release newer than stable wins',
                [
                    _release('v1.0.0', '2026-01-01T00:00:00Z', prerelease=False, release_id=1),
                    _release('v1.1.0', '2026-02-01T00:00:00Z', prerelease=True, release_id=2),
                    _release('v1.2.0', '2026-03-01T00:00:00Z', draft=True, release_id=3),
                ],
                'v1.1.0',
            ),
        ]
        for label, payload, expected_tag in cases:
            with self.subTest(label):
                result = policy.select_baseline_release(payload)
                self.assertEqual(result.tag_name if result else None, expected_tag)

    def test_unreadable_release_data_rejected(self) -> None:
        bad_payloads: list[tuple[str, object]] = [
            ('not a list', {'message': 'error'}),
            ('non-object item', ['oops']),
            (
                'missing draft flag',
                [{'tag_name': 'v0.1.0', 'published_at': '2026-01-01T00:00:00Z'}],
            ),
            ('unreadable tag', [_release('release-1', '2026-01-01T00:00:00Z')]),
            ('published release missing published_at', [_release('v0.1.0', None, draft=False)]),
            ('bad timestamp', [_release('v0.1.0', 'not-a-date')]),
            ('missing timezone', [_release('v0.1.0', '2026-01-01T00:00:00')]),
        ]
        for label, payload in bad_payloads:
            with self.subTest(label), self.assertRaises(policy.ReleasePolicyError):
                policy.select_baseline_release(payload)

    def test_failed_github_lookup_raises_instead_of_empty_history(self) -> None:
        failed = subprocess.CompletedProcess(['gh', 'api'], returncode=1, stdout='', stderr='boom')
        with (
            patch.object(prepare_release.subprocess, 'run', return_value=failed),
            self.assertRaisesRegex(policy.ReleasePolicyError, 'GitHub API lookup failed'),
        ):
            prepare_release._load_releases(None, 'org/repo')

    def test_ensure_tag_available_rejects_git_tag_and_draft_release(self) -> None:
        with self.assertRaisesRegex(policy.ReleasePolicyError, 'already exists in git'):
            policy.ensure_tag_available('v0.1.0', ['v0.1.0'], [])
        with self.assertRaisesRegex(policy.ReleasePolicyError, 'draft release'):
            policy.ensure_tag_available('v0.2.0', [], [_release('v0.2.0', None, draft=True)])
        policy.ensure_tag_available('v0.3.0', ['v0.1.0'], [_release('v0.2.0', None, draft=True)])


class VersionAndSavePolicyTests(unittest.TestCase):
    def test_version_and_save_matrix(self) -> None:
        baseline = policy.select_baseline_release(
            [_release('v0.1.0', '2026-01-01T00:00:00Z', prerelease=True)]
        )
        cargo = policy.SemVer(0, 1, 0)
        cases = [
            # (label, base, bump, explicit, base_save, cand_save, exp_version, exp_changed)
            ('initial at existing version', None, 'initial', '', None, 48, '0.1.0', False),
            ('compatible patch', baseline, 'patch', '', 48, 48, '0.1.1', False),
            ('save-breaking patch rejected', baseline, 'patch', '', 48, 49, None, None),
            (
                'save-breaking explicit patch rejected',
                baseline,
                'explicit',
                '0.1.5',
                48,
                49,
                None,
                None,
            ),
            ('minor bump unchanged save', baseline, 'minor', '', 48, 48, '0.2.0', False),
            ('minor bump changed save', baseline, 'minor', '', 48, 49, '0.2.0', True),
            ('major bump changed save', baseline, 'major', '', 48, 52, '1.0.0', True),
            (
                'explicit minor bump multiple save changes',
                baseline,
                'explicit',
                '0.3.0',
                46,
                49,
                '0.3.0',
                True,
            ),
            ('duplicate explicit rejected', baseline, 'explicit', '0.1.0', 48, 48, None, None),
            ('non-increasing explicit rejected', baseline, 'explicit', '0.0.9', 48, 48, None, None),
            (
                'invalid explicit with v prefix rejected',
                baseline,
                'explicit',
                'v0.1.1',
                48,
                48,
                None,
                None,
            ),
            ('invalid explicit semver rejected', baseline, 'explicit', '0.1', 48, 48, None, None),
            ('initial rejected after release', baseline, 'initial', '', 48, 48, None, None),
            ('patch rejected with empty history', None, 'patch', '', None, 48, None, None),
            (
                'version rejected for non-explicit bump',
                baseline,
                'patch',
                '0.1.1',
                48,
                48,
                None,
                None,
            ),
            (
                'initial explicit below cargo rejected',
                None,
                'explicit',
                '0.0.9',
                None,
                48,
                None,
                None,
            ),
            (
                'initial explicit equal cargo accepted',
                None,
                'explicit',
                '0.1.0',
                None,
                48,
                '0.1.0',
                False,
            ),
            (
                'initial explicit above cargo accepted',
                None,
                'explicit',
                '0.2.0',
                None,
                48,
                '0.2.0',
                False,
            ),
        ]
        for label, base, bump, explicit, base_save, cand_save, exp_ver, exp_changed in cases:
            with self.subTest(label):
                if exp_ver is None:
                    with self.assertRaises(policy.ReleasePolicyError):
                        policy.build_request(bump, explicit, cargo, base, base_save, cand_save)
                else:
                    req = policy.build_request(bump, explicit, cargo, base, base_save, cand_save)
                    self.assertEqual(str(req.version), exp_ver)
                    self.assertEqual(req.save_format_changed, exp_changed)
                    self.assertEqual(req.is_prerelease, exp_ver.startswith('0.'))

    def test_version_cannot_decrease_below_cargo_manifest(self) -> None:
        baseline = policy.select_baseline_release(
            [_release('v0.1.0', '2026-01-01T00:00:00Z', prerelease=True)]
        )
        cases = [
            ('patch below ahead manifest rejected', policy.SemVer(0, 2, 0), 'patch', '', None),
            (
                'explicit below ahead manifest rejected',
                policy.SemVer(0, 2, 0),
                'explicit',
                '0.1.5',
                None,
            ),
            (
                'explicit below higher manifest rejected',
                policy.SemVer(0, 5, 0),
                'explicit',
                '0.2.0',
                None,
            ),
            (
                'minor matching ahead manifest accepted',
                policy.SemVer(0, 2, 0),
                'minor',
                '',
                '0.2.0',
            ),
            (
                'explicit matching ahead manifest accepted',
                policy.SemVer(0, 2, 0),
                'explicit',
                '0.2.0',
                '0.2.0',
            ),
        ]
        for label, cargo, bump, explicit, exp_ver in cases:
            with self.subTest(label):
                if exp_ver is None:
                    with self.assertRaises(policy.ReleasePolicyError):
                        policy.build_request(bump, explicit, cargo, baseline, 48, 48)
                else:
                    req = policy.build_request(bump, explicit, cargo, baseline, 48, 48)
                    self.assertEqual(str(req.version), exp_ver)

    def test_render_pr_body_initial_cargo_change_message(self) -> None:
        unchanged = policy.build_request('initial', '', policy.SemVer(0, 1, 0), None, None, 48)
        body_unchanged = policy.render_pr_body(
            unchanged,
            'a' * 40,
            [],
            previous_cargo_version=policy.SemVer(0, 1, 0),
        )
        self.assertIn(
            'Initial playtest release at the existing `Cargo.toml` version.',
            body_unchanged,
        )

        bumped = policy.build_request('explicit', '0.2.0', policy.SemVer(0, 1, 0), None, None, 48)
        body_bumped = policy.render_pr_body(
            bumped,
            'a' * 40,
            [],
            previous_cargo_version=policy.SemVer(0, 1, 0),
        )
        self.assertIn(
            'Initial playtest release updating `Cargo.toml` and `Cargo.lock` from `0.1.0` to `0.2.0`.',
            body_bumped,
        )
        self.assertNotIn('at the existing `Cargo.toml` version', body_bumped)

    def test_cargo_and_lock_update_without_unrelated_churn(self) -> None:
        toml_in = _cargo_toml('0.1.0')
        lock_in = _cargo_lock('0.1.0')
        target = policy.SemVer(0, 2, 0)

        toml_out = policy.set_cargo_toml_version(toml_in, target)
        lock_out = policy.set_cargo_lock_version(lock_in, target)

        self.assertEqual(policy.read_cargo_toml_version(toml_out), target)
        self.assertEqual(policy.read_cargo_lock_version(lock_out), target)
        self.assertEqual(toml_in.replace('version = "0.1.0"', 'version = "0.2.0"', 1), toml_out)
        self.assertIn('name = "other-dep"\nversion = "0.1.0"', lock_out)
        self.assertIn('name = "plutonian-save"\nversion = "0.1.0"', lock_out)

    def test_reuses_bump_save_version_parser(self) -> None:
        self.assertEqual(policy.parse_save_header_version(_save_rs(0x30)), 0x30)
        self.assertEqual(policy.parse_save_header_version(_save_rs(0x0102)), 0x0102)
        two_byte = r'const HEADER: &[u8; 6] = b"PLUT\x02\x01";'
        self.assertEqual(policy.parse_save_header_version(two_byte), 0x0102)
        with self.assertRaises(policy.ReleasePolicyError):
            policy.parse_save_header_version('const HEADER: u8 = 1;')

    def test_reads_legacy_save_rs_path_at_historical_ref(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            _git(repo, 'init', '-q')
            _git(repo, 'config', 'user.name', 'Test')
            _git(repo, 'config', 'user.email', 'test@example.com')
            legacy_save = repo / 'src' / 'save' / 'save.rs'
            legacy_save.parent.mkdir(parents=True, exist_ok=True)
            legacy_save.write_text(_save_rs(47), encoding='utf-8')
            _git(repo, 'add', '.')
            _git(repo, 'commit', '-q', '-m', 'Pre-split save path')
            self.assertEqual(policy.read_save_format_at_ref(repo, 'HEAD'), 47)


class PrIdentityAndDedupeTests(unittest.TestCase):
    def test_open_release_pr_deduplication(self) -> None:
        prs = [
            _pr_payload(merged=False, head_ref='feat/other'),
            _pr_payload(merged=False, head_ref='release/prepare-v0.1.1', head_repo='fork/repo'),
        ]
        self.assertIsNone(policy.find_open_release_pr(prs, 'org/repo'))
        genuine = {
            **_pr_payload(merged=False, head_ref='release/prepare-v0.1.1'),
            'state': 'open',
            'number': 42,
            'title': 'Prepare release v0.1.1',
            'html_url': 'https://github.com/org/repo/pull/42',
        }
        self.assertEqual(policy.find_open_release_pr([*prs, genuine], 'org/repo'), genuine)

    def test_find_open_pr_cli_outputs_and_summary(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            prs_file = root / 'prs.json'
            gh_output = root / 'github_output.txt'
            gh_summary = root / 'github_summary.md'

            # Only a fork PR and a normal feature PR -> should_open=true.
            prs_file.write_text(
                json.dumps(
                    [
                        [
                            _pr_payload(merged=False, head_ref='feat/other'),
                            _pr_payload(
                                merged=False,
                                head_ref='release/prepare-v0.1.1',
                                head_repo='fork/repo',
                            ),
                        ]
                    ]
                ),
                encoding='utf-8',
            )
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = prepare_release.main(
                    [
                        'find-open-pr',
                        '--repo',
                        'org/repo',
                        '--prs-json',
                        str(prs_file),
                        '--github-output',
                        str(gh_output),
                        '--github-summary',
                        str(gh_summary),
                    ]
                )
            self.assertEqual(rc, 0)
            self.assertEqual(json.loads(out.getvalue()), {'found': False, 'should_open': True})
            self.assertEqual(
                gh_output.read_text(encoding='utf-8'),
                'should_open=true\nexisting_pr_url=\n',
            )
            self.assertFalse(gh_summary.exists())

            # Genuine same-repo open release PR -> should_open=false with URL and summary.
            gh_output.write_text('', encoding='utf-8')
            prs_file.write_text(
                json.dumps(
                    [
                        {
                            **_pr_payload(merged=False, head_ref='release/prepare-v0.1.1'),
                            'state': 'open',
                            'number': 42,
                            'title': 'Prepare release v0.1.1',
                            'html_url': 'https://github.com/org/repo/pull/42',
                        }
                    ]
                ),
                encoding='utf-8',
            )
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = prepare_release.main(
                    [
                        'find-open-pr',
                        '--repo',
                        'org/repo',
                        '--prs-json',
                        str(prs_file),
                        '--github-output',
                        str(gh_output),
                        '--github-summary',
                        str(gh_summary),
                    ]
                )
            self.assertEqual(rc, 0)
            parsed = json.loads(out.getvalue())
            self.assertFalse(parsed['should_open'])
            self.assertEqual(parsed['url'], 'https://github.com/org/repo/pull/42')
            self.assertEqual(
                gh_output.read_text(encoding='utf-8'),
                'should_open=false\nexisting_pr_url=https://github.com/org/repo/pull/42\n',
            )
            summary = gh_summary.read_text(encoding='utf-8')
            self.assertIn('Prepare release v0.1.1 (#42)', summary)
            self.assertIn('https://github.com/org/repo/pull/42', summary)

    def test_verify_release_pr_identity(self) -> None:
        target = policy.SemVer(0, 1, 1)
        valid_files = [{'filename': 'release/request.json', 'status': 'modified'}]
        self.assertEqual(
            policy.verify_release_pr_identity(_pr_payload(), 'org/repo', valid_files, target),
            'a' * 40,
        )
        rejections = [
            ('unmerged', _pr_payload(merged=False), valid_files),
            ('fork', _pr_payload(head_repo='someone/repo'), valid_files),
            ('wrong branch', _pr_payload(head_ref='feat/fake'), valid_files),
            ('wrong version branch', _pr_payload(head_ref='release/prepare-v0.2.0'), valid_files),
            ('non-bot author', _pr_payload(author='octocat'), valid_files),
            (
                'ordinary PR without request file',
                _pr_payload(),
                [{'filename': 'README.md', 'status': 'modified'}],
            ),
            (
                'deleted request file',
                _pr_payload(),
                [{'filename': 'release/request.json', 'status': 'removed'}],
            ),
            ('invalid merge sha', _pr_payload(merge_sha='short'), valid_files),
        ]
        for label, pr, files in rejections:
            with self.subTest(label), self.assertRaises(policy.ReleasePolicyError):
                policy.verify_release_pr_identity(pr, 'org/repo', files, target)


class GitWorkflowEndToEndTests(unittest.TestCase):
    def test_initial_later_multiple_saves_and_stale_revalidation(self) -> None:
        def run_cli(argv: list[str]) -> tuple[int, str, str]:
            out = io.StringIO()
            err = io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = prepare_release.main(argv)
            return code, out.getvalue(), err.getvalue()

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = root / 'repo'
            repo.mkdir()
            releases_file = root / 'releases.json'
            tags_file = root / 'tags.txt'
            _init_repo(repo, '0.1.0', 48)

            # Initial release at existing 0.1.0 leaves Cargo.toml and Cargo.lock untouched.
            releases_file.write_text('[]', encoding='utf-8')
            tags_file.write_text('', encoding='utf-8')
            pr_body = root / 'pr-body.md'
            rc, _, _ = run_cli(
                [
                    'plan',
                    '--repo-root',
                    str(repo),
                    '--bump',
                    'initial',
                    '--releases-json',
                    str(releases_file),
                    '--existing-tags-file',
                    str(tags_file),
                    '--pr-body-out',
                    str(pr_body),
                    '--apply',
                ]
            )
            self.assertEqual(rc, 0)
            self.assertEqual(
                _git(repo, 'status', '--porcelain'),
                '?? release/',
            )
            request_text = (repo / 'release' / 'request.json').read_text(encoding='utf-8')
            req = policy.parse_request(request_text)
            self.assertTrue(req.is_initial)
            self.assertEqual(str(req.version), '0.1.0')
            self.assertTrue(req.is_prerelease)
            self.assertIn('close and reopen this PR', pr_body.read_text(encoding='utf-8'))

            _git(repo, 'add', 'release/request.json')
            _git(repo, 'commit', '-q', '-m', 'Prepare release v0.1.0')
            rc, _, _ = run_cli(
                ['validate', '--repo-root', str(repo), '--releases-json', str(releases_file)]
            )
            self.assertEqual(rc, 0)
            _git(repo, 'tag', 'v0.1.0')

            # Compatible patch 0.1.1 with unchanged save format passes and updates Cargo + lockfile.
            releases_file.write_text(
                json.dumps([_release('v0.1.0', '2026-01-01T00:00:00Z', prerelease=True)]),
                encoding='utf-8',
            )
            tags_file.write_text('v0.1.0\n', encoding='utf-8')
            # Bare tag v9.9.9 must not affect baseline selection.
            _git(repo, 'tag', 'v9.9.9')
            tags_file.write_text('v0.1.0\nv9.9.9\n', encoding='utf-8')

            rc, _, _ = run_cli(
                [
                    'plan',
                    '--repo-root',
                    str(repo),
                    '--bump',
                    'patch',
                    '--releases-json',
                    str(releases_file),
                    '--existing-tags-file',
                    str(tags_file),
                    '--apply',
                ]
            )
            self.assertEqual(rc, 0)
            self.assertEqual(
                policy.read_cargo_toml_version((repo / 'Cargo.toml').read_text(encoding='utf-8')),
                policy.SemVer(0, 1, 1),
            )
            self.assertEqual(
                policy.read_cargo_lock_version((repo / 'Cargo.lock').read_text(encoding='utf-8')),
                policy.SemVer(0, 1, 1),
            )
            _git(repo, 'add', 'Cargo.toml', 'Cargo.lock', 'release/request.json')
            _git(repo, 'commit', '-q', '-m', 'Prepare release v0.1.1')
            rc, _, _ = run_cli(
                ['validate', '--repo-root', str(repo), '--releases-json', str(releases_file)]
            )
            self.assertEqual(rc, 0)

            # Stale candidate gains multiple save-format changes after prep -> fails revalidation.
            _commit_save_version(repo, 49, 'Save change 1')
            _commit_save_version(repo, 50, 'Save change 2')
            rc, _, err = run_cli(
                ['validate', '--repo-root', str(repo), '--releases-json', str(releases_file)]
            )
            self.assertEqual(rc, 1)
            self.assertIn('v0.1.0', err)
            self.assertIn('v48', err)
            self.assertIn('v50', err)
            self.assertIn('0.2.0', err)

            # Minor bump 0.2.0 accepts the intervening save changes (48 -> 50).
            rc, _, _ = run_cli(
                [
                    'plan',
                    '--repo-root',
                    str(repo),
                    '--bump',
                    'minor',
                    '--releases-json',
                    str(releases_file),
                    '--existing-tags-file',
                    str(tags_file),
                    '--apply',
                ]
            )
            self.assertEqual(rc, 0)
            _git(repo, 'add', 'Cargo.toml', 'Cargo.lock', 'release/request.json')
            _git(repo, 'commit', '-q', '-m', 'Prepare release v0.2.0')
            rc, _, _ = run_cli(
                ['validate', '--repo-root', str(repo), '--releases-json', str(releases_file)]
            )
            self.assertEqual(rc, 0)

            # Publishing a newer pre-release makes the prepared candidate stale against baseline.
            releases_file.write_text(
                json.dumps(
                    [
                        _release('v0.1.0', '2026-01-01T00:00:00Z', prerelease=True, release_id=1),
                        _release('v0.1.2', '2026-02-01T00:00:00Z', prerelease=True, release_id=2),
                    ]
                ),
                encoding='utf-8',
            )
            _git(repo, 'tag', 'v0.1.2', 'v0.1.0')
            rc, _, err = run_cli(
                ['validate', '--repo-root', str(repo), '--releases-json', str(releases_file)]
            )
            self.assertEqual(rc, 1)
            self.assertIn('v0.1.2', err)


if __name__ == '__main__':
    unittest.main()
