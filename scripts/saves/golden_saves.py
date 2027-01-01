"""Generate or round-trip-check the current-format golden save fixtures."""

import argparse
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / 'golden-saves'
OUTPUT = ROOT / 'target' / 'golden-saves'
# Mirrors MAX_PLAYER_NAME_CHARS in crates/plutonian-game/src/player/player.rs.
MAX_PLAYER_NAME_CHARS = 24
CAPTURE_COMMAND = [
    'cargo',
    'run',
    '--locked',
    '--quiet',
    '--features',
    'headless',
    '--bin',
    'plutonian-golden-capture',
    '--',
]


def process_environment():
    environment = os.environ.copy()
    environment.setdefault('BEVY_ASSET_ROOT', str(ROOT))
    return environment


def fixture_data(path):
    if path.parent.name != path.stem:
        raise ValueError(f'{path.name} must be stored in its matching scenario directory')
    try:
        with path.open(encoding='utf-8') as source:
            data = json.load(source)
    except json.JSONDecodeError as error:
        raise ValueError(f'{path} is not valid JSON: {error}') from error
    name = data.get('player_name') if isinstance(data, dict) else None
    if not isinstance(name, str) or not (1 <= len(name) <= MAX_PLAYER_NAME_CHARS):
        raise ValueError(f'{path.name} has an invalid player_name')
    if name != name.strip() or not all(char.isalnum() or char == ' ' for char in name):
        raise ValueError(f'{path.name} has an invalid player_name')
    return data


def regenerate(directory, fixtures, command, check):
    environment = process_environment()
    for fixture in fixtures:
        data = fixture_data(fixture)
        output = directory / f'{fixture.parent.name}.save'
        subprocess.run(
            [*command, 'create', fixture, '--output', output],
            check=True,
            cwd=ROOT,
            env=environment,
        )
        if check:
            inspected = subprocess.check_output(
                [*command, 'inspect', '--json', output],
                cwd=ROOT,
                env=environment,
            )
            if json.loads(inspected) != data:
                raise ValueError(f'{fixture.name} changed during the save round trip')
            print(f'Round trip passed for {fixture.name}')


def validate_output_directory():
    if OUTPUT.is_symlink():
        raise ValueError(f'Output directory is a symlink: {OUTPUT}')
    if OUTPUT.exists() and not OUTPUT.is_dir():
        raise ValueError(f'Output path is not a directory: {OUTPUT}')


def build(fixtures, command):
    target = OUTPUT.parent
    target.mkdir(parents=True, exist_ok=True)
    validate_output_directory()
    with tempfile.TemporaryDirectory(prefix='plutonian-golden-', dir=target) as temp:
        staged = Path(temp)
        regenerate(staged, fixtures, command, check=False)
        OUTPUT.mkdir(exist_ok=True)
        for old_save in OUTPUT.iterdir():
            if old_save.suffix == '.save' and (old_save.is_symlink() or old_save.is_file()):
                old_save.unlink()
        for staged_save in sorted(staged.glob('*.save')):
            output = OUTPUT / staged_save.name
            staged_save.replace(output)
            print(f'Generated {output.relative_to(ROOT)}')


def registered_scenarios():
    """List the capture registry, rejecting anything a batch could not publish safely."""
    listing = subprocess.check_output(
        [*CAPTURE_COMMAND, '--list'],
        cwd=ROOT,
        env=process_environment(),
        text=True,
    )
    names = listing.splitlines()
    if not names:
        raise ValueError('The capture registry is empty')
    for name in names:
        if not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_-]*', name):
            raise ValueError(f'Unsafe scenario name: {name!r}')
    if len(set(names)) != len(names):
        raise ValueError(f'Duplicate scenario names: {", ".join(names)}')
    registered = {FIXTURES / name / f'{name}.json' for name in names}
    orphans = sorted(set(FIXTURES.glob('*/*.json')) - registered)
    if orphans:
        listed = ', '.join(str(path.relative_to(ROOT)) for path in orphans)
        raise ValueError(f'Tracked fixtures without a capture runner: {listed}')
    return sorted(names)


def stage(directory, scenario, check_command):
    staged = directory / scenario / f'{scenario}.json'
    phase = 'capture'
    try:
        subprocess.run(
            [*CAPTURE_COMMAND, scenario, '--output', staged],
            check=True,
            cwd=ROOT,
            env=process_environment(),
        )
        phase = 'validation'
        regenerate(directory, [staged], check_command, check=True)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise ValueError(f'{scenario}: {phase} failed: {error}') from error
    return staged


def replace_file(source, destination):
    destination.parent.mkdir(parents=True, exist_ok=True)
    temp_target = None
    try:
        with tempfile.NamedTemporaryFile(
            mode='wb',
            prefix=f'.{destination.name}.',
            suffix='.tmp',
            dir=destination.parent,
            delete=False,
        ) as handle:
            temp_target = Path(handle.name)
            handle.write(source.read_bytes())
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temp_target, destination)
    finally:
        if temp_target:
            temp_target.unlink(missing_ok=True)


def recapture(scenarios, check_command):
    """Stage and validate every scenario before replacing any tracked fixture."""
    with tempfile.TemporaryDirectory(prefix='plutonian-golden-') as temp:
        staged = [(name, stage(Path(temp), name, check_command)) for name in scenarios]
        replaced = []
        for name, source in staged:
            fixture = FIXTURES / name / f'{name}.json'
            try:
                replace_file(source, fixture)
            except OSError as error:
                already = ', '.join(replaced) or 'none'
                raise ValueError(
                    f'{name}: publication failed: {error}\nFiles already replaced: {already}'
                ) from error
            replaced.append(str(fixture.relative_to(ROOT)))
            print(f'Captured {replaced[-1]}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--check', action='store_true', help='Round-trip in a temporary directory')
    mode.add_argument(
        '--recapture',
        metavar='SCENARIO',
        help='Recapture a scripted headless fixture and round-trip-check it',
    )
    mode.add_argument(
        '--recapture-all',
        action='store_true',
        help='Recapture every registered fixture, publishing only if all of them validate',
    )
    parser.add_argument('--binary', type=Path, help='Use an already built plutonian-save')
    args = parser.parse_args()
    command = (
        [args.binary.resolve()]
        if args.binary
        else [
            'cargo',
            'run',
            '--locked',
            '--quiet',
            '--bin',
            'plutonian-save',
            '--',
        ]
    )
    fixtures = sorted(FIXTURES.glob('*/*.json'))
    try:
        if args.recapture:
            recapture([args.recapture], command)
        elif args.recapture_all:
            recapture(registered_scenarios(), command)
        elif not fixtures:
            raise ValueError(f'No JSON fixtures in {FIXTURES}')
        elif args.check:
            with tempfile.TemporaryDirectory(prefix='plutonian-golden-') as temp:
                regenerate(Path(temp), fixtures, command, check=True)
        else:
            build(fixtures, command)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f'{error}\n')


if __name__ == '__main__':
    main()
