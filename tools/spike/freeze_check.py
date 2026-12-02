#!/usr/bin/env python3
"""Record-layout freeze check against docs/hld/spec/layouts.lock (D12, #123).

  python3 tools/spike/freeze_check.py          # check docs/hld/layouts/*.toml against the lock; exit 1 on any problem
  python3 tools/spike/freeze_check.py --write  # create the lock, or append new entries and apply reserve carves

Every [record] in docs/hld/layouts/*.toml is locked by record name, byte size, and each field's
name, bit offset, bit width and kind. Moving, resizing, renaming or removing a locked field fails,
except when a locked `reserve` field is carved into new fields sitting inside its bit span.
check.py calls problems(ROOT); this module is also runnable alone. Standard library only.
"""
import argparse
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
_GEN_DIR = os.path.join(ROOT, "tools", "gen")
if _GEN_DIR not in sys.path:
    sys.path.insert(0, _GEN_DIR)
import layouts  # noqa: E402

LAYOUTS_DIR = "docs/hld/layouts"
LOCK_PATH = "docs/hld/spec/layouts.lock"

HEADER = [
    "# Layout freeze lock (D12, #123): record sizes and field offsets/widths from docs/hld/layouts/*.toml.",
    "# Update (append new records/fields or carve reserve fields only):",
    "#   python3 tools/spike/freeze_check.py --write",
]

REC_RE = re.compile(r"^R (\S+) size=(\d+)$")
FLD_RE = re.compile(r"^F (\S+) (.+) off=(\d+) bits=(\d+) kind=(\S+)$")


def read_records(root=ROOT):
    """Read every [record] in docs/hld/layouts/*.toml (sorted by filename).

    Returns [(record_name, size_bytes, [(field_name, bit_offset, nbits, kind), ...])].
    Offsets are computed as a running sum of `bits` or `8 * bytes`, matching layouts.plan().
    """
    out = []
    pattern = os.path.join(root, LAYOUTS_DIR, "*.toml")
    for path in sorted(glob.glob(pattern), key=os.path.basename):
        doc = layouts.load_toml(path)
        if "record" not in doc:
            continue
        rec = doc["record"]
        fields = []
        off = 0
        for f in rec["fields"]:
            nb = int(f.get("bits", 8 * f.get("bytes", 0)))
            kind = f.get("kind") or "-"
            fields.append((f["name"], off, nb, kind))
            off += nb
        out.append((rec["name"], int(rec["size"]), fields))
    return out


def lock_lines(root=ROOT):
    """Canonical lock lines for every record and field under docs/hld/layouts/*.toml."""
    lines = []
    for rname, size, fields in read_records(root):
        lines.append(f"R {rname} size={size}")
        for fname, off, nb, kind in fields:
            lines.append(f"F {rname} {fname} off={off} bits={nb} kind={kind}")
    return lines


def _parse_lock(raw_lines):
    records = []
    fields = []
    locked_names = {}
    errors = []
    for lineno, raw in enumerate(raw_lines, 1):
        s = raw.strip()
        if not s or s.startswith("#"):
            continue
        m = REC_RE.match(s)
        if m:
            records.append((lineno, m.group(1), int(m.group(2))))
            locked_names.setdefault(m.group(1), set())
            continue
        m = FLD_RE.match(s)
        if m:
            rname, fname, off, bits, kind = (
                m.group(1),
                m.group(2),
                int(m.group(3)),
                int(m.group(4)),
                m.group(5),
            )
            fields.append((lineno, rname, fname, off, bits, kind))
            locked_names.setdefault(rname, set()).add(fname)
            continue
        errors.append(f"{LOCK_PATH}:{lineno}: malformed lock line: {s!r}")
    return records, fields, locked_names, errors


def _carve_fields(cfields, loff, lbits, rfname, locked_names):
    """Return current fields carving locked reserve [loff, loff+lbits), or None if invalid."""
    lend = loff + lbits
    over = [f for f in cfields if f[1] < lend and f[1] + f[2] > loff]
    if not over:
        return None
    for fname, foff, fbits, _ in cfields:
        if fname == rfname and not (foff >= loff and foff + fbits <= lend):
            return None
    total = 0
    for fname, foff, fbits, fkind in over:
        if foff < loff or foff + fbits > lend:
            return None
        if fname == rfname:
            if fkind != "reserve":
                return None
        elif fname in locked_names:
            return None
        total += fbits
    if total != lbits:
        return None
    return over


def problems(root=ROOT):
    """Check current layout TOMLs against docs/hld/spec/layouts.lock; return failure lines."""
    lock_file = os.path.join(root, LOCK_PATH)
    if not os.path.exists(lock_file):
        return [f"{LOCK_PATH}: missing (run python3 tools/spike/freeze_check.py --write)"]
    with open(lock_file, encoding="utf-8") as fh:
        raw_lines = fh.read().splitlines()
    records, fields, locked_names, fails = _parse_lock(raw_lines)
    cur_list = read_records(root)
    cur_records = {rname: (size, flist) for rname, size, flist in cur_list}
    cur_fields = {
        rname: {fname: (off, nb, kind) for fname, off, nb, kind in flist}
        for rname, _, flist in cur_list
    }

    for lineno, rname, lsize in records:
        if rname not in cur_records:
            fails.append(f"{LOCK_PATH}:{lineno}: record {rname} is missing")
            continue
        csize, _ = cur_records[rname]
        if csize != lsize:
            fails.append(f"{LOCK_PATH}:{lineno}: record {rname} size changed: locked {lsize}, now {csize}")

    for lineno, rname, fname, loff, lbits, lkind in fields:
        if rname not in cur_records:
            continue
        _, cflist = cur_records[rname]
        cmap = cur_fields[rname]
        if fname in cmap:
            coff, cbits, _ = cmap[fname]
            if coff == loff and cbits == lbits:
                continue
            if lkind == "reserve" and _carve_fields(cflist, loff, lbits, fname, locked_names[rname]) is not None:
                continue
            if coff != loff and cbits != lbits:
                fails.append(
                    f"{LOCK_PATH}:{lineno}: field {rname}.{fname} moved and resized: "
                    f"locked off={loff} bits={lbits}, now off={coff} bits={cbits}"
                )
            elif coff != loff:
                fails.append(
                    f"{LOCK_PATH}:{lineno}: field {rname}.{fname} moved: locked off={loff}, now off={coff}"
                )
            else:
                fails.append(
                    f"{LOCK_PATH}:{lineno}: field {rname}.{fname} width changed: locked bits={lbits}, now bits={cbits}"
                )
        else:
            if lkind == "reserve" and _carve_fields(cflist, loff, lbits, fname, locked_names[rname]) is not None:
                continue
            fails.append(
                f"{LOCK_PATH}:{lineno}: field {rname}.{fname} is missing (locked off={loff} bits={lbits})"
            )

    return fails


def write(root=ROOT):
    """Create docs/hld/spec/layouts.lock, or append new entries and apply valid reserve carves.

    Refuses with ValueError if any existing locked record or field fails the freeze check.
    """
    lock_file = os.path.join(root, LOCK_PATH)
    if not os.path.exists(lock_file):
        os.makedirs(os.path.dirname(lock_file), exist_ok=True)
        out = HEADER + lock_lines(root)
        with open(lock_file, "w", encoding="utf-8") as fh:
            fh.write("\n".join(out) + "\n")
        return

    probs = problems(root)
    if probs:
        raise ValueError("\n".join(probs))

    with open(lock_file, encoding="utf-8") as fh:
        raw_lines = fh.read().splitlines()
    _, _, locked_names, _ = _parse_lock(raw_lines)
    cur_list = read_records(root)
    cur_records = {rname: (size, flist) for rname, size, flist in cur_list}
    cur_fields = {
        rname: {fname: (off, nb, kind) for fname, off, nb, kind in flist}
        for rname, _, flist in cur_list
    }

    emitted_records = set()
    emitted_fields = set()
    out = []
    for raw in raw_lines:
        s = raw.strip()
        if not s or s.startswith("#"):
            out.append(raw)
            continue
        m = REC_RE.match(s)
        if m:
            emitted_records.add(m.group(1))
            out.append(raw)
            continue
        m = FLD_RE.match(s)
        if m:
            rname, fname, loff, lbits = m.group(1), m.group(2), int(m.group(3)), int(m.group(4))
            cmap = cur_fields[rname]
            if fname in cmap and cmap[fname][0] == loff and cmap[fname][1] == lbits:
                out.append(raw)
                emitted_fields.add((rname, fname))
            else:
                _, cflist = cur_records[rname]
                carved = _carve_fields(cflist, loff, lbits, fname, locked_names[rname])
                for cfname, coff, cbits, ckind in carved:
                    out.append(f"F {rname} {cfname} off={coff} bits={cbits} kind={ckind}")
                    emitted_fields.add((rname, cfname))
            continue
        out.append(raw)

    for rname, size, flist in cur_list:
        if rname not in emitted_records:
            out.append(f"R {rname} size={size}")
            for fname, off, nb, kind in flist:
                out.append(f"F {rname} {fname} off={off} bits={nb} kind={kind}")
        else:
            for fname, off, nb, kind in flist:
                if (rname, fname) not in emitted_fields:
                    out.append(f"F {rname} {fname} off={off} bits={nb} kind={kind}")

    with open(lock_file, "w", encoding="utf-8") as fh:
        fh.write("\n".join(out) + "\n")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--write", action="store_true", help="create or append/carve docs/hld/spec/layouts.lock")
    ap.add_argument("--root", default=ROOT, help="repository root (default: this checkout)")
    a = ap.parse_args(argv)
    if a.write:
        try:
            write(a.root)
        except ValueError as err:
            print(err)
            return 1
        return 0
    probs = problems(a.root)
    for p in probs:
        print(p)
    return 1 if probs else 0


if __name__ == "__main__":
    sys.exit(main())
