#!/usr/bin/env python3
"""gaussian's analytics: one row of measures per commit, the history file and its page.

The design is docs/hld/19-analytics.md. A row holds counts and kind names only, never card
names or text. Sources, all in the repo: the CR ledger (gx-ledger's .spike/ledger.tsv), the
scenario files and the mutation catalogue, the card census (the test run's counts; the floors in
crates/gx-compile/tests/census.counts when no run), the bench baseline (docs/hld/spec/bench-baseline.json)
and the review reports (docs/reports/*.md).

  python3 -I tools/analytics/analytics.py snapshot [--no-run] [--commit SHA] [--date ISO] [--pr N]
        measure the working tree (runs gx-ledger and the census test unless --no-run), put
        its row in docs/hld/spec/analytics.json, then write the page and the roadmap
  python3 -I tools/analytics/analytics.py backfill (--git-log [REV] | COMMIT ...)
        add a row per merge commit from git (`git log`, `git show`, `git ls-tree`, read only);
        a commit already in the file keeps its row and gains only a missing date or PR
  python3 -I tools/analytics/analytics.py page      write docs/analytics.md, docs/analytics/*.md and the charts
  python3 -I tools/analytics/analytics.py --check   exit 1 if the page or a chart is stale
  python3 -I tools/analytics/analytics.py support [OUT]
        per-card status rows (engine gaussian): carddb support shards under OUT/tree and the
        same rows for `carddb put support` in OUT/support-put.tsv (default OUT .spike/carddb,
        gitignored); never published by this tool
"""
import concurrent.futures
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
import charts  # noqa: E402  (one chart system)
import manifest  # noqa: E402  (one row per published number: docs/hld/spec/bench-manifest.json)

DATA = os.path.join(ROOT, "docs", "hld", "spec", "analytics.json")
PAGE = os.path.join(ROOT, "docs", "analytics.md")
IMG = {"ledger": os.path.join(ROOT, "docs", "img", "analytics-ledger.svg"),
       "census": os.path.join(ROOT, "docs", "img", "analytics-census.svg")}
LEDGER_TSV = os.path.join(ROOT, ".spike", "ledger.tsv")
STATUSES = ["follows", "partial", "not-impl", "n/a", "deferred"]
SEVERITIES = ["blocker", "fix-soon", "later", "nit", "perf"]
SECTIONS = {"1": "Game concepts", "2": "Parts of a card", "3": "Card types", "4": "Zones",
            "5": "Turn structure", "6": "Spells, abilities, effects", "7": "Additional rules",
            "8": "Multiplayer", "9": "Casual variants"}
MUTANTS = "crates/gx-scenario/src/run/engine/mutant.rs"
CENSUS = "crates/gx-compile/tests/census.counts"
BENCH = "docs/hld/spec/bench-baseline.json"
KEY_BENCHES = ["transition", "cast_resolve", "fork", "search_mark", "legal", "real_game"]
TOP = 10


# ---------------------------------------------------------------- trees


class WorkTree:
    """The files of a checkout, read from disk."""

    def __init__(self, root=ROOT):
        self.root = root

    def read(self, rel):
        try:
            with open(os.path.join(self.root, rel)) as f:
                return f.read()
        except OSError:
            return None

    def list(self, rel):
        out = []
        for d, _, files in os.walk(os.path.join(self.root, rel)):
            out.extend(os.path.relpath(os.path.join(d, f), self.root) for f in files)
        return sorted(out)


class GitTree:
    """The files of one commit, read through git (read only)."""

    def __init__(self, commit, root=ROOT):
        self.commit, self.root = commit, root

    def _git(self, *args):
        p = subprocess.run(["git", "-C", self.root, *args], capture_output=True, text=True)
        return p.stdout if p.returncode == 0 else None

    def read(self, rel):
        return self._git("show", f"{self.commit}:{rel}")

    def list(self, rel):
        out = self._git("ls-tree", "-r", "--name-only", self.commit, "--", rel)
        return sorted(out.split()) if out else []


def head_commit(root=ROOT):
    """HEAD's sha read from the git files (no git process), else None."""
    try:
        gitdir = os.path.join(root, ".git")
        if os.path.isfile(gitdir):
            gitdir = open(gitdir).read().split("gitdir:", 1)[1].strip()
        common = gitdir
        if os.path.exists(os.path.join(gitdir, "commondir")):
            common = os.path.normpath(os.path.join(gitdir, open(os.path.join(gitdir, "commondir")).read().strip()))
        head = open(os.path.join(gitdir, "HEAD")).read().strip()
        if not head.startswith("ref:"):
            return head
        ref = head.split(None, 1)[1]
        for base in (gitdir, common):
            p = os.path.join(base, ref)
            if os.path.exists(p):
                return open(p).read().strip()
        for line in open(os.path.join(common, "packed-refs")):
            if line.rstrip().endswith(" " + ref):
                return line.split()[0]
    except (OSError, IndexError):
        return None
    return None


# ---------------------------------------------------------------- measures


def ledger_from_tsv(text, source="gx-ledger"):
    """Status counts overall and by CR section, from gx-ledger's report. The two newest counts,
    `unproven` and `partial_four_seat_only`, are added only when the report carries the `dry`
    column (the newest one does): an older report leaves them out rather than reading zero, so
    the page can say "n/a" and the compliance page leaves its tile out."""
    if not text:
        return None
    lines = text.strip().split("\n")
    head = lines[0].split("\t")
    if head[:2] != ["cr", "status"]:
        return None
    four, dry = (head.index(n) if n in head else None for n in ("four_seat", "dry"))
    fail = head.index("fail") if "fail" in head else None
    out = {"source": source, "ids": 0, **dict.fromkeys(STATUSES, 0), "four_seat_needed": 0, "sections": {}}
    if dry is not None:
        out["unproven"] = 0
        if four is not None:
            out["partial_four_seat_only"] = 0
    for line in lines[1:]:
        c = line.split("\t")
        status = c[1]
        out["ids"] += 1
        out[status] = out.get(status, 0) + 1
        sec = out["sections"].setdefault(c[0][0], dict.fromkeys(STATUSES, 0))
        sec[status] = sec.get(status, 0) + 1
        if four is not None and c[four] == "needed":
            out["four_seat_needed"] += 1
        if dry is not None and fail is not None and int(c[fail]) == 0:
            # a not-impl id whose citing scenarios all ran dry: one mutant away from follows
            if status == "not-impl" and int(c[dry]) > 0:
                out["unproven"] += 1
            # a partial id that only lacks a four-seat pass (a one-seat pass, no fail)
            if four is not None and status == "partial" and c[four] == "needed":
                out["partial_four_seat_only"] += 1
    return out


def ledger_from_roadmap(text):
    """History before the writer: the typed ledger count in docs/roadmap.json, if any."""
    m = re.search(r'"(\d[\d,]*) of (\d[\d,]*) rule ids"', text or "")
    if not m:
        return None
    n = lambda s: int(s.replace(",", ""))  # noqa: E731
    return {"source": "roadmap.json", "ids": n(m.group(2)), "follows": n(m.group(1))}


COUNTS = ("cards", "lowered", "compiled")


def census_counts(stdout):
    """The three live counts the census test prints under its `census:` line, or None."""
    got = {}
    for line in stdout.split("\n"):
        m = re.fullmatch(r"(cards|lowered|compiled)\t(\d+)", line)
        if m:
            got[m.group(1)] = int(m.group(2))
    return got if len(got) == len(COUNTS) else None


def census(text, run=None, counts=None):
    """The census row: card, lowered and compiled counts. With `counts` (a run's printed lines)
    they are the live counts, `source` is "run", and the pinned floors are kept as `floors` only
    when they differ; without, the floors file's counts stand and `source` is "floors". The top
    refusing kinds are not pinned (the file holds floors only); they come from the run's lines."""
    if not text:
        return None
    out = {"top": []}
    for line in text.strip().split("\n"):
        w = line.split("\t")
        if w[0] in COUNTS:
            out[w[0]] = int(w[1])
        elif w[0] == "top" and len(out["top"]) < TOP:
            out["top"].append([w[1], int(w[2])])
    out["source"] = "floors"
    if counts:
        floors = {k: out.get(k) for k in COUNTS}
        out.update(counts)
        out["source"] = "run"
        if floors != counts:
            out["floors"] = floors
    if run:
        # `top` lives in census.top only (doc 19); the rest of the run is kept when it has rows
        if not out["top"]:
            out["top"] = run.get("top", [])[:TOP]
        rest = {k: v for k, v in run.items() if k != "top"}
        if any(rest.values()):
            out["run"] = rest
    return out


def census_run(stdout):
    """The census test's printed lines: top refusing kinds, sole kinds (cards one gap unlocks), compile refusals, families."""
    run = {"top": [], "sole": [], "compile": [], "families": [], "kinds": [], "alone": []}
    keys = {"top": "top", "sole": "sole", "compile": "compile", "family": "families", "kind": "kinds", "alone": "alone"}
    for line in stdout.split("\n"):
        m = re.match(r"census: (top|sole|compile|family|kind|alone) (.+)\t(\d+)$", line)
        if m:
            run[keys[m.group(1)]].append([m.group(2), int(m.group(3))])
    for k in run:
        # every reason is kept for the page's full list; the other lists are top tens
        run[k] = sorted(run[k], key=lambda kv: (-kv[1], kv[0]))[:None if k in ("kinds", "alone") else TOP]
    return run if any(run.values()) else None


def step_of(kind):
    """Which step refuses a card for this reason: the front end, the engine or the compiler."""
    if kind.startswith("engine:"):
        return "engine"
    if kind.startswith(("compile:", "shape:")):
        return "compiler"
    return "front end"


def every_reason(run):
    """The page's full list of reasons a card does not compile, one closed fold per step."""
    alone = dict(map(tuple, run.get("alone") or []))
    steps = {"front end": [], "engine": [], "compiler": []}
    for k, n in run.get("kinds") or []:
        steps[step_of(k)].append([k, n, alone.get(k, 0)])
    titles = {"front end": "Front end: kinds it does not lower yet",
              "engine": "Engine: what lowered cards still need",
              "compiler": "Compiler: shapes it refuses"}
    out = []
    for step, rows in steps.items():
        if not rows:
            continue
        out += fold(f"Every reason, {titles[step]}", ["Kind", "In rules text", "Cards", "Only gap"],
                    [[breakable(k), KIND_WORDS.get(k, plain(k)), num(n), num(s) if s else ""] for k, n, s in rows])
    return out


def breakable(kind):
    """A kind as inline code that may wrap after `::` and before each capital, so a long name
    (some run past 60 letters) never widens the table past the page."""
    esc = kind.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    return "<code>" + re.sub(r"(?<=::)|(?<=[a-z])(?=[A-Z])", "<wbr>", esc) + "</code>"


def plain(kind):
    """A kind's own words when it has no entry in KIND_WORDS: `engine:mechanic Kicker` is the
    keyword Kicker; `Operand::Foo` names its node; the rest is left empty."""
    m = re.match(r"engine:mechanic (\w+)$", kind)
    if m:
        return f"the keyword {re.sub(r'(?<!^)(?=[A-Z])', ' ', m.group(1)).lower()}"
    if kind.startswith("engine:"):
        return kind[len("engine:"):]
    return ""


def bench(text):
    """The committed baseline: its commit and instructions per unit by bench and seat count."""
    if not text:
        return None
    d = json.loads(text)
    rows = {f'{r["bench"]}/{r["seats"]}': r["instructions"] for r in d.get("results", [])
            if r.get("instructions") is not None}
    return {"baseline": (d.get("commit") or "")[:12], "backend": d.get("backend"), "rows": rows}


def table_after(lines, i):
    rows = []
    for line in lines[i:]:
        if not line.startswith("|"):
            break
        rows.append([c.strip() for c in line.strip().strip("|").split("|")])
    return rows[0], rows[2:]


def report(text):
    """One report's Filed field and its findings by severity (the reports index's reading)."""
    lines = text.split("\n")
    meta = {"filed": "", "counts": {}}
    for i, line in enumerate(lines):
        if not line.startswith("|") or (i and lines[i - 1].startswith("|")):
            continue
        head, rows = table_after(lines, i)
        low = [h.lower() for h in head]
        if low[:2] == ["field", "value"]:
            for r in rows:
                if r[0].lower() == "filed" and len(r) > 1:
                    meta["filed"] = r[1]
        elif "severity" in low:
            col = low.index("severity")
            for r in rows:
                sev = r[col].strip("*` ").lower() if col < len(r) else ""
                # "fix-soon (blocker before ...)" counts as its leading severity
                sev = next((s for s in SEVERITIES if sev.startswith(s)), sev)
                meta["counts"][sev] = meta["counts"].get(sev, 0) + 1
    return meta


def reviews(tree):
    # The reviews lived in docs/reports/ until they moved to docs/history/reports/; older trees hold the first.
    rels = [r for d in ("docs/reports", "docs/history/reports") for r in tree.list(d)
            if re.fullmatch(re.escape(d) + r"/[^/]+\.md", r) and not r.endswith("README.md")]
    metas = []
    for rel in rels:
        m = report(tree.read(rel) or "")
        m["report"] = os.path.basename(rel)[:-3]
        metas.append(m)
    findings = dict.fromkeys(SEVERITIES, 0)
    for m in metas:
        for k, v in m["counts"].items():
            findings[k] = findings.get(k, 0) + v
    main = sorted((m for m in metas if m["report"].startswith("review-main-")),
                  key=lambda m: (m["filed"], m["report"]))
    latest = None
    if main:
        m = main[-1]
        latest = {"report": m["report"], "filed": m["filed"],
                  "blocker": m["counts"].get("blocker", 0), "fix-soon": m["counts"].get("fix-soon", 0)}
    return {"reports": len(metas), "findings": findings, "latest_main": latest}


def mutants(tree):
    text = tree.read(MUTANTS) or ""
    m = re.search(r"ALL: \[\(Mutation, [^\]]*\]\); (\d+)\]", text)
    if m:
        return int(m.group(1))
    # Since the list became a slice (no length to edit on every append): count its entries.
    at = text.find("pub const ALL:")
    if at >= 0:
        body = text[at:text.find("\n    ];", at)]
        return len(re.findall(r"\bMutation::\w+,", body)) or None
    if not text:
        return None  # before the mutation catalogue existed
    # Since scen-split: each group file under mutant/ has its own `pub const ALL` rows.
    files = [f for f in tree.list(MUTANTS[:-len(".rs")]) if f.endswith(".rs")]
    if not files:
        return None  # an earlier tree: no group files yet
    n = sum(mutant_rows(f, tree.read(f) or "") for f in files)
    if not n:
        raise SystemExit(f"analytics: no mutant ALL rows in {len(files)} group files under {MUTANTS[:-3]}/")
    return n


def mutant_rows(name, text):
    """The `(M::Variant, ...)` rows of the `pub const ALL` table in one group file: the table
    ends at the first `];`, whether it is one line, many, or has rustfmt-wrapped tuples."""
    at = text.find("pub const ALL:")
    if at < 0:
        return 0
    end = text.find("];", at)
    if end < 0:
        raise SystemExit(f"analytics: {name}: `pub const ALL` has no closing `];`")
    return len(re.findall(r"\(\s*M::\w+,", text[at:end]))


def scenarios(tree):
    return len([r for r in tree.list("scenarios") if r.endswith(".scn")])


def row(tree, commit, date=None, pr=None, ledger=None, census_extra=None, counts=None):
    """One row of measures for a tree."""
    if ledger is None:
        ledger = ledger_from_roadmap(tree.read("docs/roadmap.json"))
    return {"commit": commit, "date": date, "pr": pr, "ledger": ledger,
            "scenarios": scenarios(tree), "mutants": mutants(tree),
            "census": census(tree.read(CENSUS), census_extra, counts), "bench": bench(tree.read(BENCH)),
            "reviews": reviews(tree)}


# ---------------------------------------------------------------- history file


def load():
    try:
        with open(DATA) as f:
            return json.load(f)
    except OSError:
        return {"schema": 1, "rows": []}


def order(rows):
    """Dated rows by date (stable), then undated ones in the order met."""
    dated = sorted((r for r in rows if r.get("date")), key=lambda r: r["date"])
    out = dated + [r for r in rows if not r.get("date")]
    # the census run's kind lists are kept on the newest row only, so a row stays small
    for r in out[:-1]:
        (r.get("census") or {}).pop("run", None)
    return out


def dump(data):
    rows = ",\n".join("    " + json.dumps(r, sort_keys=True) for r in data["rows"])
    return ('{\n  "schema": 1,\n  "doc": "docs/hld/19-analytics.md: one row per commit, counts and kind names only",\n'
            f'  "rows": [\n{rows}\n  ]\n}}\n')


def put(data, new, replace):
    """Adds a row keyed by commit. `replace` overwrites an existing row (a fresh measurement of
    the same commit); otherwise an existing row keeps its measures and gains a missing date or PR."""
    for i, r in enumerate(data["rows"]):
        if r["commit"] == new["commit"]:
            if replace:
                new["date"] = new["date"] or r.get("date")
                new["pr"] = new["pr"] or r.get("pr")
                # a --no-run measurement keeps the census run of the same census floors
                old, cur = r.get("census") or {}, new.get("census") or {}
                same = all(old.get(k) == cur.get(k) for k in COUNTS)
                if cur and "run" not in cur and "run" in old and same:
                    cur["run"] = old["run"]
                if cur and not cur.get("top") and old.get("top") and same:
                    cur["top"] = old["top"]
                data["rows"][i] = new
            else:
                r["date"] = r.get("date") or new["date"]
                r["pr"] = r.get("pr") or new["pr"]
            break
    else:
        data["rows"].append(new)
    data["rows"] = order(data["rows"])


# ---------------------------------------------------------------- the page


def num(v):
    return "n/a" if v is None else f"{v:,}"


def thin(labels, keep=8):
    """Axis labels: every one when few, else about `keep` evenly spaced, always the last.
    A kept label closer than a full step to the last is dropped, so the last two never overlap."""
    if len(labels) <= keep:
        return labels
    step = -(-len(labels) // keep)
    last = len(labels) - 1
    return [l if i == last or (i % step == 0 and last - i >= step) else ""
            for i, l in enumerate(labels)]


def picture(rows):
    """The two trend charts over the history."""
    led = [r for r in rows if r.get("ledger")]
    cen = [r for r in rows if r.get("census")]
    out = {}
    out["ledger"] = charts.trend(
        "CR ledger: rule ids that follow", "rule ids", thin([r["commit"][:7] for r in led]),
        {"follows": [r["ledger"].get("follows") for r in led],
         "partial": [r["ledger"].get("partial") for r in led]},
        log=False, note="follows: a passing scenario cites the id and a mutant fails it") + "\n"
    out["census"] = charts.trend(
        "Card census: pool cards that lower and compile", "cards", thin([r["commit"][:7] for r in cen]),
        {"lowered": [r["census"].get("lowered") for r in cen],
         "compiled": [r["census"].get("compiled") for r in cen]},
        log=False, note="Commander-legal pool of the pinned parser release") + "\n"
    return out


def against(rows, get):
    """(value, short commit) of the newest row in `rows` that carries the measure `get` reads, else None."""
    for r in reversed(rows):
        v = get(r)
        if v is not None:
            return v, r["commit"][:7]
    return None


def delta(now, before, bare=False):
    """The change since the newest earlier row that carries the measure, as words. `before` is
    `against`'s pair; `bare` leaves the commit off (a second figure sharing the first's)."""
    if now is None or before is None:
        return "no earlier row"
    d, short = now - before[0], f" since <code>{before[1]}</code>"
    if bare:
        short = ""
    return ("unchanged" if d == 0 else f"{'+' if d > 0 else '-'}{abs(d):,}") + short


def pair(a, b, label):
    """Two figures' deltas as one phrase; the commit is named once when both compare with the same row."""
    same = a[1] is not None and b[1] is not None and a[1][1] == b[1][1]
    return f"{delta(*a)}; {label} {delta(*b, bare=same)}"


def bench4(r):
    v = ((r or {}).get("bench") or {}).get("rows", {}).get("transition/4")
    return round(v) if v else None


def tiles(now, earlier):
    """Stat tiles for the headline measures of the newest row: raw HTML the site styles (.stats).
    `earlier` is the rows before it; each tile compares with the newest of them that has its measure."""
    g = lambda r, k, sub: ((r or {}).get(k) or {}).get(sub)  # noqa: E731
    gk = lambda k, sub: (lambda r: g(r, k, sub))  # noqa: E731
    rv = lambda r: (r.get("reviews") or {})  # noqa: E731
    blocker = lambda r: (rv(r).get("findings") or {}).get("blocker")  # noqa: E731
    cmp_ = lambda value, get: (value, against(earlier, get))  # noqa: E731
    sc, mu = cmp_(now.get("scenarios"), lambda r: r.get("scenarios")), cmp_(now.get("mutants"), lambda r: r.get("mutants"))
    rp, bl = cmp_(rv(now).get("reports"), lambda r: rv(r).get("reports")), cmp_(blocker(now), blocker)
    items = [
        ("Rule ids that follow", num(g(now, "ledger", "follows")), f"of {num(g(now, 'ledger', 'ids'))} rule ids",
         delta(*cmp_(g(now, "ledger", "follows"), gk("ledger", "follows"))), "rule-ledger"),
        ("Scenarios", num(now.get("scenarios")), f"and {num(now.get('mutants'))} mutants",
         pair(sc, mu, "mutants"), "rule-ledger"),
        ("Pool cards that lower", num(g(now, "census", "lowered")), f"of {num(g(now, 'census', 'cards'))} pool cards",
         delta(*cmp_(g(now, "census", "lowered"), gk("census", "lowered"))), "card-reach"),
        ("Pool cards that compile", num(g(now, "census", "compiled")), "of the cards that lower",
         delta(*cmp_(g(now, "census", "compiled"), gk("census", "compiled"))), "card-reach"),
        ("Instructions per decision", num(bench4(now)), "four seats, bench baseline",
         delta(*cmp_(bench4(now), bench4)), "bench"),
        ("Review reports", num(rv(now).get("reports")), f"{num(blocker(now))} blockers filed",
         pair(rp, bl, "blockers"), "reviews"),
    ]
    out = ['<div class="stats cols3">']
    for q, v, unit, change, href in items:
        out.append(f'<a class="stat" href="{HOME[href]}#{href}"><span class="stat-q">{q}</span>'
                   f'<span class="stat-v">{v}</span><span class="stat-u">{unit}</span>'
                   f'<span class="stat-c">{change}</span></a>')
    out.append("</div>")
    return ["".join(out)]


def table_fold(now, first):
    led, cen, bch, rev = now.get("ledger") or {}, now.get("census") or {}, now.get("bench") or {}, now.get("reviews") or {}
    led0, cen0 = (first.get("ledger") or {}), (first.get("census") or {})
    b0 = bench4(first)
    rev0 = first.get("reviews") or {}
    body = [
        ["Rule ids that follow", f"{num(led.get('follows'))} of {num(led.get('ids'))}", num(led0.get('follows')), "`gx-ledger`"],
        ["Rule ids partial, not-impl", f"{num(led.get('partial'))}, {num(led.get('not-impl'))}", f"{num(led0.get('partial'))}, {num(led0.get('not-impl'))}", "`gx-ledger`"],
    ]
    # the two counts the newest ledger reports: a row from before them keeps the table's shape
    if "unproven" in led:
        body.append(["Rule ids tested but unproven (dry scenarios only)", num(led.get("unproven")),
                     num(led0.get("unproven")), "`gx-ledger`"])
    body += [
        ["Rule ids n/a, deferred", f"{num(led.get('n/a'))}, {num(led.get('deferred'))}", f"{num(led0.get('n/a'))}, {num(led0.get('deferred'))}", "`gx-ledger`"],
        ["Multiplayer ids still needing a four-seat pass", num(led.get('four_seat_needed')), num(led0.get('four_seat_needed')), "`gx-ledger`"],
    ]
    if "partial_four_seat_only" in led:
        body.append(["Partial ids that only lack a four-seat pass", num(led.get("partial_four_seat_only")),
                     num(led0.get("partial_four_seat_only")), "`gx-ledger`"])
    body += [
        ["Scenarios, mutants", f"{num(now.get('scenarios'))}, {num(now.get('mutants'))}", f"{num(first.get('scenarios'))}, {num(first.get('mutants'))}", "`scenarios/`, mutation catalogue"],
        ["Pool cards that lower", f"{num(cen.get('lowered'))} of {num(cen.get('cards'))}", num(cen0.get('lowered')), "census run"],
        ["Pool cards that compile", num(cen.get('compiled')), num(cen0.get('compiled')), "census run"],
        ["Instructions per decision, four seats", num(bench4(now)), num(b0), "bench baseline"],
        ["Review reports, blockers filed", f"{num(rev.get('reports'))}, {num((rev.get('findings') or {}).get('blocker'))}",
         f"{num(rev0.get('reports'))}, {num((rev0.get('findings') or {}).get('blocker'))}", "`docs/reports/`"],
    ]
    out = fold("Full numbers: every measure", ["Measure", "Now", "First row", "Source"], body)
    return out


def fold(summary, head, rows):
    body = [f"| {' | '.join(head)} |", "|" + "---|" * len(head)]
    body += [f"| {' | '.join(str(c) for c in r)} |" for r in rows]
    return ["<details>", f"<summary>{summary}: {len(rows)} rows</summary>", ""] + body + ["", "</details>", ""]


# What a refusing kind stands for in a card's rules text. A kind with no entry shows an empty cell.
KIND_WORDS = {
    "Instruction::If": '"if ..., do this": a conditional instruction',
    "Ability::Mechanic": "a keyword ability the front end has no expansion for yet",
    "Condition::Compare": 'a test on a number: "3 or less", "two or more"',
    "Count::UpTo": '"up to N" targets or choices',
    "ObjectSet::Selected": '"the chosen cards": what an earlier instruction picked',
    "Operation::ModifyEvent": 'changing an event as it happens: "enters with a counter"',
    "Change::Rule": 'a rule a static ability changes: "can\'t block"',
    "Instruction::Optional": '"you may"',
    "Ability::Replacement": '"if ... would ..., instead": a replacement ability',
    "MovementDestination::Battlefield": '"put ... onto the battlefield"',
}


def share(n, of):
    return f"{100 * n / of:.1f}%" if of else "n/a"


def reach(cen):
    """The Card reach section's opening: where the cards come from, the two steps a card must
    pass, the gap between the release and what compiles, and how to read the tables under it."""
    cards, low, comp = cen.get("cards"), cen.get("lowered"), cen.get("compiled")
    out = ["Every card comes from [oracle-grammar](hld/02-ir-program-filters.md), which parses Oracle text",
           "into a tree of typed nodes; no card is written by hand. A node's type is its *kind*:",
           "`Instruction::If` is an \"if\" in the rules text. A card plays only when every kind it uses",
           "passes two steps.", ""]
    if not (cards and low is not None and comp is not None):
        return out
    out += ["| Step | Cards | Of the release | A card stops here when |",
            "|---|---:|---:|---|",
            f"| In the card release | {num(cards)} | 100% | |",
            f"| Lowered by the front end | {num(low)} | {share(low, cards)} |"
            " it uses a kind the front end does not lower yet |",
            f"| Compiled for the engine | {num(comp)} | {share(comp, cards)} |"
            " it lowers, but needs something the engine lacks (the `engine:` rows below) |", "",
            f"**The gap is {num(cards - comp)} cards ({share(cards - comp, cards)} of the release).**"
            f" {num(cards - low)} of them stop at the first step: the front end refuses a whole card at the",
            "first kind it cannot lower, because a card that plays in part plays wrong without saying so.",
            "The gap is kinds not built yet. It is not a parsing fault: the grammar already reads these cards.", "",
            "How to read the tables:", "",
            "- **Top refusing kinds** counts a blocked card under every kind it lacks, so the rows overlap",
            "  and add up to more than the release. Lowering the first row frees far fewer cards than its",
            "  count, because most of those cards lack other kinds too.",
            "- **Cards one gap unlocks** counts the cards where that kind is the only one missing: what one",
            "  change frees by itself.",
            "- One change usually delivers several kinds together (\"if\", its comparison and \"you may\"),",
            "  so cards lacking two or three related kinds are freed in one step.", ""]
    fl = cen.get("floors")
    if fl:
        out += [f"The pinned floors are {num(fl.get('cards'))}, {num(fl.get('lowered'))}, {num(fl.get('compiled'))};"
                " the next re-pin raises them.", ""]
    return out


# The detail pages under docs/analytics/: file stem, page title, nav title. The summary page is
# docs/analytics.md; each detail page holds whole sections of what the build measures.
DETAIL = [("rule-ledger", "Analytics: the rule ledger", "Rule ledger"),
          ("card-reach", "Analytics: card reach", "Card reach"),
          ("bench-reviews", "Analytics: bench, reviews and merges", "Bench, reviews, merges")]
DETAIL_DIR = os.path.join(ROOT, "docs", "analytics")
# A tile on the summary page links to the section on its detail page.
HOME = {"rule-ledger": "analytics/rule-ledger.html", "card-reach": "analytics/card-reach.html",
        "bench": "analytics/bench-reviews.html", "reviews": "analytics/bench-reviews.html"}


def detail_path(stem):
    return os.path.join(DETAIL_DIR, stem + ".md")


def text(data):
    """The summary page: the newest row, the trend charts, and where each measure's detail is."""
    return page_texts(data)["summary"]


def page_texts(data):
    """{"summary": text, stem: text of each detail page}, each without its provenance footer."""
    rows = data["rows"]
    now = rows[-1] if rows else None
    first = rows[0] if rows else None
    out = ["# Analytics: the build's measures over time", "",
           "A frozen history of what gaussian measured per commit until the snapshots stopped (the latest row is",
           "below); nothing re-measures it on a merge. The current daily counts are the evidence section of",
           "[compliance](compliance.md). The target is rule coverage: the [CR ledger](hld/16-scenarios.md)",
           "leads, and card counts measure reach. The data is [`analytics.json`](hld/spec/analytics.json), one",
           "row per commit; the design is [analytics](hld/19-analytics.md).", ""]
    if not now:
        return {"summary": "\n".join(out + ["No rows yet: run `python3 -I tools/analytics/analytics.py snapshot`.", ""])}
    led, cen, bch, rev = now.get("ledger") or {}, now.get("census") or {}, now.get("bench") or {}, now.get("reviews") or {}
    stamp = f"`{now['commit'][:7]}`" + (f", {now['date'][:16].replace('T', ' ')}" if now.get("date") else "")
    out += [f"Latest row: commit {stamp}; {len(rows)} row{'s' if len(rows) != 1 else ''} of history since "
            f"`{first['commit'][:7]}`.", "",
            ""]
    out += tiles(now, rows[:-1])
    out += [""]
    out += table_fold(now, first)
    out += ["## Trends", "",
            "![CR ledger: rule ids that follow](img/analytics-ledger.svg)", "",
            "![Card census: pool cards that lower and compile](img/analytics-census.svg)", "",
            "## The measures", "",
            "| Page | What it holds |", "|---|---|",
            "| [Rule ledger](analytics/rule-ledger.md) | rule ids by status, and today's row split by CR section |",
            "| [Card reach](analytics/card-reach.md) | pool cards that lower and compile, and every reason a card does not |",
            "| [Bench, reviews and merges](analytics/bench-reviews.md) | instructions per unit, review findings, pull requests merged per day |",
            ""]
    out += ["## Keeping it current", "",
            "```sh",
            "python3 -I tools/analytics/analytics.py snapshot          # measure the tree, add its row, write these pages",
            "python3 -I tools/analytics/analytics.py backfill --git-log  # a row per merge on main, from git (read only)",
            "python3 -I tools/analytics/analytics.py --check            # the gate: these pages match the data",
            "```", ""]

    def head(title, what):
        return [f"# {title}", "", f"{what} Part of [analytics](../analytics.md); the newest row is {stamp}.", ""]

    # one source (#4807): the ledger's numbers, by status and CR section, and their burndown live on the
    # compliance page, written from the evidence row (tools/analytics/evidence.py); this page only points there
    ledger = ["# Analytics: the rule ledger", "",
              "A rule id follows only when a passing scenario cites it and a deliberately wrong engine fails",
              "that scenario ([16](../hld/16-scenarios.md)). The trend of the ids that follow is on",
              "[analytics](../analytics.md#trends).", "",
              "## Rule ledger", "",
              "The rule ids by status and CR section, and the burndown of the open ids (partial and not-impl) by day,",
              "are on [Where the ledger stands](../compliance.md#where-the-ledger-stands): one page, one source, so",
              "that two pages never show different numbers.", ""]
    reach_ = ["# Analytics: card reach", ""]
    body = reach(cen)
    body = [l.replace("](hld/", "](../hld/") for l in body]
    reach_ += body[:-1] if body and body[-1] == "" else body
    reach_ += ["", f"The trend is on [analytics](../analytics.md#trends); the newest row is {stamp}.", ""]
    reach_ += ["## Card reach", ""]
    if cen.get("top"):
        reach_ += fold("Top refusing kinds, cards each refuses", ["Kind", "In rules text", "Cards"],
                       [[f"`{k}`", KIND_WORDS.get(k, ""), num(n)] for k, n in cen["top"]])
    run = cen.get("run") or {}
    if run.get("sole"):
        reach_ += fold("Cards one gap unlocks (sole refusing kind)", ["Kind", "Cards"],
                       [[f"`{k}`", num(n)] for k, n in run["sole"]])
    if run.get("compile"):
        reach_ += fold("Compile and engine refusals of lowered cards", ["Kind", "Cards"],
                       [[f"`{k}`", num(n)] for k, n in run["compile"]])
    if run.get("kinds"):
        reach_ += ["### Every reason a card does not compile", "",
                   "Each reason with the step that refuses it and what it is in rules text where that is known.",
                   "*Cards* is the cards it refuses (a card lacking several kinds is counted under each); *Only",
                   "gap* is the cards on which it is the only one missing. The list holds kind names only; the",
                   "cards themselves are in the card release, not in this repository.", ""]
        reach_ += every_reason(run)
    bench_ = head("Analytics: bench, reviews and merges",
                  "Instructions per unit, review findings and pull requests merged per day.")
    if bch.get("rows"):
        b0 = (first.get("bench") or {}).get("rows", {})
        bench_ += ["## Bench", "",
                   f"Instructions per unit from the committed baseline (commit `{bch.get('baseline', '')[:7]}`,"
                   f" {bch.get('backend')}); the [methods](../bench/methods.md) page names each unit.", ""]
        r = bch["rows"]
        fmt = lambda v: num(round(v)) if v is not None else "n/a"  # noqa: E731
        bench_ += fold("Full numbers: instructions per unit", ["Bench", "Four seats", "Eight seats", "Four seats, first row"],
                       [[name, fmt(r.get(name + '/4')), fmt(r.get(name + '/8')), fmt(b0.get(name + '/4'))]
                        for name in KEY_BENCHES])
    if rev:
        f = rev.get("findings") or {}
        latest = rev.get("latest_main") or {}
        bench_ += ["## Reviews", "",
                   "Findings filed in every [report](../reports/README.md), by severity, and the latest review of main.", "",
                   "| Severity | Findings filed |", "|---|---:|"] + [f"| {s} | {num(f.get(s, 0))} |" for s in SEVERITIES] + [""]
        if latest:
            bench_ += [f"Latest review of main: [{latest['report']}](../reports/{latest['report']}.md), filed {latest['filed']}:"
                       f" {latest['blocker']} blockers, {latest['fix-soon']} fix-soon.", ""]
    dated = [r for r in rows if r.get("date") and r.get("pr")]
    bench_ += ["## Merges per day", ""]
    if dated:
        days = {}
        for r in dated:
            days[r["date"][:10]] = days.get(r["date"][:10], 0) + 1
        table = [[d, n] for d, n in sorted(days.items())]
        if len(table) > 5:
            bench_ += fold("Full numbers: pull requests merged per day", ["Day", "Pull requests merged"], table)
        else:
            bench_ += ["| Day | Pull requests merged |", "|---|---:|"] + [f"| {d} | {n} |" for d, n in table] + [""]
    else:
        bench_ += ["No row carries a merge date and pull request yet; `backfill --git-log` adds them from main's", "merge commits.", ""]
    return {"summary": "\n".join(out), "rule-ledger": "\n".join(ledger), "card-reach": "\n".join(reach_),
            "bench-reviews": "\n".join(bench_)}


SNAPSHOT = "python3 -I tools/analytics/analytics.py snapshot"


def provenance(ctx):
    """(counter, commit, build, command) of a number in analytics.json: a row's own measures re-make with
    a snapshot at its commit; its bench rows are copies of the bench baseline at the baseline's commit."""
    row, path = ctx["row"] or {}, ctx["path"]
    if "bench" in path:
        b = row.get("bench") or {}
        return (f"{b.get('backend') or 'callgrind'} (the bench baseline's count)", b.get("baseline"),
                "release profile", manifest.REFRESH)
    return ctx["field"], row.get("commit"), "-", SNAPSHOT


def meta(data):
    """The footer facts of the analytics page: its newest row."""
    now = data["rows"][-1] if data.get("rows") else {}
    b = (now.get("bench") or {}).get("baseline")
    return {"commit": str(now.get("commit") or ""), "date": (now.get("date") or "")[:16].replace("T", " ") or None,
            "build": None, "command": SNAPSHOT, "whole_page": True,
            "tools": ("counts from gx-ledger, the card census test and the review reports at that commit"
                      + (f"; instruction counts copied from the bench baseline measured at `{b[:10]}`" if b else ""))}


def generate(data):
    """({path: text} of the pages and charts, {page: manifest entry})."""
    manifest.begin()
    w = manifest.wrap(data, manifest.rel(DATA), provenance)
    pics = picture(w["rows"])
    m = meta(data)
    texts = page_texts(w)
    paths = {"summary": PAGE, **{stem: detail_path(stem) for stem, _, _ in DETAIL}}
    out, entries = {}, {}
    for key, path in paths.items():
        if key not in texts:
            continue
        link = ("" if key == "summary" else "../") + "hld/spec/bench-manifest.json"
        page = texts[key].rstrip("\n") + "\n" + "\n".join(manifest.footer(m, link)) + "\n"
        out[path] = page
        entries[manifest.rel(path)] = manifest.entry(path, "tools/analytics/analytics.py", page, m)
    out.update({IMG["ledger"]: pics["ledger"], IMG["census"]: pics["census"]})
    return out, entries


def outputs(data):
    return generate(data)[0]


def write_page(data):
    out, entries = generate(data)
    os.makedirs(DETAIL_DIR, exist_ok=True)
    for path, want in out.items():
        with open(path, "w") as f:
            f.write(want)
    manifest.update(entries)


def row_problems(r):
    """What is wrong inside one stored row (the cross-row checks are in `check`)."""
    out = []
    if not re.fullmatch(r"[0-9a-f]{40}", r.get("commit") or ""):
        out.append(f"analytics: a row without a full commit sha: {r.get('commit')!r}")
    cen = r.get("census") or {}
    run = cen.get("run") or {}
    if "top" in run:
        out.append(f"analytics: row {r.get('commit')!r} stores census.run.top; the rows are in census.top")
    pairs = lambda k: sum(n for _, n in run.get(k) or [])  # noqa: E731
    compiled = cen.get("compiled")
    if compiled is not None and pairs("families") > compiled:
        out.append(f"analytics: row {r.get('commit')!r}: the families count {pairs('families')} cards, "
                   f"more than the {compiled} that compile")
    lowered = cen.get("lowered")
    if compiled is not None and lowered is not None:
        for kind, n in run.get("compile") or []:
            if n > lowered - compiled:
                out.append(f"analytics: row {r.get('commit')!r}: compile refusal {kind!r} counts {n} cards, "
                           f"more than the {lowered - compiled} that lower and do not compile")
    return out


def check():
    data = load()
    problems = []
    seen = set()
    for r in data.get("rows", []):
        if r.get("commit") in seen:
            problems.append(f"analytics: commit {r['commit']} has two rows")
        seen.add(r.get("commit"))
        problems += row_problems(r)
    if os.path.exists(DATA) and open(DATA).read() != dump(data):
        problems.append("analytics: docs/hld/spec/analytics.json is not in the writer's form; run the tool")
    figure = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "site", "ledger_figure.py"), "--check"],
                            capture_output=True, text=True)
    if figure.returncode:
        problems.append(figure.stdout.splitlines()[0].replace("ledger_figure:", "analytics:", 1))
    out, entries = generate(data)
    for path, want in out.items():
        if not os.path.exists(path) or open(path).read() != want:
            problems.append(f"analytics: {os.path.relpath(path, ROOT)} is stale; run tools/analytics/analytics.py page")
    problems += [f"analytics: {x}" for x in manifest.stale(entries)]
    bound = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "site", "bound_numbers.py"), "--check"],
                           capture_output=True, text=True)
    if bound.returncode:
        problems += [f"analytics: {x}" for x in bound.stdout.splitlines() if not x.startswith("bound_numbers: FAIL")]
    for p in problems:
        print(p)
    return 1 if problems else 0


# ---------------------------------------------------------------- verbs


# The snapshot's two cargo runs, in the dev profile (the ledger's wrong engines need debug assertions:
# gx_state::mutant::LIVE). The ledger plays every scenario, and every wrong engine, on GX_RUN_THREADS
# threads; no incremental builds, which sccache cannot share between checkouts.
RUN_THREADS = min(32, len(os.sched_getaffinity(0)))
RUN_ENV = {"CARGO_INCREMENTAL": "0", "GX_RUN_THREADS": str(RUN_THREADS)}


def cargo(*args, env=None):
    p = subprocess.run(["cargo", *args], cwd=ROOT, capture_output=True, text=True,
                       env={**os.environ, **(env or {})})
    sys.stderr.write(p.stderr[-2000:] if p.returncode else "")
    return p


def finish(data):
    with open(DATA, "w") as f:
        f.write(dump(data))
    write_page(data)
    # the scenarios page's ledger figure draws the newest row (tools/site/ledger_figure.py)
    subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "site", "ledger_figure.py"), "--write"], check=True)
    # the roadmap reads its ledger and census measures from the newest row
    subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "site", "roadmap.py")], check=True)
    # and prose pages quote them through <!--num ...--> markers (tools/site/bound_numbers.py)
    subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "site", "bound_numbers.py"), "--write"], check=True)


def evidence_module():
    """tools/analytics/evidence.py, which imports this module. `python3 -I`, how every workflow runs this file,
    leaves the script's own directory off the path."""
    here = os.path.dirname(os.path.abspath(__file__))
    if here not in sys.path:
        sys.path.insert(0, here)
    import evidence
    return evidence


def snapshot(args):
    opt = {"--commit": None, "--date": None, "--pr": None}
    for k in opt:
        if k in args:
            opt[k] = args[args.index(k) + 1]
    commit = opt["--commit"] or head_commit()
    if not commit:
        print("analytics: no commit: pass --commit")
        return 2
    extra = counts = None
    if "--no-run" not in args:
        # Side by side: cargo builds them one after the other (one lock on target/), then both run at once.
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            ledger_run = pool.submit(
                cargo, "run", "-q", "-p", "gx-scenario", "--bin", "gx-ledger", "--", "--out", LEDGER_TSV, env=RUN_ENV)
            census_test = pool.submit(
                cargo, "test", "-q", "-p", "gx-compile", "--test", "tests", "--", "--nocapture", "--exact",
                "census::census_ratchet", env=RUN_ENV)
            led, cen = ledger_run.result(), census_test.result()
        print(led.stdout.strip())
        if led.returncode:
            print("analytics: the ledger run failed: no row written")
            return led.returncode
        if cen.returncode or "census: SKIP" in cen.stdout:
            print("analytics: the census failed or skipped: no row written")
            return cen.returncode or 1
        extra, counts = census_run(cen.stdout), census_counts(cen.stdout)
        if not counts:
            print("analytics: the census printed no counts: no row written")
            return 1
    ledger = ledger_from_tsv(WorkTree().read(os.path.relpath(LEDGER_TSV, ROOT)))
    data = load()
    put(data, row(WorkTree(), commit, opt["--date"], int(opt["--pr"]) if opt["--pr"] else None,
                  ledger, extra, counts), replace=True)
    finish(data)
    print(f"analytics: {commit[:12]}: {len(data['rows'])} rows")
    if "--no-run" not in args and "--commit" not in args:  # tools/bench/refresh.py names its commit, and commits the pages
        # The compliance page's table and figure, from the same ledger run: the site publishes them with the tiles.
        evidence_module().live(ROOT, LEDGER_TSV, opt["--date"])
    return 0


def merges(rev):
    """(sha, date, pr) for every commit on the first-parent line of `rev` (squash merges), oldest first."""
    p = subprocess.run(["git", "-C", ROOT, "log", "--first-parent", "--reverse",
                        "--format=%H %cI %s", rev], capture_output=True, text=True, check=True)
    out = []
    for line in p.stdout.splitlines():
        sha, date, subject = line.split(" ", 2)
        m = re.search(r"#(\d+)", subject)
        out.append((sha, date, int(m.group(1)) if m else None))
    return out


def backfill(args, tree_of=GitTree, log=merges, write=None):
    """Adds a row per commit; `tree_of`, `log` and `write` are seams for the tests."""
    if args and args[0] == "--git-log":
        commits = log(args[1] if len(args) > 1 else "origin/main")
    else:
        commits = [(c, None, None) for c in args]
    data = load()
    for sha, date, pr in commits:
        put(data, row(tree_of(sha), sha, date, pr), replace=False)
    (write or finish)(data)
    print(f"analytics: {len(commits)} commits read; {len(data['rows'])} rows")
    return 0


def support(args):
    """carddb-shaped support shards (engine gaussian) under a gitignored directory."""
    pos = [a for i, a in enumerate(args) if not a.startswith("--") and (i == 0 or args[i - 1] != "--measured")]
    out = os.path.abspath(pos[0] if pos else os.path.join(ROOT, ".spike", "carddb"))
    flat_dir = os.path.join(out, "flat")
    p = cargo("test", "-q", "-p", "gx-compile", "--test", "tests", "--", "--nocapture", "--exact",
              "support_rows::support_rows",
              env={"GX_SUPPORT_OUT": flat_dir})
    flat = os.path.join(flat_dir, "support-gaussian.tsv")
    if p.returncode or not os.path.exists(flat):
        print(p.stdout.strip())
        print("analytics: support rows not written (is the card release in .cards/?)")
        return 1
    commit = head_commit() or "-"
    # carddb requires a date; this output is local and untracked, so today is the default
    measured = args[args.index("--measured") + 1] if "--measured" in args else str(__import__("datetime").date.today())
    cols = ["oracle_id", "engine", "status", "pin", "why", "measured", "writer"]
    shards = {}
    lines = open(flat).read().strip().split("\n")[1:]
    for line in lines:
        oid, engine, status, why = line.split("\t")
        stem = oid[:2] if re.fullmatch(r"[0-9a-f]{2}", oid[:2]) else "other"
        shards.setdefault(stem, []).append([oid, engine, status, commit, why or "-", measured, "gaussian"])
    os.makedirs(os.path.join(out, "tree", "support"), exist_ok=True)
    for stem, rs in shards.items():
        rs.sort(key=lambda r: (r[0].encode(), r[1].encode()))
        body = ["#carddb support v1", "\t".join(cols)] + ["\t".join(r) for r in rs]
        with open(os.path.join(out, "tree", "support", stem + ".tsv"), "w") as f:
            f.write("\n".join(body) + "\n")
    with open(os.path.join(out, "support-put.tsv"), "w") as f:
        f.write("\t".join(cols) + "\n" + "\n".join(
            "\t".join(r) for stem in sorted(shards) for r in shards[stem]) + "\n")
    print(f"analytics: {len(lines)} support rows in {len(shards)} shards under {out}")
    return 0


def main(argv):
    if "--check" in argv:
        return check()
    verb, rest = (argv[0], argv[1:]) if argv else ("", [])
    if verb == "snapshot":
        return snapshot(rest)
    if verb == "backfill":
        return backfill(rest)
    if verb == "page":
        write_page(load())
        return 0
    if verb == "support":
        return support(rest)
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
