#!/usr/bin/env python3
"""Tests for the engine-free dependency graph check."""

from __future__ import annotations

import unittest

from check_dependency_graph import package_names, violations

WORKSPACE = {'plutonian-content', 'plutonian-game', 'plutonian-rpg', 'plutonian-validate'}
ALLOWED_TREE = """\
plutonian-validate v0.1.0 (/repo/crates/plutonian-validate)
clap_derive v4.6.9 (proc-macro)
plutonian-content v0.1.0 (/repo/crates/plutonian-content)
glam v0.33.12

plutonian-content v0.1.0 (/repo/crates/plutonian-content) (*)
"""


def faults(*lines: str) -> list[str]:
    tree = ALLOWED_TREE + ''.join(f'{line}\n' for line in lines)
    return violations('plutonian-validate', package_names(tree), WORKSPACE)


class DependencyGraphTest(unittest.TestCase):
    def test_allowed_graph_passes(self) -> None:
        self.assertEqual(faults(), [])

    def test_workspace_and_engine_packages_are_rejected(self) -> None:
        for name in (
            'plutonian-game',
            'plutonian-rpg',
            'bevy',
            'bevy_ecs',
            'avian3d',
            'wgpu',
            'wgpu-types',
            'winit',
            'rodio',
            'cpal',
            'bevy_landmass',
            'landmass_rerecast',
            'avian_rerecast',
        ):
            with self.subTest(name):
                [fault] = faults(f'{name} v1.0.0 (*)')
                self.assertTrue(fault.endswith(f' {name}'), fault)

    def test_names_are_matched_whole(self) -> None:
        self.assertEqual(faults('bevyish v1.0.0', 'winit-free v1.0.0'), [])

    def test_content_may_not_depend_on_the_validator(self) -> None:
        names = package_names(ALLOWED_TREE)
        self.assertEqual(
            violations('plutonian-content', names, WORKSPACE),
            ['plutonian-content: forbidden workspace package plutonian-validate'],
        )

    def test_graph_without_content_is_rejected(self) -> None:
        self.assertEqual(
            violations('plutonian-validate', {'plutonian-validate'}, WORKSPACE),
            ['plutonian-validate: graph does not include plutonian-content'],
        )


if __name__ == '__main__':
    unittest.main()
