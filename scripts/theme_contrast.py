#!/usr/bin/env python3
"""WCAG contrast audit for the bundled Apiary themes.

Checks the color pairs the UI actually composes: body text on surfaces,
badge text on its tinted fill, buttons, tabs, sidebar and syntax colors.

Usage:
    python3 scripts/theme_contrast.py            # report, exit 1 on failures
    python3 scripts/theme_contrast.py --warn-only
"""

from __future__ import annotations

import argparse
import glob
import json
import sys
from dataclasses import dataclass

# AA for normal text is 4.5; large/bold text and UI components need 3.0.
AA_TEXT = 4.5
AA_LARGE = 3.0
# Tinted badge fills: the badge label is small bold text, so hold it to AA text.
BADGE_FILL = 0.15


@dataclass(frozen=True)
class Rgba:
    r: float
    g: float
    b: float
    a: float = 1.0


def parse_hex(value: str) -> Rgba | None:
    if not value:
        return None
    hex_value = value.lstrip("#")
    if len(hex_value) not in (6, 8):
        return None
    try:
        channels = [int(hex_value[i : i + 2], 16) / 255.0 for i in range(0, len(hex_value), 2)]
    except ValueError:
        return None
    if len(channels) == 3:
        return Rgba(*channels)
    return Rgba(*channels)


def composite(fg: Rgba, bg: Rgba) -> Rgba:
    a = fg.a + bg.a * (1 - fg.a)
    if a == 0:
        return Rgba(0, 0, 0, 0)
    return Rgba(
        (fg.r * fg.a + bg.r * bg.a * (1 - fg.a)) / a,
        (fg.g * fg.a + bg.g * bg.a * (1 - fg.a)) / a,
        (fg.b * fg.a + bg.b * bg.a * (1 - fg.a)) / a,
        a,
    )


def tint(color: Rgba, base: Rgba, fill: float = BADGE_FILL) -> Rgba:
    return composite(Rgba(color.r, color.g, color.b, fill), base)


def luminance(color: Rgba) -> float:
    def channel(c: float) -> float:
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    return 0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)


def contrast(a: Rgba, b: Rgba) -> float:
    la, lb = luminance(a), luminance(b)
    lighter, darker = max(la, lb), min(la, lb)
    return (lighter + 0.05) / (darker + 0.05)


@dataclass
class Check:
    label: str
    fg: Rgba
    bg: Rgba
    minimum: float
    token: str | None = None


def theme_checks(theme: dict) -> list[Check]:
    colors = {name: parse_hex(value) for name, value in theme.get("colors", {}).items()}
    highlight = {
        name: parse_hex(value)
        for name, value in theme.get("highlight", {}).items()
        if isinstance(value, str)
    }

    def color(name: str) -> Rgba | None:
        return colors.get(name)

    background = color("background")
    if background is None:
        return []

    checks: list[Check] = []

    def add(label: str, fg_name: str, bg: Rgba | None, minimum: float = AA_TEXT) -> None:
        fg = color(fg_name)
        if fg is not None and bg is not None:
            checks.append(Check(f"{label} ({fg_name})", fg, bg, minimum, fg_name))

    add("body", "foreground", background)
    add("muted text", "muted.foreground", background)
    add("muted text on muted", "muted.foreground", color("muted.background") or background)
    add("link", "link", background)

    for surface in ("tab.background", "tab.active.background", "sidebar.background"):
        surface_color = color(surface) or background
        prefix = surface.split(".")[0]
        add(f"{prefix} text", f"{prefix}.foreground", surface_color)

    for fill in ("button", "primary", "secondary", "danger", "warning", "success", "info"):
        add(f"{fill} button", f"{fill}.foreground", color(f"{fill}.background"), AA_LARGE)

    # Method badges and status chips: accent text on a 15% tint of itself.
    for accent in ("base.red", "base.green", "base.yellow", "base.blue", "base.magenta", "base.cyan"):
        accent_color = color(accent)
        if accent_color is not None:
            checks.append(
                Check(
                    f"badge {accent}",
                    accent_color,
                    tint(accent_color, background),
                    AA_TEXT,
                    accent,
                )
            )

    editor_background = highlight.get("editor.background") or background
    if (editor_fg := highlight.get("editor.foreground")) is not None:
        checks.append(
            Check("editor text", editor_fg, editor_background, AA_TEXT, "editor.foreground")
        )
    if (line_number := highlight.get("editor.line_number")) is not None:
        checks.append(
            Check("editor line number", line_number, editor_background, AA_LARGE, "editor.line_number")
        )

    return checks


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--warn-only", action="store_true", help="always exit 0")
    parser.add_argument("--themes", default="themes/*.json", help="glob of theme files")
    args = parser.parse_args()

    failures = 0
    checked = 0
    for path in sorted(glob.glob(args.themes)):
        with open(path, encoding="utf-8") as handle:
            theme = json.load(handle)
        name = theme.get("name", path)
        problems = []
        for check in theme_checks(theme):
            checked += 1
            ratio = contrast(check.fg, check.bg)
            if ratio + 1e-9 < check.minimum:
                problems.append((check, ratio))
        if problems:
            print(f"\n{name}  ({path})")
            for check, ratio in problems:
                failures += 1
                print(f"  {ratio:5.2f} < {check.minimum:.1f}  {check.label}")

    print(f"\n{checked} pairs checked, {failures} below threshold")
    if failures and not args.warn_only:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
