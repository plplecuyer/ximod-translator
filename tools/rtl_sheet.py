#!/usr/bin/env python3
"""Comparison sheet of the interface in Arabic (B.5 of the étape 3 lot 3,
T-AR-01): each message as egui shows it (the screenshot of
`examples/rtl_sheet.rs`) beside the same message laid out by a browser
(Chromium, `dir="rtl"`, the same fonts), for a review by eye.

    XIMOD_SHOT=egui.png XIMOD_ROWS=rows.json cargo run --example rtl_sheet
    python3 tools/rtl_sheet.py egui.png rows.json sheet.html [sheet.png]

The PNG needs Playwright (Python) and its Chromium.
"""
import base64
import html
import io
import json
import os
import sys

from PIL import Image

ROW = 32  # examples/rtl_sheet.rs: ROW
SIZE = 18  # examples/rtl_sheet.rs: SIZE


def font_url(*parts):
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    return "file://" + os.path.join(here, *parts)


def ubuntu_light():
    """The Latin font of egui (epaint_default_fonts), from the Cargo cache."""
    home = os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo"))
    reg = os.path.join(home, "registry", "src")
    for d in sorted(os.listdir(reg)) if os.path.isdir(reg) else []:
        for c in sorted(os.listdir(os.path.join(reg, d)), reverse=True):
            if c.startswith("epaint_default_fonts-"):
                p = os.path.join(reg, d, c, "fonts", "Ubuntu-Light.ttf")
                if os.path.exists(p):
                    return "file://" + p
    return ""


def main():
    shot, rows_path, out = sys.argv[1:4]
    png = sys.argv[4] if len(sys.argv) > 4 else None
    rows = json.load(open(rows_path, encoding="utf-8"))
    img = Image.open(shot).convert("RGB")
    cells = []
    for i, r in enumerate(rows):
        crop = img.crop((0, i * ROW, img.width, (i + 1) * ROW))
        buf = io.BytesIO()
        crop.save(buf, "PNG")
        data = base64.b64encode(buf.getvalue()).decode()
        cells.append(
            f"<tr><td class=n>{i + 1}</td><td class=k>{html.escape(r['key'])}</td>"
            f"<td class=e><img src='data:image/png;base64,{data}'></td>"
            f"<td class=c><div dir=rtl>{html.escape(r['text'])}</div></td></tr>"
        )
    page = f"""<!doctype html><meta charset=utf-8>
<style>
@font-face {{ font-family: EguiLatin; src: url('{ubuntu_light()}'); }}
@font-face {{ font-family: EguiArabic;
  src: url('{font_url("assets", "fonts", "Noto_Sans_Arabic", "NotoSansArabic-Regular.ttf")}'); }}
body {{ font: 13px sans-serif; margin: 12px; background: #fff; color: #000; }}
table {{ border-collapse: collapse; }}
td, th {{ border: 1px solid #ccc; padding: 0 6px; vertical-align: middle; }}
th {{ background: #eee; padding: 4px 6px; }}
td.n, td.k {{ color: #555; font-family: monospace; white-space: nowrap; }}
td.e {{ padding: 0; width: 900px; }}
td.e img {{ display: block; }}
td.c {{ width: 900px; height: {ROW}px; }}
td.c div {{ font-family: EguiLatin, EguiArabic; font-size: {SIZE}px; white-space: nowrap;
  text-align: right; padding: 0 8px; }}
</style>
<h3>XIMOD Translator — interface en arabe : egui (rtl::t) / Chromium (dir=rtl)</h3>
<table><tr><th>#</th><th>clé</th><th>egui</th><th>Chromium</th></tr>
{''.join(cells)}
</table>"""
    open(out, "w", encoding="utf-8").write(page)
    if png:
        from playwright.sync_api import sync_playwright

        with sync_playwright() as p:
            b = p.chromium.launch(args=["--allow-file-access-from-files"])
            pg = b.new_page(viewport={"width": 2200, "height": 800}, device_scale_factor=1)
            pg.goto("file://" + os.path.abspath(out))
            pg.wait_for_timeout(500)
            pg.screenshot(path=png, full_page=True)
            b.close()


if __name__ == "__main__":
    main()
