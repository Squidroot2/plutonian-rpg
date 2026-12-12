"""Generate or round-trip-check the current-format golden save fixtures."""

import argparse
import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / 'golden-saves'
OUTPUT = ROOT / 'target' / 'golden-saves'


def fixture_data(path):
    if path.parent.name != path.stem:
        raise ValueError(f'{path.name} must be stored in its matching scenario directory')
    try:
        with path.open(encoding='utf-8') as source:
            data = json.load(source)
    except json.JSONDecodeError as error:
        raise ValueError(f'{path} is not valid JSON: {error}') from error
    name = data.get('player_name') if isinstance(data, dict) else None
    if not isinstance(name, str) or not (1 <= len(name) <= 16):
        raise ValueError(f'{path.name} has an invalid player_name')
    if name != name.strip() or not all(char.isalnum() or char == ' ' for char in name):
        raise ValueError(f'{path.name} has an invalid player_name')
    equipment = data.get('equipment') if isinstance(data, dict) else None
    slots = equipment.get('slots') if isinstance(equipment, dict) else None
    main_hand = slots.get('MainHand') if isinstance(slots, dict) else None
    if not isinstance(main_hand, str) or not main_hand:
        raise ValueError(f'{path.name} has no weapon equipped in MainHand')
    return data


def regenerate(directory, fixtures, command, check):
    environment = os.environ.copy()
    environment.setdefault('BEVY_ASSET_ROOT', str(ROOT))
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


def recapture(scenario, check_command):
    environment = os.environ.copy()
    environment.setdefault('BEVY_ASSET_ROOT', str(ROOT))
    fixture = FIXTURES / scenario / f'{scenario}.json'
    with tempfile.TemporaryDirectory(prefix='plutonian-golden-') as temp:
        staged_root = Path(temp)
        staged_json = staged_root / scenario / f'{scenario}.json'
        subprocess.run(
            [
                'cargo',
                'run',
                '--locked',
                '--quiet',
                '--features',
                'headless',
                '--bin',
                'plutonian-golden-capture',
                '--',
                scenario,
                '--output',
                staged_json,
            ],
            check=True,
            cwd=ROOT,
            env=environment,
        )
        regenerate(staged_root, [staged_json], check_command, check=True)
        fixture.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(
            mode='wb',
            prefix=f'.{fixture.name}.',
            suffix='.tmp',
            dir=fixture.parent,
            delete=False,
        ) as handle:
            temp_target = Path(handle.name)
            try:
                handle.write(staged_json.read_bytes())
                handle.flush()
                os.fsync(handle.fileno())
            except BaseException:
                temp_target.unlink(missing_ok=True)
                raise
        os.replace(temp_target, fixture)
        print(f'Captured {fixture.relative_to(ROOT)}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='Round-trip in a temporary directory')
    parser.add_argument(
        '--recapture',
        metavar='SCENARIO',
        help='Recapture a scripted headless fixture and round-trip-check it',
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
            recapture(args.recapture, command)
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
