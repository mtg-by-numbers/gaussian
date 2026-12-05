#!/usr/bin/env python3
"""The roadmap's live state: each row's state and progress read from GitHub when the site builds.

docs/roadmap.json is the plan a person writes: names, start and end estimates, gates and the
`done_when` bar. What moves with every merge is not typed there. A row names what proves it in
`links`, and the site build (tools/site/build.py, the pages workflow, hourly and on every push to
main) reads those issues and pull requests and fills in the row's state and progress. Nothing it
derives is committed.

  "links": {"issues": [1548]}               issues or pull requests by number
  "links": {"milestone": 13}                every issue in a milestone
  "links": {"label": "kind/story"}          every issue with a label
  "links": {"branch": "^agy-qxpay", "expect": 6}   pull requests whose branch matches
  "links": {"title": "^SR2B"}               pull requests whose title matches

Keys combine. A row's state:

- done: every linked issue is closed and every linked pull request merged (a pull request closed
  without merging does not count), at least one item is linked, and a `branch` or `title` link has
  `expect` merged pull requests. A pattern with no `expect` never makes a row done: future work
  has no pull request yet.
- in work: not done, and a linked pull request is open or merged already, or an open linked issue
  is labelled `in-progress`. Closed issues alone do not move a row: a milestone or a label holds
  closed issues long before its row starts (a parked milestone, say).
- otherwise the state written in the JSON, except that a row written `done` whose links are not
  all closed shows in work.

The measure gains the counts in front of the written text: `3 of 5 closed`, `4 merged`,
`3 of 4 merged`. `as_of` (the "we are here" line) is the newest commit's time, from git.
A row with no `links` keeps its written state and, unless it is done, shows "not linked", so a
row nothing proves is visible as such.

Offline (`build.py --check`, `roadmap.py`, no token or no network) the committed JSON is drawn as
written and nothing here runs: the committed chart and table never hold a live number.

  python3 tools/site/roadmap_live.py      print the derived rows (needs a token; for a look by hand)
"""
import copy
import datetime as dt
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import waves  # noqa: E402  (the GitHub reader the Waves section uses: one fetch serves both)

FACTS_NAME = "roadmap-live.json"
MAX_PAGES = 60


# ---------------------------------------------------------------- reading GitHub

def fetch(tok, repo=waves.REPO, issue_items=None):
    """{"issues": {num: {...}}, "pulls": [{...}]}: the facts a row's links are read against.
    `issue_items` is the issues endpoint's list when the caller has it already. Raises on any failure."""
    issues = {}
    for i in waves.items(tok, repo) if issue_items is None else issue_items:
        if "pull_request" in i:
            continue
        issues[str(i["number"])] = {"state": i["state"], "labels": [lb["name"] for lb in i.get("labels") or []],
                                    "milestone": (i.get("milestone") or {}).get("number")}
    pulls = []
    for p in waves.pages(f"/repos/{repo}/pulls", tok, {"state": "all"}, MAX_PAGES):
        pulls.append({"number": p["number"], "state": p["state"], "merged": bool(p.get("merged_at")),
                      "branch": (p.get("head") or {}).get("ref") or "", "title": p.get("title") or ""})
    return {"issues": issues, "pulls": pulls}


def head_time(root=ROOT):
    """The newest commit's time in UTC as `YYYY-MM-DDTHH:MM`, or None outside a git tree."""
    try:
        out = subprocess.run(["git", "-C", root, "log", "-1", "--format=%cI"], capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    text = out.stdout.strip()
    if out.returncode != 0 or not text:
        return None
    return dt.datetime.fromisoformat(text).astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M")


# ---------------------------------------------------------------- the model

def linked(links, facts):
    """(issues, pulls) a row's links name: issue dicts (number added) and pull dicts."""
    issues, pulls = {}, {}
    by_num = {p["number"]: p for p in facts.get("pulls", [])}
    for n in links.get("issues", []):
        if str(n) in facts.get("issues", {}):
            issues[n] = {"number": n, **facts["issues"][str(n)]}
        elif n in by_num:
            pulls[n] = by_num[n]
        else:
            issues[n] = {"number": n, "state": "unknown", "labels": []}
    for k, i in facts.get("issues", {}).items():
        if ("milestone" in links and i.get("milestone") == links["milestone"]) or \
                ("label" in links and links["label"] in i.get("labels", [])):
            issues[int(k)] = {"number": int(k), **i}
    for key, field in (("branch", "branch"), ("title", "title")):
        if key in links:
            pat = re.compile(links[key])
            pulls.update({p["number"]: p for p in facts.get("pulls", []) if pat.search(p[field])})
    return sorted(issues.values(), key=lambda i: i["number"]), sorted(pulls.values(), key=lambda p: p["number"])


def derive_row(row, facts):
    """(state, counts text) for a row with links."""
    links = row["links"]
    issues, pulls = linked(links, facts)
    closed = sum(1 for i in issues if i["state"] == "closed")
    in_work = [i for i in issues if i["state"] == "open" and "in-progress" in i.get("labels", [])]
    merged = sum(1 for p in pulls if p["merged"])
    open_prs = sum(1 for p in pulls if p["state"] == "open")
    pattern = "branch" in links or "title" in links
    expect = links.get("expect")
    parts = []
    if issues:
        parts.append(f"{closed} of {len(issues)} closed")
    if pulls or pattern:
        parts.append(f"{merged} of {expect} merged" if expect else f"{merged} merged")
        if open_prs:
            parts.append(f"{open_prs} open")
    issues_done = all(i["state"] == "closed" for i in issues)
    pulls_done = open_prs == 0 and (merged >= expect if expect else not pattern)
    if (issues or pulls) and issues_done and pulls_done:
        return "done", ", ".join(parts)
    if open_prs or in_work or merged:
        return "active", ", ".join(parts)
    state = row["state"]
    return ("active" if state == "done" else state), ", ".join(parts)


def derive(data, facts, head=None):
    """A copy of the roadmap data with each linked row's state and measure read from `facts`, the unlinked
    rows marked, and `as_of` set to `head` (the newest commit) when there is one: never typed.
    `facts` None (GitHub could not be read) keeps every row as written and marks none."""
    out = copy.deepcopy(data)
    if head:
        out["as_of"], out["_head"] = head, True
    if facts is None:
        return out
    out["_live"] = True
    for s in out["sections"]:
        for r in s["rows"]:
            if r.get("links"):
                r["state"], counts = derive_row(r, facts)
                if counts:
                    r["measure"] = f"{counts}; {r['measure']}"
            elif r["state"] != "done":
                r["_unlinked"] = True
    return out


def facts_for_build(offline):
    """The facts for a site build: the file the pages workflow's waves step wrote beside WAVES_FILE,
    else (WAVES_FILE unset, online) read now. None when offline or on any failure: the build then
    draws the roadmap as committed."""
    if offline:
        return None
    path = os.environ.get("WAVES_FILE")
    if path:
        side = os.path.join(os.path.dirname(path), FACTS_NAME)
        if not os.path.exists(side):
            return None
        with open(side, encoding="utf-8") as f:
            return json.load(f)
    try:
        return fetch(waves.token())
    except Exception as e:  # noqa: BLE001  (a page build must never fail on the network)
        sys.stderr.write(f"roadmap_live: {type(e).__name__}: {e}\n")
        return None


def build(offline=False, data_path=None):
    """The live roadmap for a site build: the JSON's `from` counts filled from every source (the M1 file the
    pages workflow wrote, GX_M1_FILE, and the GitHub facts), linked rows derived, `as_of` the newest
    commit. Offline: the analytics counts only, nothing read from GitHub."""
    import roadmap
    import roadmap_sources
    facts = facts_for_build(offline)
    with open(data_path or roadmap.DATA, encoding="utf-8") as f:
        data = json.load(f)
    live = None if offline else {"m1": os.environ.get(roadmap_sources.M1_ENV), "facts": facts}
    data = roadmap.measures(data, live)
    return derive(data, facts, None if offline else head_time())


def head_commit(root=ROOT):
    """The newest commit's id, or None outside a git tree."""
    try:
        out = subprocess.run(["git", "-C", root, "rev-parse", "HEAD"], capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    return (out.stdout.strip() or None) if out.returncode == 0 else None


def published(live, commit=None):
    """The live roadmap as the site publishes it beside the page (roadmap-live.json): what a staleness check
    reads instead of the committed JSON."""
    return {"commit": commit or head_commit(), "as_of": live["as_of"], "live": bool(live.get("_live")),
            "rows": [{"id": r["id"], "section": s["name"], "state": r["state"], "measure": r["measure"]}
                     for s in live["sections"] for r in s["rows"]]}


def main():
    live = build()
    print(f"as of {live['as_of']}")
    for s in live["sections"]:
        for r in s["rows"]:
            mark = " (not linked)" if r.get("_unlinked") else ""
            print(f"{r['id']:<14} {r['state']:<8}{mark} {r['measure']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
