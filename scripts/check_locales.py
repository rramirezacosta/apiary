#!/usr/bin/env python3
"""Audit Apiary UI locale tables for syntax, duplicate keys, placeholders, and coverage.

Usage:
    python3 scripts/check_locales.py            # fail on syntax/duplicate/placeholder issues
    python3 scripts/check_locales.py --strict   # also fail when any locale is missing keys
"""

from __future__ import annotations

import argparse
import glob
import json
import re
import sys
from pathlib import Path

PLACEHOLDER_RE = re.compile(r"\{[^{}]+\}")


def load_unique_pairs(path: Path) -> tuple[dict[str, str], list[str]]:
    duplicates: list[str] = []

    def hook(pairs: list[tuple[str, str]]) -> dict[str, str]:
        result: dict[str, str] = {}
        for key, value in pairs:
            if key in result:
                duplicates.append(key)
            result[key] = value
        return result

    with path.open(encoding="utf-8") as handle:
        data = json.load(handle, object_pairs_hook=hook)
    if not isinstance(data, dict):
        raise ValueError(f"{path}: expected top-level JSON object")
    return data, duplicates


def placeholders(text: str) -> set[str]:
    return set(PLACEHOLDER_RE.findall(text))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--locales",
        default="locales/*.json",
        help="glob of locale JSON files",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="exit non-zero if any locale is missing keys present in other locales",
    )
    args = parser.parse_args()

    paths = [Path(p) for p in sorted(glob.glob(args.locales))]
    if not paths:
        print("No locale files matched", file=sys.stderr)
        return 1

    tables: dict[Path, dict[str, str]] = {}
    errors = 0

    for path in paths:
        try:
            table, duplicates = load_unique_pairs(path)
        except Exception as exc:
            print(f"ERROR {path}: {exc}", file=sys.stderr)
            errors += 1
            continue
        tables[path] = table
        for dup in duplicates:
            print(f"ERROR {path}: duplicate key {dup!r}", file=sys.stderr)
            errors += 1
        for key, value in table.items():
            if not isinstance(value, str):
                print(f"ERROR {path}: non-string value for {key!r}", file=sys.stderr)
                errors += 1
                continue
            expected = placeholders(key)
            actual = placeholders(value)
            if expected != actual:
                print(
                    f"ERROR {path}: placeholder mismatch for {key!r} "
                    f"(expected {sorted(expected)}, got {sorted(actual)})",
                    file=sys.stderr,
                )
                errors += 1

    all_keys = set().union(*(table.keys() for table in tables.values()))
    missing_total = 0
    for path, table in tables.items():
        missing = len(all_keys - set(table.keys()))
        missing_total += missing
        status = "complete" if missing == 0 else f"missing {missing}"
        print(f"  {path.name:14s} {len(table):4d}/{len(all_keys)} keys ({status})")

    if errors:
        print(f"\n{errors} locale error(s) found", file=sys.stderr)
        return 1
    if args.strict and missing_total > 0:
        print(f"\n{missing_total} missing translation(s) across locales", file=sys.stderr)
        return 1
    print(f"\n{len(tables)} locales checked, 0 structural errors")
    return 0


if __name__ == "__main__":
    sys.exit(main())
