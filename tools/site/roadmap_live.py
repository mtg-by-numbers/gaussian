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

A merged pull request moves a row by naming it, so nobody edits docs/roadmap.json to say what a
merge did (the label and the body line are read from GitHub; nothing goes into a commit message):

  label `roadmap:M1-TAIL`              the row is in work (a planned row starts; a done row stays done)
  label `roadmap:M1-TAIL:done`         the row is done (also `:active`, `:planned`)
  a body line `Roadmap: M1-TAIL done`  the same, with a state: done, active (or "in work"), planned
  `Roadmap: M1-TAIL active: <text>`    and the row's judgement text becomes <text> (the counts in
                                       front of it still come from its `from` and `links`)

Only pull requests merged after the row last changed in docs/roadmap.json count (git history of
the file: an edit there supersedes what earlier merges said), applied in merge order, and before
the links: a row's links still move it as above. A name that is no row is listed on stderr.
A row with no `links` keeps its written state. The table's Work column links every row to its work
(its `milestone`, with that milestone's open and closed counts, and any `links`); a row that is not done
and links to nothing shows "not linked", so a row nothing points at is visible as such (`roadmap.py
--check` fails it).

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
import roadmap  # noqa: E402  (the row's link items: one place says what a row links to)
import waves  # noqa: E402  (the GitHub reader the Waves section uses: one fetch serves both)

FACTS_NAME = "roadmap-live.json"
MAX_PAGES = 60


# ---------------------------------------------------------------- reading GitHub

DIRECTIVE = re.compile(r"(?im)^[ \t>*-]*roadmap:[ \t]+([A-Za-z][A-Za-z0-9-]*)[ \t]+(done|active|in work|planned)\b"
                       r"[ \t]*(?::[ \t]*(.*?))?[ \t]*$")
LABEL = re.compile(r"(?i)^roadmap:([A-Za-z][A-Za-z0-9-]*)(?::(done|active|planned))?$")


def directives(body, labels):
    """[[row id, state or None, text or None], ...] a pull request names: labels first, then body lines."""
    out = []
    for name in labels:
        m = LABEL.match(name.strip())
        if m:
            out.append([m.group(1).upper(), (m.group(2) or "").lower() or None, None])
    for m in DIRECTIVE.finditer(body or ""):
        state = m.group(2).lower()
        out.append([m.group(1).upper(), "active" if state == "in work" else state, m.group(3) or None])
    return out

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
        pull = {"number": p["number"], "state": p["state"], "merged": bool(p.get("merged_at")),
                "branch": (p.get("head") or {}).get("ref") or "", "title": p.get("title") or ""}
        named = directives(p.get("body"), [lb["name"] for lb in p.get("labels") or []]) if p.get("merged_at") else []
        if named:
            pull.update(merged_at=p["merged_at"], roadmap=named)
        pulls.append(pull)
    ms = {str(m["number"]): {"state": m["state"], "title": m["title"]}
          for m in waves.pages(f"/repos/{repo}/milestones", tok, {"state": "all"}, MAX_PAGES)}
    return {"issues": issues, "pulls": pulls, "milestones": ms}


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


def head_commit(root=ROOT):
    """The newest commit's id, or None outside a git tree."""
    try:
        out = subprocess.run(["git", "-C", root, "rev-parse", "HEAD"], capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    return out.stdout.strip() or None if out.returncode == 0 else None


def utc(text):
    """An ISO time (any zone, or `Z`) as `YYYY-MM-DDTHH:MM:SS` in UTC, so times compare as text."""
    t = dt.datetime.fromisoformat(text.replace("Z", "+00:00"))
    if t.tzinfo is not None:
        t = t.astimezone(dt.timezone.utc).replace(tzinfo=None)
    return t.strftime("%Y-%m-%dT%H:%M:%S")


TRACKED = ("state", "measure", "from", "measure_source")
DATA_REL = "docs/roadmap.json"


def row_edits(root=ROOT, rel=DATA_REL):
    """{row id: UTC time of the newest main commit that changed the row's state or text}, from git history.
    A row unchanged since the file began has the first commit's time. None when the history cannot be read
    or is shallow: then every pull request that names a row counts."""
    def git(*args, data=None):
        return subprocess.run(["git", "-C", root, *args], input=data, capture_output=True, timeout=60)
    try:
        if git("rev-parse", "--is-shallow-repository").stdout.strip() != b"false":
            return None
        log = git("log", "--first-parent", "--format=%H %cI", "--", rel)
        if log.returncode:
            return None
        commits = [ln.split(" ", 1) for ln in log.stdout.decode().split("\n") if ln.strip()]
        raw = git("cat-file", "--batch", data="".join(f"{c}:{rel}\n" for c, _ in commits).encode()).stdout
    except (OSError, subprocess.SubprocessError):
        return None
    versions, i = [], 0
    for _, when_ in commits:
        nl = raw.index(b"\n", i)
        head = raw[i:nl].split()
        if len(head) < 3:
            versions.append((when_, {}))
            i = nl + 1
            continue
        size = int(head[2])
        body = raw[nl + 1:nl + 1 + size]
        i = nl + 1 + size + 1
        try:
            doc = json.loads(body)
            rows = {r.get("id"): json.dumps([r.get(k) for k in TRACKED], sort_keys=True)
                    for s in doc.get("sections", []) for r in s.get("rows", [])}
        except (ValueError, AttributeError):
            rows = {}
        versions.append((when_, rows))
    out = {}
    for n, (when_, rows) in enumerate(versions):
        older = versions[n + 1][1] if n + 1 < len(versions) else {}
        for rid, fields in rows.items():
            if rid not in out and (n + 1 == len(versions) or older.get(rid) != fields):
                out[rid] = utc(when_)
    return out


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


def moves(data, facts, edits):
    """{row id: [(merged_at, number, state or None, text or None), ...]} in merge order: what the merged pull
    requests that name a row say, merged after the row's last edit (`edits`, None: every one)."""
    ids = {r["id"] for s in data["sections"] for r in s["rows"]}
    out, unknown = {}, set()
    for p in (facts or {}).get("pulls", []):
        if not (p.get("merged") and p.get("merged_at")):
            continue
        at = utc(p["merged_at"])
        for rid, state, text in p.get("roadmap") or []:
            if rid not in ids:
                unknown.add((rid, p["number"]))
            elif edits is None or at > edits.get(rid, ""):
                out.setdefault(rid, []).append((at, p["number"], state, text))
    for rid, n in sorted(unknown):
        sys.stderr.write(f"roadmap_live: #{n} names roadmap row {rid}, which docs/roadmap.json lacks\n")
    return {k: sorted(v) for k, v in out.items()}


def apply_moves(r, said):
    """A row's written state and text after the pull requests that name it, in merge order."""
    for _, number, state, text in said:
        if state:
            r["state"] = state
        elif r["state"] == "planned":
            r["state"] = "active"
        if text:
            r["measure"] = f"{text} (#{number})"
        r.setdefault("_moved_by", []).append(number)


def milestone_counts(facts, n):
    """{"open", "closed"}: the issues of milestone n in the facts."""
    mine = [i for i in facts.get("issues", {}).values() if i.get("milestone") == n]
    return {"open": sum(1 for i in mine if i["state"] == "open"), "closed": sum(1 for i in mine if i["state"] == "closed")}


def derive(data, facts, head=None, edits=None):
    """A copy of the roadmap data with each row moved by the merged pull requests that name it (merged after
    `edits[row id]`, the row's last change in git; None: all), each linked row's state and measure read
    from `facts`, the unlinked rows marked, and `as_of` set to `head` (the newest commit) when there is one.
    `facts` None (GitHub could not be read) keeps every row as written and marks none."""
    out = copy.deepcopy(data)
    if head:
        out["as_of"], out["_head"] = head, True
    if facts is None:
        return out
    out["_live"] = True
    said = moves(out, facts, edits)
    for s in out["sections"]:
        for r in s["rows"]:
            apply_moves(r, said.get(r["id"], []))
            if r.get("links"):
                r["state"], counts = derive_row(r, facts)
                if counts:
                    r["measure"] = f"{counts}; {r['measure']}" if r.get("measure") else counts
            if roadmap.row_milestones(r):
                r["_ms"] = {n: milestone_counts(facts, n) for n in roadmap.row_milestones(r) if str(n) in facts.get("milestones", {})}
            if not roadmap.link_items(r) and r["state"] != "done":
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
    pages workflow wrote, GX_M1_FILE, and the GitHub facts), moved and linked rows derived, `as_of` the
    newest commit. Offline: the analytics counts only, nothing read from GitHub."""
    import roadmap
    import roadmap_sources
    facts = facts_for_build(offline)
    with open(data_path or roadmap.DATA, encoding="utf-8") as f:
        data = json.load(f)
    live = None if offline else {"m1": os.environ.get(roadmap_sources.M1_ENV), "facts": facts}
    bad = roadmap.milestone_problems(data, (facts or {}).get("milestones"))
    if bad:
        raise SystemExit("roadmap: the roadmap and GitHub milestones disagree:\n  " + "\n  ".join(bad))
    data = roadmap.measures(data, live)
    return derive(data, facts, None if offline else head_time(), None if facts is None else row_edits())


def published(live, commit=None):
    """The live roadmap as the site publishes it beside the page (roadmap-live.json): what a staleness check
    reads instead of the committed JSON."""
    return {"commit": commit or head_commit(), "as_of": live["as_of"], "live": bool(live.get("_live")),
            "rows": [{"id": r["id"], "section": s["name"], "state": r["state"], "measure": r["measure"],
                      **({"moved_by": r["_moved_by"]} if r.get("_moved_by") else {})}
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
