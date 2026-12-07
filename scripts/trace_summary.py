#!/usr/bin/env python3
"""Summarize a Bevy `trace-chrome` capture as a text table of span hotspots.

Usage: scripts/trace_summary.py TRACE.json [--top N] [--sort total|mean|max|count]

Bevy's Chrome trace writer emits `B`/`E` event pairs.
Pairs are matched per (pid, tid) with a stack, so nesting is respected.
Spans are grouped by name; durations are inclusive and in milliseconds.
Nested or parallel spans overlap, so totals do not add up to elapsed time.
"""

import argparse
import json
import sys
from collections import defaultdict


def recover_truncated(text, path):
    """Close an interrupted capture after its last complete event object."""
    end = text.rfind("}")
    while end != -1:
        try:
            data = json.loads(text[: end + 1].rstrip(",") + "]")
        except json.JSONDecodeError:
            end = text.rfind("}", 0, end)
            continue
        print("warning: trace was not terminated; capture may be truncated", file=sys.stderr)
        return data
    sys.exit(f"error: {path} has no complete trace events (empty or killed before the first flush)")


def load_events(path):
    with open(path, encoding="utf-8") as handle:
        text = handle.read().strip()
    try:
        data = json.loads(text)
    except json.JSONDecodeError:
        data = recover_truncated(text, path)
    if isinstance(data, dict):
        data = data.get("traceEvents", [])
    return data


def summarize(events):
    stacks = defaultdict(list)
    spans = defaultdict(list)
    unmatched = 0
    for event in sorted(
        (e for e in events if e.get("ph") in ("B", "E")), key=lambda e: e.get("ts", 0)
    ):
        key = (event.get("pid"), event.get("tid"))
        if event["ph"] == "B":
            stacks[key].append(event)
        elif stacks[key]:
            begin = stacks[key].pop()
            spans[begin.get("name", "?")].append(event["ts"] - begin["ts"])
        else:
            unmatched += 1
    unmatched += sum(len(stack) for stack in stacks.values())
    return spans, unmatched


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("trace")
    parser.add_argument("--top", type=int, default=30)
    parser.add_argument("--sort", choices=["total", "mean", "max", "count"], default="total")
    args = parser.parse_args()

    spans, unmatched = summarize(load_events(args.trace))
    rows = [
        (name, len(d), sum(d) / 1000, sum(d) / len(d) / 1000, max(d) / 1000)
        for name, d in spans.items()
    ]
    column = {"count": 1, "total": 2, "mean": 3, "max": 4}[args.sort]
    rows.sort(key=lambda row: row[column], reverse=True)

    print(f"{'count':>8} {'total ms':>12} {'mean ms':>10} {'max ms':>10}  span")
    for name, count, total, mean, peak in rows[: args.top]:
        print(f"{count:>8} {total:>12.2f} {mean:>10.3f} {peak:>10.3f}  {name}")
    print(f"\n{len(rows)} distinct spans, {unmatched} unmatched events")
    print("Totals are inclusive; nested or parallel spans overlap.")
    return 0 if rows else 1


if __name__ == "__main__":
    sys.exit(main())
