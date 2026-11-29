#!/usr/bin/env python3
"""Render every Mermaid diagram in the review page with headless Chrome and list failures.

  python3 tools/spike/render_check.py PAGE.html      # PAGE built by tools/spike/site.py

Prints one line per diagram that did not render or rendered Mermaid's error graphic,
with its doc and index, and the first line of its source. Exit 1 if any failed.
"""
import html, re, subprocess, sys


def main():
    page = sys.argv[1]
    dom = subprocess.run(
        ["google-chrome", "--headless=new", "--disable-gpu", "--no-sandbox", "--hide-scrollbars",
         "--virtual-time-budget=240000", "--dump-dom", f"file://{page}#render-all"],
        capture_output=True, text=True, timeout=600).stdout
    m = re.search(r'<pre id="render-report">(.*?)</pre>', dom, re.S)
    if not m:
        print("no render report: the page did not finish parsing in time")
        sys.exit(1)
    import json
    rep = json.loads(html.unescape(m.group(1)))
    bad = [r for r in rep if not r["ok"]]
    print(f"diagrams: {len(rep)} parsed, {len(rep) - len(bad)} ok, {len(bad)} failed")
    for r in sorted(bad, key=lambda r: r["id"]):
        msg = " ".join(r["msg"].split())
        print(f"  {r['id']}: {msg[:160]}")
    blocks = rep
    sys.exit(1 if bad or not blocks else 0)


if __name__ == "__main__":
    main()
