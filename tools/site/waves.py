#!/usr/bin/env python3
"""The "Waves" section of the roadmap page, generated from GitHub milestones and issues.

A wave is a milestone: past waves closed, the current and later ones open. The description is
one sentence on what the wave holds; a due date is the projected finish where one is set. A
dependency is a line `Depends on #N` in an issue body. Nothing is committed: the page is built
from the live issue list each time the site builds (tools/site/build.py, the pages workflow,
hourly), so there is no snapshot that a pull request would have to move.

The projection is measured, not typed. Throughput is the issues closed per day over the last
seven days; each wave's open count is spent at that rate in dependency order (waves with no
order between them go in milestone order), and a parked wave starts no earlier than its due
date. Every date it prints is an estimate.

  python3 tools/site/waves.py             print the section (Markdown)
  python3 tools/site/waves.py --out FILE  write it to FILE (the pages workflow, then build.py reads it),
                                          and the roadmap's live facts beside it (roadmap-live.json)

Offline (no token, no network) the section is a short note and the exit code is still 0.
"""
import datetime as dt
import html
import json
import os
import re
import subprocess
import sys
import urllib.parse
import urllib.request

REPO = "mtg-by-numbers/gaussian"
API = "https://api.github.com"
WINDOW_DAYS = 7
DEP = re.compile(r"(?im)^[ \t>*-]*depends on[ \t]+((?:#\d+(?:[ \t]*(?:,|and|&)[ \t]*)?[ \t]*)+)")
UNAVAILABLE = ("Waves are unavailable: the GitHub milestones and issues could not be read "
               "(no token or no network). The page shows them on the next build that can.")


# ---------------------------------------------------------------- reading GitHub

def token():
    t = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if t:
        return t
    try:
        out = subprocess.run(["gh", "auth", "token"], capture_output=True, text=True, timeout=10)
        return out.stdout.strip() if out.returncode == 0 else ""
    except (OSError, subprocess.SubprocessError):
        return ""


def get(path, tok, params=None):
    url = API + path + ("?" + urllib.parse.urlencode(params) if params else "")
    req = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "gaussian-site",
                                               **({"Authorization": f"Bearer {tok}"} if tok else {})})
    with urllib.request.urlopen(req, timeout=15) as r:
        return json.load(r)


def pages(path, tok, params, max_pages=20):
    out, n = [], 1
    while n <= max_pages:
        got = get(path, tok, {**params, "per_page": 100, "page": n})
        out += got
        if len(got) < 100:
            break
        n += 1
    return out


_ITEMS = {}


def items(tok, repo=REPO):
    """Every issue and pull request of the issues endpoint (state all), read once per run: the Waves
    section and the roadmap's live rows (tools/site/roadmap_live.py) share it."""
    if (tok, repo) not in _ITEMS:
        _ITEMS[(tok, repo)] = pages(f"/repos/{repo}/issues", tok, {"state": "all"}, 60)
    return _ITEMS[(tok, repo)]


def fetch(tok, repo=REPO, now=None):
    """(milestones, issues, merged_prs_in_window); raises on any failure."""
    now = now or dt.datetime.now(dt.timezone.utc)
    since = (now - dt.timedelta(days=WINDOW_DAYS)).strftime("%Y-%m-%d")
    ms = pages(f"/repos/{repo}/milestones", tok, {"state": "all"})
    issues = [i for i in items(tok, repo) if "pull_request" not in i]
    prs = get("/search/issues", tok, {"q": f"repo:{repo} is:pr is:merged merged:>={since}", "per_page": 1})
    return ms, issues, int(prs.get("total_count", 0))


# ---------------------------------------------------------------- the model

def when(text):
    return dt.datetime.fromisoformat(text.replace("Z", "+00:00")) if text else None


def depends(body):
    """Issue numbers named by `Depends on #N` lines of a body."""
    out = []
    for m in DEP.finditer(body or ""):
        out += [int(n) for n in re.findall(r"#(\d+)", m.group(1))]
    return sorted(set(out))


def build(milestones, issues):
    """Waves in milestone-number order, each with its open and closed issue numbers, and the issue
    dependencies. An open issue in no milestone goes to a wave of its own, shown last."""
    waves = {}
    for m in sorted(milestones, key=lambda m: m["number"]):
        waves[m["number"]] = {"number": m["number"], "title": m["title"], "state": m["state"],
                              "desc": (m.get("description") or "").strip(), "due": (m.get("due_on") or "")[:10] or None,
                              "open": [], "closed": [], "url": m.get("html_url")}
    loose = {"number": 0, "title": "No wave yet", "state": "open", "desc": "Open issues in no milestone.",
             "due": None, "open": [], "closed": [], "url": None}
    where, deps = {}, {}
    for i in sorted(issues, key=lambda i: i["number"]):
        ms = (i.get("milestone") or {}).get("number")
        w = waves.get(ms)
        if w is None:
            if i["state"] != "open":
                continue
            w = loose
        w["open" if i["state"] == "open" else "closed"].append(i["number"])
        where[i["number"]] = w["number"]
        d = depends(i.get("body"))
        if d:
            deps[i["number"]] = d
    out = list(waves.values())
    if loose["open"]:
        out.append(loose)
    for w in out:
        w["parked"] = "parked" in w["desc"].lower()
    return out, where, deps


def wave_edges(where, deps):
    """(from_wave, to_wave) pairs, `from` depending on `to`, and the issue pairs behind them."""
    pairs, wedges = [], {}
    for a, ds in sorted(deps.items()):
        for b in ds:
            if a in where and b in where and where[a] != where[b]:
                pairs.append((a, b))
                wedges.setdefault((where[a], where[b]), []).append((a, b))
    return sorted(wedges), pairs


def order(waves, edges):
    """Dependency order, a dependency before its dependant; ties in milestone order. A cycle never
    loops: the waves left on it are appended in milestone order and returned as `cycle`."""
    nums = [w["number"] for w in waves]
    need = {n: set() for n in nums}
    for a, b in edges:
        if a in need and b in need and a != b:
            need[a].add(b)
    done, out = set(), []
    while len(out) < len(nums):
        ready = [n for n in nums if n not in done and need[n] <= done]
        if not ready:
            rest = [n for n in nums if n not in done]
            return out + rest, rest
        done.add(ready[0])
        out.append(ready[0])
    return out, []


def rate_of(issues, now):
    """Issues closed per day over the last WINDOW_DAYS."""
    since = now - dt.timedelta(days=WINDOW_DAYS)
    n = sum(1 for i in issues if i["state"] != "open" and when(i.get("closed_at")) and when(i["closed_at"]) >= since)
    return n / WINDOW_DAYS


def project(waves, edges, rate, now):
    """Each wave's finish: the open counts of the waves up to it in dependency order spent at `rate`
    issues a day, and a parked wave not before its due date. Done waves and a zero rate give None."""
    seq, cycle = order(waves, edges)
    by = {w["number"]: w for w in waves}
    t, finish = now, {}
    for n in seq:
        w = by[n]
        if w["state"] == "closed" or not w["open"]:
            finish[n] = None
            continue
        if rate <= 0:
            finish[n] = None
            continue
        if w["parked"] and w["due"]:
            t = max(t, when(w["due"] + "T00:00:00Z"))
        t = t + dt.timedelta(days=len(w["open"]) / rate)
        finish[n] = t
    return finish, seq, cycle


# ---------------------------------------------------------------- rendering

def day(t):
    return t.strftime("%Y-%m-%d") if t else "n/a"


def label(w, finish):
    n = len(w["open"]) + len(w["closed"])
    est = f"<br/>~{day(finish)}" if finish else ""
    return f'W{w["number"]}["{short(w["title"])}<br/>{len(w["closed"])} of {n} closed{est}"]'


def short(text):
    return re.sub(r'["<>\[\]]', "", text)


def cls(w):
    if w["state"] == "closed" or (not w["open"] and w["closed"]):
        return "data"
    if w["parked"]:
        return "engine"
    return "key" if w["open"] and w["closed"] else "step"


def mermaid_waves(waves, wedges, finish):
    lines = ["flowchart LR"]
    for w in waves:
        lines.append(f"  {label(w, finish.get(w['number']))}:::{cls(w)}")
    for a, b in wedges:
        lines.append(f"  W{b} --> W{a}")
    return "\n".join(lines)


def mermaid_issues(waves, pairs, where):
    if not pairs:
        return ""
    used = sorted({n for p in pairs for n in p})
    by = {w["number"]: w for w in waves}
    lines = ["flowchart LR"]
    for wn in sorted({where[n] for n in used}):
        lines.append(f'  subgraph G{wn}["{short(by[wn]["title"])}"]')
        lines += [f'    I{n}["#{n}"]' for n in used if where[n] == wn]
        lines.append("  end")
    lines += [f"  I{b} --> I{a}" for a, b in pairs]
    return "\n".join(lines)


def bars(waves, finish):
    """Inline SVG: one stacked bar per wave, closed solid and open pale, the estimate at the end."""
    rows = [w for w in waves if w["open"] or w["closed"]]
    if not rows:
        return ""
    top = max(len(w["open"]) + len(w["closed"]) for w in rows) or 1
    left, width, h = 250, 360, 26
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {left + width + 150} {h * len(rows) + 8}" '
           f'role="img" aria-label="Issues closed and open in each wave" style="width:100%;max-width:760px;height:auto">']
    for k, w in enumerate(rows):
        y = k * h + 4
        c, o = len(w["closed"]), len(w["open"])
        cw, ow = width * c / top, width * o / top
        fg = "var(--engine,#5d6570)" if w["parked"] else "var(--accent,#2a6fdb)"
        out.append(f'<text x="0" y="{y + 15}" font-size="12" fill="var(--fg,#1c2128)">{html.escape(short(w["title"])[:38])}</text>')
        out.append(f'<rect x="{left}" y="{y + 3}" width="{cw:.1f}" height="14" rx="2" fill="{fg}"><title>{c} closed</title></rect>')
        out.append(f'<rect x="{left + cw:.1f}" y="{y + 3}" width="{ow:.1f}" height="14" rx="2" fill="{fg}" fill-opacity=".3">'
                   f"<title>{o} open</title></rect>")
        note = f"{c}/{c + o}" + (f" · ~{day(finish.get(w['number']))}" if finish.get(w["number"]) else "")
        out.append(f'<text x="{left + cw + ow + 6:.1f}" y="{y + 15}" font-size="11" fill="var(--muted,#5d6570)">{note}</text>')
    out.append("</svg>")
    return "".join(out)


def milestone_link(w, repo=REPO):
    if not w["number"]:
        return f"https://github.com/{repo}/issues?q=is%3Aissue+is%3Aopen+no%3Amilestone"
    return f"https://github.com/{repo}/milestone/{w['number']}"


def render(waves, where, deps, rate, prs_per_day, now, repo=REPO):
    wedges, pairs = wave_edges(where, deps)
    edges = [(a, b) for a, b in wedges]
    finish, seq, cycle = project(waves, edges, rate, now)
    openn = sum(len(w["open"]) for w in waves)
    done_w = sum(1 for w in waves if w["state"] == "closed")
    out = [f"{len(waves)} waves: {done_w} done, {len(waves) - done_w} open, {openn} open issues in all. "
           "Each wave is a [GitHub milestone](https://github.com/%s/milestones); "
           "a dependency is a `Depends on #N` line in an issue body. Finish dates are **estimates**." % repo, ""]
    out += ["### Waves, issues closed and open", "", bars(waves, finish), "", "### Dependencies between waves", "",
            "An arrow runs from a wave to the wave that needs it. Solid fill: done. Dashed: parked.", "",
            "```mermaid", mermaid_waves(waves, wedges, finish), "```", ""]
    iss = mermaid_issues(waves, pairs, where)
    if iss:
        out += ["### Dependencies between issues across waves", "", "```mermaid", iss, "```", ""]
    out += ["<details>", f"<summary>Full numbers: every wave, {len(waves)} rows</summary>", "",
            "| Wave | State | Contains | Open | Closed | Due | Projected finish |", "|---|---|---|---:|---:|---|---|"]
    for n in seq:
        w = next(x for x in waves if x["number"] == n)
        link = milestone_link(w, repo)
        fin = day(finish.get(n)) if finish.get(n) else ("done" if w["state"] == "closed" else "n/a")
        if w["parked"]:
            fin += " (parked)"
        state = "closed" if w["state"] == "closed" else "open"
        out.append(f'| [{short(w["title"])}]({link}) | {state} | {w["desc"].replace("|", "/") or "no description"} | '
                   f'[{len(w["open"])}]({link}?closed=0) | [{len(w["closed"])}]({link}?closed=1) | {w["due"] or "none"} | {fin} |')
    out += ["", "</details>", "", "### How the dates are projected", "",
            f"Throughput is measured over the last {WINDOW_DAYS} days: **{rate:.1f} issues closed a day** and "
            f"**{prs_per_day:.1f} pull requests merged a day**. Each open wave's open issue count is spent at the "
            "issue rate, one wave after another in dependency order (a wave after the ones it depends on, ties "
            "in milestone order); a parked wave starts no earlier than its due date. The result is an estimate "
            "that moves with the rate and with the issues filed: new issues push later waves out. "
            f"Computed {now:%Y-%m-%d %H:%M} UTC."]
    if cycle:
        out += ["", "A dependency cycle was found between waves " + ", ".join(short(next(w["title"] for w in waves if w["number"] == n)) for n in cycle)
                + "; they are ordered by number."]
    return "\n".join(out) + "\n"


def section(now=None, tok=None, fetcher=fetch, repo=REPO):
    """The generated Markdown, or the offline note. Never raises."""
    now = now or dt.datetime.now(dt.timezone.utc)
    try:
        tok = token() if tok is None else tok
        ms, issues, prs = fetcher(tok)
        waves, where, deps = build(ms, issues)
        if not waves:
            return "No waves are defined yet: the repository has no milestones.\n"
        return render(waves, where, deps, rate_of(issues, now), prs / WINDOW_DAYS, now, repo)
    except Exception as e:  # noqa: BLE001  (a page build must never fail on the network)
        sys.stderr.write(f"waves: {type(e).__name__}: {e}\n")
        return UNAVAILABLE + "\n"


def live_facts(out, tok=None, fetcher=None):
    """Beside the --out file, the roadmap's live facts (tools/site/roadmap_live.py), so the build step,
    which has no token, draws each linked row's state. On any failure the file is not written and the
    build draws the roadmap as committed. Never raises."""
    import roadmap_live
    try:
        tok = token() if tok is None else tok
        facts = fetcher(tok) if fetcher else roadmap_live.fetch(tok, issue_items=items(tok))
        with open(os.path.join(os.path.dirname(os.path.abspath(out)), roadmap_live.FACTS_NAME), "w", encoding="utf-8") as f:
            json.dump(facts, f, separators=(",", ":"))
        return True
    except Exception as e:  # noqa: BLE001  (a page build must never fail on the network)
        sys.stderr.write(f"waves: roadmap facts: {type(e).__name__}: {e}\n")
        return False


def main(argv):
    text = section()
    if "--out" in argv:
        out = argv[argv.index("--out") + 1]
        with open(out, "w", encoding="utf-8") as f:
            f.write(text)
        live_facts(out)
    else:
        sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
