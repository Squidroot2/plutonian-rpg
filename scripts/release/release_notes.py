"""Generate categorized playtest release notes and save-compatibility notices."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

from policy import (
    DEFAULT_BRANCH,
    RELEASE_BRANCH_PREFIX,
    ReleasePolicyError,
    ReleaseRequest,
    parse_request,
)

ROOT = Path(__file__).resolve().parents[2]
_ISSUE_REF_RE = re.compile(r'(?<![\w/])#([1-9][0-9]*)\b')
_SHA_RE = re.compile(r'^[0-9a-fA-F]{40}$')

TYPE_ENHANCEMENT = 'type:enhancement'
TYPE_BUG = 'type:bug'
TYPE_REFACTOR = 'type:refactor'
TYPE_TOOLING = 'type:tooling'
RECOGNIZED_TYPES = (TYPE_ENHANCEMENT, TYPE_BUG, TYPE_REFACTOR, TYPE_TOOLING)

_TYPE_TO_CATEGORY = {
    TYPE_ENHANCEMENT: 'features',
    TYPE_BUG: 'fixes',
    TYPE_REFACTOR: 'internal',
    TYPE_TOOLING: 'tooling',
}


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


def _flatten_paginated(payload: Any) -> list[Any]:
    if isinstance(payload, list) and payload and all(isinstance(page, list) for page in payload):
        items: list[Any] = []
        for page in payload:
            items.extend(page)
        return items
    if isinstance(payload, list):
        return payload
    raise ReleasePolicyError('Expected a JSON array from GitHub API response.')


def _extract_label_names(raw_labels: object) -> set[str]:
    names: set[str] = set()
    if not isinstance(raw_labels, list):
        return names
    for label in raw_labels:
        if isinstance(label, str) and label.strip():
            names.add(label.strip())
        elif isinstance(label, Mapping):
            name = label.get('name')
            if isinstance(name, str) and name.strip():
                names.add(name.strip())
    return names


def _extract_linked_issue_numbers(pr: Mapping[str, Any]) -> list[int]:
    numbers: set[int] = set()
    for field in ('title', 'body'):
        value = pr.get(field)
        if isinstance(value, str):
            for match in _ISSUE_REF_RE.finditer(value):
                numbers.add(int(match.group(1)))
    pr_number = pr.get('number')
    if isinstance(pr_number, int):
        numbers.discard(pr_number)
    return sorted(numbers)


def _classify_pr(
    pr: Mapping[str, Any],
    issue_labels_by_number: Mapping[int, Sequence[str] | set[str]],
) -> str:
    """Return one of: 'features', 'fixes', 'internal', 'tooling', 'other'."""
    pr_types = _extract_label_names(pr.get('labels')) & set(RECOGNIZED_TYPES)
    if len(pr_types) == 1:
        return _TYPE_TO_CATEGORY[next(iter(pr_types))]
    if len(pr_types) > 1:
        return 'other'

    linked_types: set[str] = set()
    for issue_number in _extract_linked_issue_numbers(pr):
        raw = issue_labels_by_number.get(issue_number, ())
        linked_types.update(label for label in raw if label in _TYPE_TO_CATEGORY)
    if len(linked_types) == 1:
        return _TYPE_TO_CATEGORY[next(iter(linked_types))]
    return 'other'


def _sanitize_markdown_text(text: str) -> str:
    return ' '.join(text.split())


def _is_release_bookkeeping_pr(pr: Mapping[str, Any], exclude_pr_number: int | None) -> bool:
    pr_number = pr.get('number')
    if exclude_pr_number is not None and pr_number == exclude_pr_number:
        return True
    head = pr.get('head')
    if isinstance(head, Mapping):
        ref = head.get('ref')
        if isinstance(ref, str) and ref.startswith(RELEASE_BRANCH_PREFIX):
            return True
    return False


def _filter_in_range_prs(
    merged_prs: Sequence[Mapping[str, Any]],
    in_range_shas: set[str] | None,
    exclude_pr_number: int | None,
) -> list[Mapping[str, Any]]:
    normalized_shas = {sha.lower() for sha in in_range_shas} if in_range_shas is not None else None
    seen_numbers: set[int] = set()
    selected: list[Mapping[str, Any]] = []
    for pr in merged_prs:
        if not isinstance(pr, Mapping):
            continue
        if pr.get('merged_at') is None:
            continue
        number = pr.get('number')
        if not isinstance(number, int) or isinstance(number, bool):
            continue
        if number in seen_numbers:
            continue
        if _is_release_bookkeeping_pr(pr, exclude_pr_number):
            continue
        merge_sha = pr.get('merge_commit_sha')
        if normalized_shas is not None and (
            not isinstance(merge_sha, str) or merge_sha.lower() not in normalized_shas
        ):
            continue
        seen_numbers.add(number)
        selected.append(pr)
    selected.sort(key=lambda item: int(item['number']))
    return selected


def _format_pr_line(pr: Mapping[str, Any], repo_full_name: str) -> str:
    number = int(pr['number'])
    raw_title = pr.get('title')
    title = _sanitize_markdown_text(raw_title if isinstance(raw_title, str) else f'PR #{number}')
    url = pr.get('html_url')
    if not isinstance(url, str) or not url.startswith('https://'):
        url = f'https://github.com/{repo_full_name}/pull/{number}'
    return f'- {title} ([#{number}]({url}))'


def _render_save_notice(request: ReleaseRequest) -> list[str]:
    if request.is_initial:
        return [
            '## Save Compatibility',
            '',
            (
                f'This initial release uses save format `v{request.candidate_save_format}`. '
                'No earlier published release exists to compare against.'
            ),
        ]
    previous_tag = request.previous_tag or 'the previous release'
    if request.save_format_changed:
        return [
            '## Save Compatibility',
            '',
            (
                f'> **Warning:** The save format changed from `v{request.previous_save_format}` '
                f'to `v{request.candidate_save_format}` since `{previous_tag}`. '
                f'Older saves from `{previous_tag}` **cannot load** in this build. '
                'Start a new game to play this release.'
            ),
        ]
    return [
        '## Save Compatibility',
        '',
        (
            f'The save format (`v{request.candidate_save_format}`) is unchanged since '
            f'`{previous_tag}`. '
            'Compatibility is determined by the save format version rather than the release number.'
        ),
    ]


def _render_installation_section(request: ReleaseRequest) -> list[str]:
    version = request.version
    win_archive = f'the-plutonian-{version}-windows-x86_64.zip'
    linux_archive = f'the-plutonian-{version}-linux-x86_64.tar.gz'
    return [
        '## Installation',
        '',
        (
            f'- **Windows:** Download `{win_archive}` (and `{win_archive}.sha256` to verify), '
            'extract the entire folder to a clean directory, and run `plutonian-rpg.exe`.'
        ),
        (
            f'- **Linux:** Download `{linux_archive}` (and `{linux_archive}.sha256` to verify), '
            'extract the entire folder to a clean directory, and run `./plutonian-rpg`.'
        ),
        '- No Rust toolchain, Git, or repository checkout is required.',
        (
            '- When reporting a bug, include both versions shown on the title screen '
            f'(`{version}` and save format `v{request.candidate_save_format}`).'
        ),
    ]


def render_release_notes(
    *,
    request: ReleaseRequest,
    candidate_sha: str,
    repo_full_name: str,
    merged_prs: Sequence[Mapping[str, Any]] = (),
    issue_labels_by_number: Mapping[int, Sequence[str] | set[str]] | None = None,
    in_range_shas: set[str] | None = None,
    exclude_pr_number: int | None = None,
) -> str:
    """Render deterministic Markdown release notes for a playtest draft release."""
    short_sha = candidate_sha[:7]
    labels_lookup = issue_labels_by_number or {}
    lines: list[str] = [
        f'# The Plutonian {request.tag}',
        '',
        f'- **Game version:** `{request.version}`',
        f'- **Save format:** `v{request.candidate_save_format}`',
        f'- **Commit:** `{short_sha}`',
    ]
    if request.is_prerelease:
        lines.append('- **Channel:** Playtest pre-release (`0.x`)')
    if request.previous_tag is not None:
        lines.append(f'- **Previous release:** `{request.previous_tag}`')
    else:
        lines.append('- **Previous release:** none (initial release)')

    lines.extend(['', *_render_save_notice(request)])

    lines.extend(
        [
            '',
            '## Highlights',
            '',
            '- _Add player-facing highlights before publishing._',
            '',
            '## What to Playtest',
            '',
            '- _List specific areas, quests, or mechanics to focus on before publishing._',
            '',
            '## Known Issues',
            '',
            '- _List known issues or workarounds before publishing._',
            '',
            *_render_installation_section(request),
        ]
    )

    if request.is_initial:
        lines.extend(
            [
                '',
                '## Welcome',
                '',
                (
                    'This is the first packaged playtest release of The Plutonian. '
                    'Future releases will include categorized changes since the previous release.'
                ),
            ]
        )
        return '\n'.join(lines) + '\n'

    selected = _filter_in_range_prs(merged_prs, in_range_shas, exclude_pr_number)
    grouped: dict[str, list[str]] = {
        'features': [],
        'fixes': [],
        'other': [],
        'internal': [],
        'tooling': [],
    }
    for pr in selected:
        category = _classify_pr(pr, labels_lookup)
        grouped[category].append(_format_pr_line(pr, repo_full_name))

    previous_tag = request.previous_tag or 'previous release'
    lines.extend(['', f'## Changes Since `{previous_tag}`'])

    if not selected:
        lines.extend(
            ['', f'No merged pull requests found between `{previous_tag}` and `{short_sha}`.']
        )
        return '\n'.join(lines) + '\n'

    if grouped['features']:
        lines.extend(['', '### New Features and Improvements', '', *grouped['features']])
    if grouped['fixes']:
        lines.extend(['', '### Fixes', '', *grouped['fixes']])
    if grouped['other']:
        lines.extend(['', '### Other Changes', '', *grouped['other']])

    if grouped['internal'] or grouped['tooling']:
        lines.extend(['', '<details>', '<summary>Internal improvements and tooling</summary>'])
        if grouped['internal']:
            lines.extend(['', '#### Internal Improvements', '', *grouped['internal']])
        if grouped['tooling']:
            lines.extend(['', '#### Development Tooling', '', *grouped['tooling']])
        lines.extend(['', '</details>'])

    return '\n'.join(lines) + '\n'


def _list_commit_shas_in_range(repo_root: Path, previous_tag: str, candidate_sha: str) -> set[str]:
    result = subprocess.run(
        ['git', 'rev-list', f'{previous_tag}..{candidate_sha}'],
        cwd=repo_root,
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        detail = result.stderr.strip() or f'exit code {result.returncode}'
        raise ReleasePolicyError(
            f'Could not list commits in {previous_tag}..{candidate_sha}: {detail}'
        )
    return {line.strip().lower() for line in result.stdout.splitlines() if line.strip()}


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
        detail = result.stderr.strip() or f'exit code {result.returncode}'
        raise ReleasePolicyError(f'Could not resolve git ref {ref!r}: {detail}')
    sha = result.stdout.strip()
    if not _SHA_RE.fullmatch(sha):
        raise ReleasePolicyError(f'Resolved ref {ref!r} to invalid SHA {sha!r}.')
    return sha


def _fetch_issue_labels(
    repo: str,
    merged_prs: Sequence[Mapping[str, Any]],
) -> dict[int, list[str]]:
    needed: set[int] = set()
    for pr in merged_prs:
        pr_types = _extract_label_names(pr.get('labels')) & set(RECOGNIZED_TYPES)
        if pr_types:
            continue
        needed.update(_extract_linked_issue_numbers(pr))

    result: dict[int, list[str]] = {}
    for issue_number in sorted(needed):
        payload = _run_gh_json(['api', f'repos/{repo}/issues/{issue_number}'])
        if isinstance(payload, Mapping) and 'pull_request' not in payload:
            result[issue_number] = sorted(_extract_label_names(payload.get('labels')))
    return result


def _load_issue_labels_json(path: Path) -> dict[int, list[str]]:
    raw = json.loads(path.read_text(encoding='utf-8'))
    if not isinstance(raw, Mapping):
        raise ReleasePolicyError(f'Issue labels JSON {path} must be an object.')
    parsed: dict[int, list[str]] = {}
    for key, value in raw.items():
        if not isinstance(value, list):
            raise ReleasePolicyError(f'Issue labels entry for {key!r} must be a list.')
        parsed[int(key)] = [str(item) for item in value]
    return parsed


def _cmd_generate(args: argparse.Namespace) -> int:
    repo_root: Path = args.repo_root.resolve()
    candidate_sha = _resolve_sha(repo_root, args.candidate_ref)
    request = parse_request(args.request_file.read_text(encoding='utf-8'))

    if request.is_initial or request.previous_tag is None:
        notes = render_release_notes(
            request=request,
            candidate_sha=candidate_sha,
            repo_full_name=args.repo,
        )
    else:
        if args.commits_file is not None:
            in_range_shas = {
                line.strip().lower()
                for line in args.commits_file.read_text(encoding='utf-8').splitlines()
                if line.strip()
            }
        else:
            in_range_shas = _list_commit_shas_in_range(
                repo_root, request.previous_tag, candidate_sha
            )

        if args.prs_json is not None:
            raw_prs = json.loads(args.prs_json.read_text(encoding='utf-8'))
        else:
            raw_prs = _run_gh_json(
                [
                    'api',
                    '--paginate',
                    '--slurp',
                    f'repos/{args.repo}/pulls?state=closed&base={DEFAULT_BRANCH}&per_page=100',
                ]
            )
        merged_prs = _flatten_paginated(raw_prs)
        filtered = _filter_in_range_prs(merged_prs, in_range_shas, args.exclude_pr)

        if args.issues_json is not None:
            issue_labels = _load_issue_labels_json(args.issues_json)
        else:
            issue_labels = _fetch_issue_labels(args.repo, filtered)

        notes = render_release_notes(
            request=request,
            candidate_sha=candidate_sha,
            repo_full_name=args.repo,
            merged_prs=merged_prs,
            issue_labels_by_number=issue_labels,
            in_range_shas=in_range_shas,
            exclude_pr_number=args.exclude_pr,
        )

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(notes, encoding='utf-8', newline='\n')
    print(f'Wrote release notes to {args.out}')
    return 0


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest='command', required=True)

    generate = subparsers.add_parser('generate', help='Generate draft release notes Markdown.')
    generate.add_argument('--repo-root', type=Path, default=ROOT)
    generate.add_argument('--request-file', type=Path, required=True)
    generate.add_argument('--candidate-ref', default='HEAD')
    generate.add_argument('--repo', required=True)
    generate.add_argument('--out', type=Path, required=True)
    generate.add_argument('--exclude-pr', type=int)
    generate.add_argument('--prs-json', type=Path)
    generate.add_argument('--issues-json', type=Path)
    generate.add_argument('--commits-file', type=Path)
    generate.set_defaults(handler=_cmd_generate)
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
