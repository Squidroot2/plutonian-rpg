"""Verify release CI/artifacts and safely create or resume a draft GitHub Release."""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from policy import ReleasePolicyError, SemVer, parse_request

DEFAULT_CI_WORKFLOW_NAME = 'Rust CI'


@dataclass(frozen=True)
class DraftPlan:
    action: str  # 'create' or 'resume'
    release_id: int | None
    update_prerelease: bool
    update_body: bool
    assets_to_delete: tuple[int, ...]
    assets_to_upload: tuple[str, ...]


def expected_asset_names(version: SemVer) -> tuple[str, ...]:
    linux = f'the-plutonian-{version}-linux-x86_64.tar.gz'
    windows = f'the-plutonian-{version}-windows-x86_64.zip'
    return (linux, f'{linux}.sha256', windows, f'{windows}.sha256')


def sha256_file(path: Path) -> str:
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def verify_artifact_bundle(dist_dir: Path, version: SemVer) -> dict[str, Path]:
    """Verify all four expected release files and SHA-256 checksums exist and match."""
    names = expected_asset_names(version)
    found: dict[str, Path] = {}
    missing = [name for name in names if not (dist_dir / name).is_file()]
    if missing:
        raise ReleasePolicyError(
            f'Missing required release artifact(s) in {dist_dir}: {", ".join(missing)}'
        )
    for name in names:
        found[name] = dist_dir / name

    linux_archive = names[0]
    windows_archive = names[2]
    for archive_name in (linux_archive, windows_archive):
        archive_path = found[archive_name]
        checksum_path = found[f'{archive_name}.sha256']
        expected_line = f'{sha256_file(archive_path)}  {archive_name}\n'
        actual_text = checksum_path.read_text(encoding='utf-8')
        if actual_text != expected_line:
            raise ReleasePolicyError(
                f'Checksum mismatch for {archive_name}: expected {expected_line.strip()!r}, '
                f'got {actual_text.strip()!r}.'
            )
    return found


def verify_ci_workflow_runs(
    runs: object,
    head_sha: str,
    workflow_name: str = DEFAULT_CI_WORKFLOW_NAME,
) -> Mapping[str, Any]:
    """Require at least one completed successful CI run for the release PR head SHA."""
    if isinstance(runs, Mapping):
        raw_runs = runs.get('workflow_runs')
    else:
        raw_runs = runs
    if not isinstance(raw_runs, list):
        raise ReleasePolicyError('GitHub Actions workflow runs response must be a JSON array.')

    target = head_sha.lower()
    matching = [
        run
        for run in raw_runs
        if isinstance(run, Mapping)
        and run.get('name') == workflow_name
        and isinstance(run.get('head_sha'), str)
        and run['head_sha'].lower() == target
    ]
    if not matching:
        raise ReleasePolicyError(
            f'No {workflow_name!r} workflow run found for release PR head {head_sha}.'
        )
    succeeded = [
        run
        for run in matching
        if run.get('status') == 'completed' and run.get('conclusion') == 'success'
    ]
    if not succeeded:
        states = [f'{run.get("status")}/{run.get("conclusion")}' for run in matching]
        raise ReleasePolicyError(
            f'Required {workflow_name!r} check did not succeed for {head_sha} '
            f'(seen: {", ".join(states)}).'
        )
    return succeeded[0]


def verify_tag_state(tag: str, existing_tag_sha: str | None, candidate_sha: str) -> str:
    """Return 'create' or 'reuse'; refuse to move an existing tag pointing elsewhere."""
    if existing_tag_sha is None:
        return 'create'
    if existing_tag_sha.lower() != candidate_sha.lower():
        raise ReleasePolicyError(
            f'Tag {tag} already points to {existing_tag_sha}, '
            f'not candidate {candidate_sha}. Refusing to move an existing tag.'
        )
    return 'reuse'


def plan_draft_action(
    *,
    existing_release: Mapping[str, Any] | None,
    tag: str,
    candidate_sha: str,
    is_prerelease: bool,
    expected_assets: Mapping[str, int],
) -> DraftPlan:
    """Plan creating or safely resuming a draft release without clobbering manual edits."""
    if existing_release is None:
        return DraftPlan(
            action='create',
            release_id=None,
            update_prerelease=False,
            update_body=True,
            assets_to_delete=(),
            assets_to_upload=tuple(sorted(expected_assets)),
        )

    if existing_release.get('draft') is not True:
        raise ReleasePolicyError(
            f'Release {tag} is already published. Refusing to modify a published release.'
        )

    release_id = existing_release.get('id')
    if not isinstance(release_id, int) or isinstance(release_id, bool):
        raise ReleasePolicyError(f'Existing draft release {tag} is missing a numeric id.')

    target_commitish = existing_release.get('target_commitish')
    if (
        isinstance(target_commitish, str)
        and len(target_commitish) == 40
        and target_commitish.lower() != candidate_sha.lower()
    ):
        raise ReleasePolicyError(
            f'Existing draft release {tag} targets {target_commitish}, '
            f'not candidate {candidate_sha}.'
        )

    existing_assets = existing_release.get('assets')
    by_name: dict[str, list[Mapping[str, Any]]] = {}
    if isinstance(existing_assets, list):
        for asset in existing_assets:
            if not isinstance(asset, Mapping):
                continue
            name = asset.get('name')
            if isinstance(name, str):
                by_name.setdefault(name, []).append(asset)

    to_delete: list[int] = []
    to_upload: list[str] = []
    for name in sorted(expected_assets):
        expected_size = expected_assets[name]
        matches = by_name.get(name, [])
        if len(matches) == 1 and matches[0].get('size') == expected_size:
            continue
        for asset in matches:
            asset_id = asset.get('id')
            if isinstance(asset_id, int) and not isinstance(asset_id, bool):
                to_delete.append(asset_id)
        to_upload.append(name)

    return DraftPlan(
        action='resume',
        release_id=release_id,
        update_prerelease=existing_release.get('prerelease') is not is_prerelease,
        update_body=False,  # Preserve manual edits on retry.
        assets_to_delete=tuple(to_delete),
        assets_to_upload=tuple(to_upload),
    )


def _run_gh(args: list[str]) -> str:
    result = subprocess.run(
        ['gh', *args],
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        detail = result.stderr.strip() or result.stdout.strip() or f'exit code {result.returncode}'
        raise ReleasePolicyError(f'gh {" ".join(args)} failed: {detail}')
    return result.stdout


def _run_gh_json(args: list[str]) -> Any:
    raw = _run_gh(args)
    try:
        return json.loads(raw)
    except json.JSONDecodeError as error:
        raise ReleasePolicyError(f'GitHub API returned invalid JSON: {error}') from error


def _flatten_paginated(payload: Any) -> list[Any]:
    if isinstance(payload, list) and payload and all(isinstance(page, list) for page in payload):
        items: list[Any] = []
        for page in payload:
            items.extend(page)
        return items
    if isinstance(payload, list):
        return payload
    raise ReleasePolicyError('Expected a JSON array from GitHub API response.')


def _lookup_remote_tag_sha(repo: str, tag: str) -> str | None:
    result = subprocess.run(
        ['gh', 'api', f'repos/{repo}/git/ref/tags/{tag}'],
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        stderr = result.stderr.lower()
        if '404' in stderr or 'not found' in stderr:
            return None
        detail = result.stderr.strip() or result.stdout.strip() or f'exit code {result.returncode}'
        raise ReleasePolicyError(f'Could not inspect tag {tag}: {detail}')
    payload = json.loads(result.stdout)
    obj = payload.get('object')
    if not isinstance(obj, Mapping):
        raise ReleasePolicyError(f'Tag ref {tag} response is missing object metadata.')
    obj_type = obj.get('type')
    obj_sha = obj.get('sha')
    if not isinstance(obj_sha, str):
        raise ReleasePolicyError(f'Tag ref {tag} response is missing object SHA.')
    if obj_type == 'tag':
        tag_obj = _run_gh_json(['api', f'repos/{repo}/git/tags/{obj_sha}'])
        inner = tag_obj.get('object')
        if isinstance(inner, Mapping) and isinstance(inner.get('sha'), str):
            return inner['sha']
    return obj_sha


def _create_remote_tag(repo: str, tag: str, candidate_sha: str) -> None:
    payload = json.dumps({'ref': f'refs/tags/{tag}', 'sha': candidate_sha})
    result = subprocess.run(
        ['gh', 'api', '-X', 'POST', f'repos/{repo}/git/refs', '--input', '-'],
        input=payload,
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        detail = result.stderr.strip() or result.stdout.strip() or f'exit code {result.returncode}'
        raise ReleasePolicyError(f'Could not create tag {tag} at {candidate_sha}: {detail}')


def _find_release_by_tag(repo: str, tag: str) -> Mapping[str, Any] | None:
    releases = _flatten_paginated(
        _run_gh_json(['api', '--paginate', '--slurp', f'repos/{repo}/releases?per_page=100'])
    )
    matches = [
        item for item in releases if isinstance(item, Mapping) and item.get('tag_name') == tag
    ]
    if len(matches) > 1:
        raise ReleasePolicyError(f'Found multiple GitHub Releases for tag {tag}.')
    return matches[0] if matches else None


def _cmd_verify_ci(args: argparse.Namespace) -> int:
    if args.runs_json is not None:
        runs = json.loads(args.runs_json.read_text(encoding='utf-8'))
    else:
        runs = _run_gh_json(
            ['api', f'repos/{args.repo}/actions/runs?head_sha={args.head_sha}&per_page=100']
        )
    matched = verify_ci_workflow_runs(runs, args.head_sha, args.workflow_name)
    print(
        json.dumps(
            {
                'workflow': matched.get('name'),
                'run_id': matched.get('id'),
                'head_sha': args.head_sha,
                'conclusion': matched.get('conclusion'),
            }
        )
    )
    return 0


def _cmd_verify_artifacts(args: argparse.Namespace) -> int:
    request = parse_request(args.request_file.read_text(encoding='utf-8'))
    verified = verify_artifact_bundle(args.dist_dir, request.version)
    print(
        json.dumps(
            {
                'version': str(request.version),
                'assets': sorted(verified),
            }
        )
    )
    return 0


def _cmd_publish_draft(args: argparse.Namespace) -> int:
    request = parse_request(args.request_file.read_text(encoding='utf-8'))
    verified = verify_artifact_bundle(args.dist_dir, request.version)
    expected_sizes = {name: path.stat().st_size for name, path in verified.items()}

    existing_tag_sha = _lookup_remote_tag_sha(args.repo, request.tag)
    tag_action = verify_tag_state(request.tag, existing_tag_sha, args.candidate_sha)

    existing_release = _find_release_by_tag(args.repo, request.tag)
    plan = plan_draft_action(
        existing_release=existing_release,
        tag=request.tag,
        candidate_sha=args.candidate_sha,
        is_prerelease=request.is_prerelease,
        expected_assets=expected_sizes,
    )

    if tag_action == 'create':
        _create_remote_tag(args.repo, request.tag, args.candidate_sha)

    if plan.action == 'create':
        create_args = [
            'release',
            'create',
            request.tag,
            '--repo',
            args.repo,
            '--draft',
            '--title',
            f'The Plutonian {request.tag}',
            '--notes-file',
            str(args.notes_file),
            '--target',
            args.candidate_sha,
        ]
        if request.is_prerelease:
            create_args.append('--prerelease')
        create_args.extend(str(verified[name]) for name in plan.assets_to_upload)
        _run_gh(create_args)
    else:
        for asset_id in plan.assets_to_delete:
            _run_gh(['api', '-X', 'DELETE', f'repos/{args.repo}/releases/assets/{asset_id}'])
        if plan.update_prerelease:
            flag = '--prerelease' if request.is_prerelease else '--prerelease=false'
            _run_gh(['release', 'edit', request.tag, '--repo', args.repo, flag])
        if plan.assets_to_upload:
            upload_args = ['release', 'upload', request.tag, '--repo', args.repo]
            upload_args.extend(str(verified[name]) for name in plan.assets_to_upload)
            _run_gh(upload_args)

    print(
        json.dumps(
            {
                'tag': request.tag,
                'tag_action': tag_action,
                'draft_action': plan.action,
                'prerelease': request.is_prerelease,
                'preserved_existing_notes': not plan.update_body,
                'uploaded_assets': list(plan.assets_to_upload),
                'deleted_stale_assets': list(plan.assets_to_delete),
            },
            indent=2,
        )
    )
    return 0


def _build_parser(argv: Sequence[str] | None = None) -> argparse.ArgumentParser:
    del argv
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest='command', required=True)

    verify_ci = subparsers.add_parser('verify-ci', help='Verify normal PR CI succeeded.')
    verify_ci.add_argument('--repo', required=True)
    verify_ci.add_argument('--head-sha', required=True)
    verify_ci.add_argument('--workflow-name', default=DEFAULT_CI_WORKFLOW_NAME)
    verify_ci.add_argument('--runs-json', type=Path)
    verify_ci.set_defaults(handler=_cmd_verify_ci)

    verify_artifacts = subparsers.add_parser(
        'verify-artifacts',
        help='Verify both archives and SHA-256 files exist and match.',
    )
    verify_artifacts.add_argument('--request-file', type=Path, required=True)
    verify_artifacts.add_argument('--dist-dir', type=Path, required=True)
    verify_artifacts.set_defaults(handler=_cmd_verify_artifacts)

    publish_draft = subparsers.add_parser(
        'publish-draft',
        help='Create tag and draft release (or resume existing draft safely).',
    )
    publish_draft.add_argument('--repo', required=True)
    publish_draft.add_argument('--request-file', type=Path, required=True)
    publish_draft.add_argument('--dist-dir', type=Path, required=True)
    publish_draft.add_argument('--notes-file', type=Path, required=True)
    publish_draft.add_argument('--candidate-sha', required=True)
    publish_draft.set_defaults(handler=_cmd_publish_draft)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = _build_parser(argv)
    args = parser.parse_args(argv)
    try:
        return int(args.handler(args))
    except (ReleasePolicyError, OSError, json.JSONDecodeError) as error:
        print(f'ERROR: {error}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main())
