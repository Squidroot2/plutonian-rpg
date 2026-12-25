"""Unit tests for CI gate, artifact verification, tag safety, and draft resumption."""

from __future__ import annotations

import hashlib
import sys
import tempfile
import unittest
from pathlib import Path

RELEASE_DIR = Path(__file__).resolve().parent
if str(RELEASE_DIR) not in sys.path:
    sys.path.insert(0, str(RELEASE_DIR))

import policy  # noqa: E402
import publish_draft  # noqa: E402

SHA_A = 'a' * 40
SHA_B = 'b' * 40


class PublishDraftTests(unittest.TestCase):
    def test_verify_artifact_bundle_passes_and_rejects_missing_or_bad_checksum(self) -> None:
        version = policy.parse_semver('0.1.0')
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            linux, linux_sha, windows, windows_sha = publish_draft.expected_asset_names(version)
            for archive, sha_name, data in (
                (linux, linux_sha, b'linux-archive'),
                (windows, windows_sha, b'windows-archive'),
            ):
                (dist / archive).write_bytes(data)
                digest = hashlib.sha256(data).hexdigest()
                (dist / sha_name).write_text(f'{digest}  {archive}\n', encoding='utf-8')

            verified = publish_draft.verify_artifact_bundle(dist, version)
            self.assertEqual(set(verified), {linux, linux_sha, windows, windows_sha})

            (dist / linux_sha).write_text('0' * 64 + f'  {linux}\n', encoding='utf-8')
            with self.assertRaises(policy.ReleasePolicyError):
                publish_draft.verify_artifact_bundle(dist, version)

            (dist / windows).unlink()
            with self.assertRaises(policy.ReleasePolicyError):
                publish_draft.verify_artifact_bundle(dist, version)

    def test_verify_ci_workflow_runs(self) -> None:
        runs = {
            'workflow_runs': [
                {
                    'id': 1,
                    'name': 'Rust CI',
                    'head_sha': SHA_A,
                    'status': 'completed',
                    'conclusion': 'failure',
                },
                {
                    'id': 2,
                    'name': 'Rust CI',
                    'head_sha': SHA_A,
                    'status': 'completed',
                    'conclusion': 'success',
                },
            ]
        }
        matched = publish_draft.verify_ci_workflow_runs(runs, SHA_A)
        self.assertEqual(matched['id'], 2)

        with self.assertRaises(policy.ReleasePolicyError):
            publish_draft.verify_ci_workflow_runs(
                {
                    'workflow_runs': [
                        {
                            'id': 3,
                            'name': 'Rust CI',
                            'head_sha': SHA_A,
                            'status': 'completed',
                            'conclusion': 'failure',
                        }
                    ]
                },
                SHA_A,
            )

        with self.assertRaises(policy.ReleasePolicyError):
            publish_draft.verify_ci_workflow_runs({'workflow_runs': []}, SHA_A)

    def test_verify_tag_state_never_moves_existing_tag(self) -> None:
        self.assertEqual(publish_draft.verify_tag_state('v0.1.0', None, SHA_A), 'create')
        self.assertEqual(publish_draft.verify_tag_state('v0.1.0', SHA_A, SHA_A), 'reuse')
        with self.assertRaises(policy.ReleasePolicyError):
            publish_draft.verify_tag_state('v0.1.0', SHA_B, SHA_A)

    def test_plan_draft_action_preserves_edits_and_resumes_partial_upload(self) -> None:
        expected = {
            'a.tar.gz': 100,
            'a.tar.gz.sha256': 80,
            'b.zip': 200,
            'b.zip.sha256': 70,
        }
        create_plan = publish_draft.plan_draft_action(
            existing_release=None,
            tag='v0.1.0',
            candidate_sha=SHA_A,
            is_prerelease=True,
            expected_assets=expected,
        )
        self.assertEqual(create_plan.action, 'create')
        self.assertTrue(create_plan.update_body)
        self.assertEqual(set(create_plan.assets_to_upload), set(expected))

        resume_plan = publish_draft.plan_draft_action(
            existing_release={
                'id': 42,
                'draft': True,
                'prerelease': False,
                'target_commitish': SHA_A,
                'assets': [
                    {'id': 1, 'name': 'a.tar.gz', 'size': 100},
                    {'id': 2, 'name': 'b.zip', 'size': 50},  # truncated partial upload
                ],
            },
            tag='v0.1.0',
            candidate_sha=SHA_A,
            is_prerelease=True,
            expected_assets=expected,
        )
        self.assertEqual(resume_plan.action, 'resume')
        self.assertFalse(resume_plan.update_body)
        self.assertTrue(resume_plan.update_prerelease)
        self.assertEqual(resume_plan.assets_to_delete, (2,))
        self.assertEqual(
            resume_plan.assets_to_upload,
            ('a.tar.gz.sha256', 'b.zip', 'b.zip.sha256'),
        )

        with self.assertRaises(policy.ReleasePolicyError):
            publish_draft.plan_draft_action(
                existing_release={'id': 99, 'draft': False, 'target_commitish': SHA_A},
                tag='v0.1.0',
                candidate_sha=SHA_A,
                is_prerelease=True,
                expected_assets=expected,
            )

        with self.assertRaises(policy.ReleasePolicyError):
            publish_draft.plan_draft_action(
                existing_release={'id': 99, 'draft': True, 'target_commitish': SHA_B},
                tag='v0.1.0',
                candidate_sha=SHA_A,
                is_prerelease=True,
                expected_assets=expected,
            )

        with self.assertRaises(policy.ReleasePolicyError):
            publish_draft.plan_draft_action(
                existing_release={'id': 99, 'draft': True, 'target_commitish': 'master'},
                tag='v0.1.0',
                candidate_sha=SHA_A,
                is_prerelease=True,
                expected_assets=expected,
            )


if __name__ == '__main__':
    unittest.main()
