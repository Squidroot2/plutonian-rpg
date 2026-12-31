#!/usr/bin/env python3
"""Fail if catalog validation regains a game or engine dependency.

Reads the normal, build and dev dependency graph of each engine-free package on
its own, so features another workspace member enables cannot hide or add edges.
"""

from __future__ import annotations

import json
import subprocess
import sys
from collections.abc import Iterable
from collections.abc import Set as AbstractSet
from pathlib import Path

REPOSITORY = Path(__file__).resolve().parents[2]

# Each checked package, with the only workspace packages its graph may hold.
ALLOWED_WORKSPACE_PACKAGES = {
    'plutonian-content': frozenset({'plutonian-content'}),
    'plutonian-validate': frozenset({'plutonian-content', 'plutonian-validate'}),
}
# Both graphs must show it: a graph without it was not read correctly.
REQUIRED_PACKAGE = 'plutonian-content'

ENGINE_PACKAGES = frozenset(
    {
        'avian3d',
        'avian_rerecast',
        'bevy',
        'bevy_landmass',
        'bevy_rerecast',
        'bevy_rerecast_core',
        'cpal',
        'landmass',
        'landmass_rerecast',
        'rerecast',
        'rodio',
        'wgpu',
        'winit',
    }
)
ENGINE_PREFIXES = ('bevy_', 'wgpu-')


def package_names(tree: str) -> set[str]:
    """The names in `cargo tree --prefix none --format '{p}'` output."""
    # A line reads `name vX.Y.Z`, optionally followed by a source and `(*)`.
    return {line.split()[0] for line in tree.splitlines() if line.strip()}


def violations(package: str, names: AbstractSet[str], workspace: AbstractSet[str]) -> list[str]:
    """What is wrong with `package`'s dependency graph, one message per fault."""
    faults = []
    if REQUIRED_PACKAGE not in names:
        faults.append(f'{package}: graph does not include {REQUIRED_PACKAGE}')
    for name in sorted(names):
        if name in workspace and name not in ALLOWED_WORKSPACE_PACKAGES[package]:
            faults.append(f'{package}: forbidden workspace package {name}')
        elif name in ENGINE_PACKAGES or name.startswith(ENGINE_PREFIXES):
            faults.append(f'{package}: forbidden engine package {name}')
    return faults


def cargo(arguments: Iterable[str]) -> str:
    return subprocess.run(
        ['cargo', *arguments], cwd=REPOSITORY, check=True, stdout=subprocess.PIPE, text=True
    ).stdout


def main() -> int:
    try:
        metadata = json.loads(cargo(['metadata', '--locked', '--no-deps', '--format-version', '1']))
        workspace = {package['name'] for package in metadata['packages']}
        faults = []
        for package in ALLOWED_WORKSPACE_PACKAGES:
            tree = cargo(
                ['tree', '--locked', '-p', package, '-e', 'normal,build,dev']
                + ['--prefix', 'none', '--format', '{p}']
            )
            faults += violations(package, package_names(tree), workspace)
    except subprocess.CalledProcessError as error:
        # Cargo has already printed why.
        print(f'cargo failed with exit code {error.returncode}', file=sys.stderr)
        return 1

    for fault in faults:
        print(fault, file=sys.stderr)
    if faults:
        print('Trace an edge with: cargo tree --locked -p <package> -i <name>', file=sys.stderr)
        return 1
    print(f'Dependency graphs are engine-free: {", ".join(ALLOWED_WORKSPACE_PACKAGES)}')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
