#!/usr/bin/env python3
"""Cross-check each rule-map row's gaussian claim against the evidence (check.py step 12).

A rule map's status cell (the fifth cell, "Reference status") leads with the sister engine's
verdict; gaussian's own status is the tail, `gx <word>` (`follows; gx unbuilt: ...`,
`none: no row; gx follows: ...`). This reads every row and sets its gx word against what the
corpus shows for each of the row's ids:

  * cited: a scenario under scenarios/ cites the id (a `cites` line), or, for a bare title id,
    one of its lettered subrules;
  * named: a mutant row (`ALL` or `SCOPED` under crates/gx-scenario/src/run/engine/mutant/)
    names the id, so a citing scenario can prove it (the ledger credits a pass only then);
  * exempt: the id reads n/a or deferred in the ledger whatever cites it
    (scenarios/unobservable.txt, scenarios/variant-only.txt, mechanism `definition`/`deferred`).

The ledger's status for an id is the same derivation over a run; `--ledger PATH` reads a
gx-ledger TSV (`cargo run -p gx-scenario --bin gx-ledger`, `.spike/ledger.tsv`) for the run's
statuses instead of the static estimate (cited and named: follows; cited only: not-impl, dry;
neither: not-impl). No run is needed for the check: it reads committed files only.

Finding classes:

  follows-uncited   the gx tail says follows and an id of the row that is not exempt has no
                    citing scenario. Fails (check.py step 12).
  follows-unproven  the gx tail says follows, every id is cited, but one has no mutant row naming
                    it (or, with --ledger, the run does not read follows). Report only.
  says-uncited      the status cell says "no scenario cites it" (or "no scenario cites ID, ID") and
                    a scenario cites an id the claim covers (each id of a range counts). Fails
                    (check.py step 12): the row tells a reader work is missing when it is done.
  untailed-open     no gx tail, and an id of the row is open (estimate not-impl or partial): the
                    first word is the sister engine's, so the row says nothing true about
                    gaussian. Fails (check.py step 12).
  untailed-follows  no gx tail and the first word is "follows": easy to read as gaussian's. Report.

  python3 tools/spike/gx_claims.py                 # counts per class
  python3 tools/spike/gx_claims.py --list CLASS    # every finding of a class, file:line id why
  python3 tools/spike/gx_claims.py --check         # exit 1 on a failing class (check.py step 12)
  python3 tools/spike/gx_claims.py --ledger .spike/ledger.tsv --list follows-unproven
  python3 tools/spike/gx_claims.py --fix untailed-follows --files 'docs/rules/7*.md' --ledger .spike/ledger.tsv [--dry-run]

--fix writes the missing gx tail into the status cell of every row of the class in the pages
matching --files (a path glob from the repository root), from the run's statuses (--ledger is
required: the static estimate is not proof); only untailed-follows is accepted. The line's bytes
outside that one cell are kept. A second run finds nothing to write. --dry-run prints the same
lines and the count and writes nothing.
"""
import collections
import fnmatch
import glob
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import check as spike_check  # noqa: E402  (ids_in: the one reader of a CR id cell)

CLASSES = ("follows-uncited", "says-uncited", "follows-unproven", "untailed-open", "untailed-follows")
FAILING = ("follows-uncited", "says-uncited", "untailed-open", "untailed-follows")
FIX = {
    "follows-uncited": "say gx partial and name the uncited ids, or cite them in a scenario",
    "says-uncited": "name the scenario that cites the id and what it still lacks, or say which part has no proof",
    "untailed-follows": "end the status cell with the gx tail the ledger run gives: gx_claims.py --fix untailed-follows --files GLOB --ledger .spike/ledger.tsv",
    "untailed-open": "end the status cell with a gx tail: gx not-impl, gx partial (<why>) or gx unbuilt (#issue)",
}
ROW = re.compile(r"^\|\s*`?\d{3}")
GX = re.compile(r"\bgx\s+(follows|partial|not-impl|unbuilt|unproven|n/a|deferred|deviates)\b")
CR_ID = re.compile(r'"(\d{3}(?:\.\d+[a-z]?)?)"')
NO_CITE = re.compile(r"no scenario cites ((?:it|\d{3}(?:\.\d+[a-z]?)?(?:,\s*(?:and\s+)?\d{3}(?:\.\d+[a-z]?)?)*))")
MUTANT_TABLE = re.compile(r"pub const (?:ALL|SCOPED): &\[\(M,[^=]*=(.*?)\];", re.S)


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def cells_of(line):
    return [c.strip() for c in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def gx_word(status):
    """gaussian's word in a status cell, or None when the row has no gx tail. A cell with several
    gx words ("gx follows (2 scn); gx partial") claims follows only when every one is follows."""
    words = GX.findall(status.replace("`", ""))
    if not words:
        return None
    return next((w for w in words if w != "follows"), "follows")


def first_word(status):
    m = re.match(r"[a-z/-]+", status.replace("`", "").strip())
    return m.group(0) if m else ""


def scenario_cites(root):
    out = set()
    for path in glob.glob(os.path.join(root, "scenarios/**/*.scn"), recursive=True):
        for line in read(path).splitlines():
            if line.startswith("cites "):
                out.update(line.split()[1:])
    return out


def mutant_ids(root):
    """Ids a mutant row names: the id lists of every `ALL` and `SCOPED` table."""
    out = set()
    for path in glob.glob(os.path.join(root, "crates/gx-scenario/src/run/engine/mutant/**/*.rs"), recursive=True):
        for table in MUTANT_TABLE.findall(read(path)):
            out.update(CR_ID.findall(table))
    return out


def listed(root, name):
    path = os.path.join(root, "scenarios", name)
    if not os.path.exists(path):
        return set()
    return {l.split()[0] for l in read(path).splitlines() if l.strip() and not l.startswith("#")}


def ledger_tsv(path):
    out = {}
    for line in read(path).splitlines()[1:]:
        f = line.split("\t")
        if len(f) > 1:
            out[f[0]] = f[1]
    return out


class Evidence:
    def __init__(self, root=ROOT, ledger=None):
        self.cites = scenario_cites(root)
        self.named = mutant_ids(root)
        self.exempt = listed(root, "unobservable.txt") | listed(root, "variant-only.txt")
        self.ledger = ledger_tsv(ledger) if ledger else None
        self.order = spike_check.ORDER

    def subrules(self, i):
        return [k for k in self.order if k.startswith(i) and re.fullmatch(r"[a-z]+", k[len(i):] or "-")]

    def cited(self, i):
        return i in self.cites or any(s in self.cites for s in self.subrules(i))

    def status(self, i, mech):
        """(status, why) for an id: the run's when a ledger TSV is given, else the static estimate."""
        if i in self.exempt or mech == "definition":
            return "n/a", ""
        if mech == "deferred":
            return "deferred", ""
        if self.ledger is not None:
            return self.ledger.get(i, "not-impl"), "ledger"
        if not self.cited(i):
            return "not-impl", "no scenario cites it"
        if i not in self.named and not any(s in self.named for s in self.subrules(i)):
            return "not-impl", "cited, but no mutant row names it (dry)"
        return "follows", ""


def findings(root=ROOT, ev=None):
    """[(class, path:line, row ids text, why)] over every rule map row."""
    ev = ev or Evidence(root)
    out = []
    for path in sorted(glob.glob(os.path.join(root, "docs/rules/*.md"))):
        rel = os.path.relpath(path, root)
        for n, line in enumerate(read(path).split("\n"), 1):
            if not ROW.match(line):
                continue
            cells = cells_of(line)
            if len(cells) < 5:
                continue
            ids = [i for i in spike_check.ids_in(cells[0]) if isinstance(i, str)]
            mech = cells[3].replace("`", "").strip()
            status = cells[4]
            if first_word(status) == "none" and not gx_word(status) and mech == "definition":
                continue
            word, at = gx_word(status), f"{rel}:{n}"
            open_ids = [(i, *ev.status(i, mech)) for i in ids]
            open_ids = [(i, s, why) for i, s, why in open_ids if s in ("not-impl", "partial")]
            uncited = [i for i in ids if ev.status(i, mech)[0] not in ("n/a", "deferred") and not ev.cited(i)]
            m = NO_CITE.search(status)
            if m:
                named = ids if m.group(1) == "it" else re.findall(r"\d{3}(?:\.\d+[a-z]?)?", m.group(1))
                hit = [i for i in named if i in ev.cites]
                if hit:
                    out.append(("says-uncited", at, cells[0], "status says no scenario cites it, but one cites " + ", ".join(hit)))
            if word == "follows":
                if uncited:
                    out.append(("follows-uncited", at, cells[0], "no scenario cites " + ", ".join(uncited)))
                elif open_ids:
                    out.append(("follows-unproven", at, cells[0],
                                "; ".join(f"{i} {s}" + (f" ({why})" if why else "") for i, s, why in open_ids)))
            elif word is None:
                if open_ids:
                    out.append(("untailed-open", at, cells[0],
                                f"reads {first_word(status) or 'blank'}; open: " + ", ".join(i for i, _, _ in open_ids)))
                if first_word(status) == "follows":
                    out.append(("untailed-follows", at, cells[0], "first word follows, no gx tail"))
    return out


SEP = re.compile(r"(?<!\\)\|")
FIXABLE = ("untailed-follows",)


def tail_for(ev, ids, mech):
    """The gx tail for a row's ids from the run: follows when every id is follows, n/a or deferred
    and one is follows; the word n/a or deferred when none is built; else partial (or not-impl when
    nothing is built) with the open ids and their words."""
    sts = [(i, ev.status(i, mech)[0]) for i in ids]
    open_ = [(i, s) for i, s in sts if s in ("not-impl", "partial")]
    if not open_:
        words = {s for _, s in sts}
        if "follows" in words:
            return "; gx follows"
        return "; gx " + ("deferred" if "deferred" in words else "n/a")
    built = any(s in ("follows", "partial") for _, s in sts)
    return f"; gx {'partial' if built else 'not-impl'} (" + ", ".join(f"{i} {s}" for i, s in open_) + ")"


def with_status_cell(line, tail):
    """`line` with `tail` appended to the fifth cell; every other byte is kept, an escaped pipe
    is not a separator."""
    seps = [m.start() for m in SEP.finditer(line)]
    start, end = seps[4] + 1, seps[5] if len(seps) > 5 else len(line)
    body = line[start:end].rstrip()
    return line[:start] + body + tail + line[start + len(body):]


def fix(root, cls, files, ledger, dry_run=False):
    """Write the missing tails of class `cls` in the pages matching `files`; [(path:line, ids, tail)]."""
    ev = Evidence(root, ledger)
    todo = collections.defaultdict(list)
    for c, at, _, _ in findings(root, ev):
        path, n = at.rsplit(":", 1)
        if c == cls and fnmatch.fnmatch(path, files):
            todo[path].append(int(n))
    done = []
    for path in sorted(todo):
        full = os.path.join(root, path)
        with open(full, encoding="utf-8", newline="") as f:
            lines = f.read().split("\n")
        for n in todo[path]:
            cells = cells_of(lines[n - 1])
            ids = [i for i in spike_check.ids_in(cells[0]) if isinstance(i, str)]
            tail = tail_for(ev, ids, cells[3].replace("`", "").strip())
            lines[n - 1] = with_status_cell(lines[n - 1], tail)
            done.append((f"{path}:{n}", " ".join(ids), tail))
        if not dry_run:
            with open(full, "w", encoding="utf-8", newline="") as f:
                f.write("\n".join(lines))
    return done


def check(root=ROOT):
    """Failure lines for check.py step 12: every row of a failing class."""
    return [f"gx claim: {at}: {ids}: {c}: {why}; {FIX[c]}" for c, at, ids, why in findings(root) if c in FAILING]


def main(argv):
    ledger = argv[argv.index("--ledger") + 1] if "--ledger" in argv else None
    if "--fix" in argv:
        cls = argv[argv.index("--fix") + 1]
        if cls not in FIXABLE:
            print(f"gx_claims: --fix takes {', '.join(FIXABLE)}, not {cls}")
            return 2
        if ledger is None:
            print("gx_claims: --fix needs --ledger TSV (the static estimate is not proof)")
            return 2
        if "--files" not in argv:
            print("gx_claims: --fix needs --files GLOB")
            return 2
        done = fix(ROOT, cls, argv[argv.index("--files") + 1], ledger, "--dry-run" in argv)
        for at, ids, tail in done:
            print(f"{at} {ids} -> {tail}")
        print(f"{len(done)} rows" + (" (dry run)" if "--dry-run" in argv else ""))
        return 0
    fs = findings(ROOT, Evidence(ROOT, ledger))
    if "--list" in argv:
        want = argv[argv.index("--list") + 1]
        for c, at, ids, why in fs:
            if c == want:
                print(f"{at}\t{ids}\t{why}")
        return 0
    counts = collections.Counter(c for c, *_ in fs)
    if "--check" in argv:
        bad = check(ROOT)
        for line in bad:
            print(line)
        return 1 if bad else 0
    for c in CLASSES:
        print(f"{c}\t{counts[c]}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
