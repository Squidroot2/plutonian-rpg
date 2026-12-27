"""Stage timing snapshots and slow-test reports must tell interrupted runs apart."""

import tempfile
import unittest
from pathlib import Path

import ci_timing


class StageTimingTests(unittest.TestCase):
    def test_begin_completes_the_running_stage(self):
        state = ci_timing.new_state(
            'Build and test', ['Setup', 'Cache restore', 'Test execution'], 1000.0
        )
        ci_timing.begin_stage(state, 'Setup', 1010.0)
        ci_timing.begin_stage(state, 'Cache restore', 1070.0)
        ci_timing.end_stage(state, 'Cache restore', 1100.0, 'completed', 'exact cache hit: true')

        table = ci_timing.render(state, 1100.0, final=True)

        self.assertIn('| Setup | completed | 1m 00s |', table)
        self.assertIn('| Cache restore | completed | 30.0s | exact cache hit: true |', table)
        self.assertIn('| Test execution | not reached | — |', table)
        self.assertIn('Total elapsed: 1m 40s', table)

    def test_finish_ends_the_running_stage_with_the_job_outcome(self):
        cases = [
            ('success', 'completed'),
            ('failure', 'failed'),
            ('cancelled', 'incomplete'),
        ]
        for job_status, stage_status in cases:
            with self.subTest(job_status=job_status):
                state = ci_timing.new_state('Build and test', ['Test execution', 'Clippy'], 0.0)
                ci_timing.begin_stage(state, 'Test execution', 10.0)
                ci_timing.finish_stages(state, 70.0, job_status)

                table = ci_timing.render(state, 70.0, final=True)

                self.assertIn(f'| Test execution | {stage_status} | 1m 00s |', table)
                self.assertIn('| Clippy | not reached | — |', table)

    def test_running_stage_shows_elapsed_time_in_a_snapshot(self):
        state = ci_timing.new_state('Build and test', ['Test execution'], 0.0)
        ci_timing.begin_stage(state, 'Test execution', 100.0)

        table = ci_timing.render(state, 160.0, final=False)

        self.assertIn('Progress snapshot', table)
        self.assertIn('| Test execution | running | ≥ 1m 00s (still running) |', table)

    def test_duration_format(self):
        cases = [
            (0.04, '0.0s'),
            (12.34, '12.3s'),
            (65.0, '1m 05s'),
            (3661.0, '1h 01m'),
        ]
        for seconds, expected in cases:
            with self.subTest(seconds=seconds):
                self.assertEqual(ci_timing.format_duration(seconds), expected)


class SlowTestReportTests(unittest.TestCase):
    def test_slowest_tests_are_sorted_with_totals(self):
        junit = (
            '<?xml version="1.0"?><testsuites><testsuite name="run">'
            '<testcase classname="pkg::bin" name="fast_test" time="0.25"/>'
            '<testcase classname="pkg::bin" name="slow_test" time="12.5"/>'
            '<testcase classname="other" name="mid_test" time="2.0"/>'
            '</testsuite></testsuites>'
        )
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'junit.xml'
            path.write_text(junit, encoding='utf-8')
            report = ci_timing.slow_tests_markdown(path, top=2)

        self.assertIn('3 tests · sum of per-test times 14.8s', report)
        self.assertLess(report.index('slow_test'), report.index('mid_test'))
        self.assertNotIn('fast_test', report)

    def test_missing_report_records_the_stage_as_incomplete(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = ci_timing.slow_tests_markdown(Path(tmp) / 'absent.xml', top=10)

        self.assertIn('Slow-test report unavailable', report)
        self.assertIn('did not finish writing', report)


if __name__ == '__main__':
    unittest.main()
