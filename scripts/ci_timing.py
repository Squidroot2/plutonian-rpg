#!/usr/bin/env python3
"""Record per-stage CI timings and publish them to the Actions step summary.

Each platform job in `.github/workflows/ci.yml` drives this script:

    python3 scripts/ci_timing.py init --job "Build and test" --stages "Setup|Cache restore|..."
    python3 scripts/ci_timing.py begin "Setup"
    python3 scripts/ci_timing.py end "Setup"
    python3 scripts/ci_timing.py begin "Cache restore"
    ...
    python3 scripts/ci_timing.py finish --status "${{ job.status }}"

`begin` publishes a progress snapshot to `$GITHUB_STEP_SUMMARY` before the
stage's steps run, so a run cancelled or timed out mid-stage still leaves a
summary showing which stage was in progress. `finish` runs with
`if: always()` and publishes the final table; it ends the running stage as
completed, failed, or incomplete to match the job status.

State lives in `$CI_TIMING_STATE` (default `target/ci-timings.json`). The timing
commands are reporting only: they warn on stderr and exit 0 on internal
errors so a reporting bug can never fail an otherwise green job.
"""

import argparse
import json
import os
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any

STATE_ENV = 'CI_TIMING_STATE'
SUMMARY_ENV = 'GITHUB_STEP_SUMMARY'
DEFAULT_STATE_NAME = 'target/ci-timings.json'
STATUS_COMPLETED = 'completed'
STATUS_FAILED = 'failed'
STATUS_RUNNING = 'running'
STATUS_INCOMPLETE = 'incomplete'
STATUS_NOT_REACHED = 'not reached'


def state_path() -> Path:
    return Path(os.environ.get(STATE_ENV, DEFAULT_STATE_NAME))


def format_duration(seconds: float) -> str:
    """Format a duration as `12.3s`, `2m 03s`, or `1h 01m`."""
    if seconds < 60:
        return f'{seconds:.1f}s'
    if seconds < 3600:
        minutes, secs = divmod(int(seconds), 60)
        return f'{minutes}m {secs:02d}s'
    hours, remainder = divmod(int(seconds), 3600)
    return f'{hours}h {remainder // 60:02d}m'


def context_line() -> str:
    """Identify the run from the variables GitHub Actions provides."""
    parts = []
    sha = os.environ.get('GITHUB_SHA', '')
    if sha:
        parts.append(f'commit `{sha[:7]}`')
    ref = os.environ.get('GITHUB_REF_NAME', '')
    if ref:
        parts.append(f'ref `{ref}`')
    run_id = os.environ.get('GITHUB_RUN_ID', '')
    if run_id:
        parts.append(f'run {run_id}')
    runner = os.environ.get('RUNNER_OS', '')
    if runner:
        parts.append(runner)
    return ' · '.join(parts)


def new_state(job: str, stages: list[str], at: float) -> dict[str, Any]:
    return {
        'version': 1,
        'job': job,
        'expected_stages': list(stages),
        'started_at': at,
        'updated_at': at,
        'stages': {},
        'order': [],
    }


def load_state(path: Path) -> dict[str, Any] | None:
    try:
        data = json.loads(path.read_text(encoding='utf-8'))
    except (OSError, json.JSONDecodeError):
        return None
    return data if isinstance(data, dict) else None


def save_state(path: Path, state: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + '.tmp')
    tmp.write_text(json.dumps(state, indent=2) + '\n', encoding='utf-8')
    tmp.replace(path)


def running_stage(state: dict[str, Any]) -> str | None:
    stages: dict[str, Any] = state.get('stages', {})
    for name in state.get('order', []):
        if stages.get(name, {}).get('status') == STATUS_RUNNING:
            return str(name)
    return None


def begin_stage(state: dict[str, Any], name: str, at: float) -> None:
    """Start `name`; a stage already running is completed at `at`.

    Record steps only run after the previous stage's steps succeeded, so
    reaching the next `begin` means the running stage finished.
    """
    previous = running_stage(state)
    if previous is not None and previous != name:
        _end(state, previous, at, STATUS_COMPLETED, None)
    stages: dict[str, Any] = state.setdefault('stages', {})
    order: list[str] = state.setdefault('order', [])
    if name not in order:
        order.append(name)
    stages[name] = {
        'status': STATUS_RUNNING,
        'started_at': at,
        'ended_at': None,
        'detail': '',
    }
    state['updated_at'] = at


def _end(state: dict[str, Any], name: str, at: float, status: str, detail: str | None) -> None:
    stages: dict[str, Any] = state.setdefault('stages', {})
    order: list[str] = state.setdefault('order', [])
    if name not in order:
        order.append(name)
    stage = stages.setdefault(
        name,
        {'status': STATUS_RUNNING, 'started_at': None, 'ended_at': None, 'detail': ''},
    )
    stage['status'] = status
    stage['ended_at'] = at
    if detail is not None:
        stage['detail'] = detail
    state['updated_at'] = at


def end_stage(state: dict[str, Any], name: str, at: float, status: str, detail: str | None) -> None:
    _end(state, name, at, status, detail)


def finish_stages(state: dict[str, Any], at: float, job_status: str) -> None:
    """End the running stage with the outcome matching the job status."""
    running = running_stage(state)
    if running is None:
        state['updated_at'] = at
        return
    if job_status == 'success':
        status = STATUS_COMPLETED
    elif job_status == 'failure':
        status = STATUS_FAILED
    else:
        status = STATUS_INCOMPLETE
    _end(state, running, at, status, None)


def _cell(text: str) -> str:
    return text.replace('|', '\\|')


def render(state: dict[str, Any], at: float, *, final: bool) -> str:
    """Render the stage table as Markdown for the step summary."""
    job = str(state.get('job', 'CI job'))
    lines = [f'### CI stage timings — {job}', '']
    context = context_line()
    if context:
        lines += [context, '']
    if not final:
        lines.append(
            '_Progress snapshot_; the last table published for this job is the'
            ' final record. A stage shown as running here had not finished'
            ' when the snapshot was taken.'
        )
        lines.append('')
    lines.append('| Stage | Status | Duration | Notes |')
    lines.append('| --- | --- | --- | --- |')
    stages: dict[str, Any] = state.get('stages', {})
    expected = [str(name) for name in state.get('expected_stages', [])]
    order = [str(name) for name in state.get('order', [])]
    names = expected or order
    for name in names:
        stage = stages.get(name)
        if stage is None:
            lines.append(f'| {_cell(name)} | {STATUS_NOT_REACHED} | — | |')
            continue
        status = str(stage.get('status', STATUS_RUNNING))
        started = stage.get('started_at')
        ended = stage.get('ended_at')
        if status == STATUS_RUNNING and isinstance(started, (int, float)):
            duration = f'≥ {format_duration(at - float(started))} (still running)'
        elif isinstance(started, (int, float)) and isinstance(ended, (int, float)):
            duration = format_duration(float(ended) - float(started))
        else:
            duration = '—'
        detail = _cell(str(stage.get('detail', '')))
        lines.append(f'| {_cell(name)} | {status} | {duration} | {detail} |')
    started_at = state.get('started_at')
    if isinstance(started_at, (int, float)):
        lines.append('')
        lines.append(f'Total elapsed: {format_duration(at - float(started_at))}')
    return '\n'.join(lines) + '\n'


def publish(text: str) -> None:
    """Append `text` to the step summary file when running in Actions."""
    summary = os.environ.get(SUMMARY_ENV, '')
    if summary:
        with open(summary, 'a', encoding='utf-8') as handle:
            handle.write(text)


def parse_junit(path: Path) -> list[tuple[float, str, str]]:
    """Return (seconds, binary, test) rows from a nextest JUnit report."""
    if not path.is_file():
        raise FileNotFoundError(f'no JUnit report at {path}')
    root = ET.parse(path).getroot()
    rows = []
    for case in root.iter('testcase'):
        try:
            seconds = float(case.get('time', '0'))
        except ValueError:
            seconds = 0.0
        rows.append((seconds, case.get('classname', ''), case.get('name', '')))
    return rows


def slow_tests_markdown(path: Path, top: int) -> str:
    """Render the slowest-tests section; never raise for a missing report."""
    heading = '### Slowest tests (cargo nextest)\n'
    try:
        rows = parse_junit(path)
    except (OSError, ET.ParseError) as error:
        return (
            heading
            + '\nSlow-test report unavailable: '
            + f'{error}. The test stage did not finish writing its report '
            + '(interrupted, cancelled, or never started), so no per-test '
            + 'timings are available for this run.\n'
        )
    if not rows:
        return heading + '\nSlow-test report unavailable: the report contains no test results.\n'
    rows.sort(key=lambda row: row[0], reverse=True)
    total = sum(row[0] for row in rows)
    lines = [
        heading,
        (
            f'{len(rows)} tests · sum of per-test times {format_duration(total)} '
            '(tests run in parallel, so this is not wall-clock time)'
        ),
        '',
        '| Seconds | Test | Binary |',
        '| ---: | --- | --- |',
    ]
    for seconds, binary, test in rows[:top]:
        lines.append(f'| {seconds:.2f} | `{_cell(test)}` | `{_cell(binary)}` |')
    return '\n'.join(lines) + '\n'


def _save_and_publish(state: dict[str, Any], at: float, *, final: bool) -> None:
    save_state(state_path(), state)
    publish(render(state, at, final=final))


def cmd_init(args: argparse.Namespace) -> None:
    at = time.time()
    stages = [name for name in args.stages.split('|') if name]
    state = new_state(args.job, stages, at)
    _save_and_publish(state, at, final=False)
    print(f'ci_timing: initialized report for {args.job}')


def cmd_begin(args: argparse.Namespace) -> None:
    at = time.time()
    state = load_state(state_path()) or new_state('', [], at)
    begin_stage(state, args.stage, at)
    _save_and_publish(state, at, final=False)
    print(f'ci_timing: stage started: {args.stage}')


def cmd_end(args: argparse.Namespace) -> None:
    at = time.time()
    state = load_state(state_path()) or new_state('', [], at)
    end_stage(state, args.stage, at, args.status, args.detail)
    _save_and_publish(state, at, final=False)
    print(f'ci_timing: stage ended: {args.stage} ({args.status})')


def cmd_finish(args: argparse.Namespace) -> None:
    at = time.time()
    state = load_state(state_path())
    if state is None:
        publish('### CI stage timings\n\nTiming state was unavailable at job end.\n')
        print('ci_timing: warning: no timing state found at finish', file=sys.stderr)
        return
    finish_stages(state, at, args.status)
    _save_and_publish(state, at, final=True)
    print('ci_timing: final stage timings published')


def cmd_summary(_args: argparse.Namespace) -> None:
    at = time.time()
    state = load_state(state_path())
    if state is None:
        print('ci_timing: no timing state found', file=sys.stderr)
        return
    print(render(state, at, final=True), end='')


def cmd_slow_tests(args: argparse.Namespace) -> None:
    text = slow_tests_markdown(Path(args.junit), args.top)
    summary = os.environ.get(SUMMARY_ENV, '')
    if summary:
        publish(text)
        print('ci_timing: slowest-tests report published')
    else:
        print(text, end='')


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)

    init = sub.add_parser('init', help='start a new timing report')
    init.add_argument('--job', required=True)
    init.add_argument('--stages', required=True, help='stage names separated by |')
    init.set_defaults(func=cmd_init)

    begin = sub.add_parser('begin', help='start a stage, completing the running one')
    begin.add_argument('stage')
    begin.set_defaults(func=cmd_begin)

    end = sub.add_parser('end', help='end a stage')
    end.add_argument('stage')
    end.add_argument(
        '--status', default=STATUS_COMPLETED, choices=[STATUS_COMPLETED, STATUS_FAILED]
    )
    end.add_argument('--detail', default=None)
    end.set_defaults(func=cmd_end)

    finish = sub.add_parser('finish', help='publish final timings at job end')
    finish.add_argument('--status', default='')
    finish.set_defaults(func=cmd_finish)

    summary = sub.add_parser('summary', help='print the current table')
    summary.set_defaults(func=cmd_summary)

    slow = sub.add_parser('slow-tests', help='report slowest tests from a JUnit file')
    slow.add_argument('junit')
    slow.add_argument('--top', type=int, default=10)
    slow.set_defaults(func=cmd_slow_tests)
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        args.func(args)
    except Exception as error:  # noqa: BLE001 - reporting must never gate the job.
        print(f'ci_timing: warning: {error}', file=sys.stderr)
    return 0


if __name__ == '__main__':
    sys.exit(main())
