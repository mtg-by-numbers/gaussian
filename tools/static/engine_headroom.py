#!/usr/bin/env python3
"""Engine headroom report: free opcodes, listened kinds, internal kinds and count bits (#2782). Report only.

    python3 tools/static/engine_headroom.py --report [--days N]

Reads the sources, never builds Rust: the op table and the deferred blocks in
crates/gx-prog/src/op/code.rs (held codes from crates/gx-prog/tests/headroom.rs),
the kind blocks in docs/hld/spec/events.toml, and the count `ext` table in
crates/gx-prog/src/count.rs. For each space it prints the free count, the additions over the
last DAYS days (the sources at HEAD against the sources at the last commit before then, from
`git show`), the weeks left at that rate, and WARN under the warning threshold. A space the
sources do not have yet (internal kinds, the count `ext` word) prints `n/a (not yet)`, and
starts reporting by itself when its source appears. It always exits 0: the hard floors are
the tests crates/gx-prog/tests/headroom.rs and crates/gx-state/tests/kind_headroom.rs.
Design: engine headroom, "Headroom check". Not tools/static/headroom.py, the line-cap report.
"""
import argparse
import os
import re
import subprocess
import sys
import tomllib

ROOT = subprocess.run(
    ["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, cwd=os.path.dirname(os.path.abspath(__file__))
).stdout.strip() or "."

CODE = "crates/gx-prog/src/op/code.rs"
HEADROOM_TEST = "crates/gx-prog/tests/headroom.rs"
EVENTS = "docs/hld/spec/events.toml"
COUNT = "crates/gx-prog/src/count.rs"
SOURCES = (CODE, HEADROOM_TEST, EVENTS, COUNT)
# Warn when a space has fewer free than this.
WARN = {"opcodes": 48, "listened kinds": 16, "internal kinds": 32, "count bits": 4}
ROW = re.compile(r"=\s*(0x[0-9A-Fa-f]{2,3})\s+\"[A-Z0-9_]+\"\s+\w+\s+\[")
BLOCK = re.compile(r"\(\s*(0x[0-9A-Fa-f]{2,3})\s*,\s*\"")
HELD = re.compile(r"const HELD:[^=]*=\s*\[([^\]]*)\]")
EXT = re.compile(r"pub const EXT_\w+:\s*u16\s*=\s*([^;]+);")


def opcodes(code, test):
    """(free, total) opcodes from code.rs and the test's held codes, or None."""
    if code is None:
        return None
    rows = {int(m, 16) for m in ROW.findall(code)}
    held = set()
    m = HELD.search(test or "")
    if m:
        held = {int(x, 16) for x in re.findall(r"0x[0-9A-Fa-f]+", m.group(1))}
    deferred_src = re.search(r"pub const DEFERRED:[^=]*=\s*\[(.*?)\];", code, re.S)
    blocks = set()
    for start in (deferred_src and BLOCK.findall(deferred_src.group(1))) or []:
        blocks.update(range(int(start, 16), int(start, 16) + 8))
    total = 1024 if re.search(r"#\[repr\(u16\)\]\s*#\[derive[^\]]*\]\s*pub enum Opcode", code) else 256
    taken = rows | held | blocks
    return total - len(taken), len(rows)


def kinds(events):
    """(listened free, listened used, internal free or None, internal used) from events.toml."""
    if events is None:
        return None
    doc = tomllib.loads(events)
    row = doc["row"]
    ords = [k["ordinal"] for k in doc.get("kind", [])]
    reserved = row["reserved_from"]
    lo, hi = row.get("ordinary_from"), row.get("ordinary_to")
    slots = reserved + (hi - lo + 1 if lo is not None and hi is not None else 0)
    internal_from = row.get("internal_from")
    ordinary = [o for o in ords if o < reserved or (lo is not None and lo <= o <= hi)]
    if internal_from is None:
        return slots - len(ordinary), len(ordinary), None, 0
    internal = [o for o in ords if o >= internal_from]
    return slots - len(ordinary), len(ordinary), 256 - internal_from - len(internal), len(internal)


def count_bits(src):
    """(free, used) of the 16 count `ext` bits, or None when the table is not there yet."""
    if src is None:
        return None
    used = 0
    for expr in EXT.findall(src):
        expr = expr.strip()
        m = re.fullmatch(r"1\s*<<\s*(\d+)", expr)
        if m:
            used |= 1 << int(m.group(1))
        elif re.fullmatch(r"0[xX][0-9A-Fa-f_]+|\d+", expr):
            used |= int(expr.replace("_", ""), 0)
    return 16 - bin(used & 0xFFFF).count("1"), bin(used & 0xFFFF).count("1")


def spaces(read):
    """{space: (free, used) or None} from `read(path) -> text or None`."""
    k = kinds(read(EVENTS))
    return {
        "opcodes": opcodes(read(CODE), read(HEADROOM_TEST)),
        "listened kinds": k and (k[0], k[1]),
        "internal kinds": k and k[2] is not None and (k[2], k[3]) or None,
        "count bits": count_bits(read(COUNT)),
    }


def git_reader(rev, root=ROOT):
    def read(path):
        arg = f"{rev}:{path}" if rev else None
        if arg is None:
            try:
                with open(f"{root}/{path}") as f:
                    return f.read()
            except OSError:
                return None
        p = subprocess.run(["git", "show", arg], cwd=root, capture_output=True, text=True)
        return p.stdout if p.returncode == 0 else None

    return read


def base_rev(days, root=ROOT):
    p = subprocess.run(
        ["git", "rev-list", "-1", f"--before={days} days ago", "HEAD"],
        cwd=root, capture_output=True, text=True,
    )
    return p.stdout.strip() or None


def line(space, now, then, days):
    """One report line for a space; `then` is None when the old sources lack it."""
    if now is None:
        return f"{space}: n/a (not yet)"
    free, used = now
    out = f"{space}: {free} free"
    if then is None:
        out += ", additions n/a, weeks left n/a"
    else:
        added = max(0, used - then[1])
        weeks = "no growth" if added == 0 else f"{free / (added * 7 / days):.1f}"
        out += f", {added} added in {days} days, weeks left {weeks}"
    if free < WARN[space]:
        out += f"  WARN (under {WARN[space]} free)"
    return out


def report(now, then, days):
    rows = [line(s, now[s], then.get(s) if then else None, days) for s in WARN]
    warned = sum(1 for r in rows if "WARN" in r)
    return "\n".join(rows + [f"headroom: {warned} of {len(WARN)} spaces under their warning threshold"])


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--report", action="store_true", help="print the report (the only mode)")
    ap.add_argument("--days", type=int, default=7, help="history window for weeks left")
    args = ap.parse_args(argv)
    now = spaces(git_reader(None))
    rev = base_rev(args.days)
    then = spaces(git_reader(rev)) if rev else None
    print(report(now, then, args.days))
    return 0


if __name__ == "__main__":
    sys.exit(main())
