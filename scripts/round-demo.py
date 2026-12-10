#!/usr/bin/env python3
"""Give the demo GIF rounded corners and a background per theme.

GitHub strips style attributes from README images, so the rounding is baked into
the pixels. Each corner is filled with the sheet background instead of left
transparent, so the card sits cleanly on the light and the dark README.

Frames are composited first (the recording stores most of them as small delta
tiles with their own palettes), then mapped onto one palette that carries the
corner colour exactly. If gifsicle is on PATH the result is re-optimised, which
puts the delta encoding back and keeps the file small.

    python3 scripts/round-demo.py [--radius 14]
"""
import argparse
import shutil
import subprocess
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "docs" / "readme" / "demo.gif"
# corner: the sheet background the corners blend into. surface: the card colour
# for that theme. In dark mode the recording's own background is the page colour,
# so the card is lifted to GitHub's subtle surface: no border, still a card.
THEMES = {
    "light": {"corner": (255, 255, 255), "surface": None},
    "dark": {"corner": (13, 17, 23), "surface": (22, 27, 34)},
}
RECORDING_BG = (13, 17, 23)


def target_palette(corner, surface):
    """The recording's own palette, plus slots for the corner and the card surface.

    Returns (palette, corner_index, swap) where `swap` maps the recording's
    background index to the surface index, applied after quantising."""
    source = Image.open(SRC)
    palette = source.getpalette()
    colours = [tuple(palette[i * 3:i * 3 + 3]) for i in range(len(palette) // 3)]
    free = [i for i in range(len(colours)) if i >= 192]
    corner_index = colours.index(corner) if corner in colours else free.pop(0)
    palette[corner_index * 3:corner_index * 3 + 3] = list(corner)
    swap = {}
    if surface and RECORDING_BG in colours:
        surface_index = free.pop(0)
        palette[surface_index * 3:surface_index * 3 + 3] = list(surface)
        swap[colours.index(RECORDING_BG)] = surface_index
    return palette, corner_index, swap


def round_gif(out, corner, surface, radius, inset):
    source = Image.open(SRC)
    palette, index, swap = target_palette(corner, surface)
    base = Image.new("P", (1, 1))
    base.putpalette(palette)
    table = [swap.get(i, i) for i in range(256)]

    frames, durations = [], []
    for i in range(source.n_frames):
        source.seek(i)
        frame = source.convert("RGB")  # composites the delta tile onto the canvas
        if inset:
            width, height = frame.size
            frame = frame.crop((inset, inset, width - inset, height - inset))
        card = frame.quantize(palette=base, dither=Image.NONE)
        if swap:
            card = card.point(table)
        mask = Image.new("L", card.size, 0)
        ImageDraw.Draw(mask).rounded_rectangle(
            [0, 0, card.size[0] - 1, card.size[1] - 1], radius=radius, fill=255
        )
        card.paste(index, mask=Image.eval(mask, lambda v: 255 - v))
        frames.append(card)
        durations.append(source.info.get("duration", 40))

    frames[0].save(
        out, save_all=True, append_images=frames[1:], duration=durations,
        loop=0, disposal=2,
    )
    if shutil.which("gifsicle"):
        subprocess.run(["gifsicle", "-O3", "--batch", str(out)], check=True)
    print(f"{out.relative_to(ROOT)}  {len(frames)} frames, {out.stat().st_size/1024:.0f} KB")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--radius", type=int, default=14)
    ap.add_argument("--inset", type=int, default=2, help="pixels of baked-in outline to drop")
    args = ap.parse_args()
    for theme, spec in THEMES.items():
        round_gif(
            ROOT / "docs" / "readme" / f"demo-{theme}.gif",
            spec["corner"], spec["surface"], args.radius, args.inset,
        )


if __name__ == "__main__":
    main()
