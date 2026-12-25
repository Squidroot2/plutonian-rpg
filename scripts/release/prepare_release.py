"""CLI for preparing and revalidating release PR candidates."""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from policy import (
    CARGO_LOCK_POSIX,
    CARGO_TOML_POSIX,
    DEFAULT_BRANCH,
    RELEASE_BRANCH_PREFIX,
    REQUEST_POSIX,
    ReleasePolicyError,
    ReleaseRequest,
    build_request,
    ensure_tag_available,
    find_open_release_pr,
    format_request,
    parse_request,
    read_cargo_lock_version,
    read_cargo_toml_version,
    read_git_file,
    read_save_format_at_ref,
    render_pr_body,
    select_baseline_release,
    set_cargo_lock_version,
    set_cargo_toml_version,
    validate_candidate,
    verify_release_pr_identity,
)

ROOT = Path(__file__).resolve().parents[2]
MAX_CHANGE_LINES = 50


def _run_gh_json(args: list[str]) -> Any:
    result = subprocess.run(
        ['gh', *args],
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        detail = result.stderr.strip() or result.stdout.strip() or f'exit code {result.returncode}'
        raise ReleasePolicyError(f'GitHub API lookup failed (gh {" ".join(args)}): {detail}')
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise ReleasePolicyError(f'GitHub API returned invalid JSON: {error}') from error


def _load_releases(releases_json: Path | None, repo: str | None) -> Any:
    if releases_json is not None:
        try:
            return json.loads(releases_json.read_text(encoding='utf-8'))
        except (OSError, json.JSONDecodeError) as error:
            raise ReleasePolicyError(
                f'Could not read releases JSON {releases_json}: {error}'
            ) from error
    if not repo:
        raise ReleasePolicyError('Either --releases-json or --repo is required.')
    return _run_gh_json(['api', '--paginate', '--slurp', f'repos/{repo}/releases?per_page=100'])


def _flatten_paginated_payload(payload: Any) -> Any:
    # `gh api --paginate --slurp` wraps pages into a list of lists.
    if isinstance(payload, list) and payload and all(isinstance(page, list) for page in payload):
        flattened: list[Any] = []
        for page in payload:
            flattened.extend(page)
        return flattened
    return payload


def _load_open_prs(prs_json: Path | None, repo: str | None) -> Any:
    if prs_json is not None:
        try:
            return json.loads(prs_json.read_text(encoding='utf-8'))
        except (OSError, json.JSONDecodeError) as error:
            raise ReleasePolicyError(f'Could not read PRs JSON {prs_json}: {error}') from error
    if not repo:
        raise ReleasePolicyError('Either --prs-json or --repo is required.')
    return _run_gh_json(
        [
            'api',
            '--paginate',
            '--slurp',
            f'repos/{repo}/pulls?state=open&base={DEFAULT_BRANCH}&per_page=100',
        ]
    )


def _write_open_pr_output(path: Path, existing: Mapping[str, Any] | None) -> None:
    if existing is None:
        lines = ['should_open=true', 'existing_pr_url=']
    else:
        url = existing.get('html_url')
        safe_url = url if isinstance(url, str) else ''
        lines = ['should_open=false', f'existing_pr_url={safe_url}']
    with path.open('a', encoding='utf-8', newline='\n') as stream:
        stream.write('\n'.join(lines) + '\n')


def _write_open_pr_summary(path: Path, existing: Mapping[str, Any]) -> None:
    title = existing.get('title', '')
    number = existing.get('number', '')
    url = existing.get('html_url', '')
    head = existing.get('head')
    branch = head.get('ref', '') if isinstance(head, Mapping) else ''
    text = (
        '## Release PR already open\n\n'
        f'Skipped creating a duplicate release PR because [{title} (#{number})]({url}) '
        f'on `{branch}` is already open.\n\n'
        'Merge or close it before preparing another release.\n'
    )
    with path.open('a', encoding='utf-8', newline='\n') as stream:
        stream.write(text)


def _cmd_find_open_pr(args: argparse.Namespace) -> int:
    prs = _flatten_paginated_payload(_load_open_prs(args.prs_json, args.repo))
    existing = find_open_release_pr(prs, args.repo)
    if args.github_output is not None:
        _write_open_pr_output(args.github_output, existing)
    if existing is None:
        print(json.dumps({'found': False, 'should_open': True}))
        return 0
    if args.github_summary is not None:
        _write_open_pr_summary(args.github_summary, existing)
    head = existing.get('head')
    branch = head.get('ref') if isinstance(head, Mapping) else None
    print(
        json.dumps(
            {
                'found': True,
                'should_open': False,
                'number': existing.get('number'),
                'title': existing.get('title'),
                'url': existing.get('html_url'),
                'branch': branch,
            }
        )
    )
    return 0


def _load_existing_tags(repo_root: Path, tags_file: Path | None) -> list[str]:
    if tags_file is not None:
        try:
            return [
                line.strip()
                for line in tags_file.read_text(encoding='utf-8').splitlines()
                if line.strip()
            ]
        except OSError as error:
            raise ReleasePolicyError(f'Could not read tags file {tags_file}: {error}') from error
    result = subprocess.run(
        ['git', 'tag', '--list'],
        cwd=repo_root,
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        raise ReleasePolicyError(f'Could not list git tags: {result.stderr.strip()}')
    return [line.strip() for line in result.stdout.splitlines() if line.strip()]


def _resolve_sha(repo_root: Path, ref: str) -> str:
    result = subprocess.run(
        ['git', 'rev-parse', f'{ref}^{{commit}}'],
        cwd=repo_root,
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        raise ReleasePolicyError(f'Could not resolve git ref {ref!r}: {result.stderr.strip()}')
    return result.stdout.strip()


def _collect_changes(repo_root: Path, previous_tag: str | None, candidate_ref: str) -> list[str]:
    if previous_tag is None:
        return []
    result = subprocess.run(
        [
            'git',
            'log',
            '--first-parent',
            '--oneline',
            '--no-decorate',
            f'{previous_tag}..{candidate_ref}',
        ],
        cwd=repo_root,
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        raise ReleasePolicyError(
            f'Could not collect commit summary for {previous_tag}..{candidate_ref}: '
            f'{result.stderr.strip()}'
        )
    entries = [line.strip() for line in result.stdout.splitlines() if line.strip()]
    if len(entries) > MAX_CHANGE_LINES:
        remaining = len(entries) - MAX_CHANGE_LINES
        return [*entries[:MAX_CHANGE_LINES], f'…and {remaining} more commits']
    return entries


def _write_github_output(path: Path, request: ReleaseRequest, candidate_sha: str) -> None:
    previous_save = (
        '' if request.previous_save_format is None else str(request.previous_save_format)
    )
    lines = [
        f'version={request.version}',
        f'tag={request.tag}',
        f'branch={RELEASE_BRANCH_PREFIX}{request.version}',
        f'title=Prepare release {request.tag}',
        f'bump={request.bump}',
        f'is_initial={"true" if request.is_initial else "false"}',
        f'is_prerelease={"true" if request.is_prerelease else "false"}',
        f'previous_tag={request.previous_tag or ""}',
        f'previous_version={request.previous_version or ""}',
        f'previous_save_format={previous_save}',
        f'candidate_save_format={request.candidate_save_format}',
        f'save_format_changed={"true" if request.save_format_changed else "false"}',
        f'candidate_sha={candidate_sha}',
        f'request_path={REQUEST_POSIX}',
    ]
    with path.open('a', encoding='utf-8', newline='\n') as stream:
        stream.write('\n'.join(lines) + '\n')


def _apply_files(repo_root: Path, request: ReleaseRequest, current_cargo_version: str) -> list[str]:
    changed: list[str] = []
    request_file = repo_root / REQUEST_POSIX
    request_file.parent.mkdir(parents=True, exist_ok=True)
    request_file.write_text(format_request(request), encoding='utf-8', newline='\n')
    changed.append(REQUEST_POSIX)

    if str(request.version) != current_cargo_version:
        cargo_toml = repo_root / CARGO_TOML_POSIX
        with cargo_toml.open('r', encoding='utf-8', newline='') as stream:
            toml_text = stream.read()
        with cargo_toml.open('w', encoding='utf-8', newline='') as stream:
            stream.write(set_cargo_toml_version(toml_text, request.version))
        changed.append(CARGO_TOML_POSIX)

        cargo_lock = repo_root / CARGO_LOCK_POSIX
        with cargo_lock.open('r', encoding='utf-8', newline='') as stream:
            lock_text = stream.read()
        with cargo_lock.open('w', encoding='utf-8', newline='') as stream:
            stream.write(set_cargo_lock_version(lock_text, request.version))
        changed.append(CARGO_LOCK_POSIX)
    return changed


def _cmd_plan(args: argparse.Namespace) -> int:
    repo_root: Path = args.repo_root.resolve()
    candidate_sha = _resolve_sha(repo_root, args.candidate_ref)
    releases = _flatten_paginated_payload(_load_releases(args.releases_json, args.repo))
    baseline = select_baseline_release(releases)

    cargo_toml_version = read_cargo_toml_version(
        read_git_file(repo_root, candidate_sha, CARGO_TOML_POSIX)
    )
    cargo_lock_version = read_cargo_lock_version(
        read_git_file(repo_root, candidate_sha, CARGO_LOCK_POSIX)
    )
    if cargo_toml_version != cargo_lock_version:
        raise ReleasePolicyError(
            f'Current Cargo.toml version ({cargo_toml_version}) does not match '
            f'Cargo.lock version ({cargo_lock_version}). '
            'Fix the mismatch before preparing a release.'
        )

    candidate_save = read_save_format_at_ref(repo_root, candidate_sha)
    baseline_save = read_save_format_at_ref(repo_root, baseline.tag_name) if baseline else None
    request = build_request(
        bump=args.bump,
        explicit_version=args.version,
        current_cargo_version=cargo_toml_version,
        baseline=baseline,
        baseline_save_format=baseline_save,
        candidate_save_format=candidate_save,
    )
    existing_tags = _load_existing_tags(repo_root, args.existing_tags_file)
    ensure_tag_available(request.tag, existing_tags, releases)

    changed_files: list[str] = []
    if args.apply:
        changed_files = _apply_files(repo_root, request, str(cargo_toml_version))

    if args.request_out is not None:
        args.request_out.parent.mkdir(parents=True, exist_ok=True)
        args.request_out.write_text(format_request(request), encoding='utf-8', newline='\n')
    if args.pr_body_out is not None:
        changes = _collect_changes(repo_root, request.previous_tag, candidate_sha)
        args.pr_body_out.parent.mkdir(parents=True, exist_ok=True)
        args.pr_body_out.write_text(
            render_pr_body(
                request,
                candidate_sha,
                changes,
                previous_cargo_version=cargo_toml_version,
            ),
            encoding='utf-8',
            newline='\n',
        )
    if args.github_output is not None:
        _write_github_output(args.github_output, request, candidate_sha)

    payload = {
        **request.to_dict(),
        'candidate_sha': candidate_sha,
        'branch': f'{RELEASE_BRANCH_PREFIX}{request.version}',
        'changed_files': changed_files,
    }
    print(json.dumps(payload, indent=2))
    return 0


def _cmd_validate(args: argparse.Namespace) -> int:
    repo_root: Path = args.repo_root.resolve()
    candidate_sha = _resolve_sha(repo_root, args.candidate_ref)
    releases = _flatten_paginated_payload(_load_releases(args.releases_json, args.repo))
    baseline = select_baseline_release(releases)

    request = parse_request(read_git_file(repo_root, candidate_sha, REQUEST_POSIX))
    cargo_toml_version = read_cargo_toml_version(
        read_git_file(repo_root, candidate_sha, CARGO_TOML_POSIX)
    )
    cargo_lock_version = read_cargo_lock_version(
        read_git_file(repo_root, candidate_sha, CARGO_LOCK_POSIX)
    )
    candidate_save = read_save_format_at_ref(repo_root, candidate_sha)
    baseline_save = read_save_format_at_ref(repo_root, baseline.tag_name) if baseline else None

    validate_candidate(
        request=request,
        cargo_toml_version=cargo_toml_version,
        cargo_lock_version=cargo_lock_version,
        baseline=baseline,
        baseline_save_format=baseline_save,
        candidate_save_format=candidate_save,
    )
    if args.github_output is not None:
        _write_github_output(args.github_output, request, candidate_sha)

    payload = {**request.to_dict(), 'candidate_sha': candidate_sha}
    print(json.dumps(payload, indent=2))
    return 0


def _cmd_verify_pr(args: argparse.Namespace) -> int:
    pr = json.loads(args.pr_json.read_text(encoding='utf-8'))
    files = json.loads(args.files_json.read_text(encoding='utf-8'))
    request = parse_request(args.request_file.read_text(encoding='utf-8'))
    merge_sha = verify_release_pr_identity(
        pr=pr,
        repo_full_name=args.repo,
        changed_files=files,
        request_version=request.version,
    )
    print(
        json.dumps(
            {
                'merge_commit_sha': merge_sha,
                'version': str(request.version),
                'tag': request.tag,
            }
        )
    )
    return 0


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest='command', required=True)

    plan = subparsers.add_parser('plan', help='Plan and optionally apply a release preparation PR.')
    plan.add_argument('--repo-root', type=Path, default=ROOT)
    plan.add_argument('--candidate-ref', default='HEAD')
    plan.add_argument('--bump', required=True)
    plan.add_argument('--version', default='')
    plan.add_argument('--repo')
    plan.add_argument('--releases-json', type=Path)
    plan.add_argument('--existing-tags-file', type=Path)
    plan.add_argument('--apply', action='store_true')
    plan.add_argument('--request-out', type=Path)
    plan.add_argument('--pr-body-out', type=Path)
    plan.add_argument('--github-output', type=Path)
    plan.set_defaults(handler=_cmd_plan)

    validate = subparsers.add_parser('validate', help='Revalidate a release candidate commit.')
    validate.add_argument('--repo-root', type=Path, default=ROOT)
    validate.add_argument('--candidate-ref', default='HEAD')
    validate.add_argument('--repo')
    validate.add_argument('--releases-json', type=Path)
    validate.add_argument('--github-output', type=Path)
    validate.set_defaults(handler=_cmd_validate)

    verify_pr = subparsers.add_parser('verify-pr', help='Verify merged release PR identity.')
    verify_pr.add_argument('--pr-json', type=Path, required=True)
    verify_pr.add_argument('--files-json', type=Path, required=True)
    verify_pr.add_argument('--request-file', type=Path, required=True)
    verify_pr.add_argument('--repo', required=True)
    verify_pr.set_defaults(handler=_cmd_verify_pr)

    find_open_pr = subparsers.add_parser(
        'find-open-pr',
        help='Find an existing open same-repository release preparation PR.',
    )
    find_open_pr.add_argument('--repo', required=True)
    find_open_pr.add_argument('--prs-json', type=Path)
    find_open_pr.add_argument('--github-output', type=Path)
    find_open_pr.add_argument('--github-summary', type=Path)
    find_open_pr.set_defaults(handler=_cmd_find_open_pr)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)
    try:
        return int(args.handler(args))
    except (ReleasePolicyError, OSError, json.JSONDecodeError) as error:
        print(f'ERROR: {error}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main())
