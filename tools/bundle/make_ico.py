# /// script
# dependencies = ["pillow"]
# ///
"""Turns the app icon PNG into a Windows .ico holding every size Explorer,
the taskbar and the Start menu ask for.

Run with `uv run tools/bundle/make_ico.py [in.png] [out.ico]`; the result is
committed as assets/icon/zcel.ico, which crates/zcel/build.rs embeds in
zcel.exe and tools/bundle/zcel.iss uses for the installer. Rerun it
whenever assets/icon/zcel-1024.png changes.
"""

import sys

from PIL import Image

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def main() -> None:
    src = sys.argv[1] if len(sys.argv) > 1 else "assets/icon/zcel-1024.png"
    out = sys.argv[2] if len(sys.argv) > 2 else "assets/icon/zcel.ico"
    img = Image.open(src).convert("RGBA")
    # Pillow downsamples the source for each size with a good filter.
    img.save(out, format="ICO", sizes=[(s, s) for s in SIZES])


if __name__ == "__main__":
    main()
