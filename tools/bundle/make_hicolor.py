# /// script
# dependencies = ["pillow"]
# ///
"""Turns the app icon PNG into the sizes the freedesktop hicolor icon
theme looks for, for zcel's Linux packages.

Run with `uv run tools/bundle/make_hicolor.py [in.png] [out-dir]`; the
results are committed as assets/icon/hicolor/<size>.png, which
tools/bundle/linux.sh and nix/package.nix install as
share/icons/hicolor/<size>x<size>/apps/org.zcel.zcel.png. Rerun it
whenever assets/icon/zcel-1024.png changes.
"""

import os
import sys

from PIL import Image

SIZES = [16, 24, 32, 48, 64, 128, 256, 512]


def main() -> None:
    src = sys.argv[1] if len(sys.argv) > 1 else "assets/icon/zcel-1024.png"
    out = sys.argv[2] if len(sys.argv) > 2 else "assets/icon/hicolor"
    os.makedirs(out, exist_ok=True)
    img = Image.open(src).convert("RGBA")
    for s in SIZES:
        img.resize((s, s), Image.LANCZOS).save(
            os.path.join(out, f"{s}.png"), optimize=True
        )


if __name__ == "__main__":
    main()
