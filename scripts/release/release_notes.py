"""Generate categorized playtest release notes and save-compatibility notices."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import unicodedata
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

from policy import (
    CARGO_LOCK_POSIX,
    CARGO_TOML_POSIX,
    DEFAULT_BRANCH,
    RELEASE_BRANCH_PREFIX,
    REQUEST_SCHEMA_VERSION,
    ReleasePolicyError,
    ReleaseRequest,
    archive_name_for_platform,
    check_save_compatibility,
    flatten_paginated_payload,
    parse_request,
    read_cargo_lock_version,
    read_cargo_toml_version,
    read_git_file,
    read_save_format_at_ref,
    resolve_sha,
    run_gh_json,
    select_baseline_release,
    validate_candidate,
)

ROOT = Path(__file__).resolve().parents[2]

_REPO_NAME_RE = re.compile(r'^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$')
_SHA_RE = re.compile(r'^[0-9a-fA-F]{40}$')
_CONTROL_CHARS_RE = re.compile(r'[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]')
_URL_AUTOLINK_RE = re.compile(r'\b(https?|ftp)://', re.IGNORECASE)
_WWW_AUTOLINK_RE = re.compile(r'\bwww\.', re.IGNORECASE)
_FENCED_CODE_RE = re.compile(
    r'^[ \t]*(`{3,}|~{3,})[^\n]*\n.*?\n[ \t]*\1[ \t]*$', re.MULTILINE | re.DOTALL
)
_INLINE_CODE_RE = re.compile(r'(`+)(?!`)(.+?)(?<!`)\1', re.DOTALL)
_ANY_ISSUE_REF_TOKEN = (
    r'(?:https?://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/issues/[1-9][0-9]*\b'
    r'|(?<![A-Za-z0-9_./-])[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+#[1-9][0-9]*\b'
    r'|(?<![A-Za-z0-9_./-])#[1-9][0-9]*\b)'
)
_REF_SEP = r'(?:\s*,\s*(?:and\s+)?|\s+and\s+|\s*&\s*)'
_CLOSING_CHAIN_RE = re.compile(
    rf'\b(?:closes?|closed|fix(?:es|ed)?|resolves?|resolved)(?:\s*:\s*|\s+)'
    rf'(?P<refs>{_ANY_ISSUE_REF_TOKEN}(?:{_REF_SEP}{_ANY_ISSUE_REF_TOKEN})*)',
    re.IGNORECASE,
)
_LINKING_CHAIN_RE = re.compile(
    rf'\b(?:address(?:es|ed)?|part\s+of|refs?|references?|relates?\s+to|related\s+to|implements?)'
    rf'(?:\s*:\s*|\s+)'
    rf'(?P<refs>{_ANY_ISSUE_REF_TOKEN}(?:{_REF_SEP}{_ANY_ISSUE_REF_TOKEN})*)',
    re.IGNORECASE,
)
_URL_ISSUE_RE = re.compile(
    r'https?://github\.com/(?P<repo>[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)/issues/(?P<num>[1-9][0-9]*)\b',
    re.IGNORECASE,
)
_QUALIFIED_ISSUE_RE = re.compile(
    r'(?<![A-Za-z0-9_./-])(?P<repo>[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)#(?P<num>[1-9][0-9]*)\b'
)
_BARE_ISSUE_RE = re.compile(r'(?<![A-Za-z0-9_./-])#(?P<num>[1-9][0-9]*)\b')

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

_PR_FIELDS_GQL = """
number
title
body
url
merged
mergedAt
headRefName
baseRefName
baseRepository { nameWithOwner }
mergeCommit { oid }
labels(first: 20) {
  pageInfo { hasNextPage endCursor }
  nodes { name }
}
closingIssuesReferences(first: 10) {
  pageInfo { hasNextPage endCursor }
  nodes {
    number
    repository { nameWithOwner }
    labels(first: 20) {
      pageInfo { hasNextPage endCursor }
      nodes { name }
    }
  }
}
"""

_COMMIT_HISTORY_QUERY = (
    'query($owner: String!, $name: String!, $oid: GitObjectID!, $cursor: String) {'
    '  repository(owner: $owner, name: $name) {'
    '    object(oid: $oid) {'
    '      ... on Commit {'
    '        history(first: 100, after: $cursor) {'
    '          pageInfo { hasNextPage endCursor }'
    '          nodes {'
    '            oid'
    '            associatedPullRequests(first: 5) {'
    '              pageInfo { hasNextPage endCursor }'
    f'              nodes {{ {_PR_FIELDS_GQL} }}'
    '            }'
    '          }'
    '        }'
    '      }'
    '    }'
    '  }'
    '}'
)

_ASSOCIATED_PRS_QUERY = (
    'query($owner: String!, $name: String!, $oid: GitObjectID!, $cursor: String) {'
    '  repository(owner: $owner, name: $name) {'
    '    object(oid: $oid) {'
    '      ... on Commit {'
    '        associatedPullRequests(first: 20, after: $cursor) {'
    '          pageInfo { hasNextPage endCursor }'
    f'          nodes {{ {_PR_FIELDS_GQL} }}'
    '        }'
    '      }'
    '    }'
    '  }'
    '}'
)

_PR_LABELS_QUERY = (
    'query($owner: String!, $name: String!, $number: Int!, $cursor: String) {'
    '  repository(owner: $owner, name: $name) {'
    '    pullRequest(number: $number) {'
    '      labels(first: 100, after: $cursor) {'
    '        pageInfo { hasNextPage endCursor }'
    '        nodes { name }'
    '      }'
    '    }'
    '  }'
    '}'
)

_PR_CLOSING_ISSUES_QUERY = (
    'query($owner: String!, $name: String!, $number: Int!, $cursor: String) {'
    '  repository(owner: $owner, name: $name) {'
    '    pullRequest(number: $number) {'
    '      closingIssuesReferences(first: 100, after: $cursor) {'
    '        pageInfo { hasNextPage endCursor }'
    '        nodes {'
    '          number'
    '          repository { nameWithOwner }'
    '          labels(first: 50) {'
    '            pageInfo { hasNextPage endCursor }'
    '            nodes { name }'
    '          }'
    '        }'
    '      }'
    '    }'
    '  }'
    '}'
)

_ISSUE_LABELS_QUERY = (
    'query($owner: String!, $name: String!, $number: Int!, $cursor: String) {'
    '  repository(owner: $owner, name: $name) {'
    '    issue(number: $number) {'
    '      labels(first: 100, after: $cursor) {'
    '        pageInfo { hasNextPage endCursor }'
    '        nodes { name }'
    '      }'
    '    }'
    '  }'
    '}'
)


def _positive_int(value: object) -> int | None:
    if isinstance(value, int) and not isinstance(value, bool) and value > 0:
        return value
    return None


def _validate_repo_name(repo_full_name: str) -> str:
    if not _REPO_NAME_RE.fullmatch(repo_full_name):
        raise ReleasePolicyError(
            f'Invalid repository name {repo_full_name!r}. Expected owner/name.'
        )
    return repo_full_name


def _validate_sha(sha: str) -> str:
    if not _SHA_RE.fullmatch(sha):
        raise ReleasePolicyError(
            f'Invalid candidate SHA {sha!r}. Expected a 40-character hexadecimal commit SHA.'
        )
    return sha


def _extract_label_names(raw_labels: object) -> set[str]:
    names: set[str] = set()
    if isinstance(raw_labels, Mapping):
        raw_labels = raw_labels.get('nodes')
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


def _strip_code_spans(text: str) -> str:
    normalized = text.replace('\r\n', '\n').replace('\r', '\n')
    without_fences = _FENCED_CODE_RE.sub(' ', normalized)
    return _INLINE_CODE_RE.sub(' ', without_fences)


def _extract_same_repo_refs(text: str, repo_full_name: str | None) -> list[int]:
    numbers: set[int] = set()
    expected_repo = repo_full_name.lower() if repo_full_name is not None else None
    for match in _URL_ISSUE_RE.finditer(text):
        if expected_repo is None or match.group('repo').lower() == expected_repo:
            numbers.add(int(match.group('num')))
    for match in _QUALIFIED_ISSUE_RE.finditer(text):
        if expected_repo is None or match.group('repo').lower() == expected_repo:
            numbers.add(int(match.group('num')))
    for match in _BARE_ISSUE_RE.finditer(text):
        numbers.add(int(match.group('num')))
    return sorted(numbers)


def _extract_closing_issue_refs(
    pr: Mapping[str, Any],
    repo_full_name: str | None,
) -> tuple[list[int], dict[int, set[str]]]:
    raw_refs = pr.get('closingIssuesReferences')
    if isinstance(raw_refs, Mapping):
        nodes = raw_refs.get('nodes')
    else:
        nodes = raw_refs
    if not isinstance(nodes, list):
        return [], {}

    pr_number = _positive_int(pr.get('number'))
    expected_repo = repo_full_name.lower() if repo_full_name is not None else None
    numbers: set[int] = set()
    labels_by_number: dict[int, set[str]] = {}
    for node in nodes:
        if not isinstance(node, Mapping):
            continue
        number = _positive_int(node.get('number'))
        if number is None or number == pr_number:
            continue
        repo_meta = node.get('repository')
        if isinstance(repo_meta, Mapping):
            node_repo = repo_meta.get('nameWithOwner') or repo_meta.get('full_name')
            if (
                expected_repo is not None
                and isinstance(node_repo, str)
                and node_repo.strip()
                and node_repo.strip().lower() != expected_repo
            ):
                continue
        numbers.add(number)
        if 'labels' in node:
            labels_by_number.setdefault(number, set()).update(
                _extract_label_names(node.get('labels'))
            )
    return sorted(numbers), labels_by_number


def _extract_linked_issue_numbers(
    pr: Mapping[str, Any],
    repo_full_name: str | None = None,
) -> list[int]:
    """Resolve linked same-repo issue numbers using three priority tiers."""
    pr_number = _positive_int(pr.get('number'))

    # Tier 1: authoritative closingIssuesReferences attached by GitHub.
    closing_numbers, _ = _extract_closing_issue_refs(pr, repo_full_name)
    if closing_numbers:
        return closing_numbers

    raw_title = pr.get('title')
    raw_body = pr.get('body')
    clean_title = _strip_code_spans(raw_title) if isinstance(raw_title, str) else ''
    clean_body = _strip_code_spans(raw_body) if isinstance(raw_body, str) else ''

    # Tier 2: explicit closing keywords in cleaned title or body.
    tier2: set[int] = set()
    for text in (clean_title, clean_body):
        for match in _CLOSING_CHAIN_RE.finditer(text):
            tier2.update(_extract_same_repo_refs(match.group('refs'), repo_full_name))
    if pr_number is not None:
        tier2.discard(pr_number)
    if tier2:
        return sorted(tier2)

    # Tier 3: non-closing link keywords in body and explicit refs in title.
    tier3: set[int] = set()
    for match in _LINKING_CHAIN_RE.finditer(clean_body):
        tier3.update(_extract_same_repo_refs(match.group('refs'), repo_full_name))
    tier3.update(_extract_same_repo_refs(clean_title, repo_full_name))
    if pr_number is not None:
        tier3.discard(pr_number)
    return sorted(tier3)


def _classify_pr(
    pr: Mapping[str, Any],
    issue_labels_by_number: Mapping[int, Sequence[str] | set[str]],
    repo_full_name: str | None = None,
) -> str:
    """Return one of: 'features', 'fixes', 'internal', 'tooling', 'other'."""
    pr_types = _extract_label_names(pr.get('labels')) & set(RECOGNIZED_TYPES)
    if len(pr_types) == 1:
        return _TYPE_TO_CATEGORY[next(iter(pr_types))]
    if len(pr_types) > 1:
        return 'other'

    _, inline_issue_labels = _extract_closing_issue_refs(pr, repo_full_name)
    linked_types: set[str] = set()
    for issue_number in _extract_linked_issue_numbers(pr, repo_full_name):
        if issue_number in inline_issue_labels:
            linked_types.update(
                label for label in inline_issue_labels[issue_number] if label in _TYPE_TO_CATEGORY
            )
        raw = issue_labels_by_number.get(issue_number, ())
        linked_types.update(label for label in raw if label in _TYPE_TO_CATEGORY)
    if len(linked_types) == 1:
        return _TYPE_TO_CATEGORY[next(iter(linked_types))]
    return 'other'


def _sanitize_markdown_text(text: str) -> str:
    """Neutralize control/bidi characters, HTML, autolinks, and Markdown syntax."""
    no_controls = _CONTROL_CHARS_RE.sub('', text)
    cleaned = ''.join(ch for ch in no_controls if unicodedata.category(ch) != 'Cf')
    collapsed = ' '.join(cleaned.split())
    if not collapsed:
        return ''
    escaped = collapsed
    for raw, replacement in (
        ('\\', '\\\\'),
        ('<', '&lt;'),
        ('>', '&gt;'),
        ('`', '\\`'),
        ('[', '\\['),
        (']', '\\]'),
        ('*', '\\*'),
        ('_', '\\_'),
        ('~', '\\~'),
        ('|', '\\|'),
    ):
        escaped = escaped.replace(raw, replacement)
    escaped = _URL_AUTOLINK_RE.sub(r'\1\\://', escaped)
    escaped = _WWW_AUTOLINK_RE.sub(r'www\\.', escaped)
    escaped = re.sub(r'^(#{1,6})(?=\s|$)', r'\\\1', escaped)
    escaped = re.sub(r'^([-+])(?=\s|$)', r'\\\1', escaped)
    escaped = re.sub(r'^(\d+)([.)])(?=\s|$)', r'\1\\\2', escaped)
    return escaped


def _extract_head_ref(pr: Mapping[str, Any]) -> str | None:
    ref = pr.get('headRefName')
    if isinstance(ref, str) and ref:
        return ref
    head = pr.get('head')
    if isinstance(head, Mapping):
        nested = head.get('ref')
        if isinstance(nested, str) and nested:
            return nested
    return None


def _extract_base_ref(pr: Mapping[str, Any]) -> str | None:
    ref = pr.get('baseRefName')
    if isinstance(ref, str) and ref:
        return ref
    base = pr.get('base')
    if isinstance(base, Mapping):
        nested = base.get('ref')
        if isinstance(nested, str) and nested:
            return nested
    return None


def _extract_base_repo(pr: Mapping[str, Any]) -> str | None:
    base_repo = pr.get('baseRepository')
    if isinstance(base_repo, Mapping):
        name = base_repo.get('nameWithOwner')
        if isinstance(name, str) and name:
            return name
    base = pr.get('base')
    if isinstance(base, Mapping):
        repo = base.get('repo')
        if isinstance(repo, Mapping):
            full_name = repo.get('full_name')
            if isinstance(full_name, str) and full_name:
                return full_name
    return None


def _extract_merge_sha(pr: Mapping[str, Any]) -> str | None:
    sha = pr.get('merge_commit_sha')
    if isinstance(sha, str) and sha:
        return sha
    merge_commit = pr.get('mergeCommit')
    if isinstance(merge_commit, Mapping):
        oid = merge_commit.get('oid')
        if isinstance(oid, str) and oid:
            return oid
    return None


def _is_merged_pr(pr: Mapping[str, Any]) -> bool:
    merged_flag = pr.get('merged')
    if merged_flag is True:
        return True
    if merged_flag is False:
        return False
    merged_at = pr.get('merged_at')
    if merged_at is None:
        merged_at = pr.get('mergedAt')
    return isinstance(merged_at, str) and bool(merged_at.strip())


def _is_release_bookkeeping_pr(pr: Mapping[str, Any], exclude_pr_number: int | None) -> bool:
    pr_number = _positive_int(pr.get('number'))
    if exclude_pr_number is not None and pr_number == exclude_pr_number:
        return True
    head_ref = _extract_head_ref(pr)
    return head_ref is not None and head_ref.startswith(RELEASE_BRANCH_PREFIX)


def _filter_in_range_prs(
    merged_prs: Sequence[Mapping[str, Any]],
    in_range_shas: set[str] | None,
    exclude_pr_number: int | None,
    repo_full_name: str | None = None,
) -> list[Mapping[str, Any]]:
    normalized_shas = {sha.lower() for sha in in_range_shas} if in_range_shas is not None else None
    expected_repo = repo_full_name.lower() if repo_full_name is not None else None
    seen_numbers: set[int] = set()
    selected: list[Mapping[str, Any]] = []
    for pr in merged_prs:
        if not isinstance(pr, Mapping):
            continue
        if not _is_merged_pr(pr):
            continue
        number = _positive_int(pr.get('number'))
        if number is None or number in seen_numbers:
            continue
        base_ref = _extract_base_ref(pr)
        if base_ref is not None and base_ref != DEFAULT_BRANCH:
            continue
        base_repo = _extract_base_repo(pr)
        if (
            base_repo is not None
            and expected_repo is not None
            and base_repo.lower() != expected_repo
        ):
            continue
        if _is_release_bookkeeping_pr(pr, exclude_pr_number):
            continue
        merge_sha = _extract_merge_sha(pr)
        if normalized_shas is not None and (
            merge_sha is None or merge_sha.lower() not in normalized_shas
        ):
            continue
        seen_numbers.add(number)
        selected.append(pr)
    selected.sort(key=lambda item: int(item['number']))
    return selected


def _format_pr_line(pr: Mapping[str, Any], repo_full_name: str) -> str:
    number = int(pr['number'])
    raw_title = pr.get('title')
    sanitized = _sanitize_markdown_text(raw_title) if isinstance(raw_title, str) else ''
    title = sanitized or f'PR #{number}'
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
            'Save compatibility depends on matching the save format version rather than '
            'release numbering alone, and only the current save format is supported.'
        ),
    ]


def _render_installation_section(request: ReleaseRequest) -> list[str]:
    version = request.version
    win_archive = archive_name_for_platform(version, 'windows')
    linux_archive = archive_name_for_platform(version, 'linux')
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


def resolve_notes_request(
    *,
    repo_root: Path,
    candidate_sha: str,
    request_file: Path | None = None,
    releases: object | None = None,
) -> ReleaseRequest:
    """Load or construct release metadata, validating against the baseline when available."""
    _validate_sha(candidate_sha)
    if request_file is not None and releases is None:
        return parse_request(request_file.read_text(encoding='utf-8'))

    if releases is None:
        raise ReleasePolicyError(
            'Either --request-file, --releases-json, or a live releases lookup is required.'
        )

    baseline = select_baseline_release(flatten_paginated_payload(releases))
    cargo_toml_version = read_cargo_toml_version(
        read_git_file(repo_root, candidate_sha, CARGO_TOML_POSIX)
    )
    cargo_lock_version = read_cargo_lock_version(
        read_git_file(repo_root, candidate_sha, CARGO_LOCK_POSIX)
    )
    candidate_save = read_save_format_at_ref(repo_root, candidate_sha)
    baseline_save = read_save_format_at_ref(repo_root, baseline.tag_name) if baseline else None

    if request_file is not None:
        request = parse_request(request_file.read_text(encoding='utf-8'))
        validate_candidate(
            request=request,
            cargo_toml_version=cargo_toml_version,
            cargo_lock_version=cargo_lock_version,
            baseline=baseline,
            baseline_save_format=baseline_save,
            candidate_save_format=candidate_save,
        )
        return request

    if cargo_toml_version != cargo_lock_version:
        raise ReleasePolicyError(
            f'Cargo.lock version ({cargo_lock_version}) does not match '
            f'Cargo.toml version ({cargo_toml_version}).'
        )
    is_initial = baseline is None
    save_format_changed = check_save_compatibility(
        baseline,
        cargo_toml_version,
        baseline_save,
        candidate_save,
    )
    return ReleaseRequest(
        schema_version=REQUEST_SCHEMA_VERSION,
        version=cargo_toml_version,
        tag=cargo_toml_version.tag,
        bump='initial' if is_initial else 'explicit',
        is_initial=is_initial,
        is_prerelease=cargo_toml_version.is_prerelease,
        previous_tag=baseline.tag_name if baseline else None,
        previous_version=baseline.version if baseline else None,
        previous_save_format=baseline_save,
        candidate_save_format=candidate_save,
        save_format_changed=save_format_changed,
    )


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
    _validate_sha(candidate_sha)
    _validate_repo_name(repo_full_name)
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

    selected = _filter_in_range_prs(
        merged_prs,
        in_range_shas,
        exclude_pr_number,
        repo_full_name=repo_full_name,
    )
    grouped: dict[str, list[str]] = {
        'features': [],
        'fixes': [],
        'other': [],
        'internal': [],
        'tooling': [],
    }
    for pr in selected:
        category = _classify_pr(pr, labels_lookup, repo_full_name=repo_full_name)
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


def _next_cursor(
    page_info: object,
    prev_cursor: str | None,
    context: str,
) -> str | None:
    if not isinstance(page_info, Mapping):
        return None
    if page_info.get('hasNextPage') is not True:
        return None
    end_cursor = page_info.get('endCursor')
    if not isinstance(end_cursor, str) or not end_cursor or end_cursor == prev_cursor:
        raise ReleasePolicyError(
            f'GitHub GraphQL {context} pagination reported hasNextPage without advancing endCursor.'
        )
    return end_cursor


def _run_graphql(query: str, variables: Mapping[str, str | int]) -> Mapping[str, Any]:
    args = ['api', 'graphql', '-f', f'query={query}']
    for key, value in variables.items():
        if isinstance(value, int):
            args.extend(['-F', f'{key}={value}'])
        else:
            args.extend(['-f', f'{key}={value}'])
    payload = run_gh_json(args)
    if not isinstance(payload, Mapping):
        raise ReleasePolicyError('GitHub GraphQL response must be a JSON object.')
    errors = payload.get('errors')
    if errors:
        raise ReleasePolicyError(f'GitHub GraphQL query failed: {errors}')
    data = payload.get('data')
    if not isinstance(data, Mapping):
        raise ReleasePolicyError('GitHub GraphQL response is missing data.')
    return data


def _extract_connection_nodes(
    parent: Mapping[str, Any],
    field_name: str,
    context: str,
) -> tuple[list[Any], object]:
    connection = parent.get(field_name)
    if not isinstance(connection, Mapping):
        raise ReleasePolicyError(f'GitHub GraphQL response is missing {context}.{field_name}.')
    nodes = connection.get('nodes')
    if not isinstance(nodes, list):
        raise ReleasePolicyError(
            f'GitHub GraphQL response is missing {context}.{field_name}.nodes.'
        )
    return list(nodes), connection.get('pageInfo')


def _fetch_remaining_labels(
    query: str,
    owner: str,
    name: str,
    number: int,
    initial_cursor: str,
    root_field: str,
    context: str,
) -> list[Any]:
    extra: list[Any] = []
    cursor: str | None = initial_cursor
    while cursor is not None:
        data = _run_graphql(
            query, {'owner': owner, 'name': name, 'number': number, 'cursor': cursor}
        )
        repo = data.get('repository')
        obj = repo.get(root_field) if isinstance(repo, Mapping) else None
        if not isinstance(obj, Mapping):
            raise ReleasePolicyError(f'GitHub GraphQL response is missing {context}.')
        nodes, page_info = _extract_connection_nodes(obj, 'labels', context)
        extra.extend(nodes)
        cursor = _next_cursor(page_info, cursor, f'{context}.labels')
    return extra


def _fetch_remaining_closing_issues(
    owner: str,
    name: str,
    pr_number: int,
    initial_cursor: str,
) -> list[Any]:
    extra: list[Any] = []
    cursor: str | None = initial_cursor
    while cursor is not None:
        data = _run_graphql(
            _PR_CLOSING_ISSUES_QUERY,
            {'owner': owner, 'name': name, 'number': pr_number, 'cursor': cursor},
        )
        repo = data.get('repository')
        pr = repo.get('pullRequest') if isinstance(repo, Mapping) else None
        if not isinstance(pr, Mapping):
            raise ReleasePolicyError(
                f'GitHub GraphQL response is missing pullRequest #{pr_number}.'
            )
        nodes, page_info = _extract_connection_nodes(
            pr, 'closingIssuesReferences', f'pullRequest #{pr_number}'
        )
        extra.extend(nodes)
        cursor = _next_cursor(
            page_info, cursor, f'pullRequest #{pr_number}.closingIssuesReferences'
        )
    return extra


def _fetch_remaining_associated_prs(
    owner: str,
    name: str,
    commit_oid: str,
    initial_cursor: str,
) -> list[Any]:
    extra: list[Any] = []
    cursor: str | None = initial_cursor
    while cursor is not None:
        data = _run_graphql(
            _ASSOCIATED_PRS_QUERY,
            {'owner': owner, 'name': name, 'oid': commit_oid, 'cursor': cursor},
        )
        repo = data.get('repository')
        obj = repo.get('object') if isinstance(repo, Mapping) else None
        if not isinstance(obj, Mapping):
            raise ReleasePolicyError(f'GitHub GraphQL response is missing commit {commit_oid[:7]}.')
        nodes, page_info = _extract_connection_nodes(
            obj, 'associatedPullRequests', f'commit {commit_oid[:7]}'
        )
        extra.extend(nodes)
        cursor = _next_cursor(page_info, cursor, f'commit {commit_oid[:7]}.associatedPullRequests')
    return extra


def _complete_pr_node(
    owner: str,
    name: str,
    pr_node: Mapping[str, Any],
) -> dict[str, Any]:
    completed: dict[str, Any] = dict(pr_node)
    repo_full_name = f'{owner}/{name}'
    pr_number = _positive_int(completed.get('number'))
    if pr_number is None:
        return completed

    labels_conn = completed.get('labels')
    if isinstance(labels_conn, Mapping) and isinstance(labels_conn.get('nodes'), list):
        label_nodes = list(labels_conn['nodes'])
        label_cursor = _next_cursor(
            labels_conn.get('pageInfo'), None, f'pullRequest #{pr_number}.labels'
        )
        if label_cursor is not None:
            label_nodes.extend(
                _fetch_remaining_labels(
                    _PR_LABELS_QUERY,
                    owner,
                    name,
                    pr_number,
                    label_cursor,
                    'pullRequest',
                    f'pullRequest #{pr_number}',
                )
            )
        completed['labels'] = {'nodes': label_nodes}

    closing_conn = completed.get('closingIssuesReferences')
    if isinstance(closing_conn, Mapping) and isinstance(closing_conn.get('nodes'), list):
        issue_nodes: list[Any] = list(closing_conn['nodes'])
        issue_cursor = _next_cursor(
            closing_conn.get('pageInfo'),
            None,
            f'pullRequest #{pr_number}.closingIssuesReferences',
        )
        if issue_cursor is not None:
            issue_nodes.extend(
                _fetch_remaining_closing_issues(owner, name, pr_number, issue_cursor)
            )
        completed_issues: list[Any] = []
        for raw_issue in issue_nodes:
            if not isinstance(raw_issue, Mapping):
                continue
            issue = dict(raw_issue)
            issue_number = _positive_int(issue.get('number'))
            issue_repo_meta = issue.get('repository')
            issue_repo = (
                issue_repo_meta.get('nameWithOwner')
                if isinstance(issue_repo_meta, Mapping)
                else None
            )
            same_repo = (
                not isinstance(issue_repo, str)
                or not issue_repo.strip()
                or issue_repo.strip().lower() == repo_full_name.lower()
            )
            issue_labels_conn = issue.get('labels')
            if (
                same_repo
                and issue_number is not None
                and isinstance(issue_labels_conn, Mapping)
                and isinstance(issue_labels_conn.get('nodes'), list)
            ):
                il_nodes = list(issue_labels_conn['nodes'])
                il_cursor = _next_cursor(
                    issue_labels_conn.get('pageInfo'),
                    None,
                    f'issue #{issue_number}.labels',
                )
                if il_cursor is not None:
                    il_nodes.extend(
                        _fetch_remaining_labels(
                            _ISSUE_LABELS_QUERY,
                            owner,
                            name,
                            issue_number,
                            il_cursor,
                            'issue',
                            f'issue #{issue_number}',
                        )
                    )
                issue['labels'] = {'nodes': il_nodes}
            completed_issues.append(issue)
        completed['closingIssuesReferences'] = {'nodes': completed_issues}

    return completed


def _collect_inline_issue_labels(
    prs: Sequence[Mapping[str, Any]],
    repo_full_name: str,
) -> dict[int, set[str]]:
    collected: dict[int, set[str]] = {}
    for pr in prs:
        _, inline = _extract_closing_issue_refs(pr, repo_full_name)
        for issue_number, labels in inline.items():
            collected.setdefault(issue_number, set()).update(labels)
    return collected


def _fetch_prs_graphql(
    repo_full_name: str,
    candidate_sha: str,
    in_range_shas: set[str],
) -> tuple[list[Mapping[str, Any]], dict[int, set[str]]]:
    if not in_range_shas:
        return [], {}
    _validate_repo_name(repo_full_name)
    _validate_sha(candidate_sha)
    owner, name = repo_full_name.split('/', 1)
    remaining = {sha.lower() for sha in in_range_shas}
    collected_prs: list[Mapping[str, Any]] = []
    cursor: str | None = None

    while remaining:
        variables: dict[str, str | int] = {
            'owner': owner,
            'name': name,
            'oid': candidate_sha,
        }
        if cursor is not None:
            variables['cursor'] = cursor
        data = _run_graphql(_COMMIT_HISTORY_QUERY, variables)
        repo = data.get('repository')
        obj = repo.get('object') if isinstance(repo, Mapping) else None
        if not isinstance(obj, Mapping):
            raise ReleasePolicyError(
                f'GitHub GraphQL response is missing commit object for {candidate_sha}.'
            )
        commit_nodes, page_info = _extract_connection_nodes(obj, 'history', 'commit')
        for commit in commit_nodes:
            if not isinstance(commit, Mapping):
                continue
            oid = commit.get('oid')
            if not isinstance(oid, str):
                continue
            oid_lower = oid.lower()
            if oid_lower not in remaining:
                continue
            remaining.discard(oid_lower)
            pr_nodes, pr_page_info = _extract_connection_nodes(
                commit, 'associatedPullRequests', f'commit {oid_lower[:7]}'
            )
            pr_cursor = _next_cursor(
                pr_page_info, None, f'commit {oid_lower[:7]}.associatedPullRequests'
            )
            if pr_cursor is not None:
                pr_nodes.extend(_fetch_remaining_associated_prs(owner, name, oid, pr_cursor))
            for raw_pr in pr_nodes:
                if isinstance(raw_pr, Mapping):
                    collected_prs.append(_complete_pr_node(owner, name, raw_pr))
        if not remaining:
            break
        cursor = _next_cursor(page_info, cursor, 'commit history')
        if cursor is None:
            break

    return collected_prs, _collect_inline_issue_labels(collected_prs, repo_full_name)


def _extract_prs_from_graphql_page(payload: Mapping[str, Any]) -> list[Mapping[str, Any]]:
    errors = payload.get('errors')
    if errors:
        raise ReleasePolicyError(f'GitHub GraphQL response contains errors: {errors}')
    data = payload.get('data')
    if not isinstance(data, Mapping):
        raise ReleasePolicyError('GitHub GraphQL response is missing data.')
    repo = data.get('repository')
    obj = repo.get('object') if isinstance(repo, Mapping) else None
    if not isinstance(obj, Mapping):
        raise ReleasePolicyError('GitHub GraphQL response is missing commit object.')
    commit_nodes, _ = _extract_connection_nodes(obj, 'history', 'commit')
    prs: list[Mapping[str, Any]] = []
    for commit in commit_nodes:
        if not isinstance(commit, Mapping):
            continue
        pr_nodes, _ = _extract_connection_nodes(commit, 'associatedPullRequests', 'commit')
        for pr in pr_nodes:
            if isinstance(pr, Mapping):
                prs.append(pr)
    return prs


def _load_prs_payload(
    raw_prs: Any,
    repo_full_name: str,
) -> tuple[list[Mapping[str, Any]], dict[int, set[str]]]:
    if isinstance(raw_prs, Mapping) and ('data' in raw_prs or 'errors' in raw_prs):
        prs = _extract_prs_from_graphql_page(raw_prs)
    elif (
        isinstance(raw_prs, list)
        and raw_prs
        and all(
            isinstance(item, Mapping) and ('data' in item or 'errors' in item) for item in raw_prs
        )
    ):
        prs = []
        for page in raw_prs:
            prs.extend(_extract_prs_from_graphql_page(page))
    else:
        prs = [item for item in flatten_paginated_payload(raw_prs) if isinstance(item, Mapping)]
    return prs, _collect_inline_issue_labels(prs, repo_full_name)


def _fetch_issue_json(repo: str, issue_number: int) -> Mapping[str, Any] | None:
    result = subprocess.run(
        ['gh', 'api', f'repos/{repo}/issues/{issue_number}'],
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
        raise ReleasePolicyError(f'GitHub API lookup failed for {repo}#{issue_number}: {detail}')
    try:
        payload = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise ReleasePolicyError(
            f'GitHub API returned invalid JSON for {repo}#{issue_number}: {error}'
        ) from error
    if not isinstance(payload, Mapping):
        raise ReleasePolicyError(f'GitHub API returned non-object JSON for {repo}#{issue_number}.')
    return payload


def _fetch_issue_labels(
    repo: str,
    merged_prs: Sequence[Mapping[str, Any]],
    known_issue_labels: Mapping[int, set[str] | Sequence[str]] | None = None,
) -> dict[int, list[str]]:
    known = known_issue_labels or {}
    needed: set[int] = set()
    for pr in merged_prs:
        pr_types = _extract_label_names(pr.get('labels')) & set(RECOGNIZED_TYPES)
        if pr_types:
            continue
        for issue_number in _extract_linked_issue_numbers(pr, repo):
            if issue_number not in known:
                needed.add(issue_number)

    result: dict[int, list[str]] = {
        issue_number: sorted(labels) for issue_number, labels in known.items()
    }
    for issue_number in sorted(needed):
        payload = _fetch_issue_json(repo, issue_number)
        if payload is not None and 'pull_request' not in payload:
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
    repo_full_name = _validate_repo_name(args.repo)
    candidate_sha = resolve_sha(repo_root, args.candidate_ref)

    releases: object | None = None
    if args.releases_json is not None:
        releases = json.loads(args.releases_json.read_text(encoding='utf-8'))
    elif args.request_file is None:
        releases = run_gh_json(
            ['api', '--paginate', '--slurp', f'repos/{repo_full_name}/releases?per_page=100']
        )

    request = resolve_notes_request(
        repo_root=repo_root,
        candidate_sha=candidate_sha,
        request_file=args.request_file,
        releases=releases,
    )

    if request.is_initial or request.previous_tag is None:
        notes = render_release_notes(
            request=request,
            candidate_sha=candidate_sha,
            repo_full_name=repo_full_name,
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
            merged_prs, inline_issue_labels = _load_prs_payload(raw_prs, repo_full_name)
        else:
            merged_prs, inline_issue_labels = _fetch_prs_graphql(
                repo_full_name, candidate_sha, in_range_shas
            )

        filtered = _filter_in_range_prs(
            merged_prs,
            in_range_shas,
            args.exclude_pr,
            repo_full_name=repo_full_name,
        )

        if args.issues_json is not None:
            loaded_issues = _load_issue_labels_json(args.issues_json)
            issue_labels: dict[int, list[str]] = {
                issue_number: sorted(labels) for issue_number, labels in inline_issue_labels.items()
            }
            for issue_number, labels in loaded_issues.items():
                issue_labels[issue_number] = sorted(
                    set(issue_labels.get(issue_number, ())) | set(labels)
                )
        else:
            issue_labels = _fetch_issue_labels(
                repo_full_name,
                filtered,
                known_issue_labels=inline_issue_labels,
            )

        notes = render_release_notes(
            request=request,
            candidate_sha=candidate_sha,
            repo_full_name=repo_full_name,
            merged_prs=filtered,
            issue_labels_by_number=issue_labels,
            in_range_shas=None,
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
    generate.add_argument('--request-file', type=Path)
    generate.add_argument('--releases-json', type=Path)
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
