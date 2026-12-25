"""Pure release version, baseline, save-compatibility, and PR-identity rules."""

from __future__ import annotations

import functools
import importlib.util
import json
import re
import subprocess
import tomllib
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any, cast

PACKAGE_NAME = 'plutonian-rpg'
REQUEST_PATH = Path('release/request.json')
REQUEST_POSIX = 'release/request.json'
REQUEST_SCHEMA_VERSION = 1
RELEASE_BRANCH_PREFIX = 'release/prepare-v'
DEFAULT_BRANCH = 'master'
EXPECTED_BOT_LOGIN = 'github-actions[bot]'
SAVE_RS_POSIX = 'crates/plutonian-game/src/save/save.rs'
LEGACY_SAVE_RS_POSIX = 'src/save/save.rs'
CARGO_TOML_POSIX = 'Cargo.toml'
CARGO_LOCK_POSIX = 'Cargo.lock'
VALID_BUMPS = ('initial', 'patch', 'minor', 'major', 'explicit')

_SEMVER_RE = re.compile(r'^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$')
_SHA_RE = re.compile(r'^[0-9a-fA-F]{40}$')
_SECTION_RE = re.compile(r'^\[([^\]]+)\]\s*$')
_VERSION_LINE_RE = re.compile(r'^(version\s*=\s*")([^"]+)(".*)$')


class ReleasePolicyError(ValueError):
    """Raised when release inputs, metadata, or compatibility rules fail."""


@dataclass(frozen=True, order=True)
class SemVer:
    major: int
    minor: int
    patch: int

    def __str__(self) -> str:
        return f'{self.major}.{self.minor}.{self.patch}'

    @property
    def tag(self) -> str:
        return f'v{self}'

    @property
    def is_prerelease(self) -> bool:
        return self.major == 0


@dataclass(frozen=True)
class PublishedRelease:
    tag_name: str
    version: SemVer
    published_at: datetime
    prerelease: bool
    html_url: str
    release_id: int


@dataclass(frozen=True)
class ReleaseRequest:
    schema_version: int
    version: SemVer
    tag: str
    bump: str
    is_initial: bool
    is_prerelease: bool
    previous_tag: str | None
    previous_version: SemVer | None
    previous_save_format: int | None
    candidate_save_format: int
    save_format_changed: bool

    def to_dict(self) -> dict[str, object]:
        return {
            'schema_version': self.schema_version,
            'version': str(self.version),
            'tag': self.tag,
            'bump': self.bump,
            'is_initial': self.is_initial,
            'is_prerelease': self.is_prerelease,
            'previous_tag': self.previous_tag,
            'previous_version': str(self.previous_version) if self.previous_version else None,
            'previous_save_format': self.previous_save_format,
            'candidate_save_format': self.candidate_save_format,
            'save_format_changed': self.save_format_changed,
        }


def parse_semver(text: str) -> SemVer:
    match = _SEMVER_RE.fullmatch(text.strip())
    if not match:
        raise ReleasePolicyError(
            f'Invalid version {text!r}. Expected strict X.Y.Z without a leading "v" or suffix.'
        )
    return SemVer(int(match.group(1)), int(match.group(2)), int(match.group(3)))


def parse_release_tag(tag: str) -> SemVer:
    if not isinstance(tag, str) or not tag.startswith('v'):
        raise ReleasePolicyError(f'Unreadable release tag {tag!r}. Expected format vX.Y.Z.')
    try:
        return parse_semver(tag[1:])
    except ReleasePolicyError as error:
        raise ReleasePolicyError(
            f'Unreadable release tag {tag!r}. Expected format vX.Y.Z.'
        ) from error


def _parse_published_at(raw: object, tag_name: str) -> datetime:
    if not isinstance(raw, str) or not raw.strip():
        raise ReleasePolicyError(f'Unreadable published_at timestamp for release {tag_name!r}.')
    normalized = raw.strip()
    if normalized.endswith('Z'):
        normalized = normalized[:-1] + '+00:00'
    try:
        parsed = datetime.fromisoformat(normalized)
    except ValueError as error:
        raise ReleasePolicyError(
            f'Unreadable published_at timestamp {raw!r} for release {tag_name!r}.'
        ) from error
    if parsed.tzinfo is None:
        raise ReleasePolicyError(
            f'published_at timestamp {raw!r} for release {tag_name!r} is missing a timezone.'
        )
    return parsed.astimezone(UTC)


def select_baseline_release(releases: object) -> PublishedRelease | None:
    """Return the most recently published non-draft release, including pre-releases.

    Distinguishes an empty release history (returns None) from malformed payloads
    or unreadable version metadata (raises ReleasePolicyError).
    """
    if not isinstance(releases, list):
        raise ReleasePolicyError('GitHub releases response must be a JSON array.')

    published: list[PublishedRelease] = []
    for index, item in enumerate(releases):
        if not isinstance(item, Mapping):
            raise ReleasePolicyError(f'Release entry #{index} is not a JSON object.')
        draft = item.get('draft')
        if not isinstance(draft, bool):
            raise ReleasePolicyError(f'Release entry #{index} is missing a boolean draft field.')
        if draft:
            continue
        published_at_raw = item.get('published_at')
        tag_name = item.get('tag_name')
        if not isinstance(tag_name, str) or not tag_name.strip():
            raise ReleasePolicyError(f'Published release entry #{index} is missing tag_name.')
        version = parse_release_tag(tag_name)
        published_at = _parse_published_at(published_at_raw, tag_name)
        prerelease = item.get('prerelease', False)
        if not isinstance(prerelease, bool):
            raise ReleasePolicyError(
                f'Published release {tag_name!r} has a non-boolean prerelease field.'
            )
        html_url = item.get('html_url', '')
        if not isinstance(html_url, str):
            raise ReleasePolicyError(f'Published release {tag_name!r} has an invalid html_url.')
        release_id = item.get('id', 0)
        if not isinstance(release_id, int) or isinstance(release_id, bool):
            raise ReleasePolicyError(f'Published release {tag_name!r} has an invalid id.')
        published.append(
            PublishedRelease(
                tag_name=tag_name,
                version=version,
                published_at=published_at,
                prerelease=prerelease,
                html_url=html_url,
                release_id=release_id,
            )
        )

    if not published:
        return None

    published.sort(
        key=lambda rel: (rel.published_at, rel.version, rel.release_id),
        reverse=True,
    )
    return published[0]


def ensure_tag_available(
    target_tag: str,
    existing_tags: Sequence[str],
    releases: object,
) -> None:
    """Reject a target tag that already exists as a git tag or GitHub release."""
    if target_tag in set(existing_tags):
        raise ReleasePolicyError(f'Tag {target_tag} already exists in git. Choose a newer version.')
    if not isinstance(releases, list):
        raise ReleasePolicyError('GitHub releases response must be a JSON array.')
    for item in releases:
        if isinstance(item, Mapping) and item.get('tag_name') == target_tag:
            kind = 'draft release' if item.get('draft') else 'published release'
            raise ReleasePolicyError(
                f'Release tag {target_tag} already exists as a {kind}. Choose a newer version.'
            )


def plan_version(
    bump: str,
    explicit_version: str,
    current_cargo_version: SemVer,
    baseline: PublishedRelease | None,
) -> SemVer:
    """Compute and validate the candidate game version against the baseline."""
    if bump not in VALID_BUMPS:
        choices = ', '.join(VALID_BUMPS)
        raise ReleasePolicyError(f'Invalid bump choice {bump!r}. Expected one of: {choices}.')
    cleaned_explicit = explicit_version.strip()
    if bump != 'explicit' and cleaned_explicit:
        raise ReleasePolicyError(
            f'Version input {cleaned_explicit!r} is only allowed when bump is "explicit".'
        )

    if baseline is None:
        if bump == 'initial':
            if current_cargo_version == SemVer(0, 0, 0):
                raise ReleasePolicyError('Current Cargo.toml version cannot be 0.0.0.')
            return current_cargo_version
        if bump == 'explicit':
            target = parse_semver(cleaned_explicit)
            if target == SemVer(0, 0, 0):
                raise ReleasePolicyError('Explicit version cannot be 0.0.0.')
            if target < current_cargo_version:
                raise ReleasePolicyError(
                    f'Version {target} is lower than the current Cargo.toml version '
                    f'({current_cargo_version}). Versions must not decrease.'
                )
            return target
        raise ReleasePolicyError(
            f'Cannot apply a {bump} bump because no published release exists yet. '
            'Use bump "initial" (or "explicit").'
        )

    prev = baseline.version
    if bump == 'initial':
        raise ReleasePolicyError(
            f'Cannot prepare an initial release because {baseline.tag_name} is already published. '
            'Use "patch", "minor", "major", or "explicit".'
        )
    if bump == 'patch':
        target = SemVer(prev.major, prev.minor, prev.patch + 1)
    elif bump == 'minor':
        target = SemVer(prev.major, prev.minor + 1, 0)
    elif bump == 'major':
        target = SemVer(prev.major + 1, 0, 0)
    else:
        target = parse_semver(cleaned_explicit)
        if target == prev:
            raise ReleasePolicyError(
                f'Version {target} duplicates the last published release {baseline.tag_name}. '
                'Choose a strictly higher version.'
            )
        if target < prev:
            raise ReleasePolicyError(
                f'Version {target} is lower than the last published release {baseline.tag_name} '
                f'({prev}). Versions must increase.'
            )
    if target < current_cargo_version:
        raise ReleasePolicyError(
            f'Version {target} (from {bump}) is lower than the current Cargo.toml version '
            f'({current_cargo_version}). Choose a higher bump or explicit version '
            f'>= {current_cargo_version} (and > {baseline.tag_name}).'
        )
    return target


def check_save_compatibility(
    baseline: PublishedRelease | None,
    target_version: SemVer,
    baseline_save_format: int | None,
    candidate_save_format: int,
) -> bool:
    """Validate save-format compatibility and return whether the format changed."""
    if baseline is None:
        return False
    if baseline_save_format is None:
        raise ReleasePolicyError(f'Missing baseline save format version for {baseline.tag_name}.')
    if baseline_save_format == candidate_save_format:
        return False

    prev = baseline.version
    valid_minor = target_version.major == prev.major and target_version.minor > prev.minor
    valid_major = target_version.major > prev.major
    if valid_minor or valid_major:
        return True

    min_minor = SemVer(prev.major, prev.minor + 1, 0)
    min_major = SemVer(prev.major + 1, 0, 0)
    raise ReleasePolicyError(
        f'Version {target_version} is not allowed because the save format changed from '
        f'v{baseline_save_format} (at {baseline.tag_name}) to v{candidate_save_format}. '
        f'A changed save format requires at least a minor bump ({min_minor}) '
        f'or a major bump ({min_major}).'
    )


def build_request(
    bump: str,
    explicit_version: str,
    current_cargo_version: SemVer,
    baseline: PublishedRelease | None,
    baseline_save_format: int | None,
    candidate_save_format: int,
) -> ReleaseRequest:
    version = plan_version(bump, explicit_version, current_cargo_version, baseline)
    save_format_changed = check_save_compatibility(
        baseline,
        version,
        baseline_save_format,
        candidate_save_format,
    )
    return ReleaseRequest(
        schema_version=REQUEST_SCHEMA_VERSION,
        version=version,
        tag=version.tag,
        bump=bump,
        is_initial=baseline is None,
        is_prerelease=version.is_prerelease,
        previous_tag=baseline.tag_name if baseline else None,
        previous_version=baseline.version if baseline else None,
        previous_save_format=baseline_save_format if baseline else None,
        candidate_save_format=candidate_save_format,
        save_format_changed=save_format_changed,
    )


def format_request(request: ReleaseRequest) -> str:
    return json.dumps(request.to_dict(), indent=2) + '\n'


def _require_bool(data: Mapping[str, Any], key: str) -> bool:
    value = data.get(key)
    if not isinstance(value, bool):
        raise ReleasePolicyError(f'release/request.json field {key!r} must be a boolean.')
    return value


def _require_int(data: Mapping[str, Any], key: str) -> int:
    value = data.get(key)
    if not isinstance(value, int) or isinstance(value, bool) or value < 0:
        raise ReleasePolicyError(
            f'release/request.json field {key!r} must be a non-negative integer.'
        )
    return value


def _require_optional_int(data: Mapping[str, Any], key: str) -> int | None:
    value = data.get(key)
    if value is None:
        return None
    if not isinstance(value, int) or isinstance(value, bool) or value < 0:
        raise ReleasePolicyError(
            f'release/request.json field {key!r} must be a non-negative integer or null.'
        )
    return value


def parse_request(text: str) -> ReleaseRequest:
    try:
        data = json.loads(text)
    except json.JSONDecodeError as error:
        raise ReleasePolicyError(f'release/request.json is not valid JSON: {error}') from error
    if not isinstance(data, Mapping):
        raise ReleasePolicyError('release/request.json must contain a JSON object.')

    schema_version = _require_int(data, 'schema_version')
    if schema_version != REQUEST_SCHEMA_VERSION:
        raise ReleasePolicyError(
            f'Unsupported release/request.json schema_version {schema_version}. '
            f'Expected {REQUEST_SCHEMA_VERSION}.'
        )
    version_raw = data.get('version')
    if not isinstance(version_raw, str):
        raise ReleasePolicyError('release/request.json field "version" must be a string.')
    version = parse_semver(version_raw)

    tag = data.get('tag')
    if not isinstance(tag, str) or tag != version.tag:
        raise ReleasePolicyError(
            f'release/request.json tag {tag!r} does not match version {version.tag!r}.'
        )
    bump = data.get('bump')
    if not isinstance(bump, str) or bump not in VALID_BUMPS:
        raise ReleasePolicyError(f'release/request.json has invalid bump {bump!r}.')

    is_initial = _require_bool(data, 'is_initial')
    is_prerelease = _require_bool(data, 'is_prerelease')
    if is_prerelease != version.is_prerelease:
        raise ReleasePolicyError(
            f'release/request.json is_prerelease={is_prerelease} does not match version {version}.'
        )

    previous_tag_raw = data.get('previous_tag')
    previous_version_raw = data.get('previous_version')
    previous_save_format = _require_optional_int(data, 'previous_save_format')
    candidate_save_format = _require_int(data, 'candidate_save_format')
    save_format_changed = _require_bool(data, 'save_format_changed')

    if is_initial:
        if (
            previous_tag_raw is not None
            or previous_version_raw is not None
            or previous_save_format is not None
        ):
            raise ReleasePolicyError(
                'Initial release/request.json must have null previous release fields.'
            )
        if save_format_changed:
            raise ReleasePolicyError(
                'Initial release/request.json must have save_format_changed=false.'
            )
        previous_tag = None
        previous_version = None
    else:
        if not isinstance(previous_tag_raw, str) or not isinstance(previous_version_raw, str):
            raise ReleasePolicyError(
                'Non-initial release/request.json must record previous_tag and previous_version.'
            )
        previous_tag = previous_tag_raw
        previous_version = parse_semver(previous_version_raw)
        if parse_release_tag(previous_tag) != previous_version:
            raise ReleasePolicyError(
                f'release/request.json previous_tag {previous_tag!r} does not match '
                f'previous_version {str(previous_version)!r}.'
            )
        if previous_save_format is None:
            raise ReleasePolicyError(
                'Non-initial release/request.json must record previous_save_format.'
            )
        if save_format_changed != (previous_save_format != candidate_save_format):
            raise ReleasePolicyError(
                'release/request.json save_format_changed does not match the recorded save formats.'
            )

    return ReleaseRequest(
        schema_version=schema_version,
        version=version,
        tag=tag,
        bump=bump,
        is_initial=is_initial,
        is_prerelease=is_prerelease,
        previous_tag=previous_tag,
        previous_version=previous_version,
        previous_save_format=previous_save_format,
        candidate_save_format=candidate_save_format,
        save_format_changed=save_format_changed,
    )


def validate_candidate(
    request: ReleaseRequest,
    cargo_toml_version: SemVer,
    cargo_lock_version: SemVer,
    baseline: PublishedRelease | None,
    baseline_save_format: int | None,
    candidate_save_format: int,
) -> None:
    """Revalidate a prepared candidate commit against its baseline and save format."""
    if cargo_toml_version != request.version:
        raise ReleasePolicyError(
            f'Cargo.toml version {cargo_toml_version} does not match '
            f'release/request.json version {request.version}. '
            'Re-run Prepare Release so the manifest and request agree.'
        )
    if cargo_lock_version != request.version:
        raise ReleasePolicyError(
            f'Cargo.lock version for {PACKAGE_NAME} ({cargo_lock_version}) does not match '
            f'release/request.json version {request.version}. '
            'Re-run Prepare Release so the lockfile and request agree.'
        )

    if baseline is None:
        if not request.is_initial or request.previous_tag is not None:
            raise ReleasePolicyError(
                f'release/request.json expects baseline {request.previous_tag!r}, '
                'but no published release exists on GitHub. Re-run Prepare Release.'
            )
        if request.candidate_save_format != candidate_save_format:
            raise ReleasePolicyError(
                f'Save format changed after preparation (request recorded '
                f'v{request.candidate_save_format}, candidate has v{candidate_save_format}). '
                'Re-run Prepare Release to refresh the release request.'
            )
        return

    if request.is_initial or request.previous_tag != baseline.tag_name:
        expected = request.previous_tag or 'none (initial)'
        raise ReleasePolicyError(
            f'Stale release baseline: release/request.json was prepared against {expected}, '
            f'but the latest published release is now {baseline.tag_name}. '
            'Re-run Prepare Release against the current baseline.'
        )
    if request.previous_version != baseline.version:
        raise ReleasePolicyError(
            f'Stale release baseline version: request recorded {request.previous_version}, '
            f'but {baseline.tag_name} is {baseline.version}. Re-run Prepare Release.'
        )
    if baseline_save_format is None:
        raise ReleasePolicyError(
            f'Could not determine baseline save format at {baseline.tag_name}.'
        )
    if request.previous_save_format != baseline_save_format:
        raise ReleasePolicyError(
            f'Recorded baseline save format v{request.previous_save_format} does not match '
            f'{baseline.tag_name} (v{baseline_save_format}). Re-run Prepare Release.'
        )
    if request.version <= baseline.version:
        raise ReleasePolicyError(
            f'Version {request.version} must be strictly higher than the latest published '
            f'release {baseline.tag_name} ({baseline.version}). Re-run Prepare Release.'
        )

    # Check save compatibility first so a stale patch that gained a save-breaking
    # change reports the exact baseline and required minimum bump.
    save_format_changed = check_save_compatibility(
        baseline,
        request.version,
        baseline_save_format,
        candidate_save_format,
    )
    if request.candidate_save_format != candidate_save_format:
        raise ReleasePolicyError(
            f'Save format changed after preparation against {baseline.tag_name} '
            f'(request recorded v{request.candidate_save_format}, '
            f'candidate has v{candidate_save_format}). '
            'Re-run Prepare Release so the PR comparison matches the candidate.'
        )
    if request.save_format_changed != save_format_changed:
        raise ReleasePolicyError(
            'release/request.json save_format_changed disagrees with the actual save comparison. '
            'Re-run Prepare Release.'
        )


def read_cargo_toml_version(text: str) -> SemVer:
    try:
        data = tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise ReleasePolicyError(f'Cargo.toml is not valid TOML: {error}') from error
    package = data.get('package')
    if not isinstance(package, Mapping):
        raise ReleasePolicyError('Cargo.toml is missing a [package] table.')
    if package.get('name') != PACKAGE_NAME:
        raise ReleasePolicyError(
            f'Root Cargo.toml package name is {package.get("name")!r}, expected {PACKAGE_NAME!r}.'
        )
    version = package.get('version')
    if not isinstance(version, str):
        raise ReleasePolicyError('Cargo.toml [package].version must be a string.')
    return parse_semver(version)


def set_cargo_toml_version(text: str, new_version: SemVer) -> str:
    read_cargo_toml_version(text)
    lines = text.splitlines(keepends=True)
    in_package = False
    replaced = 0
    for index, line in enumerate(lines):
        ending = '\r\n' if line.endswith('\r\n') else '\n' if line.endswith('\n') else ''
        content = line[: len(line) - len(ending)] if ending else line
        section = _SECTION_RE.fullmatch(content)
        if section:
            in_package = section.group(1).strip() == 'package'
            continue
        if in_package:
            match = _VERSION_LINE_RE.fullmatch(content)
            if match:
                lines[index] = f'{match.group(1)}{new_version}{match.group(3)}{ending}'
                replaced += 1
    if replaced != 1:
        raise ReleasePolicyError(
            f'Expected exactly 1 version line in Cargo.toml [package], found {replaced}.'
        )
    updated = ''.join(lines)
    if read_cargo_toml_version(updated) != new_version:
        raise ReleasePolicyError('Updated Cargo.toml version verification failed.')
    return updated


def _find_lock_package_version_lines(lines: list[str]) -> list[int]:
    version_lines: list[int] = []
    in_package = False
    block_name: str | None = None
    block_version_lines: list[int] = []

    def flush() -> None:
        if in_package and block_name == PACKAGE_NAME:
            version_lines.extend(block_version_lines)

    for index, line in enumerate(lines):
        stripped = line.strip()
        if stripped == '[[package]]':
            flush()
            in_package = True
            block_name = None
            block_version_lines = []
            continue
        if stripped.startswith('['):
            flush()
            in_package = False
            block_name = None
            block_version_lines = []
            continue
        if not in_package:
            continue
        if stripped == f'name = "{PACKAGE_NAME}"':
            block_name = PACKAGE_NAME
        elif stripped.startswith('name = '):
            block_name = stripped
        elif _VERSION_LINE_RE.fullmatch(line.rstrip('\r\n')):
            block_version_lines.append(index)
    flush()
    return version_lines


def read_cargo_lock_version(text: str) -> SemVer:
    lines = text.splitlines(keepends=True)
    matches = _find_lock_package_version_lines(lines)
    if len(matches) != 1:
        raise ReleasePolicyError(
            f'Expected exactly 1 Cargo.lock version entry for {PACKAGE_NAME}, found {len(matches)}.'
        )
    match = _VERSION_LINE_RE.fullmatch(lines[matches[0]].rstrip('\r\n'))
    if not match:
        raise ReleasePolicyError(f'Unreadable Cargo.lock version entry for {PACKAGE_NAME}.')
    return parse_semver(match.group(2))


def set_cargo_lock_version(text: str, new_version: SemVer) -> str:
    lines = text.splitlines(keepends=True)
    matches = _find_lock_package_version_lines(lines)
    if len(matches) != 1:
        raise ReleasePolicyError(
            f'Expected exactly 1 Cargo.lock version entry for {PACKAGE_NAME}, found {len(matches)}.'
        )
    index = matches[0]
    line = lines[index]
    ending = '\r\n' if line.endswith('\r\n') else '\n' if line.endswith('\n') else ''
    content = line[: len(line) - len(ending)] if ending else line
    match = _VERSION_LINE_RE.fullmatch(content)
    if not match:
        raise ReleasePolicyError(f'Unreadable Cargo.lock version entry for {PACKAGE_NAME}.')
    lines[index] = f'{match.group(1)}{new_version}{match.group(3)}{ending}'
    updated = ''.join(lines)
    if read_cargo_lock_version(updated) != new_version:
        raise ReleasePolicyError('Updated Cargo.lock version verification failed.')
    return updated


@functools.lru_cache(maxsize=1)
def _load_parse_header_version() -> Callable[[str], int]:
    module_path = Path(__file__).resolve().parents[1] / 'saves' / 'bump_save_version.py'
    spec = importlib.util.spec_from_file_location('bump_save_version', module_path)
    if spec is None or spec.loader is None:
        raise ReleasePolicyError(f'Could not load save header parser from {module_path}.')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    parser = getattr(module, 'parse_header_version', None)
    if not callable(parser):
        raise ReleasePolicyError(f'parse_header_version is missing from {module_path}.')
    return cast(Callable[[str], int], parser)


def parse_save_header_version(save_rs_text: str) -> int:
    """Reuse bump_save_version.parse_header_version to read the save header version."""
    parser = _load_parse_header_version()
    try:
        version = parser(save_rs_text)
    except RuntimeError as error:
        raise ReleasePolicyError(str(error)) from error
    if not isinstance(version, int) or isinstance(version, bool) or version < 0:
        raise ReleasePolicyError(f'Invalid save header version: {version!r}.')
    return version


def archive_name_for_platform(version: SemVer | str, platform: str) -> str:
    """Return the versioned portable archive filename for 'linux' or 'windows'."""
    suffix = '.tar.gz' if platform == 'linux' else '.zip'
    return f'the-plutonian-{version}-{platform}-x86_64{suffix}'


def expected_release_asset_names(version: SemVer | str) -> tuple[str, ...]:
    """Return both archive filenames and their SHA-256 sidecar filenames."""
    linux = archive_name_for_platform(version, 'linux')
    windows = archive_name_for_platform(version, 'windows')
    return (linux, f'{linux}.sha256', windows, f'{windows}.sha256')


def run_gh(args: Sequence[str]) -> str:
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


def run_gh_json(args: Sequence[str]) -> Any:
    try:
        raw = run_gh(args)
    except ReleasePolicyError as error:
        raise ReleasePolicyError(f'GitHub API lookup failed: {error}') from error
    try:
        return json.loads(raw)
    except json.JSONDecodeError as error:
        raise ReleasePolicyError(f'GitHub API returned invalid JSON: {error}') from error


def flatten_paginated_payload(payload: Any) -> list[Any]:
    """Flatten `gh api --paginate --slurp` responses (list of lists) into a single list."""
    if isinstance(payload, list) and payload and all(isinstance(page, list) for page in payload):
        flattened: list[Any] = []
        for page in payload:
            flattened.extend(page)
        return flattened
    if isinstance(payload, list):
        return payload
    raise ReleasePolicyError('Expected a JSON array from GitHub API response.')


def resolve_sha(repo_root: Path, ref: str) -> str:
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


def read_git_file(repo_root: Path, ref: str, posix_path: str) -> str:
    result = subprocess.run(
        ['git', 'show', f'{ref}:{posix_path}'],
        cwd=repo_root,
        capture_output=True,
        text=True,
        encoding='utf-8',
        check=False,
    )
    if result.returncode != 0:
        stderr = result.stderr.strip() or f'exit code {result.returncode}'
        raise ReleasePolicyError(f'Could not read {posix_path} at ref {ref!r}: {stderr}')
    return result.stdout


def read_save_format_at_ref(repo_root: Path, ref: str) -> int:
    try:
        save_rs = read_git_file(repo_root, ref, SAVE_RS_POSIX)
    except ReleasePolicyError as current_error:
        try:
            save_rs = read_git_file(repo_root, ref, LEGACY_SAVE_RS_POSIX)
        except ReleasePolicyError:
            raise current_error from None
    return parse_save_header_version(save_rs)


def find_open_release_pr(prs: object, repo_full_name: str) -> Mapping[str, Any] | None:
    """Return an existing open same-repository release preparation PR, if any."""
    if not isinstance(prs, list):
        raise ReleasePolicyError('GitHub pull requests response must be a JSON array.')
    matches: list[Mapping[str, Any]] = []
    for pr in prs:
        if not isinstance(pr, Mapping):
            continue
        if pr.get('state', 'open') != 'open':
            continue
        base = pr.get('base')
        head = pr.get('head')
        if not isinstance(base, Mapping) or not isinstance(head, Mapping):
            continue
        if base.get('ref') != DEFAULT_BRANCH:
            continue
        head_repo = head.get('repo')
        if not isinstance(head_repo, Mapping) or head_repo.get('full_name') != repo_full_name:
            continue
        head_ref = head.get('ref')
        if isinstance(head_ref, str) and head_ref.startswith(RELEASE_BRANCH_PREFIX):
            matches.append(pr)
    if not matches:
        return None
    matches.sort(key=lambda item: int(item.get('number', 0)))
    return matches[0]


def verify_release_pr_identity(
    pr: Mapping[str, Any],
    repo_full_name: str,
    changed_files: Sequence[Mapping[str, Any]],
    request_version: SemVer,
    expected_author: str = EXPECTED_BOT_LOGIN,
) -> str:
    """Verify a merged PR is a genuine same-repo release PR and return its merge SHA.

    Rejects ordinary PRs, forks, wrong base/head branches, non-bot authors,
    unmerged PRs, and PRs that do not add or modify release/request.json.
    """
    if pr.get('merged') is not True:
        raise ReleasePolicyError('Pull request is not merged.')
    base = pr.get('base')
    head = pr.get('head')
    if not isinstance(base, Mapping) or not isinstance(head, Mapping):
        raise ReleasePolicyError('Pull request is missing base or head metadata.')
    if base.get('ref') != DEFAULT_BRANCH:
        raise ReleasePolicyError(
            f'Pull request targets {base.get("ref")!r}, expected {DEFAULT_BRANCH!r}.'
        )
    base_repo = base.get('repo')
    if not isinstance(base_repo, Mapping) or base_repo.get('full_name') != repo_full_name:
        raise ReleasePolicyError('Pull request base repository does not match expected repo.')
    head_repo = head.get('repo')
    if not isinstance(head_repo, Mapping) or head_repo.get('full_name') != repo_full_name:
        raise ReleasePolicyError('Pull request comes from a fork or unknown repository.')

    expected_branch = f'{RELEASE_BRANCH_PREFIX}{request_version}'
    if head.get('ref') != expected_branch:
        raise ReleasePolicyError(
            f'Pull request branch {head.get("ref")!r} does not match expected {expected_branch!r}.'
        )

    user = pr.get('user')
    if not isinstance(user, Mapping) or user.get('login') != expected_author:
        actual = user.get('login') if isinstance(user, Mapping) else None
        raise ReleasePolicyError(
            f'Pull request author {actual!r} does not match expected bot {expected_author!r}.'
        )

    touched_request = any(
        entry.get('filename') == REQUEST_POSIX and entry.get('status') in {'added', 'modified'}
        for entry in changed_files
        if isinstance(entry, Mapping)
    )
    if not touched_request:
        raise ReleasePolicyError(
            f'Pull request does not add or modify {REQUEST_POSIX}; ignoring ordinary merge.'
        )

    merge_sha = pr.get('merge_commit_sha')
    if not isinstance(merge_sha, str) or not _SHA_RE.fullmatch(merge_sha):
        raise ReleasePolicyError(f'Pull request has an invalid merge_commit_sha: {merge_sha!r}.')
    return merge_sha


def render_pr_body(
    request: ReleaseRequest,
    candidate_sha: str,
    change_lines: Sequence[str],
    previous_cargo_version: SemVer | None = None,
) -> str:
    """Render the release preparation PR description."""
    lines = [
        f'## Prepare release `{request.tag}`',
        '',
        f'- **Proposed version:** `{request.version}` (`{request.bump}`)',
        f'- **Tag (on later release):** `{request.tag}`',
        f'- **GitHub pre-release flag:** `{"true" if request.is_prerelease else "false"}`',
        f'- **Base commit:** `{candidate_sha}`',
    ]
    if request.is_initial:
        lines.extend(
            [
                '- **Previous published release:** none (initial release)',
                f'- **Save format version:** `v{request.candidate_save_format}` (baseline N/A)',
            ]
        )
    else:
        status = (
            'changed — minor/major bump enforced' if request.save_format_changed else 'unchanged'
        )
        lines.extend(
            [
                f'- **Previous published release:** `{request.previous_tag}`',
                (
                    f'- **Save format comparison:** `v{request.previous_save_format}` -> '
                    f'`v{request.candidate_save_format}` ({status})'
                ),
            ]
        )

    lines.extend(['', '### Summary of changes', ''])
    if change_lines:
        lines.extend(f'- {entry}' for entry in change_lines)
    elif request.is_initial:
        if previous_cargo_version is not None and previous_cargo_version != request.version:
            lines.append(
                'Initial playtest release updating `Cargo.toml` and `Cargo.lock` '
                f'from `{previous_cargo_version}` to `{request.version}`.'
            )
        else:
            lines.append('Initial playtest release at the existing `Cargo.toml` version.')
    else:
        lines.append(f'No commits found between `{request.previous_tag}` and `{candidate_sha}`.')

    lines.extend(
        [
            '',
            '### Next steps and CI approval',
            '',
            (
                '- Preparation updates tracked files only; it does **not** create tags, drafts, '
                'or published releases.'
            ),
            (
                '- This PR modifies `release/request.json` so normal full Rust CI runs '
                '(not the Markdown-only path).'
            ),
            (
                '- Repository setting required: **Settings -> Actions -> General -> '
                'Allow GitHub Actions to create and approve pull requests**.'
            ),
            (
                '- Because PRs opened with `GITHUB_TOKEN` do not automatically trigger '
                '`pull_request` workflows, a maintainer with write access should **close and reopen '
                'this PR** (or push a commit with user credentials) to trigger normal CI, '
                'and approve any pending workflow run if prompted.'
            ),
            '- Merge only after normal CI passes.',
        ]
    )
    return '\n'.join(lines) + '\n'
