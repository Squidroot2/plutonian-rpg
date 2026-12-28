#!/usr/bin/env python3
"""Run the world loading, memory and residency benchmark and summarize it.

    scripts/residency_bench.py run --out DIR
    scripts/residency_bench.py report DIR

`run` needs a desktop with a GPU. It builds the release game, then drives
`--smoke-residency` through cold starts, warm starts and full workloads.
`report` turns the results into Markdown tables, including an offline replay
of the recorded positions against candidate residency grids.
The replay changes nothing in the game. See docs/contributing/profiling.md.
"""

import argparse
import csv
import json
import math
import os
import platform
import statistics
import subprocess
import sys
import threading
import time
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / 'golden-saves/after-inn-cellar/after-inn-cellar.json'
BINARY = ROOT / 'target/release' / ('plutonian-rpg.exe' if os.name == 'nt' else 'plutonian-rpg')
CELL_WIDTHS_M = (128.0, 256.0)
PRELOAD_DISTANCES_M = (0.0, 64.0, 128.0, 256.0)
# A cell loaded again this soon after eviction was thrown away too early.
RELOAD_WINDOW_S = 60.0
STALL_MS = (33.3, 100.0)
RUN_TIMEOUT_S = 1800
# Some Wayland compositors pace frames to the display even with VSync off,
# and only for some runs. Mesa's headless swapchain keeps them uncapped.
UNPACED = ('MESA_VK_WSI_HEADLESS_SWAPCHAIN', '1')


def percentile(ordered, fraction):
    """Nearest rank below, matching the game's smoke statistics."""
    if not ordered:
        return 0.0
    return ordered[min(int(len(ordered) * fraction), len(ordered) - 1)]


def cell_of(x, z, width):
    return (math.floor(x / width), math.floor(z / width))


def cells_covering(box, width):
    """Every cell an axis-aligned (min_x, min_z, max_x, max_z) box touches."""
    low_x, low_z = cell_of(box[0], box[1], width)
    high_x, high_z = cell_of(box[2], box[3], width)
    return {(x, z) for x in range(low_x, high_x + 1) for z in range(low_z, high_z + 1)}


def neighbourhood(x, z, width):
    """The 3 x 3 block of cells around the traveler."""
    cx, cz = cell_of(x, z, width)
    return frozenset((cx + dx, cz + dz) for dx in (-1, 0, 1) for dz in (-1, 0, 1))


def within_distance(x, z, width, distance):
    """Every cell whose square is no further than `distance` from the traveler."""
    resident = set()
    for cell in cells_covering((x - distance, z - distance, x + distance, z + distance), width):
        near_x = min(max(x, cell[0] * width), (cell[0] + 1) * width)
        near_z = min(max(z, cell[1] * width), (cell[1] + 1) * width)
        if math.hypot(x - near_x, z - near_z) <= distance:
            resident.add(cell)
    resident.add(cell_of(x, z, width))
    return frozenset(resident)


class Content:
    """Nivalis Basin items indexed by the cells that would have to hold them.

    `by_centre` assigns each item to the one cell containing its centre,
    as authored ownership would; otherwise every cell it overlaps needs it,
    as it would if large merged meshes are not split.
    """

    def __init__(self, items, width, by_centre):
        self.triangles = [item['triangles'] for item in items]
        self.collider = [item['kind'] == 'collider' for item in items]
        self.cells = defaultdict(set)
        for index, item in enumerate(items):
            box = item['box']
            if by_centre:
                cells = {cell_of((box[0] + box[2]) / 2, (box[1] + box[3]) / 2, width)}
            else:
                cells = cells_covering(box, width)
            for cell in cells:
                self.cells[cell].add(index)
        self.total_triangles = sum(self.triangles)
        self.total_colliders = sum(self.collider)

    def resident(self, cells):
        held = set()
        for cell in cells:
            held |= self.cells.get(cell, set())
        return (
            sum(self.triangles[index] for index in held),
            sum(self.collider[index] for index in held),
        )


def replay(positions, content, policy, width):
    """Follow `positions` of (seconds, x, z) under a residency `policy`.

    Loading is instantaneous here, so `lead` is the time between a cell being
    requested and the traveler entering it: the budget a real load would have.
    """
    loaded_at = {}
    evicted_at = {}
    previous = None
    current = None
    loads = reloads = 0
    leads = []
    weights = []
    counts = []
    shares = []
    cache = {}
    start = positions[0][0] if positions else 0.0
    # Positions are recorded once a frame, so weigh each by the time it lasted.
    ends = [position[0] for position in positions[1:]]
    ends += [position[0] for position in positions[-1:]]
    for (seconds, x, z), end in zip(positions, ends):
        cells = policy(x, z)
        if cells != previous:
            old = previous or frozenset()
            for cell in cells - old:
                loaded_at[cell] = seconds
                if previous is not None:
                    loads += 1
                    if seconds - evicted_at.get(cell, -math.inf) <= RELOAD_WINDOW_S:
                        reloads += 1
            for cell in old - cells:
                evicted_at[cell] = seconds
            previous = cells
        here = cell_of(x, z, width)
        # Cells resident from the start had no load to race.
        if current is not None and here != current and loaded_at.get(here, start) > start:
            leads.append(seconds - loaded_at[here])
        current = here
        if cells not in cache:
            cache[cells] = content.resident(cells)
        weights.append(end - seconds)
        counts.append(len(cells))
        shares.append(cache[cells])
    total = sum(weights)

    def mean(values):
        return math.sumprod(values, weights) / total if total else 0.0

    triangles = [share[0] for share in shares]
    colliders = [share[1] for share in shares]
    return {
        'cells_mean': mean(counts),
        'triangles_mean': mean(triangles),
        'triangles_max': max(triangles, default=0),
        'triangle_share_mean': mean(triangles) / max(content.total_triangles, 1),
        'triangle_share_max': max(triangles, default=0) / max(content.total_triangles, 1),
        'collider_share_mean': mean(colliders) / max(content.total_colliders, 1),
        'loads': loads,
        'reloads': reloads,
        'lead_min_s': min(leads, default=None),
    }


def policies(width):
    yield '3 x 3', lambda x, z: neighbourhood(x, z, width)
    for distance in PRELOAD_DISTANCES_M:
        yield (
            f'within {distance:.0f} m',
            lambda x, z, distance=distance: within_distance(x, z, width, distance),
        )


def read_content(path):
    with open(path, encoding='utf-8') as handle:
        return [
            {
                'kind': row['kind'],
                'box': tuple(float(row[key]) for key in ('min_x', 'min_z', 'max_x', 'max_z')),
                'triangles': int(row['triangles']),
            }
            for row in csv.DictReader(handle)
        ]


def read_positions(path):
    with open(path, encoding='utf-8') as handle:
        return [
            (float(row['seconds']), float(row['x']), float(row['z']))
            for row in csv.DictReader(handle)
        ]


def table(headers, rows):
    lines = ['| ' + ' | '.join(headers) + ' |', '|' + ' --- |' * len(headers)]
    lines += ['| ' + ' | '.join(str(cell) for cell in row) + ' |' for row in rows]
    return '\n'.join(lines)


def mib(kib):
    return '-' if kib is None else f'{kib / 1024:.0f}'


def evict_page_cache(paths):
    """Ask the kernel to drop cached file data, so the next read hits the disk."""
    if not hasattr(os, 'posix_fadvise'):
        return False
    for path in paths:
        with open(path, 'rb') as handle:
            os.posix_fadvise(handle.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
    return True


def game_files():
    for folder in ('assets', 'data'):
        yield from (path for path in (ROOT / folder).rglob('*') if path.is_file())
    yield BINARY


def host_description(build='cargo build --release --locked --features smoke'):
    def read(path, key):
        try:
            text = Path(path).read_text(encoding='utf-8')
        except OSError:
            return None
        for line in text.splitlines():
            if line.startswith(key):
                return line.split(':', 1)[1].strip()
        return None

    commit = subprocess.run(
        ['git', 'describe', '--always', '--dirty'],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    ).stdout.strip()
    return {
        'cpu': read('/proc/cpuinfo', 'model name') or platform.processor(),
        'memory': read('/proc/meminfo', 'MemTotal'),
        'os': platform.platform(),
        'commit': commit,
        'build': build,
        UNPACED[0]: os.environ.get(*UNPACED),
    }


def run_game(out, environment):
    """Run once, returning the seconds from launch to the first playable frame."""
    out.mkdir(parents=True, exist_ok=True)
    started = time.monotonic()
    playable = None
    with (
        open(out / 'game.log', 'w', encoding='utf-8') as log,
        subprocess.Popen(
            [str(BINARY), '--smoke-residency', '--windowed'],
            cwd=ROOT,
            env=environment,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors='replace',
        ) as game,
    ):
        watchdog = threading.Timer(RUN_TIMEOUT_S, game.kill)
        watchdog.start()
        assert game.stdout is not None
        for line in game.stdout:
            if playable is None and '"phase":"new_game_load"' in line:
                playable = time.monotonic() - started
            log.write(line)
        watchdog.cancel()
    if game.returncode != 0:
        print(f'warning: {out.name} exited with {game.returncode}; see game.log', file=sys.stderr)
    return {'exit': game.returncode, 'launch_to_playable_s': playable}


def run_one(out, copies, scenario, cache, state, rounds, shipped_nav=None):
    """One process. `cache` holds what a warm start may reuse."""
    environment = os.environ | {
        'BEVY_ASSET_ROOT': str(ROOT),
        'PLUTONIAN_RESIDENCY_OUT': str(out),
        'PLUTONIAN_RESIDENCY_SCENARIO': scenario,
        'PLUTONIAN_RESIDENCY_COPIES': str(copies),
        'PLUTONIAN_RESIDENCY_ROUNDS': str(rounds),
        'PLUTONIAN_RESIDENCY_SAVE': str(FIXTURE),
        'PLUTONIAN_RESIDENCY_NAV_CACHE': str(cache / 'navigation'),
        'MESA_SHADER_CACHE_DIR': str(cache / 'shaders'),
    }
    paths = list(game_files())
    if shipped_nav is not None:
        resolved = shipped_nav.resolve()
        environment['PLUTONIAN_RESIDENCY_SHIPPED_NAV'] = str(resolved)
        paths.extend(path for path in resolved.rglob('*') if path.is_file())
    environment.setdefault(*UNPACED)
    evicted = evict_page_cache(paths) if state == 'cold' else False
    print(f'running {out.name}', flush=True)
    result = run_game(out, environment)
    result |= {
        'copies': copies,
        'scenario': scenario,
        'cache': state,
        'shipped_nav': shipped_nav is not None,
        'page_cache_evicted': evicted,
        'navigation_cache_bytes': sum(
            path.stat().st_size for path in (cache / 'navigation').rglob('*') if path.is_file()
        ),
    }
    (out / 'result.json').write_text(json.dumps(result, indent=2), encoding='utf-8')


def run(args):
    out = args.out.resolve()
    if out.exists() and any(out.iterdir()):
        sys.exit(f'error: {out} is not empty; a reused directory would fake a cold start')
    subprocess.run(
        [
            'cargo',
            'build',
            '--release',
            '--locked',
            '--features',
            'smoke',
            '--bin',
            'plutonian-rpg',
        ],
        cwd=ROOT,
        check=True,
    )
    out.mkdir(parents=True, exist_ok=True)
    (out / 'host.json').write_text(json.dumps(host_description(), indent=2), encoding='utf-8')
    for copies in args.copies:
        for repeat in range(1, args.repeats + 1):
            cache = out / f'cache-{copies}-{repeat}'
            for state in ('cold', 'warm'):
                name = f'x{copies}-startup-{state}-{repeat}'
                run_one(out / name, copies, 'startup', cache, state, args.rounds, args.shipped_nav)
        for repeat in range(1, args.full_repeats + 1):
            name = f'x{copies}-full-warm-{repeat}'
            cache = out / f'cache-{copies}-1'
            run_one(out / name, copies, 'full', cache, 'warm', args.rounds, args.shipped_nav)
    if args.soak_rounds:
        copies = args.copies[0]
        cache = out / f'cache-{copies}-1'
        run_one(
            out / f'x{copies}-soak',
            copies,
            'trips',
            cache,
            'warm',
            args.soak_rounds,
            args.shipped_nav,
        )


def load_runs(out):
    runs = []
    for result in sorted(out.glob('*/result.json')):
        folder = result.parent
        data = json.loads(result.read_text(encoding='utf-8'))
        measured = folder / 'run.json'
        if data['exit'] == 0 and measured.exists():
            data |= json.loads(measured.read_text(encoding='utf-8'))
            data['folder'] = folder
            runs.append(data)
    return runs


def events(run_data, kind):
    return [event for event in run_data['events'] if event['kind'] == kind]


def load_ms(run_data, phase):
    values = [event['load_ms'] for event in events(run_data, 'load') if event['phase'] == phase]
    return f'{values[0]:.0f}' if values else '-'


def startup_table(runs):
    grouped = defaultdict(list)
    for data in runs:
        grouped[(data['copies'], data['cache'], data['scenario'])].append(data)
    rows = []
    for (copies, cache, scenario), group in sorted(grouped.items()):
        launch = [data['launch_to_playable_s'] for data in group]
        rows.append(
            (
                copies,
                cache,
                scenario,
                ', '.join(f'{value:.2f}' for value in launch),
                ', '.join(load_ms(data, 'new_game_load') for data in group),
                ', '.join(load_ms(data, 'checkpoint_load') for data in group),
                f'{group[0]["navigation_cache_bytes"] / 1e6:.1f}',
            )
        )
    headers = (
        'copies',
        'cache',
        'scenario',
        'launch to playable (s)',
        'new game load (ms)',
        'checkpoint load (ms)',
        'navigation on disk (MB)',
    )
    return table(headers, rows)


def frame_group(phase):
    if phase.startswith('travel_'):
        return 'area transfers'
    if phase in ('new_game', 'checkpoint', 'after_travel', 'after_tour', 'final'):
        return 'standing still'
    return phase


def frame_table(runs):
    rows = []
    for data in runs:
        if data['scenario'] != 'full':
            continue
        groups = defaultdict(list)
        with open(data['folder'] / 'frames.csv', encoding='utf-8') as handle:
            for row in csv.DictReader(handle):
                groups[frame_group(row['phase'])].append(float(row['ms']))
        for group, values in groups.items():
            values.sort()
            rows.append(
                (
                    data['folder'].name,
                    group,
                    len(values),
                    *(f'{percentile(values, q):.2f}' for q in (0.5, 0.95, 0.99)),
                    f'{values[-1]:.0f}',
                    *(sum(value > limit for value in values) for limit in STALL_MS),
                )
            )
    headers = ('run', 'phase', 'frames', 'p50 ms', 'p95 ms', 'p99 ms', 'worst ms')
    headers += tuple(f'> {limit:.0f} ms' for limit in STALL_MS)
    return table(headers, rows)


def destination_label(destination):
    # Older captures used the original Area name.
    return 'Nivalis Basin' if destination in ('NivalisBasin', 'Surface') else destination


def transfer_table(runs):
    rows = []
    for data in runs:
        times = defaultdict(list)
        for event in events(data, 'transfer'):
            times[destination_label(event['destination'])].append(event['load_ms'])
        for destination, values in times.items():
            revisits = values[1:]
            rows.append(
                (
                    data['folder'].name,
                    destination,
                    f'{values[0]:.0f}',
                    f'{statistics.median(revisits):.0f}' if revisits else '-',
                    f'{max(revisits):.0f}' if revisits else '-',
                )
            )
    headers = ('run', 'destination', 'first visit ms', 'revisit median ms', 'revisit max ms')
    return table(headers, rows)


def settled_points(data):
    """Settled samples worth comparing: the fixed stops and the end of each round."""
    points = []
    transfers = events(data, 'transfer')
    settled = [sample for sample in data['samples'] if sample['settled']]
    travelled = 0
    for sample in settled:
        label = sample['settled']
        if label != 'after_travel':
            points.append((label, sample))
            continue
        travelled += 1
        transfer = transfers[travelled - 1]
        rounds = {event['round'] for event in transfers[travelled:]}
        is_basin = destination_label(transfer['destination']) == 'Nivalis Basin'
        if is_basin and transfer['round'] not in rounds:
            points.append((f'round {transfer["round"]} in Nivalis Basin', sample))
    return points


def memory_table(runs):
    rows = []
    for data in runs:
        if data['scenario'] == 'startup':
            continue
        for label, sample in settled_points(data):
            process = sample['process']
            rows.append(
                (
                    data['folder'].name,
                    label,
                    mib(process['rss_kb']),
                    mib(process['peak_rss_kb']),
                    mib(process['swap_kb']),
                    mib(sample['gpu']['vram_kb']),
                    mib(sample['gpu']['gtt_kb']),
                    sample['entities'],
                    sample['mesh_entities'],
                    sample['colliders'],
                    sample['mesh_assets'],
                    sample['image_assets'],
                    sample['gltf_assets'],
                    f'{sample["navigation"]["areas"]} / {sample["navigation"]["polygons"]}',
                )
            )
    headers = (
        'run',
        'point',
        'RSS MiB',
        'peak RSS MiB',
        'swap MiB',
        'VRAM MiB',
        'GTT MiB',
        'entities',
        'mesh entities',
        'colliders',
        'mesh assets',
        'image assets',
        'glTF assets',
        'nav areas / polygons',
    )
    return table(headers, rows)


def peak_mib(samples, group, key):
    values = (sample[group][key] for sample in samples)
    return mib(max((value for value in values if value is not None), default=None))


def peak_table(runs):
    rows = [
        (
            data['folder'].name,
            'x'.join(str(side) for side in data['meta']['resolution']),
            peak_mib(data['samples'], 'process', 'peak_rss_kb'),
            peak_mib(data['samples'], 'process', 'swap_kb'),
            peak_mib(data['samples'], 'gpu', 'vram_kb'),
            peak_mib(data['samples'], 'gpu', 'gtt_kb'),
        )
        for data in runs
    ]
    headers = ('run', 'window', 'peak RSS MiB', 'peak swap MiB', 'peak VRAM MiB', 'peak GTT MiB')
    return table(headers, rows)


def replay_tables(runs):
    sections = []
    seen = set()
    for data in runs:
        if data['scenario'] != 'full' or data['copies'] in seen:
            continue
        seen.add(data['copies'])
        items = read_content(data['folder'] / 'content.csv')
        positions = read_positions(data['folder'] / 'positions.csv')
        rows = []
        for width in CELL_WIDTHS_M:
            for by_centre in (False, True):
                content = Content(items, width, by_centre)
                for name, policy in policies(width):
                    result = replay(positions, content, policy, width)
                    lead = result['lead_min_s']
                    rows.append(
                        (
                            f'{width:.0f}',
                            'centre' if by_centre else 'overlap',
                            name,
                            f'{result["cells_mean"]:.1f}',
                            f'{result["triangles_mean"] / 1e6:.2f}',
                            f'{result["triangle_share_mean"]:.0%}',
                            f'{result["triangle_share_max"]:.0%}',
                            f'{result["collider_share_mean"]:.0%}',
                            result['loads'],
                            result['reloads'],
                            '-' if lead is None else f'{lead:.1f}',
                        )
                    )
        total = Content(items, CELL_WIDTHS_M[0], False)
        headers = (
            'cell m',
            'assignment',
            'policy',
            'mean cells',
            'mean M triangles',
            'mean share',
            'max share',
            'mean collider share',
            'loads',
            'reloads',
            'min lead s',
        )
        sections.append(
            f'#### {data["copies"]} extra copies '
            f'({total.total_triangles / 1e6:.2f} M drawn and collision triangles, '
            f'{total.total_colliders} colliders)\n\n{table(headers, rows)}'
        )
    return '\n\n'.join(sections)


def report(out):
    runs = load_runs(out)
    if not runs:
        sys.exit(f'error: no successful runs in {out}')
    host = json.loads((out / 'host.json').read_text(encoding='utf-8'))
    meta = runs[0]['meta']
    described = [f'- {key}: {value}' for key, value in (host | meta).items()]
    described.remove(f'- surface_copies: {meta["surface_copies"]}')
    described.remove(f'- resolution: {meta["resolution"]}')
    return '\n\n'.join(
        (
            '### Host and build',
            '\n'.join(described),
            '### Time to play',
            startup_table(runs),
            '### Frame times',
            frame_table(runs),
            '### Area transfers',
            transfer_table(runs),
            '### Peak memory',
            peak_table(runs),
            '### Settled memory and residency',
            memory_table(runs),
            '### Grid replay (estimates)',
            replay_tables(runs),
        )
    )


def main():
    parser = argparse.ArgumentParser(description=(__doc__ or '').splitlines()[0])
    commands = parser.add_subparsers(dest='command', required=True)
    runner = commands.add_parser('run', help='benchmark on this desktop')
    runner.add_argument('--out', type=Path, required=True, help='new or empty directory')
    runner.add_argument('--copies', type=int, nargs='+', default=[0, 3])
    runner.add_argument('--repeats', type=int, default=3, help='cold/warm start pairs')
    runner.add_argument('--full-repeats', type=int, default=2)
    runner.add_argument('--rounds', type=int, default=4, help='round trips per interior')
    runner.add_argument(
        '--soak-rounds', type=int, default=16, help='round trips in one long run; 0 to skip'
    )
    runner.add_argument(
        '--shipped-nav', type=Path, help='directory of prebuilt shipped .nav files to use'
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
