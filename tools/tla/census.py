#!/usr/bin/env python3
"""Census of event traces (`gx_log::trace`, the files a harness writes under GX_TRACE_DIR).

    python3 tools/tla/census.py NAME=DIR [NAME=DIR...] [--out CENSUS.md] [--jobs N] [--top N]

Each DIR is one corpus (every `*.ndjson` or `*.ndjson.gz` under it); NAME is its column. The
census reads each trace through `rows.py` (the decoded lines, whatever the file's format
version), as a checker would: rows in order, cut back at every `rb` line, the frame stack
rebuilt from the frame rows alone. It counts

- frame pushes by (frame below, frame pushed) and pops by (frame popped, frame under it);
- posed decisions by (posing frame, decision kind, topic, options: 0, 1, 2+), and for a
  decision with one option the class of the action that answered it;
- event kinds by the frame on top when the row was appended;
- rollbacks by the frame on top when the mark was opened;
- seat departures by cause, engine call, frame on top and the decision that was pending;
- how each trace ended, and whether a GameOver row was alive at the end;
- the longest run of rows between two decisions (the setup before the first decision and
  the rows after the last are counted apart).

A count is of appended rows unless it says alive (a row a later rollback took back was still
appended). What did not read as it must (a reader's error, a `*.tmp` file of a run that did not
finish) is the report's Checks table, and the exit code is 1 when there is any. Standard library
only. Test: tools/tla/test_census.py.
"""
import argparse
import collections
import multiprocessing
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rows  # noqa: E402

CLASS = {0x00: "Pass", 0x01: "Keep", 0x02: "Mulligan", 0x10: "Special", 0x20: "Mana", 0x30: "Cast",
         0x40: "Activate", 0x50: "Choose", 0x60: "Order", 0x70: "Attack", 0x80: "Block", 0xF0: "Done",
         0xFF: "Withdrawn"}
RUNS = (10, 30, 100, 300, 1000, 3000)
NONE = "-"


def bucket(n):
    """Options of a decision as the census groups them."""
    return "0" if n == 0 else "1" if n == 1 else "2+"


def run_bucket(n):
    for cap in RUNS:
        if n <= cap:
            return "<=%d" % cap
    return ">%d" % RUNS[-1]


class Scan:
    """One trace, folded into counters keyed by table name."""

    def __init__(self, path):
        self.path = path
        self.t = collections.defaultdict(collections.Counter)
        self.examples = {}
        self.stack = []          # frame kinds, bottom first
        self.before = []         # before[i]: the stack before row i (alive rows only)
        self.kinds = []          # kinds[i]: row i's event kind
        self.call = None         # the engine call the harness is inside
        self.call_rb = False     # a rollback happened inside this call
        self.dec = None          # the last decision line
        self.run = 0             # rows appended since the last decision line
        self.longest = (0, 0)    # (rows, row index where the run ended)
        self.waiting = []        # departures waiting for the next decision line
        self.single = None       # a one-option decision waiting for its answer's class
        self.empty = None        # a zero-option decision waiting for the next call
        self.harness = "?"

    def count(self, table, key, n=1):
        self.t[table][key] += n
        self.examples.setdefault((table, key), self.path)

    def top(self):
        return self.stack[-1] if self.stack else NONE

    def where(self):
        return self.call or "(harness)"

    def feed(self, o):
        kind = o.get("t")
        handler = getattr(self, "on_" + kind, None) if isinstance(kind, str) else None
        if handler is None:
            self.count("lines", "unknown line type")
            return
        self.count("lines", kind)
        handler(o)

    def on_trace(self, o):
        self.harness = o.get("harness", "?")
        engine = "a wrong engine" if o.get("point") else "the real engine"
        self.count("files", (self.harness, "seats %s" % o.get("seats"), engine))
        if o.get("point"):
            self.count("engine points", o["point"])

    def on_note(self, o):
        pass

    def on_call(self, o):
        self.call, self.call_rb = o.get("o"), False
        if self.empty is not None:
            self.count("after an empty decision", self.empty + (self.call,))
            self.empty = None

    def on_ret(self, o):
        self.count("calls", (self.call or "?", o.get("o")))
        self.call = None

    def on_e(self, o):
        k, top = o.get("k", "?"), self.top()
        if o.get("i") != len(self.kinds):
            self.count("checks", "row index out of step")
        self.before.append(tuple(self.stack))
        self.kinds.append(k)
        self.run += 1
        self.count("rows", "appended")
        self.count("inside", (top, k))
        if k == "FramePush":
            below = o.get("below") or NONE
            if below != top:
                self.count("checks", "push below differs from the rebuilt stack")
            self.count("push", (below, o.get("fk", "?")))
            self.stack.append(o.get("fk", "?"))
            self.count("depth", len(self.stack))
        elif k == "FramePop":
            if self.stack:
                popped = self.stack.pop()
                if popped != o.get("fk"):
                    self.count("checks", "pop differs from the rebuilt stack")
                self.count("pop", (popped, self.top()))
            else:
                self.count("checks", "pop of an empty stack")
        elif k == "SetDecision":
            self.count("set-decision rows", (o.get("fk", "?"), o.get("dk", "?"), bucket(o.get("n", 0))))
        elif k == "ChoiceMade" and self.single is not None:
            cls = CLASS.get(o.get("cls", 0), "0x%02x" % o.get("cls", 0))
            self.count("single option answered by", self.single + (cls,))
            self.single = None
        elif k == "SeatLeaves":
            self.leaves(o, top)
        elif k == "GameOver":
            self.count("game over", (self.where(), top))

    def leaves(self, o, top):
        why, mask = o.get("why", "?"), o.get("mask", 0)
        pending = NONE
        if self.call == "leave" and self.dec is not None:
            own = "its own" if mask >> self.dec.get("seat", 0) & 1 else "another seat's"
            pending = "%s: %s" % (own, " ".join(self.posed(self.dec)[:3]))
        undone = "after a rollback" if self.call_rb else "no rollback"
        self.count("leave", (why, self.where(), top, pending, undone))
        self.waiting.append(why)

    def posed(self, d):
        """(posing frame, decision kind, topic, options) of a decision line."""
        frame = next((f[0] for f in d.get("fs", []) if f[2] == d.get("at")), "?")
        return (frame, d.get("dk", "?"), d.get("topic", "?"), bucket(d.get("n", 0)))

    def on_rb(self, o):
        to = o.get("to", 0)
        if to > len(self.kinds) or len(self.kinds) - to != o.get("drop"):
            self.count("checks", "rollback out of step")
            to = min(to, len(self.kinds))
        opened = self.before[to][-1] if to < len(self.before) and self.before[to] else NONE
        row = self.kinds[to] if to < len(self.kinds) else "(nothing)"
        self.count("rollback", (self.where(), opened, row, self.top()))
        self.count("rows", "rolled back", len(self.kinds) - to)
        if to < len(self.before):
            self.stack = list(self.before[to])
        del self.before[to:], self.kinds[to:]
        self.call_rb = True

    def on_dec(self, o):
        again = self.dec is not None and (self.dec.get("i"), self.dec.get("tag")) == (o.get("i"), o.get("tag"))
        kinds = [f[0] for f in o.get("fs", [])]
        if kinds != self.stack:
            self.count("checks", "rebuilt stack differs from the store's at a decision")
            self.stack = kinds
        if o.get("ok") != 1:
            self.count("checks", "the recorder's stack differed (ok:0)")
        if o.get("i") != len(self.kinds):
            self.count("checks", "decision row index out of step")
        first, self.dec = self.dec is None, o
        if again:
            return
        key = self.posed(o)
        self.count("decision", key)
        self.count("posing frame is on top", key[0] == self.top())
        self.count("stack at a decision", " > ".join(kinds))
        # The rows before the first decision are the setup or the deal, not a move.
        self.count("run before the first decision" if first else "run", run_bucket(self.run))
        if not first and self.run > self.longest[0]:
            self.longest = (self.run, o.get("i", 0))
        self.run = 0
        for why in self.waiting:
            self.count("after a departure", (why,) + key)
        self.waiting = []
        self.single = key[:3] if key[3] == "1" else None
        self.empty = key[:3] if key[3] == "0" else None

    def on_end(self, o):
        over = "GameOver alive" if "GameOver" in self.kinds else "no GameOver"
        self.count("end", (self.harness, o.get("why") or "(the harness stopped)", over))
        if o.get("rows") != len(self.kinds):
            self.count("checks", "end row count out of step")
        self.count("rows", "alive at the end", len(self.kinds))
        self.count("run after the last decision", run_bucket(self.run))
        for why in self.waiting:
            self.count("after a departure", (why, "(no decision: the trace ends)", NONE, NONE, NONE))


def scan(path):
    """One file's counters, examples, longest run and size."""
    s = Scan(path)
    reader = rows.Reader(path)
    for o in rows.read(path, reader):
        s.feed(o)
    for _row, what, _detail in reader.errors:
        s.count("checks", "reader: " + what)
    if "end" not in s.t["lines"]:
        s.count("checks", "no end line")
    # The size is of the text, so a compressed corpus counts the same.
    return dict(s.t), s.examples, (s.longest[0], s.longest[1], path), reader.size


class Corpus:
    def __init__(self, name):
        self.name = name
        self.t = collections.defaultdict(collections.Counter)
        self.examples = {}
        self.longest = []
        self.files = 0
        self.bytes = 0

    def add(self, result):
        tables, examples, longest, size = result
        for table, counter in tables.items():
            self.t[table].update(counter)
        for key, path in examples.items():
            if key not in self.examples or path < self.examples[key]:
                self.examples[key] = path
        self.longest = sorted(self.longest + [longest], reverse=True)[:5]
        self.files += 1
        self.bytes += size


def files_under(root):
    found = []
    for base, _dirs, files in os.walk(root):
        found += [os.path.join(base, f) for f in files if f.endswith((".ndjson", ".ndjson.gz"))]
    return sorted(found)


def read(corpora, jobs):
    """`corpora` is [(name, dir)]; returns [Corpus]. A `*.tmp` file under a directory (a trace
    whose run did not finish) is a check of its corpus."""
    out = []
    with multiprocessing.Pool(jobs) as pool:
        for name, root in corpora:
            c = Corpus(name)
            for result in pool.imap_unordered(scan, files_under(root), chunksize=8):
                c.add(result)
            left = len(rows.unfinished(root))
            if left:
                c.t["checks"]["unfinished trace file (*.tmp), not read"] += left
            out.append(c)
    return out


def cell(v):
    return "{:,}".format(v) if isinstance(v, int) and not isinstance(v, bool) else str(v)


def table(out, corpora, name, heads, top=None, note=None, example=False):
    """One markdown table: a row per key, a column per corpus, most frequent first."""
    total = collections.Counter()
    for c in corpora:
        total.update(c.t.get(name, {}))
    if note:
        out.append(note + "\n")
    if not total:
        out.append("None.\n")
        return
    keys = sorted(total, key=lambda k: (-total[k], str(k)))
    shown = keys[:top] if top else keys
    cols = [c.name for c in corpora] + (["all"] if len(corpora) > 1 else [])
    tail = ["example"] if example else []
    out.append("| " + " | ".join(list(heads) + cols + tail) + " |")
    out.append("|" + "---|" * len(heads) + "---:|" * len(cols) + "---|" * len(tail))
    for k in shown:
        parts = [cell(p) for p in (k if isinstance(k, tuple) else (k,))]
        nums = [cell(c.t.get(name, {}).get(k, 0)) for c in corpora]
        nums += [cell(total[k])] if len(corpora) > 1 else []
        ex = []
        if example:
            paths = [c.examples[(name, k)] for c in corpora if (name, k) in c.examples]
            ex = ["`%s`" % short(paths[0])] if paths else [""]
        out.append("| " + " | ".join(parts + nums + ex) + " |")
    if top and len(keys) > top:
        rest = sum(total[k] for k in keys[top:])
        out.append("\n%s more rows not shown (%s in all).\n" % (cell(len(keys) - top), cell(rest)))
    else:
        out.append("")


def short(path):
    """The last three parts of a trace path: corpus, folder, file (as the plain file's name)."""
    return "/".join(path.removesuffix(".gz").split(os.sep)[-3:])


def report(corpora, top=40):
    out = ["# Trace census\n"]
    out.append("Written by `tools/tla/census.py`; a count is of appended rows unless it says alive.\n")
    out.append("## Corpus\n")
    out.append("| corpus | files | bytes | lines | rows appended | rows rolled back | rows alive | decisions | rollbacks "
               "| engine points |")
    out.append("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
    for c in corpora:
        rows = c.t.get("rows", {})
        nums = [c.files, c.bytes, sum(c.t.get("lines", {}).values()), rows.get("appended", 0),
                rows.get("rolled back", 0), rows.get("alive at the end", 0),
                sum(c.t.get("decision", {}).values()), sum(c.t.get("rollback", {}).values()),
                len(c.t.get("engine points", {}))]
        out.append("| %s | " % c.name + " | ".join(cell(n) for n in nums) + " |")
    out.append("")
    sections = [
        ("Files by harness", "files", ("harness", "seats", "engine"), {}),
        ("Checks", "checks", ("what did not hold",),
         {"note": "Every count here is a trace the census could not read as it expects; none is the usual."}),
        ("Engine calls", "calls", ("call", "result"), {}),
        ("Frame pushes", "push", ("frame below", "frame pushed"), {"example": True}),
        ("Frame pops", "pop", ("frame popped", "frame under it"), {}),
        ("Depth of the frame stack after a push", "depth", ("frames",), {}),
        ("Decisions", "decision", ("posing frame", "decision", "topic", "options"),
         {"example": True, "note": "One per posed decision (a decision line that repeats the last one is not counted)."}),
        ("Decisions with one option: the action that answered", "single option answered by",
         ("posing frame", "decision", "topic", "action class"), {"example": True}),
        ("Decisions with no option: the next call", "after an empty decision",
         ("posing frame", "decision", "topic", "next call"), {"example": True}),
        ("Is the posing frame on top?", "posing frame is on top", ("on top",), {}),
        ("SetDecision rows", "set-decision rows", ("frame", "decision", "options"), {}),
        ("Frame stacks at a decision", "stack at a decision", ("stack, bottom first",), {"top": top}),
        ("Rollbacks", "rollback",
         ("call", "frame on top when the mark opened", "row at the mark", "frame on top at the rollback"),
         {"example": True}),
        ("Seat departures", "leave",
         ("cause", "call", "frame on top", "pending decision", "cast or activation undone first"),
         {"example": True}),
        ("The decision after a departure", "after a departure",
         ("cause", "posing frame", "decision", "topic", "options"), {"example": True}),
        ("GameOver rows", "game over", ("call", "frame on top"), {}),
        ("How traces end", "end", ("harness", "why", "GameOver"), {"example": True}),
        ("Rows between two decisions", "run", ("rows",), {}),
        ("Rows before the first decision", "run before the first decision", ("rows",),
         {"note": "The setup of a scenario, or the deal of a game."}),
        ("Rows after the last decision", "run after the last decision", ("rows",), {}),
        ("Event kinds by the frame on top", "inside", ("frame on top", "event kind"), {"top": 4 * top}),
    ]
    for title, name, heads, opts in sections:
        out.append("## %s\n" % title)
        table(out, corpora, name, heads, **opts)
    out.append("## Longest runs of rows between two decisions\n")
    out.append("| corpus | rows | ends at row | trace |")
    out.append("|---|---:|---:|---|")
    for c in corpora:
        for rows, at, path in c.longest:
            out.append("| %s | %s | %s | `%s` |" % (c.name, cell(rows), cell(at), short(path)))
    out.append("")
    return "\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("corpus", nargs="+", metavar="NAME=DIR")
    ap.add_argument("--out", help="write the report here (default: standard output)")
    ap.add_argument("--jobs", type=int, default=8)
    ap.add_argument("--top", type=int, default=40, help="rows shown of the long tables")
    a = ap.parse_args(argv)
    corpora = []
    for spec in a.corpus:
        name, sep, root = spec.partition("=")
        if not sep or not os.path.isdir(root):
            ap.error("%s: want NAME=DIR with DIR a directory" % spec)
        corpora.append((name, root))
    read_in = read(corpora, a.jobs)
    text = report(read_in, a.top)
    if a.out:
        with open(a.out, "w", encoding="utf-8") as f:
            f.write(text + "\n")
    else:
        print(text)
    # A check is a trace that did not read as it must: the report lists them, the exit says so.
    failed = sum(sum(c.t.get("checks", {}).values()) for c in read_in)
    if failed:
        print("census: %d check(s) did not hold (the report's Checks table)" % failed, file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
