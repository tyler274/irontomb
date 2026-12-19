#!/usr/bin/env python3
"""Summarize bench samples. Missing samples, skips and timeouts are gaps, not passes."""
from __future__ import annotations

import argparse
import json
import math
import sys


def percentile(samples: list[float], pct: float) -> float:
    if not samples:
        raise ValueError('empty suite')
    ordered = sorted(samples)
    if len(ordered) == 1:
        return ordered[0]
    rank = (len(ordered) - 1) * pct
    low = math.floor(rank)
    high = math.ceil(rank)
    if low == high:
        return ordered[low]
    weight = rank - low
    return ordered[low] * (1 - weight) + ordered[high] * weight


REQUIRED_SAMPLES = 3


def summarize(samples: list[float], hits: int, misses: int, first_failure: str | None, target: float) -> dict:
    gap = first_failure
    if not samples:
        gap = gap or 'empty suite'
    elif len(samples) < REQUIRED_SAMPLES:
        gap = gap or 'missing samples'
    if gap:
        return {
            'samples': len(samples),
            'p50': None if not samples else round(percentile(samples, 0.50), 3),
            'p95': None if not samples else round(percentile(samples, 0.95), 3),
            'hit_rate': None,
            'first_failure': gap,
            'target_s': target,
            'median_vs_target': 'gap',
        }
    p50 = percentile(samples, 0.50)
    p95 = percentile(samples, 0.95)
    total = hits + misses
    return {
        'samples': len(samples),
        'p50': round(p50, 3),
        'p95': round(p95, 3),
        'hit_rate': None if total == 0 else round(hits / total, 3),
        'first_failure': None,
        'target_s': target,
        'median_vs_target': 'within' if p50 <= target else 'over',
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', type=float, required=True)
    parser.add_argument('--hits', type=int, default=0)
    parser.add_argument('--misses', type=int, default=0)
    parser.add_argument('--first-failure', default='')
    parser.add_argument('samples', nargs='*', type=float)
    args = parser.parse_args()
    report = summarize(args.samples, args.hits, args.misses, args.first_failure or None, args.target)
    print(json.dumps(report, sort_keys=True))
    if report['samples'] == 0 or report['first_failure']:
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
