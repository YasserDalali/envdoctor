#!/usr/bin/env python3
"""Re-record demo.gif from a release build. Run cargo build --locked --release first; needs Pillow."""
import errno
import os
from pathlib import Path
import pty
import subprocess

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "docs" / "readme"
BIN = ROOT / "target" / "release" / "envdoctor"
COMMAND = ("envdoctor",)
W, PAD, TOP, LINE = 1000, 32, 77, 31


def capture():
    """Run the actual release binary in a pseudo-terminal, preserving its output."""
    master, slave = pty.openpty()
    try:
        with subprocess.Popen(COMMAND, cwd=ASSETS / "demo", executable=BIN, stdout=slave, stderr=slave) as proc:
            os.close(slave)
            slave = None
            chunks = []
            while True:
                try:
                    chunk = os.read(master, 4096)
                except OSError as err:
                    if err.errno != errno.EIO:
                        raise
                    break
                if not chunk:
                    break
                chunks.append(chunk)
            if proc.wait() != 1:
                raise SystemExit("Expected exit code 1 (the demo fixture has a missing key).")
    finally:
        os.close(master)
        if slave is not None:
            os.close(slave)
    lines = b"".join(chunks).decode("utf-8").splitlines()
    for section in ("MISSING (1)", "UNUSED (1)", "DYNAMIC (1)"):
        if not any(line.startswith(section) for line in lines):
            raise SystemExit(f"Expected {section} in live demo output.")
    return lines


def main():
    lines = capture()
    regular = ImageFont.truetype(ROOT / "fonts" / "GeistMono-Regular.ttf", 26)
    bold = ImageFont.truetype(ROOT / "fonts" / "GeistMono-Bold.ttf", 26)
    label = ImageFont.truetype(ROOT / "fonts" / "GeistMono-Regular.ttf", 17)
    height = TOP + (len(lines) + 1) * LINE + 24
    command = " ".join(COMMAND)

    def frame(typed, output=()):
        img = Image.new("RGB", (W, height), "#161b22")
        draw = ImageDraw.Draw(img)
        draw.rounded_rectangle((0, 0, W - 1, height - 1), radius=3, fill="#0d1117", outline="#30363d")
        draw.line((PAD, 53, W - PAD, 53), fill="#30363d")
        draw.text((PAD, 21), "TERMINAL  /  DEMO PROJECT", font=label, fill="#9ca3af", anchor="lt")
        for i, line in enumerate((f"$ {command[:typed]}", *output)):
            y = TOP + i * LINE
            color = "#e6edf3" if i else "#9ca3af"
            word, separator, continuation = line.partition("  ")
            if word.startswith(("MISSING (", "UNUSED (", "DYNAMIC (")):
                draw.text((PAD, y), word, font=bold, fill="#f87171" if word.startswith("MISSING") else "#e6edf3", anchor="lt")
                x = PAD + regular.getlength(word + separator)
                draw.text((x, y), continuation, font=regular, fill="#e6edf3", anchor="lt")
            else:
                draw.text((PAD, y), line, font=regular, fill=color, anchor="lt")
            if regular.getlength(line) > W - 2 * PAD:
                raise SystemExit(f"Terminal line exceeds the canvas: {line!r}")
        if not output:
            x = PAD + regular.getlength(f"$ {command[:typed]}") + 1
            draw.rectangle((x, TOP, x + 13, TOP + 25), fill="#e6edf3")
        return img

    frames = [frame(n) for n in range(len(command) + 1)] + [frame(len(command), lines)]
    durations = [260] + [65] * (len(command) - 1) + [180, 5300]
    frames[0].save(ASSETS / "demo.gif", save_all=True, append_images=frames[1:], duration=durations, loop=0, optimize=True)


if __name__ == "__main__":
    main()
