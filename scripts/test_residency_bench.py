"""The offline grid replay must count residency the way the report claims."""

import unittest
from pathlib import Path

import residency_bench as bench


class ReportTests(unittest.TestCase):
    def test_transfer_table_combines_old_and_new_basin_labels(self):
        run = {
            'folder': Path('capture'),
            'events': [
                {'kind': 'transfer', 'destination': 'Surface', 'load_ms': 400},
                {'kind': 'transfer', 'destination': 'NivalisBasin', 'load_ms': 410},
            ],
        }
        report = bench.transfer_table([run])
        self.assertIn('| capture | Nivalis Basin | 400 | 410 | 410 |', report)
        self.assertEqual(report.count('Nivalis Basin'), 1)


class ReplayTests(unittest.TestCase):
    def test_policies_follow_cell_and_distance_rules(self):
        self.assertEqual(len(bench.neighbourhood(-1.0, 1.0, 128.0)), 9)
        self.assertIn((-2, -1), bench.neighbourhood(-1.0, 1.0, 128.0))
        self.assertEqual(bench.within_distance(64.0, 64.0, 128.0, 0.0), {(0, 0)})
        near = bench.within_distance(120.0, 64.0, 128.0, 16.0)
        self.assertEqual(near, {(0, 0), (1, 0)})

    def test_a_reversal_reloads_and_preload_distance_buys_lead_time(self):
        items = [
            {'kind': 'mesh', 'box': (10.0, 0.0, 20.0, 10.0), 'triangles': 30},
            # Spans both cells, but its centre is in the second one.
            {'kind': 'collider', 'box': (120.0, 0.0, 200.0, 10.0), 'triangles': 10},
        ]
        walk = [*range(100, 160, 2), *range(160, 100, -2), *range(100, 160, 2)]
        positions = [(float(second), float(x), 5.0) for second, x in enumerate(walk)]

        def replay(distance, by_centre):
            content = bench.Content(items, 128.0, by_centre)
            return bench.replay(
                positions,
                content,
                lambda x, z: bench.within_distance(x, z, 128.0, distance),
                128.0,
            )

        tight = replay(0.0, False)
        wide = replay(32.0, False)
        self.assertGreater(tight['reloads'], 0)
        self.assertEqual(tight['lead_min_s'], 0.0)
        self.assertGreater(wide['lead_min_s'], 0.0)
        self.assertEqual(tight['triangle_share_max'], 1.0)
        self.assertLess(replay(0.0, True)['triangle_share_mean'], tight['triangle_share_mean'])

    def test_means_weigh_time_not_frames(self):
        content = bench.Content(
            [{'kind': 'mesh', 'box': (0.0, 0.0, 1.0, 1.0), 'triangles': 4}], 128.0, False
        )
        # Many fast frames beside the item, then one long stay far from it.
        positions = [(index * 0.001, 5.0, 5.0) for index in range(100)]
        positions += [(0.1, 500.0, 5.0), (1.0, 500.0, 5.0)]
        result = bench.replay(
            positions, content, lambda x, z: bench.within_distance(x, z, 128.0, 0.0), 128.0
        )
        self.assertAlmostEqual(result['triangle_share_mean'], 0.1)


if __name__ == '__main__':
    unittest.main()
