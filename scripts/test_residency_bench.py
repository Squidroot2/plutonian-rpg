"""The offline grid replay must count residency the way the report claims."""

import unittest

import residency_bench as bench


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


if __name__ == '__main__':
    unittest.main()
