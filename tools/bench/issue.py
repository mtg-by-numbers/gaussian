#!/usr/bin/env python3
"""The issue the post-merge bench run opens when a gated row is over its tolerance.

  python3 tools/bench/issue.py VERDICTS.json --head SHA [--since SHA] [--repo OWNER/NAME] --out DIR

VERDICTS.json is regress.py's `--json` output. With no failing row it writes nothing and exits 0;
otherwise it writes DIR/title.txt and DIR/body.md (the row, the numbers, the commit range since the
last passing run) and exits 1, so a workflow step can open the issue and fail the run.
"""
import argparse
import json
import os
import sys


def failing(doc):
    return [v for v in doc["verdicts"] if v["fails"]]


def render(doc, head, since=None, repo=None):
    """(title, body) for the failing rows of a verdict document."""
    bad = failing(doc)
    names = ", ".join(v["row"] for v in bad)
    title = f"bench: {names} over tolerance at {head[:10]}"
    if since and repo:
        span = f"[`{since[:10]}..{head[:10]}`](https://github.com/{repo}/compare/{since}...{head})"
    elif since:
        span = f"`{since[:10]}..{head[:10]}`"
    else:
        span = f"up to `{head[:10]}` (no earlier passing run was found)"
    rows = ["| row | baseline | now | delta | tolerance |", "|---|---:|---:|---:|---:|"]
    for v in bad:
        now = f"{v['now']:,.1f}" if v["now"] is not None else "-"
        base = f"{v['base']:,.1f}" if v["base"] is not None else "-"
        d = f"{v['delta_pct']:+.2f}%" if v["delta_pct"] is not None else "-"
        rows.append(f"| {v['row']} | {base} | {now} | {d} | {v['tol']:.1f}% |")
    body = [
        f"The post-merge bench run (Callgrind `Ir`, every gated row) found {len(bad)} row(s) over tolerance.",
        "",
        f"Commits since the last passing run: {span}",
        "",
        *rows,
        "",
        *[f"- {v['message']}" for v in bad if v["message"]],
        "",
        "Bisect the range above, recover the instructions, or ask the owner to approve a new baseline.",
    ]
    return title, "\n".join(body) + "\n"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("verdicts")
    ap.add_argument("--head", required=True)
    ap.add_argument("--since")
    ap.add_argument("--repo")
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    doc = json.load(open(a.verdicts))
    if not failing(doc):
        print("bench-main: every gated row is within tolerance")
        return 0
    title, body = render(doc, a.head, a.since, a.repo)
    os.makedirs(a.out, exist_ok=True)
    open(os.path.join(a.out, "title.txt"), "w").write(title + "\n")
    open(os.path.join(a.out, "body.md"), "w").write(body)
    print(f"bench-main: {title}")
    return 1


if __name__ == "__main__":
    sys.exit(main())
