#!/usr/bin/env python3
"""WCAG contrast audit for the bundled Apiary themes.

Checks the color pairs the UI actually composes: body text on surfaces,
badge text on its tinted fill, buttons, tabs, sidebar, syntax colors, and the
Try-it-out request tab (header strips, cards, banners, badges, alerts).

Usage:
    python3 scripts/theme_contrast.py            # report, exit 1 on failures
    python3 scripts/theme_contrast.py --warn-only
"""

from __future__ import annotations

import argparse
import colorsys
import glob
import json
import sys
from dataclasses import dataclass

# AA for normal text is 4.5; large/bold text and UI components need 3.0.
AA_TEXT = 4.5
AA_LARGE = 3.0
# Selected surfaces are supplementary state indicators (an accent border or
# text change carries the WCAG 1.4.11 signal); keep them perceptibly distinct
# from the strip they sit on without competing with the text on top.
AA_SURFACE = 1.15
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


def darken(color: Rgba, amount: float) -> Rgba:
    """Mirror the theme engine's fallback for a missing active background."""
    hue, lightness, saturation = colorsys.rgb_to_hls(color.r, color.g, color.b)
    r, g, b = colorsys.hls_to_rgb(hue, lightness * (1.0 - amount), saturation)
    return Rgba(r, g, b, color.a)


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
    # How a theme color can resolve this check:
    #   "fg"   - `token` is the text color, `bg` is fixed.
    #   "bg"   - `token` is the background, `fg` is fixed.
    #   "tint" - `token` is the text color and its background is a tint of it
    #            composited over `surface` at `alpha`.
    kind: str = "fg"
    surface: Rgba | None = None
    alpha: float = BADGE_FILL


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
        fg = color(f"{fill}.foreground")
        bg = color(f"{fill}.background")
        if fg is not None and bg is not None:
            checks.append(
                Check(
                    f"{fill} button ({fill}.foreground)",
                    fg,
                    bg,
                    AA_LARGE,
                    f"{fill}.background",
                    "bg",
                )
            )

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
                    "tint",
                    background,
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

    checks.extend(request_tab_checks(theme))
    return checks


def request_tab_checks(theme: dict) -> list[Check]:
    """Pairs composed by the Try-it-out request tab.

    The tab puts ghost buttons and badges on the `muted` header strips, cards
    and banners on the page background, and colored accents on both. Alert copy
    is painted with the base accent (the variant color only tints the fill), so
    it is audited as accent text on that tint.
    """
    colors = {name: parse_hex(value) for name, value in theme.get("colors", {}).items()}

    def color(name: str) -> Rgba | None:
        return colors.get(name)

    background = color("background")
    muted = color("muted.background")
    if background is None or muted is None:
        return []

    checks: list[Check] = []

    def add(label: str, fg_name: str, bg: Rgba | None, minimum: float = AA_TEXT) -> None:
        fg = color(fg_name)
        if fg is not None and bg is not None:
            checks.append(Check(f"request {label} ({fg_name})", fg, bg, minimum, fg_name))

    def add_tint(
        label: str,
        accent_name: str,
        surface: Rgba,
        alpha: float = BADGE_FILL,
        minimum: float = AA_TEXT,
    ) -> None:
        accent = color(accent_name)
        if accent is not None:
            checks.append(
                Check(
                    f"request {label} ({accent_name})",
                    accent,
                    tint(accent, surface, alpha),
                    minimum,
                    accent_name,
                    "tint",
                    surface,
                    alpha,
                )
            )

    # Header strips (top bar, section tabs, response header, endpoint list)
    # and the page/card surfaces carry ghost-button labels and body copy.
    add("text on muted", "foreground", muted)
    for surface, where in ((muted, "muted"), (background, "background")):
        add(f"secondary text on {where}", "secondary.foreground", surface)
    secondary_active = color("secondary.active.background")
    if secondary_active is None and (secondary := color("secondary.background")) is not None:
        # Themes rarely set the active fill; the engine derives it by darkening.
        secondary_active = darken(secondary, 0.2 if theme.get("mode") == "dark" else 0.1)
    add("secondary text on selected tab", "secondary.foreground", secondary_active)
    add("link on muted", "link", muted)
    add("text on active endpoint row", "foreground", color("list.active.background"))
    add("muted text on active endpoint row", "muted.foreground", color("list.active.background"))
    # The selected endpoint row paints the active surface at full strength;
    # it must also read as a distinct surface against the sidebar.
    if (list_active := color("list.active.background")) is not None:
        checks.append(
            Check(
                "request selected endpoint row surface (list.active.background)",
                muted,
                list_active,
                AA_SURFACE,
                "list.active.background",
                "bg",
            )
        )
    add("outline button label", "button.foreground", color("input.background"))

    # Method badges (header strips), status chips (response header) and the
    # required marker (page background) are accent text on a 15% self tint.
    for accent in ("base.red", "base.green", "base.yellow", "base.blue", "base.magenta", "base.cyan"):
        add_tint(f"badge over muted {accent}", accent, muted)
        add(f"{accent} text on muted", accent, muted)
        add(f"{accent} text on active endpoint row", accent, color("list.active.background"))
    # 1xx/unknown status chips and unknown-method badges use muted text.
    add_tint("muted badge over muted", "muted.foreground", muted)

    # Missing-parameter banner and contract issue path.
    add_tint("missing-params banner", "base.yellow", background, 0.12)
    add("contract path on background", "base.yellow", background)

    # Contract pill and card accents on muted panels.
    add("contract-ok pill on muted", "base.green", muted)
    add("contract-mismatch pill on muted", "base.yellow", muted)
    add("pending spinner on muted", "base.blue", muted, AA_LARGE)
    add("contract-ok icon on muted", "base.green", muted, AA_LARGE)
    add("oauth error feedback on muted", "base.red", muted)
    add("oauth ok feedback on muted", "base.green", muted)

    # Alert copy: base accent text on a 4% tint of the variant color.
    for variant, accent in (("warning", "base.yellow"), ("danger", "base.red")):
        fill = color(f"{variant}.background")
        accent_color = color(accent)
        if fill is not None and accent_color is not None:
            checks.append(
                Check(
                    f"request alert text on {variant} tint ({accent})",
                    accent_color,
                    tint(fill, background, 0.04),
                    AA_TEXT,
                    accent,
                )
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
