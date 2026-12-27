#!/usr/bin/env python3
"""Summarize a Bevy `trace-chrome` capture as a text table of span hotspots.

Usage: scripts/trace_summary.py TRACE.json [--top N] [--sort total|mean|max|count]
                                [--skip-frames N] [--frames] [--filter TEXT]

Bevy's Chrome trace writer emits `B`/`E` event pairs.
Pairs are matched per (pid, tid) with a stack, so nesting is respected.
Spans are grouped by name; durations are inclusive and in milliseconds.
Nested or parallel spans overlap, so totals do not add up to elapsed time.

A trace of more than a few hundred megabytes does not fit in memory:
`--stream` totals it while reading, without `--frames` or `--skip-frames`.
"""

import argparse
import json
import sys
from collections import defaultdict


def recover_truncated(text, path):
    """Close an interrupted capture after its last complete event object."""
    end = text.rfind('}')
    while end != -1:
        try:
            data = json.loads(text[: end + 1].rstrip(',') + ']')
        except json.JSONDecodeError:
            end = text.rfind('}', 0, end)
            continue
        print('warning: trace was not terminated; capture may be truncated', file=sys.stderr)
        return data
    sys.exit(f'error: {path} has no complete trace events (empty or killed before the first flush)')


def load_events(path):
    with open(path, encoding='utf-8') as handle:
        text = handle.read().strip()
    try:
        data = json.loads(text)
    except json.JSONDecodeError:
        data = recover_truncated(text, path)
    if isinstance(data, dict):
        data = data.get('traceEvents', [])
    return data


def collect_intervals(events):
    stacks = defaultdict(list)
    intervals = []
    unmatched = 0
    for event in sorted(
        (e for e in events if e.get('ph') in ('B', 'E')), key=lambda e: e.get('ts', 0)
    ):
        key = (event.get('pid'), event.get('tid'))
        if event['ph'] == 'B':
            stacks[key].append(event)
        elif stacks[key]:
            begin = stacks[key].pop()
            intervals.append(
                (begin['ts'], event['ts'], event['ts'] - begin['ts'], begin.get('name', '?'))
            )
        else:
            unmatched += 1
    unmatched += sum(len(stack) for stack in stacks.values())
    return intervals, unmatched


def stream_spans(path, substring):
    """Total each span as it closes, holding only the open ones.

    Bevy writes one event per line and each thread's events in order.
    Returns `{name: [count, total, max]}` in microseconds, and the unmatched count.
    """
    stacks = defaultdict(list)
    spans = defaultdict(lambda: [0, 0.0, 0.0])
    unmatched = 0
    with open(path, encoding='utf-8') as handle:
        for line in handle:
            try:
                event = json.loads(line.strip().rstrip(',]'))
            except json.JSONDecodeError:
                continue
            if not isinstance(event, dict) or event.get('ph') not in ('B', 'E'):
                continue
            stack = stacks[(event.get('pid'), event.get('tid'))]
            if event['ph'] == 'B':
                stack.append((event.get('name', '?'), event['ts']))
            elif stack:
                name, begin = stack.pop()
                if substring in name:
                    totals = spans[name]
                    totals[0] += 1
                    totals[1] += event['ts'] - begin
                    totals[2] = max(totals[2], event['ts'] - begin)
            else:
                unmatched += 1
    return spans, unmatched + sum(len(stack) for stack in stacks.values())


def percentile(sorted_values, fraction):
    if not sorted_values:
        return 0.0
    index = min(len(sorted_values) - 1, int(len(sorted_values) * fraction))
    return sorted_values[index]


def print_frame_summary(intervals, skip_frames):
    updates = sorted((iv for iv in intervals if iv[3] == 'update: '), key=lambda iv: iv[0])
    if skip_frames:
        updates = updates[skip_frames:]
    if not updates:
        print('No `update: ` frame spans found after skipping.', file=sys.stderr)
        return
    durs = sorted(iv[2] / 1000.0 for iv in updates)
    wall_s = (updates[-1][1] - updates[0][0]) / 1e6
    fps = len(updates) / wall_s if wall_s > 0 else 0.0
    mean_ms = sum(durs) / len(durs)
    print(
        f'Frames ({len(updates)}): wall={wall_s:.3f}s, mean_fps={fps:.1f}, '
        f'mean={mean_ms:.3f}ms, min={durs[0]:.3f}ms, p50={percentile(durs, 0.50):.3f}ms, '
        f'p95={percentile(durs, 0.95):.3f}ms, p99={percentile(durs, 0.99):.3f}ms, max={durs[-1]:.3f}ms'
    )
    key_prefixes = [
        ('Main', 'schedule: name=Main'),
        ('RunFixedMainLoop', 'schedule: name=RunFixedMainLoop'),
        ('FixedMain', 'schedule: name=FixedMain'),
        ('Update', 'schedule: name=Update'),
        ('PostUpdate', 'schedule: name=PostUpdate'),
        ('RenderExtractApp', 'sub app: name=RenderExtractApp'),
        ('RenderApp', 'sub app: name=RenderApp'),
        ('RenderGraph', 'schedule: name=RenderGraph'),
        (
            'submit_cmd_bufs',
            'system: name="bevy_core_pipeline::schedule::submit_pending_command_buffers"',
        ),
    ]
    start_ts = updates[0][0]
    active = [iv for iv in intervals if iv[0] >= start_ts]
    print('Per-frame averages:')
    for label, exact in key_prefixes:
        vals = [iv[2] / 1000.0 for iv in active if iv[3] == exact]
        if vals:
            print(
                f'  {label:<18} {sum(vals) / len(updates):>7.3f} ms/frame (n={len(vals)}, max={max(vals):.3f}ms)'
            )
    qs = [iv[2] / 1000.0 for iv in active if iv[3].startswith('queue_submit')]
    if qs:
        print(
            f'  {"queue_submit":<18} {sum(qs) / len(updates):>7.3f} ms/frame (n={len(qs)}, max={max(qs):.3f}ms)'
        )
    print()


def summarize(intervals, skip_frames, substring):
    start_ts = None
    if skip_frames > 0:
        updates = sorted((iv for iv in intervals if iv[3] == 'update: '), key=lambda iv: iv[0])
        if skip_frames < len(updates):
            start_ts = updates[skip_frames][0]
        else:
            start_ts = float('inf')
    spans = defaultdict(list)
    for begin_ts, _, dur, name in intervals:
        if start_ts is not None and begin_ts < start_ts:
            continue
        if substring and substring not in name:
            continue
        spans[name].append(dur)
    return spans


def main():
    parser = argparse.ArgumentParser(description=(__doc__ or '').splitlines()[0])
    parser.add_argument('trace')
    parser.add_argument('--top', type=int, default=30)
    parser.add_argument('--sort', choices=['total', 'mean', 'max', 'count'], default='total')
    parser.add_argument('--skip-frames', type=int, default=0)
    parser.add_argument('--frames', action='store_true')
    parser.add_argument('--filter', default='')
    parser.add_argument('--stream', action='store_true')
    args = parser.parse_args()

    if args.stream:
        if args.frames or args.skip_frames:
            parser.error('--stream supports neither --frames nor --skip-frames')
        totals, unmatched = stream_spans(args.trace, args.filter)
    else:
        intervals, unmatched = collect_intervals(load_events(args.trace))
        if args.frames:
            print_frame_summary(intervals, args.skip_frames)
        spans = summarize(intervals, args.skip_frames, args.filter)
        totals = {name: (len(d), sum(d), max(d)) for name, d in spans.items()}
    rows = [
        (name, count, total / 1000, total / count / 1000, peak / 1000)
        for name, (count, total, peak) in totals.items()
    ]
    column = {'count': 1, 'total': 2, 'mean': 3, 'max': 4}[args.sort]
    rows.sort(key=lambda row: row[column], reverse=True)

    print(f'{"count":>8} {"total ms":>12} {"mean ms":>10} {"max ms":>10}  span')
    for name, count, total, mean, peak in rows[: args.top]:
        print(f'{count:>8} {total:>12.2f} {mean:>10.3f} {peak:>10.3f}  {name}')
    print(f'\n{len(rows)} distinct spans, {unmatched} unmatched events')
    print('Totals are inclusive; nested or parallel spans overlap.')
    return 0 if rows else 1


if __name__ == '__main__':
    sys.exit(main())
