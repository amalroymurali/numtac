#!/usr/bin/env python3
"""Render a NumTacStudio reveal.js HTML page (or loopback URL) to PDF.

Usage:
  python print_pdf.py URL_OR_HTML OUT.pdf

Chrome's --print-to-pdf races Reveal's print-pdf layout; this waits for
Reveal.isReady(), every iframe, and a short settle time, then prints with the
deck's own CSS page size.
"""
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    source = sys.argv[1]
    pdf = Path(sys.argv[2])
    if source.startswith("http://") or source.startswith("https://"):
        url = source
    else:
        url = Path(source).resolve().as_uri()
    url += ("&" if "?" in url else "?") + "print-pdf"

    with sync_playwright() as p:
        browser = p.chromium.launch()
        page = browser.new_page(viewport={"width": 1280, "height": 720})
        page.goto(url, wait_until="networkidle")
        page.wait_for_function(
            "() => window.Reveal && Reveal.isReady && Reveal.isReady()",
            timeout=120000,
        )
        page.wait_for_function(
            """() => Array.from(document.querySelectorAll('iframe')).every(f => {
                   try { return !f.contentDocument || f.contentDocument.readyState === 'complete'; }
                   catch (e) { return true; }
               })""",
            timeout=180000,
        )
        page.wait_for_timeout(6000)
        page.pdf(path=str(pdf), print_background=True, prefer_css_page_size=True)
        browser.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
