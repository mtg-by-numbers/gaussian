"""classes.py: the first-difference class census and the M2 measure over xengine run dirs.

    python3 -I tools/xengine/parity/classes.py census DIR [DIR...] [--mode lockstep|stock]
                                                        [--pair A~B] [--json OUT]
    python3 -I tools/xengine/parity/classes.py m2 DIR [DIR...] --known known-classes.tsv
                                                        [--mode lockstep|stock]

`census` walks one or more run directories, compares the engines' traces of every policy directory
the way parity.py does, and prints, per (policy, pair), the games compared, the games excluded (by
exclusion class), the identical games and the uncapped sub-class histogram: one entry per first
difference, keyed by class and by the set of differing fields, which is the sub-class key of the
12-04 class census. Both run layouts are one code path: a flat run directory holds one
subdirectory per policy, and a batched one (`xpar-batch.sh` output, `s0001-0100/...`) holds one
subdirectory per batch, each with one subdirectory per policy; a batch's counts are summed into
its policy's row. `--mode stock` reads the `stock-<engine>.trace` files instead of the
`<engine>.trace` files, and `--pair A~B` keeps one engine pair.

`m2` prints the roadmap milestone measure from the same census: one line

    m2: <compared> compared, <identical> identical, <known> first differences with an issue,
        <unknown> unexplained, <stalls> stalls

and then every unexplained sub-class with its count, most frequent first, and, when a game was
excluded, one `excluded:` line and every unexplained exclusion: its reason and the X record's own
detail, matched against the same rows (an excluded game is never compared and never leaves the
denominator, X7). A first difference is
*known* when its class and field set match a row of the `--known` table
(`known-classes.tsv`: class, fields, issue, rule, owner, note, corpus), which is the list of sub-classes a
named finding already explains; a row's `fields` cell may use `*` (fnmatch) where a field name
holds a seat index that varies between games. `m2` never fails on its numbers: the counts are a
report, not a gate. It exits 2 only when it cannot read its inputs, and 0 otherwise.

Counts are per engine pair and summed over every run directory and batch given, so a three-engine
run counts one game once per pair, exactly as `census` prints it.

parity.py keeps only its first KEEP (10) first-divergence records per class, which is enough to
name a class but not to count its sub-classes; `census` raises the cap on its own imported module
object, as the 12-04 census script did, and never writes parity.json, so parity.py's own outputs
are unchanged. The tool is deterministic (sorted keys, no clock, no randomness) and reads traces
only; it never runs an engine and never commits a run.
"""
import fnmatch
import json
import os
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import parity  # noqa: E402

SCHEMA = "parity/census/1"
MODES = ("lockstep", "stock")
STOCK = "stock-"
TRACE = ".trace"
KNOWN_COLUMNS = ("class", "fields", "issue", "rule", "owner", "note", "corpus")
OWNERS = ("gaussian", "gorge", "adapter")
# The uncapped tally: parity.py keeps KEEP records per class, which loses sub-class counts.
UNCAPPED = 10 ** 9


def _uncap():
    """Raise parity.py's record cap on the module object this file imported."""
    parity.KEEP = UNCAPPED


# ---------------------------------------------------------------- run directories

def _has_trace(path):
    try:
        return any(n.endswith(TRACE) for n in os.listdir(path))
    except OSError:
        return False


def _policy_dirs(root):
    """(policy, path) for every policy directory of one run root, flat or batched."""
    if not os.path.isdir(root):
        raise ValueError(f"{root}: not a directory")
    found = []
    for name in sorted(os.listdir(root)):
        path = os.path.join(root, name)
        if name.startswith(".") or not os.path.isdir(path):
            continue
        if _has_trace(path):
            found.append((name, path))
            continue
        for sub in sorted(os.listdir(path)):
            sub_path = os.path.join(path, sub)
            if sub.startswith(".") or not os.path.isdir(sub_path) or not _has_trace(sub_path):
                continue
            found.append((sub, sub_path))
    return found


def _traces(path, mode):
    """{engine: parsed trace} for one policy directory under `mode`."""
    traces = {}
    for name in sorted(os.listdir(path)):
        if not name.endswith(TRACE):
            continue
        engine = name[:-len(TRACE)]
        if engine.startswith(STOCK):
            if mode != "stock":
                continue
            engine = engine[len(STOCK):]
        elif mode != "lockstep":
            continue
        traces[engine] = parity.parse_trace(os.path.join(path, name))
    return traces


# ---------------------------------------------------------------- the census

def _row(policy, pair):
    return {"policy": policy, "pair": pair, "compared": 0, "identical": 0,
            "excluded": {}, "counts": {}, "excluded_counts": {}}


def _finish(row):
    """A row in output order: excluded reasons and sub-classes sorted by count then name."""
    counts = sorted(row["counts"].items(), key=lambda kv: (-kv[1], kv[0]))
    excl = sorted(row["excluded_counts"].items(), key=lambda kv: (-kv[1], kv[0]))
    return {
        "policy": row["policy"],
        "pair": row["pair"],
        "compared": row["compared"],
        "identical": row["identical"],
        "excluded": dict(sorted(row["excluded"].items())),
        "subclasses": [{"class": cls, "fields": fields, "count": n}
                       for (cls, fields), n in counts],
        "excluded_subclasses": [{"class": reason, "fields": detail, "count": n}
                                for (reason, detail), n in excl],
    }


def census(dirs, mode="lockstep", pair=None):
    """The uncapped first-difference census of the given run directories."""
    if mode not in MODES:
        raise ValueError(f"unknown mode {mode!r}, want one of {', '.join(MODES)}")
    _uncap()
    rows = {}
    for root in dirs:
        for policy, path in _policy_dirs(root):
            traces = _traces(path, mode)
            if len(traces) < 2:
                continue
            doc = parity.compare(traces)
            for name, rec in doc["pairs"].items():
                if pair and name != pair:
                    continue
                row = rows.setdefault((policy, name), _row(policy, name))
                row["compared"] += rec["games_compared"]
                row["identical"] += rec["identical"]
                for reason, n in rec["excluded_by_reason"].items():
                    row["excluded"][reason] = row["excluded"].get(reason, 0) + n
                for reason, by in rec.get("excluded_by_detail", {}).items():
                    for detail, n in by.items():
                        key = (reason, detail)
                        row["excluded_counts"][key] = row["excluded_counts"].get(key, 0) + n
                for cls, recs in rec["first_divergences"].items():
                    for r in recs:
                        key = (cls, r.get("field", "?"))
                        row["counts"][key] = row["counts"].get(key, 0) + 1
    out = [_finish(rows[key]) for key in sorted(rows)]
    return {"schema": SCHEMA, "mode": mode, "pair": pair, "rows": out}


def format_census(doc):
    """The census as text: one head line per (policy, pair) and its sub-class histogram."""
    lines = []
    for row in doc["rows"]:
        head = (f"{row['policy']:15s} {row['pair']:20s} cmp={row['compared']:3d} "
                f"excl={sum(row['excluded'].values()):3d} ident={row['identical']:3d}")
        if row["excluded"]:
            head += " [" + ", ".join(f"{k} {v}" for k, v in row["excluded"].items()) + "]"
        lines.append(head)
        parts = [f"{sc['class']}:{sc['fields']} {sc['count']}" for sc in row["subclasses"]]
        lines.append("   " + (", ".join(parts) if parts else "-"))
    return "\n".join(lines)


# ---------------------------------------------------------------- the known classes

def read_known(path):
    """The known-classes rows: class, fields (fnmatch pattern), issue, rule, owner, note, corpus.

    `corpus` names the corpus whose runs showed the row (the standing run judges only its own
    corpus's rows); a table without the column reads every row's corpus as empty."""
    rows = []
    with open(path, encoding="utf-8") as fh:
        for no, line in enumerate(fh, 1):
            line = line.rstrip("\r\n")
            if not line.strip() or line.startswith("#"):
                continue
            cells = line.split("\t")
            if cells[0] == KNOWN_COLUMNS[0]:
                continue
            if len(cells) not in (len(KNOWN_COLUMNS) - 1, len(KNOWN_COLUMNS)):
                raise ValueError(f"{os.path.basename(path)}:{no}: want {len(KNOWN_COLUMNS)} "
                                 f"tab-separated columns ({', '.join(KNOWN_COLUMNS)})")
            row = dict(zip(KNOWN_COLUMNS, cells + [""]))
            if row["owner"] not in OWNERS:
                raise ValueError(f"{os.path.basename(path)}:{no}: owner {row['owner']!r} is not one "
                                 f"of {', '.join(OWNERS)}")
            rows.append(row)
    return rows


def _explained(known, cls, fields):
    for row in known:
        if row["class"] == cls and fnmatch.fnmatchcase(fields, row["fields"]):
            return True
    return False


# ---------------------------------------------------------------- the M2 measure

def m2(dirs, known, mode="lockstep"):
    """The roadmap M2 measure (report-only) from the census of the given run directories."""
    rows = read_known(known)
    doc = census(dirs, mode=mode)
    compared = sum(r["compared"] for r in doc["rows"])
    identical = sum(r["identical"] for r in doc["rows"])
    stalls = sum(r["excluded"].get("stall", 0) for r in doc["rows"])
    known_n, unknown = 0, {}
    for r in doc["rows"]:
        for sc in r["subclasses"]:
            if _explained(rows, sc["class"], sc["fields"]):
                known_n += sc["count"]
            else:
                key = (sc["class"], sc["fields"])
                unknown[key] = unknown.get(key, 0) + sc["count"]
    lines = [f"m2: {compared} compared, {identical} identical, {known_n} first differences with "
             f"an issue, {sum(unknown.values())} unexplained, {stalls} stalls"]
    for (cls, fields), n in sorted(unknown.items(), key=lambda kv: (-kv[1], kv[0])):
        lines.append(f"   {cls}:{fields} {n}")
    # Excluded games stay out of `compared` and in the run's denominator (X7); a row names their cause.
    ex_known, ex_unknown = 0, {}
    for r in doc["rows"]:
        for sc in r["excluded_subclasses"]:
            if _explained(rows, sc["class"], sc["fields"]):
                ex_known += sc["count"]
            else:
                key = (sc["class"], sc["fields"])
                ex_unknown[key] = ex_unknown.get(key, 0) + sc["count"]
    if ex_known or ex_unknown:
        lines.append(f"excluded: {ex_known} with an issue, {sum(ex_unknown.values())} unexplained")
        for (cls, fields), n in sorted(ex_unknown.items(), key=lambda kv: (-kv[1], kv[0])):
            lines.append(f"   {cls}:{fields} {n}")
    return "\n".join(lines)


# ---------------------------------------------------------------- command line

def _usage():
    print(__doc__.split("\n\n")[0], file=sys.stderr)
    return 2


def _parse(argv, allowed):
    """Positional directories and the `--name VALUE` options in `allowed`."""
    dirs, opts = [], {}
    it = iter(argv)
    for arg in it:
        if arg.startswith("--"):
            if arg not in allowed:
                raise ValueError(f"unknown option {arg}")
            value = next(it, None)
            if value is None:
                raise ValueError(f"{arg} wants a value")
            opts[arg] = value
        else:
            dirs.append(arg)
    return dirs, opts


def cmd_census(argv):
    try:
        dirs, opts = _parse(argv, ("--mode", "--pair", "--json"))
        if not dirs:
            return _usage()
        doc = census(dirs, mode=opts.get("--mode", "lockstep"), pair=opts.get("--pair"))
    except (ValueError, OSError, parity.ParseError) as e:
        print(f"classes: {e}", file=sys.stderr)
        return 2
    text = format_census(doc)
    if text:
        print(text)
    if "--json" in opts:
        try:
            with open(opts["--json"], "w", encoding="utf-8") as fh:
                json.dump(doc, fh, indent=1, sort_keys=True)
                fh.write("\n")
        except OSError as e:
            print(f"classes: {e}", file=sys.stderr)
            return 2
    return 0


def cmd_m2(argv):
    try:
        dirs, opts = _parse(argv, ("--mode", "--known"))
        if not dirs or "--known" not in opts:
            return _usage()
        text = m2(dirs, opts["--known"], mode=opts.get("--mode", "lockstep"))
    except (ValueError, OSError, parity.ParseError) as e:
        print(f"classes: {e}", file=sys.stderr)
        return 2
    print(text)
    return 0


def main(argv):
    if not argv or argv[0] not in ("census", "m2"):
        return _usage()
    return (cmd_census if argv[0] == "census" else cmd_m2)(argv[1:])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
