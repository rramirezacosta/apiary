#!/usr/bin/env python3
"""Minimally adjust bundled theme colors until the WCAG audit passes.

Only colors that fail the audit are touched: hue and saturation are preserved
and HSL lightness moves just enough to reach the threshold. JSON formatting is
preserved because values are replaced textually.

Usage:
    python3 scripts/fix_theme_contrast.py            # dry run, print changes
    python3 scripts/fix_theme_contrast.py --apply    # rewrite theme files
"""

from __future__ import annotations

import argparse
import colorsys
import glob
import json
import re
import sys

sys.path.insert(0, "scripts")
from theme_contrast import (  # noqa: E402
    Rgba,
    composite,
    contrast,
    parse_hex,
    theme_checks,
)


# Hex colors are quantized to 8 bits, so aim slightly above the audit threshold
# to avoid landing a hair below it after rounding.
MARGIN = 0.05


def to_hsl(color: Rgba) -> tuple[float, float, float]:
    h, l, s = colorsys.rgb_to_hls(color.r, color.g, color.b)
    return h, s, l


def from_hsl(h: float, s: float, l: float, alpha: float) -> Rgba:
    r, g, b = colorsys.hls_to_rgb(h, l, s)
    return Rgba(r, g, b, alpha)


def shifted(color: Rgba, t: float, lighten: bool) -> Rgba:
    h, s, l = to_hsl(color)
    target_l = l + (1.0 - l) * t if lighten else l * (1.0 - t)
    return from_hsl(h, s, target_l, color.a)


def pair(
    candidate: Rgba,
    kind: str,
    other: Rgba | None,
    surface: Rgba | None,
    alpha: float,
) -> tuple[Rgba, Rgba]:
    """Resolve a constraint to (fg, bg) for a candidate color.

    `tint`      candidate is the text; its background is a tint of itself over `surface`.
    `fg`        candidate is the text; `other` is the background.
    `bg`        candidate is the background; `other` is the text.
    """
    if kind == "tint":
        assert surface is not None
        return candidate, composite(Rgba(candidate.r, candidate.g, candidate.b, alpha), surface)
    assert other is not None
    if kind == "fg":
        return candidate, other
    return other, candidate


Constraint = tuple[str, Rgba | None, float, Rgba | None, float]


def meets(candidate: Rgba, constraints: list[Constraint]) -> bool:
    for kind, other, minimum, surface, alpha in constraints:
        fg, bg = pair(candidate, kind, other, surface, alpha)
        if contrast(fg, bg) + 1e-9 < minimum + MARGIN:
            return False
    return True


def search_direction(
    color: Rgba,
    constraints: list[Constraint],
    lighten: bool,
) -> Rgba | None:
    """Smallest lightness move in one direction that satisfies every constraint."""
    low, high = 0.0, 1.0
    best = None
    for _ in range(30):
        mid = (low + high) / 2
        candidate = shifted(color, mid, lighten)
        if meets(candidate, constraints):
            best = candidate
            high = mid
        else:
            low = mid
    return best


def score(color: Rgba, constraints: list[Constraint]) -> float:
    total = 0.0
    for kind, other, minimum, surface, alpha in constraints:
        fg, bg = pair(color, kind, other, surface, alpha)
        total += min(contrast(fg, bg), minimum)
    return total


def minimal_adjustment(color: Rgba, constraints: list[Constraint]) -> Rgba:
    if meets(color, constraints):
        return color
    candidates = [
        candidate
        for lighten in (True, False)
        if (candidate := search_direction(color, constraints, lighten)) is not None
    ]
    if candidates:
        original_l = to_hsl(color)[2]
        return min(candidates, key=lambda c: abs(to_hsl(c)[2] - original_l))
    # Nothing satisfies every constraint: keep the direction with the best result.
    endpoints = [shifted(color, 1.0, lighten) for lighten in (True, False)]
    return max(endpoints, key=lambda c: score(c, constraints))


def hex_of(color: Rgba) -> str:
    channels = [round(c * 255) for c in (color.r, color.g, color.b)]
    return "#" + "".join(f"{max(0, min(255, c)):02x}" for c in channels)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apply", action="store_true", help="rewrite theme files")
    parser.add_argument("--themes", default="themes/*.json")
    args = parser.parse_args()

    changed_files = 0
    changed_values = 0
    for path in sorted(glob.glob(args.themes)):
        with open(path, encoding="utf-8") as handle:
            theme = json.load(handle)
        colors = {name: parse_hex(value) for name, value in theme.get("colors", {}).items()}
        highlight = {
            name: parse_hex(value)
            for name, value in theme.get("highlight", {}).items()
            if isinstance(value, str)
        }
        values = {**colors, **highlight}
        surface = colors.get("background")
        if surface is None:
            continue

        constraints: dict[str, list[Constraint]] = {}
        for check in theme_checks(theme):
            token = check.token
            if token is None:
                continue
            if check.kind == "tint":
                constraints.setdefault(token, []).append(
                    ("tint", None, check.minimum, check.surface, check.alpha)
                )
            elif check.kind == "bg":
                constraints.setdefault(token, []).append(("bg", check.fg, check.minimum, None, 0.0))
            else:
                constraints.setdefault(token, []).append(("fg", check.bg, check.minimum, None, 0.0))

        replacements: dict[str, tuple[str, str]] = {}
        for token, token_constraints in constraints.items():
            original = values[token]
            if original is None:
                continue
            fixed = minimal_adjustment(original, token_constraints)
            if hex_of(fixed) != hex_of(original):
                replacements[token] = (hex_of(original), hex_of(fixed))

        if not replacements:
            continue
        changed_files += 1
        print(f"\n{theme.get('name', path)}  ({path})")
        for token, (old, new) in sorted(replacements.items()):
            changed_values += 1
            print(f"  {token:32s} {old} -> {new}")

        if args.apply:
            source = open(path, encoding="utf-8").read()
            for token, (old, new) in replacements.items():
                source, count = re.subn(
                    rf'("{re.escape(token)}"\s*:\s*)"{re.escape(old)}"',
                    rf'\1"{new}"',
                    source,
                )
                if count != 1:
                    print(f"  ! expected 1 replacement for {token}, got {count}", file=sys.stderr)
            with open(path, "w", encoding="utf-8") as handle:
                handle.write(source)

    print(f"\n{changed_files} themes, {changed_values} colors {'updated' if args.apply else 'to update'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
