#!/usr/bin/env python3
"""Run the actor population benchmark and summarize it.

    scripts/population_bench.py run --out DIR
    scripts/population_bench.py report DIR

`run` builds with the profiling profile and runs each workload headless,
once per --repeats to count its work and once to time its fixed ticks,
then in a real window to time its frames. It fails if the counting runs of a
workload disagree or its actors did not act as intended.
`--no-desktop` needs no GPU. `report` turns the results into Markdown tables.
See docs/contributing/profiling.md.
"""

import argparse
import csv
import json
import os
import subprocess
import sys
from pathlib import Path

from residency_bench import ROOT, UNPACED, host_description, percentile, table

PROFILE = 'profiling'
TARGET = ROOT / 'target' / PROFILE
SUFFIX = '.exe' if os.name == 'nt' else ''
HEADLESS = TARGET / f'plutonian-population{SUFFIX}'
GAME = TARGET / f'plutonian-rpg{SUFFIX}'
RUN_TIMEOUT_S = 900
TIMING_QUANTILES = (0.5, 0.95, 0.99)


def build(features, binary):
    """Build `binary` and return the command that did."""
    command = ['cargo', 'build', '--profile', PROFILE, '--locked']
    command += ['--features', features, '--bin', binary]
    subprocess.run(command, cwd=ROOT, check=True)
    return ' '.join(command)


def listed_workloads():
    """The names the game can run; unavailable ones carry their reason."""
    text = subprocess.run(
        [str(HEADLESS), '--list'], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout
    available, unavailable = [], {}
    for line in text.splitlines():
        name, _, note = line.partition(' (unavailable: ')
        if note:
            unavailable[name] = note.removesuffix(')')
        else:
            available.append(name)
    return available, unavailable


def run_process(command, out, environment):
    out.mkdir(parents=True, exist_ok=True)
    print(f'running {out.parent.name} {out.name}', flush=True)
    with open(out / 'game.log', 'w', encoding='utf-8') as log:
        try:
            result = subprocess.run(
                command,
                cwd=ROOT,
                env=environment,
                stdout=log,
                stderr=subprocess.STDOUT,
                timeout=RUN_TIMEOUT_S,
                check=False,
            )
        except subprocess.TimeoutExpired:
            print(f'error: ran over {RUN_TIMEOUT_S} s; see {out}/game.log', file=sys.stderr)
            return False
    if result.returncode != 0:
        print(f'error: exited with {result.returncode}; see {out}/game.log', file=sys.stderr)
    return result.returncode == 0


def read_rows(path):
    with open(path, encoding='utf-8') as handle:
        return list(csv.DictReader(handle))


def work_rows(folder):
    """Per-tick counts, without the frame times that differ between runs."""
    return [
        {key: int(value) for key, value in row.items() if key != 'ms'}
        for row in read_rows(folder / 'frames.csv')
    ]


def run(args):
    out = args.out.resolve()
    if out.exists() and any(out.iterdir()):
        sys.exit(f'error: {out} is not empty')
    headless_build = build('population', 'plutonian-population')
    desktop_build = build('smoke', 'plutonian-rpg') if args.desktop else None
    available, unavailable = listed_workloads()
    names = args.workloads or available
    if unknown := set(names) - set(available):
        sys.exit(f'error: unknown or unavailable workloads: {", ".join(sorted(unknown))}')
    out.mkdir(parents=True, exist_ok=True)
    host = host_description(headless_build)
    if desktop_build:
        host['desktop_build'] = desktop_build
    host['unavailable'] = unavailable
    (out / 'host.json').write_text(json.dumps(host, indent=2), encoding='utf-8')

    environment = os.environ | {'BEVY_ASSET_ROOT': str(ROOT)}
    failed = []
    for name in names:
        headless = [str(HEADLESS), name, '--seed', str(args.seed), '--out']
        counted = []
        for repeat in range(1, args.repeats + 1):
            folder = out / name / f'count-{repeat}'
            if run_process([*headless, str(folder)], folder, environment):
                counted.append(work_rows(folder))
            else:
                failed.append(f'{name} count {repeat}')
        if any(work != counted[0] for work in counted[1:]):
            failed.append(f'{name}: counting runs disagree')
        folder = out / name / 'timing'
        if not run_process([*headless, str(folder), '--timing'], folder, environment):
            failed.append(f'{name} timing')
        if args.desktop:
            folder = out / name / 'desktop'
            desktop = environment | {
                'PLUTONIAN_POPULATION_WORKLOAD': name,
                'PLUTONIAN_POPULATION_SEED': str(args.seed),
                'PLUTONIAN_POPULATION_OUT': str(folder),
            }
            desktop.setdefault(*UNPACED)
            command = [str(GAME), '--smoke-population', '--windowed']
            if not run_process(command, folder, desktop):
                failed.append(f'{name} desktop')
    if failed:
        sys.exit('error: ' + '; '.join(failed))


def load(folder):
    path = folder / 'run.json'
    return json.loads(path.read_text(encoding='utf-8')) if path.exists() else None


def quantiles(path, column='ms'):
    values = sorted(float(row[column]) for row in read_rows(path))
    return [f'{percentile(values, q):.2f}' for q in TIMING_QUANTILES] + [f'{values[-1]:.1f}']


def behavior_table(folders):
    rows = []
    for folder in folders:
        data = load(folder / 'count-1')
        if not data:
            continue
        kinds = data['behavior']
        acted = [
            f'{kind} {seen["actors"]}: {seen["moved"]} moved, {seen["engaged"]} engaged'
            for kind, seen in kinds.items()
        ]
        rows.append(
            (folder.name, '; '.join(acted) or '-', data['hits_on_player'], len(data['failures']))
        )
    return table(('workload', 'actors', 'hits on player', 'failures'), rows)


def work_table(folders):
    rows = []
    counters = []
    for folder in folders:
        if not load(folder / 'count-1'):
            continue
        work = work_rows(folder / 'count-1')
        counters = [key for key in work[0] if key != 'ticks']
        cells = []
        for counter in counters:
            values = [tick[counter] for tick in work]
            cells.append(f'{sum(values) / len(values):.1f} / {max(values)}')
        rows.append((folder.name, *cells))
    headers = ('workload', *(counter.replace('_', ' ') for counter in counters))
    return table(headers, rows)


def timing_table(folders, runner, file):
    rows = [
        (folder.name, *quantiles(folder / runner / file))
        for folder in folders
        if load(folder / runner)
    ]
    return table(('workload', 'p50 ms', 'p95 ms', 'p99 ms', 'max ms'), rows)


def report(out):
    host = json.loads((out / 'host.json').read_text(encoding='utf-8'))
    folders = sorted(
        (path for path in out.iterdir() if path.is_dir()),
        key=lambda path: natural_key(path.name),
    )
    if not folders:
        sys.exit(f'error: no results in {out}')
    sample = load(folders[0] / 'count-1') or {}
    desktop = next(
        (data for folder in folders if (data := load(folder / 'desktop'))), {'desktop': None}
    )['desktop']
    unavailable = host.pop('unavailable', {})
    described = host | {
        key: sample.get(key)
        for key in ('seed', 'fixed_timestep_ms', 'warmup_ticks', 'measure_ticks')
    }
    described |= desktop or {}
    sections = [
        '### Host, build and settings',
        '\n'.join(f'- {key}: {value}' for key, value in described.items()),
    ]
    if unavailable:
        sections += [
            '### Unavailable workloads',
            '\n'.join(f'- `{name}`: {reason}' for name, reason in unavailable.items()),
        ]
    sections += [
        '### What the actors did',
        behavior_table(folders),
        '### Work per fixed tick (mean / max)',
        work_table(folders),
        '### Headless fixed tick times',
        timing_table(folders, 'timing', 'ticks.csv'),
    ]
    if desktop:
        sections += [
            '### Desktop frame times',
            timing_table(folders, 'desktop', 'frames.csv'),
            '### Desktop fixed tick times',
            timing_table(folders, 'desktop', 'ticks.csv'),
        ]
    return '\n\n'.join(sections)


def natural_key(name):
    """Order `mixed-25` before `mixed-100`."""
    stem, _, count = name.rpartition('-')
    return (stem, int(count)) if count.isdigit() else (name, 0)


def main():
    parser = argparse.ArgumentParser(description=(__doc__ or '').splitlines()[0])
    commands = parser.add_subparsers(dest='command', required=True)
    runner = commands.add_parser('run', help='run the workloads')
    runner.add_argument('--out', type=Path, required=True, help='new or empty directory')
    runner.add_argument('--workloads', nargs='+', help='default: every available one')
    runner.add_argument('--seed', type=int, default=1)
    runner.add_argument('--repeats', type=int, default=2, help='counting runs to compare')
    runner.add_argument(
        '--no-desktop', dest='desktop', action='store_false', help='skip the windowed runs'
    )
    reporter = commands.add_parser('report', help='summarize a results directory')
    reporter.add_argument('out', type=Path)
    args = parser.parse_args()
    if args.command == 'run':
        run(args)
    else:
        print(report(args.out))


if __name__ == '__main__':
    main()
