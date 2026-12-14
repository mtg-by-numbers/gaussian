"""The bench manifest, docs/hld/spec/bench-manifest.json: one row per published number.

The generators (tools/bench/page.py, tools/bench/article_charts.py, tools/analytics/analytics.py,
tools/site/roadmap.py) write it; nobody edits it by hand. Each row names a number on a page: the page,
the heading anchor it sits under, the value as printed, its source file, the row key and the counter,
the commit and build it was measured at, and the one command that re-makes it.

How a number earns its row. A generator loads its JSON through `load()`, which wraps every numeric
leaf in `Num` (a float) or `Int`, each carrying its `Source`. Arithmetic on them carries the inputs'
sources along, and formatting one (`f"{v:,.0f}"`) records the printed text against the page being
rendered. After a page is rendered, `rows()` walks it and gives each printed number the source its
text was recorded with. A number typed into a generator as a plain literal records nothing, so it
has no row, and `check()` refuses it beside a bench name or the word "instructions" (the stated
constants a generator does use, such as the 3 GHz clock of a time estimate, go through `stated()`
and are listed as stated). Numbers inside JSON prose (a workload or provenance string) are traced to
that string.

`check()` reads every page under docs/: a number in a unit of text (a paragraph, a list item, a table
cell, a chart) that names a bench row or says "instructions" (in the cell, its column header or its
row label for a table) must be a manifest value, or the unit must say `measured at <commit>`.
On a generated page it must be that page's own row. Not numbers: rule ids (CR 608.2c), versions,
dates, times, commit ids, pull-request numbers, byte sizes (`N B`, layout facts with their own check),
counts of things named right after them (400 objects), chart axis ranges, and design estimates
("about 300 instructions" in a unit that says neither "measured" nor a bench row). docs/reports/
holds dated records, each of its own commit, and is not read. tools/bench/numbers-allow.txt lists
the few lines on pages outside the bench pipeline still waiting for their commit; it only shrinks:
an entry that no longer fails is itself a failure.
"""
import json
import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PATH = os.path.join(ROOT, "docs", "hld", "spec", "bench-manifest.json")
ALLOW = os.path.join(ROOT, "tools", "bench", "numbers-allow.txt")
DOCS = os.path.join(ROOT, "docs")
COLUMNS = ["page", "anchor", "value", "source", "key", "counter", "commit", "build", "command"]
REFRESH = "python3 tools/bench/refresh.py"
NOT_REPRODUCIBLE = "not reproducible from this repository"


def rel(path):
    return os.path.relpath(os.path.abspath(path), ROOT)


# ---------------------------------------------------------------- numbers that know their source

class Source(tuple):
    """(file, key, counter, commit, build, command) of one measured or stated value."""
    __slots__ = ()

    def __new__(cls, file, key, counter, commit="-", build="-", command="-"):
        return tuple.__new__(cls, (file, key, counter, commit or "-", build or "-", command or "-"))

    file = property(lambda s: s[0])
    key = property(lambda s: s[1])
    counter = property(lambda s: s[2])


_RECORD = {}   # normalised printed text -> sources, for the page being rendered
_TEXT = {}     # normalised number -> source, for numbers inside JSON prose (process-wide)
MAX_SOURCES = 4


def _merge(*xs):
    out = []
    for x in xs:
        for s in getattr(x, "src", ()):
            if s not in out:
                out.append(s)
    return tuple(out[:MAX_SOURCES])


def _record(text, src):
    for tok in TOKEN.finditer(text):
        _RECORD.setdefault(norm(tok.group(0)), src)


def _lift(v, src, arith):
    if isinstance(v, bool) or not isinstance(v, (int, float)):
        return v
    out = Int(v) if isinstance(v, int) else Num(v)
    out.src, out.arith = src, arith
    return out


class _Tracked:
    """Arithmetic and formatting for Num and Int: results carry their inputs' sources."""

    def __format__(self, spec):
        text = self._base.__format__(self, spec)
        _record(text, self.src)
        return text

    def __str__(self):
        text = self._base.__repr__(self)
        _record(text, self.src)
        return text

    def _op(self, other, f):
        r = f(self._base(self), _plain(other))
        return _lift(r, _merge(self, other), True)

    def __add__(self, o): return self._op(o, lambda a, b: a + b)
    def __radd__(self, o): return self._op(o, lambda a, b: b + a)
    def __sub__(self, o): return self._op(o, lambda a, b: a - b)
    def __rsub__(self, o): return self._op(o, lambda a, b: b - a)
    def __mul__(self, o): return self._op(o, lambda a, b: a * b)
    def __rmul__(self, o): return self._op(o, lambda a, b: b * a)
    def __truediv__(self, o): return self._op(o, lambda a, b: a / b)
    def __rtruediv__(self, o): return self._op(o, lambda a, b: b / a)
    def __floordiv__(self, o): return self._op(o, lambda a, b: a // b)
    def __rfloordiv__(self, o): return self._op(o, lambda a, b: b // a)
    def __pow__(self, o): return self._op(o, lambda a, b: a ** b)
    def __neg__(self): return _lift(-self._base(self), self.src, True)
    def __pos__(self): return self
    def __abs__(self): return _lift(abs(self._base(self)), self.src, True)

    def __round__(self, nd=None):
        return _lift(round(self._base(self), nd) if nd is not None else round(self._base(self)), self.src, self.arith)

    def relabel(self, counter):
        """The same value with its sources' counter renamed (a figure read out of a prose field)."""
        return _lift(self._base(self), tuple(Source(s[0], s[1], counter, *s[3:]) for s in self.src), self.arith)


def _plain(x):
    if isinstance(x, Int):
        return int(x)
    if isinstance(x, Num):
        return float(x)
    return x


class Num(_Tracked, float):
    _base = float
    src, arith = (), False
    __hash__ = float.__hash__
    __eq__ = float.__eq__


class Int(_Tracked, int):
    _base = int
    src, arith = (), False
    __hash__ = int.__hash__
    __eq__ = int.__eq__


def stated(value, file, what, note="stated"):
    """A constant a generator states (a clock rate, a budget choice, a design size): listed as stated."""
    return _lift(value, (Source(file, what, note),), False)


def derived(value, *inputs):
    """A number computed from wrapped inputs by hand (parsed out of prose, say)."""
    return _lift(value, _merge(*inputs), True)


# ---------------------------------------------------------------- loading JSON with sources

def _row_key(d, path):
    if "bench" in d and "seats" in d:
        return f"{d['bench']}@{d['seats']}"
    if "id" in d and "engine" in d:
        return f"{d['id']}/{d['engine']}"
    if "engine" in d and "depth" in d and "counter" in d:
        return f"{d['engine']} {d.get('child')} D{d['depth']} {d.get('payment')} {d['counter']}"
    if "engine" in d and "counter" in d:
        return f"{d['engine']} {d.get('payment', '')} {d['counter']}".replace("  ", " ")
    if "label" in d and "instructions" in d:
        return f"{'.'.join(path)} {d['label']}"
    if "axis" in d and "value" in d:
        return f"{'.'.join(path)} {d['axis']}={d['value']}"
    if "commit" in d and "date" in d:
        return f"{'.'.join(path)} {str(d['commit'])[:10]}"
    return ".".join(path)


def load(path, provenance=None):
    """The JSON at `path` with every number wrapped (see `wrap`)."""
    with open(path, encoding="utf-8") as f:
        return wrap(json.load(f), rel(path), provenance)


def wrap(doc, file, provenance=None):
    """`doc` (parsed JSON from `file`) with every number wrapped. `provenance(ctx)` gives (counter,
    commit, build, command) for a leaf from its context: {"file", "doc", "row" (the nearest object with a
    row key), "key", "field", "path"}."""

    def leaf_src(row, key, field, pth):
        ctx = {"file": file, "doc": doc, "row": row, "key": key, "field": field, "path": pth}
        counter, commit, build, command = (provenance(ctx) if provenance else (field, "-", "-", "-"))
        return Source(file, f"{key}.{field}" if key else field, counter, commit, build, command)

    def walk(x, pth, row, key):
        if isinstance(x, dict):
            if any(k in x for k in ("bench", "id", "engine", "label", "axis")) or ("commit" in x and "date" in x):
                row, key = x, _row_key(x, pth)
            return {k: walk(v, pth + (k,), row, key) if not (isinstance(v, (int, float)) and not isinstance(v, bool))
                    else _lift(v, (leaf_src(row, key, k, pth + (k,)),), False) for k, v in x.items()}
        if isinstance(x, list):
            out = []
            for i, v in enumerate(x):
                if isinstance(v, (int, float)) and not isinstance(v, bool):
                    out.append(_lift(v, (leaf_src(row, key, pth[-1] if pth else str(i), pth + (str(i),)),), False))
                else:
                    out.append(walk(v, pth + (str(i),), row, key))
            return out
        if isinstance(x, str):
            for tok in TOKEN.finditer(x):
                _TEXT.setdefault(norm(tok.group(0)), leaf_src(row, key, (pth[-1] if pth else "") , pth))
        return x
    return walk(doc, (), None, None)


# ---------------------------------------------------------------- reading a page

TOKEN = re.compile(r"(?<![\w.#/\\])[-+]?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?(?![\w,.]*\d)")
INSTR = re.compile(r"(?i:\binstructions?\b|\binstr\.)|\bIr\b")
WORKLOAD = re.compile(r"^\s?-?(?:objects?|cards?|seats?|games?|turns?|permanents?|creatures?|roots?|simulations?|sims|"
                      r"rows?|slots?|entries|lines?|words?|members?|ids?|rules?|kinds?|pull requests?|commits?|merges?|"
                      r"days?|hours?|minutes?|seconds?|ms|s\b|tokens?|files?|pages?|charts?|tests?|scenarios?|mutants?|"
                      r"abilit(?:y|ies)|faces?|clauses?|ops?|records?|references?|pending|departures?|transitions?)\b",
                      re.I)
ESTIMATE = re.compile(r"\b(?:about|roughly|around|an estimate|estimated?|by design)\b|~", re.I)
SENTENCE = re.compile(r"[.;!?](?=\s|$)")
# Files the pages workflow's `measure` job rewrites before the build: their committed values lag the site's.
LIVE_SOURCES = ("docs/hld/spec/analytics.json",)
MEASURED_AT = re.compile(r"measured at\s*(?:`|<code>)?[0-9a-f]{7,40}\b", re.I)
PIN = re.compile(r"<!-- pin \S+ \S+(?: \S+)? -->[^<]*<!-- /pin -->")
HEXID = re.compile(r"(?<![0-9A-Za-z-])(?:[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}|[0-9a-fA-F]{7,64})(?![0-9A-Za-z-])")
SUFFIX = re.compile(r"^(?:\s?(KB|MB|GB|B)\b|(k|M|G|x|%))")


def norm(text):
    """A printed number without sign, thousands separators or unit: '+1,234.5%' -> '1234.5'."""
    return text.strip().lstrip("+-").replace(",", "")


def vkey(printed):
    """How a printed number is compared with the manifest: its digits and its unit, so 10k is not 10 and
    0.11% is not 0.11: '+1,234.5%' -> '1234.5%'."""
    t = printed.strip()
    m = re.match(r"([-+]?[\d,]*\.?\d+)\s?(.*)$", t)
    return (norm(m.group(1)) + m.group(2).strip()) if m else norm(t)


def bench_names():
    try:
        doc = json.load(open(os.path.join(ROOT, "docs", "hld", "spec", "bench-baseline.json")))
        names = {r["bench"] for r in doc.get("results", [])}
    except (OSError, ValueError):
        names = set()
    try:
        names |= {k.split("@")[0] for k in json.load(open(os.path.join(ROOT, "tools", "bench", "gate-rows.json")))["rows"]}
    except (OSError, ValueError, KeyError):
        pass
    return sorted(names, key=len, reverse=True)


_BENCH = None


def bench_re():
    global _BENCH
    if _BENCH is None:
        names = bench_names() or ["transition"]
        under = [re.escape(n) for n in names if "_" in n]
        plain = [re.escape(n) for n in names if "_" not in n]
        alts = []
        if under:
            alts.append(r"\b(?:" + "|".join(under) + r")\b")
        if plain:
            alts.append(r"`(?:" + "|".join(plain) + r")(?:@\d+)?`")
            alts.append(r"\b(?:" + "|".join(plain) + r")@\d+")
        _BENCH = re.compile("|".join(alts))
    return _BENCH


def slug(text):
    t = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    t = re.sub(r"[`*]", "", t).strip()
    return re.sub(r"[^\w\- ]", "", t.lower()).replace(" ", "-")


def _strip(text):
    """Text as a reader sees its numbers: code spans, link targets, tags, rule ids and dates removed."""
    s = re.sub(r"`[^`]*`", " ", text)
    s = re.sub(r"\]\([^)]*\)", "]", s)
    s = re.sub(r"<[^>]*>", " ", s)
    s = re.sub(r"https?://\S+", " ", s)
    s = re.sub(r"\b(?:CR|rule|rules)\s+\d{3}(?:\.\d+[a-z]?)?(?:\s*(?:to|-|and|,)\s*\d{3}(?:\.\d+[a-z]?)?)*", " ", s)
    s = re.sub(r"\b\d{3}\.\d{1,3}[a-z]+\b", " ", s)
    s = re.sub(r"\b\d{4}-\d{2}-\d{2}(?:[ T]\d{2}:\d{2}(?::\d{2})?)?", " ", s)
    s = re.sub(r"\b\d{1,2}:\d{2}\b", " ", s)
    s = re.sub(r"#\d+", " ", s)
    s = re.sub(r"\b\d+(?:\.\d+){2,}\b", " ", s)
    return s


def tokens(text):
    """The counted numbers in `text`: (printed, unit, flags). A number counts when it is 100 or more,
    has a decimal point or carries a unit suffix (k, M, G, x, %, B)."""
    s = HEXID.sub(lambda m: " " * len(m.group(0)) if re.search(r"[a-fA-F]", m.group(0)) or "-" in m.group(0) else m.group(0),
                  _strip(text))  # an oracle id or commit hash quoted in prose is no number
    out = []
    for m in TOKEN.finditer(s):
        raw = m.group(0)
        after = s[m.end():]
        u = SUFFIX.match(after)
        unit = (u.group(1) or u.group(2)) if u else ""
        v = float(norm(raw))
        if re.fullmatch(r"\d{3}\.\d{1,3}", norm(raw)) and not unit:
            continue  # a rule id such as 608.2 (CR numbers), never a published count with no unit
        if not (abs(v) >= 100 or "." in raw or unit):
            continue
        flags = set()
        if unit in ("B", "KB", "MB", "GB"):
            flags.add("bytes")
        # the sentence the number sits in: an estimate says so before it ("about 300 instructions",
        # "about 200,000 for canon, 20,000 for encode"); a measurement says "measured"
        cuts = [x.end() for x in SENTENCE.finditer(s, 0, m.start())]
        start = cuts[-1] if cuts else 0
        nxt = SENTENCE.search(s, m.end())
        sentence = s[start:nxt.start() if nxt else len(s)]
        if ESTIMATE.search(s[start:m.start()]) or re.search(r"\bby design\b", sentence, re.I):
            flags.add("about")
        if re.search(r"\bmeasured\b", sentence, re.I):
            flags.add("measured")
        if not unit and WORKLOAD.match(after):
            flags.add("count")
        out.append((raw.strip() + (unit if unit in ("k", "M", "G", "x", "%") else (f" {unit}" if unit else "")), unit, flags))
    return out


def units(text):
    """The page as units of text: (anchor, text, bench-bearing, kind, generated). A paragraph, a list
    item, a table cell (bench-bearing by its own text, its column header or its row label), a chart
    block, a heading. `generated` is True inside a `<!-- gen:... -->` block. A number inside a pin
    comment pair (tools/bench/prose_pins.py) is read out: `pins.check()` holds it to docs/bench/history.json."""
    lines = PIN.sub(" ", text).splitlines()
    bench = bench_re()
    anchor, out, i, gen = "", [], 0, False

    def bearing(t):
        return bool(INSTR.search(re.sub(r"`[^`]*::[^`]*`", " ", t)) or bench.search(t))
    while i < len(lines):
        ln = lines[i]
        if re.match(r"\s*<!-- gen:\w+ -->", ln):
            gen = True
            i += 1
            continue
        if re.match(r"\s*<!-- /gen:\w+ -->", ln):
            gen = False
            i += 1
            continue
        if ln.startswith("```"):
            lang = ln[3:].strip()
            j = i + 1
            while j < len(lines) and not lines[j].startswith("```"):
                j += 1
            if lang == "mermaid":
                body = [x for x in lines[i + 1:j] if not re.match(r"\s*[xy]-axis\b.*-->", x)]
                body_all = "\n".join(lines[i + 1:j])
                out.append((anchor, "\n".join(body), bearing(body_all), "chart", gen))
            i = j + 1
            continue
        m = re.match(r"(#{1,6}) (.*)", ln)
        if m:
            anchor = slug(m.group(2))
            out.append((anchor, m.group(2), bearing(m.group(2)), "heading", gen))
            i += 1
            continue
        if ln.startswith("|"):
            j = i
            while j < len(lines) and lines[j].startswith("|"):
                j += 1
            block = lines[i:j]
            cells = [re.split(r"(?<!\\)\|", r.strip().strip("|")) for r in block]
            head = cells[0]
            hb = [bool(INSTR.search(h)) for h in head]
            body = cells[2:] if len(cells) > 1 and re.fullmatch(r"[\s:|-]+", block[1]) else cells[1:]
            for c in head:
                out.append((anchor, c, bearing(c), "header", gen))
            for row in body:
                label = bench.search(row[0]) is not None if row else False
                for k, c in enumerate(row):
                    out.append((anchor, c, bearing(c) or (k < len(hb) and hb[k]) or label, "cell", gen))
            i = j
            continue
        if not ln.strip():
            i += 1
            continue
        j = i + 1
        item = re.match(r"\s*(?:[-*]|\d+\.)\s", ln)
        while j < len(lines) and lines[j].strip() and not lines[j].startswith(("|", "#", "```", "<!--")):
            if re.match(r"\s*(?:[-*]|\d+\.)\s", lines[j]) and (item or not lines[j].startswith(" ")):
                break
            j += 1
        t = " ".join(x.strip() for x in lines[i:j])
        out.append((anchor, t, bearing(t), "item" if item else "para", gen))
        i = j
    return out


# ---------------------------------------------------------------- rows

def begin():
    """Starts recording for one page."""
    _RECORD.clear()


def rows(page, text, generated_only=False):
    """The manifest rows of a rendered page: every counted number whose printed text was recorded
    while the page was rendered (or that comes from JSON prose)."""
    out = []
    for anchor, t, _, _, gen in units(text):
        if generated_only and not gen:
            continue
        for tok, _, _ in tokens(t):
            src = _RECORD.get(norm(tok.split(" ")[0].rstrip("kMGx%")))
            if src is None:
                s = _TEXT.get(norm(tok.split(" ")[0].rstrip("kMGx%")))
                src = (s,) if s else None
            if not src:
                continue
            s0 = src[0]
            key = s0[1] if len(src) == 1 else "arithmetic: " + "; ".join(s[1] for s in src)
            counter = " ".join(dict.fromkeys(s[2] for s in src))
            commit = " ".join(dict.fromkeys(str(s[3])[:10] for s in src))
            build = " | ".join(dict.fromkeys(s[4] for s in src))
            command = " | ".join(dict.fromkeys(s[5] for s in src))
            out.append([rel(page), anchor, tok, s0[0], key, counter, commit, build, command])
    return out


def entry(page, generator, text, meta, generated_only=False):
    """One page's manifest entry: its rows and the footer facts (`meta`)."""
    return {"generator": generator, **meta, "rows": rows(page, text, generated_only)}


def read():
    if not os.path.exists(PATH):
        return {"schema": 1, "doc": __doc__.splitlines()[0], "columns": COLUMNS, "pages": {}}
    with open(PATH, encoding="utf-8") as f:
        return json.load(f)


def dump(doc):
    """The file's text: one row per line, so a refresh diffs row by row."""
    out = ['{', f' "schema": {json.dumps(doc["schema"])},', f' "doc": {json.dumps(doc["doc"])},',
           f' "columns": {json.dumps(doc["columns"])},', ' "pages": {']
    pages = sorted(doc["pages"])
    for n, p in enumerate(pages):
        e = doc["pages"][p]
        meta = {k: v for k, v in e.items() if k != "rows"}
        out.append(f'  {json.dumps(p)}: {{')
        for k in sorted(meta):
            out.append(f'   {json.dumps(k)}: {json.dumps(meta[k], sort_keys=True)},')
        out.append('   "rows": [')
        rs = e["rows"]
        out += [f'    {json.dumps(r)}' + ("," if i < len(rs) - 1 else "") for i, r in enumerate(rs)]
        out.append('   ]')
        out.append('  }' + ("," if n < len(pages) - 1 else ""))
    out += [' }', '}']
    return "\n".join(out) + "\n"


def _stored(entry_):
    """An entry as the file stores it (rows without their page column)."""
    return dict(entry_, rows=[r[1:] for r in entry_["rows"]])


def update(entries):
    """Replaces the given pages' entries and writes the file."""
    doc = read()
    doc.update(schema=1, doc=__doc__.splitlines()[0], columns=COLUMNS)
    for p, e in entries.items():
        doc["pages"][p] = _stored(e)
    with open(PATH, "w", encoding="utf-8") as f:
        f.write(dump(doc))


def stale(entries):
    """The pages whose committed entry differs from `entries`, as messages."""
    doc = read()
    out = []
    for p, e in entries.items():
        have = doc.get("pages", {}).get(p)
        if have != _stored(e):
            out.append(f"{p}: its rows in docs/hld/spec/bench-manifest.json are stale (run {e.get('command', REFRESH)})")
    return out


# ---------------------------------------------------------------- the footer

def footer(meta, manifest_link):
    """The provenance footer of a generated page, from its manifest facts."""
    env = meta.get("env") or {}
    fb = meta.get("fallback_env") or {}
    head = f"Measured at `{meta['commit'][:10]}`" if meta.get("commit") else "Commit not recorded"
    dirty = (meta.get("tree") or {}).get("dirty")
    if dirty:
        head += f" with uncommitted changes to {', '.join(f'`{d}`' for d in dirty)}"
    head += f" on {meta['date']}" if meta.get("date") else " (no measurement date recorded)"
    head += f", {meta['build']}" if meta.get("build") else ""
    head += f", binary SHA-256 `{meta['binary_sha256'][:16]}`." if meta.get("binary_sha256") else "."
    tools = []
    if env.get("counter"):
        tools.append(f"Callgrind from {env['counter']}")
    if fb.get("counter"):
        tools.append(f"the hardware counter from {fb['counter']}")
    if env.get("compiler"):
        tools.append(env["compiler"])
    if env.get("libc"):
        tools.append(f"C library {env['libc']}")
    host = fb.get("cpu") or env.get("cpu")
    if host:
        load = fb.get("load")
        tools.append(f"hardware-counter host {host}, kernel {fb.get('kernel') or env.get('kernel')}"
                     + (f", 1-minute load {load[0]} to {load[1]} on {fb.get('cores')} cores" if load else ""))
    if meta.get("tools"):
        tools = [meta["tools"]]
    text = (f"*Provenance.* {head} "
            + (f"Counters and tools: {'; '.join(tools)}. " if tools else "Tool versions were not recorded for this measurement. ")
            + (f"{meta['reference']} " if meta.get("reference") else "")
            + f"Every number on this page with its source file, row and counter: [`bench-manifest.json`]({manifest_link}). "
            + f"Re-make it: `{meta.get('command', REFRESH)}`.")
    return ["", "---", "", text]


# ---------------------------------------------------------------- the check

def _allowed():
    out = []
    if os.path.exists(ALLOW):
        for ln in open(ALLOW, encoding="utf-8"):
            ln = ln.rstrip("\n")
            if ln.strip() and not ln.startswith("#"):
                path, tok, why = (ln.split("\t") + ["", ""])[:3]
                out.append((path, tok, why))
    return out


def violations(doc=None, root=DOCS):
    """Every number on a page under docs/ that is not a manifest value, as (path, line text, number)."""
    doc = doc or read()
    pages = doc.get("pages", {})
    # A row read from a file the pages build re-measures (LIVE_SOURCES) is no value for another page's prose:
    # the committed copy passes here and the site build, on the fresh measure, refuses the same line (#5363).
    every = {vkey(r[1]) for e in pages.values() for r in e.get("rows", []) if r[2] not in LIVE_SOURCES}
    out = []
    for dp, dn, fn in os.walk(root):
        dn.sort()
        for f in sorted(fn):
            if not f.endswith(".md"):
                continue
            path = os.path.join(dp, f)
            r = rel(path)
            if r.startswith(("docs/reports/", "docs/history/")):
                continue
            entry_ = pages.get(r)
            mine = {vkey(x[1]) for x in (entry_ or {}).get("rows", [])}
            full = bool(entry_) and entry_.get("whole_page")
            text = open(path, encoding="utf-8").read()
            for anchor, t, bearing, kind, gen in units(text):
                if not bearing or kind == "header":
                    continue
                if MEASURED_AT.search(t):
                    continue
                names_row = bench_re().search(t)
                for tok, unit, flags in tokens(t):
                    if "bytes" in flags or "count" in flags or (
                            "about" in flags and "measured" not in flags and not names_row):
                        continue
                    n = vkey(tok)
                    ok = n in mine if (full or gen) else (n in mine or n in every)
                    if not ok:
                        out.append((r, t.strip()[:160], tok))
    return out


def check(doc=None):
    """Problems as lines: numbers that are not manifest values, and allow-list entries that no longer fail."""
    v = violations(doc)
    allow = _allowed()
    used, problems = set(), []
    for path, text, tok in v:
        hit = [i for i, (p, t, _) in enumerate(allow) if p == path and t == tok]
        if hit:
            used.update(hit)
            continue
        problems.append(f"{path}: {tok} is not a manifest value and its line names no commit: {text}")
    for i, (p, t, why) in enumerate(allow):
        if i not in used:
            problems.append(f"tools/bench/numbers-allow.txt: {p} {t} no longer fails the check: delete the entry")
    return problems
