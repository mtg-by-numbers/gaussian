#!/usr/bin/env python3
"""Record-layout and enum-ordinal freeze check against docs/hld/spec/layouts.lock (D12, #123).

  python3 tools/spike/freeze_check.py                  # check layouts and enum specs against the lock; exit 1 on any problem
  python3 tools/spike/freeze_check.py --write          # create the lock, or append new entries and apply reserve-field carves
  python3 tools/spike/freeze_check.py --write --carve  # also carve locked reserved enum ranges (rewrites only X lines)

Every [record] in docs/hld/layouts/*.toml is locked by record name, byte size, and each field's
name, bit offset, bit width and kind. Moving, resizing, renaming, removing or changing the kind of
a locked field fails, except when a locked `reserve` field is carved into new fields sitting inside
its bit span. Fields are keyed by (name, offset), so a record may repeat a name (two `reserve`s left
by a middle carve).

Every machine-readable enum under docs/hld/spec/ and docs/hld/layouts/ (`event_kind`, `facet_bit`,
`chars_field`, `signature_bit`) is locked by `(name, ordinal)` in `E` lines and reserved ordinal
ranges in `X` lines. Renumbering or removing a locked entry, or placing a used ordinal inside a
locked reserved range, fails. Every current entry, locked or new, needs an ordinal >= 0, one
ordinal per name and one name per ordinal; --write refuses while any check fails. check.py calls problems(ROOT); this module is also runnable alone.
Standard library only.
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
SPEC_DIR = "docs/hld/spec"
LOCK_PATH = "docs/hld/spec/layouts.lock"

HEADER = [
    "# Layout freeze lock (D12, #123): record sizes, field offsets/widths, enum ordinals and reserved ranges.",
    "# Update (append new records/fields/enums or carve reserve fields only):",
    "#   python3 tools/spike/freeze_check.py --write",
    "# Carve a locked reserved enum range (rewrites only X lines; never rewrites R/F/E lines):",
    "#   python3 tools/spike/freeze_check.py --write --carve",
]

REC_RE = re.compile(r"^R (\S+) size=(\d+)$")
FLD_RE = re.compile(r"^F (\S+) (.+) off=(\d+) bits=(\d+) kind=(\S+)$")
ENUM_RE = re.compile(r"^E (\S+) (\S+) (\d+)$")
RSV_RE = re.compile(r"^X (\S+) (\d+)-(\d+) reserved$")


def _coalesce_ranges(ordinals):
    """Turn an iterable of ints into sorted inclusive (start, end) ranges."""
    vals = sorted(set(ordinals))
    if not vals:
        return []
    out = []
    start = prev = vals[0]
    for v in vals[1:]:
        if v == prev + 1:
            prev = v
        else:
            out.append((start, prev))
            start = prev = v
    out.append((start, prev))
    return out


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


def read_enums(root=ROOT):
    """Read every machine-readable enum under docs/hld/spec/ and docs/hld/layouts/.

    Returns [(enum_name, entries, used_entries, reserved_ranges)], where:
    - entries: [(name, ordinal), ...] sorted by (ordinal, name)
    - used_entries: [(name, ordinal), ...] for non-deferred/non-reserved entries
    - reserved_ranges: [(start, end), ...] sorted inclusive reserved ranges
    """
    out = []

    ev_path = os.path.join(root, SPEC_DIR, "events.toml")
    if os.path.exists(ev_path):
        doc = layouts.load_toml(ev_path)
        kinds = doc.get("kind", [])
        entries = sorted(((k["name"], int(k["ordinal"])) for k in kinds), key=lambda x: (x[1], x[0]))
        used = sorted(
            ((k["name"], int(k["ordinal"])) for k in kinds if not k.get("deferred")),
            key=lambda x: (x[1], x[0]),
        )
        used_ords = {o for _, o in used}
        rsv_ords = set()
        row = doc.get("row", {})
        if "reserved_from" in row:
            rstart = int(row["reserved_from"])
            rend = int(row.get("mask_bits", 128)) - 1
            if rend >= rstart:
                rsv_ords.update(range(rstart, rend + 1))
        for blk in doc.get("free", []):
            span = range(int(blk["start"]), int(blk["end"]) + 1)
            if blk.get("reserved"):
                rsv_ords.update(span)
            else:
                rsv_ords.difference_update(span)
        for k in kinds:
            if k.get("deferred"):
                rsv_ords.add(int(k["ordinal"]))
        rsv_ords.difference_update(used_ords)
        out.append(("event_kind", entries, used, _coalesce_ranges(rsv_ords)))

    fa_path = os.path.join(root, SPEC_DIR, "facets.toml")
    if os.path.exists(fa_path):
        doc = layouts.load_toml(fa_path)
        facets = doc.get("facet", [])
        entries = sorted(((f["name"], int(f["bit"])) for f in facets), key=lambda x: (x[1], x[0]))
        used = sorted(
            ((f["name"], int(f["bit"])) for f in facets if not f.get("reserved")),
            key=lambda x: (x[1], x[0]),
        )
        rsv_ords = {int(f["bit"]) for f in facets if f.get("reserved")}
        out.append(("facet_bit", entries, used, _coalesce_ranges(rsv_ords)))

    cf_path = os.path.join(root, SPEC_DIR, "chars_fields.toml")
    if os.path.exists(cf_path):
        doc = layouts.load_toml(cf_path)
        fields = doc.get("field", [])
        entries = sorted(((f["name"], int(f["bit"])) for f in fields), key=lambda x: (x[1], x[0]))
        out.append(("chars_field", entries, entries, []))

    sig_path = os.path.join(root, LAYOUTS_DIR, "02-signature.toml")
    if os.path.exists(sig_path):
        doc = layouts.load_toml(sig_path)
        kws = doc.get("keyword", [])
        if kws:
            kw_off = 0
            if "record" in doc:
                off = 0
                for f in doc["record"].get("fields", []):
                    if f["name"] == "keywords":
                        kw_off = off
                        break
                    off += int(f.get("bits", 8 * f.get("bytes", 0)))
            entries = sorted(((k["name"], kw_off + int(k["bit"])) for k in kws), key=lambda x: (x[1], x[0]))
            out.append(("signature_bit", entries, entries, []))

    return out


def lock_lines(root=ROOT):
    """Canonical lock lines for every record, field, enum entry and reserved range."""
    lines = []
    for rname, size, fields in read_records(root):
        lines.append(f"R {rname} size={size}")
        for fname, off, nb, kind in fields:
            lines.append(f"F {rname} {fname} off={off} bits={nb} kind={kind}")
    for ename, entries, _used, rsv_ranges in read_enums(root):
        for name, ordinal in entries:
            lines.append(f"E {ename} {name} {ordinal}")
        for start, end in rsv_ranges:
            lines.append(f"X {ename} {start}-{end} reserved")
    return lines


def _parse_lock(raw_lines):
    records = []
    fields = []
    enums = []
    reserved = []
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
        m = ENUM_RE.match(s)
        if m:
            enums.append((lineno, m.group(1), m.group(2), int(m.group(3))))
            continue
        m = RSV_RE.match(s)
        if m:
            start, end = int(m.group(2)), int(m.group(3))
            if start > end:
                errors.append(f"{LOCK_PATH}:{lineno}: invalid reserved range {start}-{end}")
            else:
                reserved.append((lineno, m.group(1), start, end))
            continue
        errors.append(f"{LOCK_PATH}:{lineno}: malformed lock line: {s!r}")
    return records, fields, enums, reserved, locked_names, errors


def _locked_exact(fields):
    """{record: {(name, offset, width), ...}} of the locked F lines."""
    out = {}
    for _lineno, rname, fname, off, bits, _kind in fields:
        out.setdefault(rname, set()).add((fname, off, bits))
    return out


def _locked_reserves(fields):
    """{record: [(name, start, end), ...]} of the locked `reserve` F lines.

    A record may hold two same-named reserves (a middle carve leaves one on each
    side), and one edit may carve both, so a same-named current reserve is inside
    *some* locked reserve span of that name, not necessarily this one.
    """
    out = {}
    for _lineno, rname, fname, off, bits, kind in fields:
        if kind == "reserve":
            out.setdefault(rname, []).append((fname, off, off + bits))
    return out


def _by_name_off(flist):
    """{(name, offset): (width, kind)} of a record's current fields."""
    return {(fname, off): (nb, kind) for fname, off, nb, kind in flist}


def _carve_fields(cfields, loff, lbits, rfname, locked_names, locked_exact=frozenset(), locked_reserves=()):
    """Return current fields carving locked reserve [loff, loff+lbits), or None if invalid.

    `locked_exact` holds the record's locked (name, offset, width) triples: a same-named current
    field outside the span that matches one of them is that other locked field, not a move.
    `locked_reserves` holds the record's locked (name, start, end) reserve spans: a same-named
    current `reserve` slice inside another of them is that other reserve being carved in the same
    edit, not a move.
    """
    lend = loff + lbits
    over = [f for f in cfields if f[1] < lend and f[1] + f[2] > loff]
    if not over:
        return None
    for fname, foff, fbits, fkind in cfields:
        if fname == rfname and not (foff >= loff and foff + fbits <= lend):
            if (fname, foff, fbits) in locked_exact:
                continue
            if fkind == "reserve" and any(
                rn == fname and foff >= roff and foff + fbits <= rend for rn, roff, rend in locked_reserves
            ):
                continue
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


def _check_enums(enums, reserved, cur_enums, ignore_reserved_ranges=False):
    fails = []
    cur_by_name = {}
    cur_by_ord = {}
    cur_used = {}
    for ename, entries, used, _ in cur_enums:
        nmap = {}
        omap = {}
        for name, ordinal in entries:
            nmap.setdefault(name, []).append(ordinal)
            omap.setdefault(ordinal, []).append(name)
        cur_by_name[ename] = nmap
        cur_by_ord[ename] = omap
        cur_used[ename] = used

    # Every current entry, locked or new: ordinals are >= 0, and names and ordinals pair one to one.
    for ename, nmap in cur_by_name.items():
        omap = cur_by_ord[ename]
        for ordinal in sorted(omap):
            if ordinal < 0:
                fails.append(f"enum {ename} {', '.join(sorted(omap[ordinal]))} has negative ordinal {ordinal}")
        for name in sorted(nmap):
            if len(nmap[name]) != 1:
                ords = ", ".join(str(o) for o in sorted(nmap[name]))
                fails.append(f"enum {ename} {name} is on {len(nmap[name])} ordinals: {ords}")
        for ordinal in sorted(omap):
            if len(omap[ordinal]) != 1:
                fails.append(f"enum {ename} ordinal {ordinal} is used by {', '.join(sorted(omap[ordinal]))}")

    for lineno, ename, name, lord in enums:
        nmap = cur_by_name.get(ename)
        if nmap is None or name not in nmap:
            fails.append(f"{LOCK_PATH}:{lineno}: enum {ename} {name} is missing (locked ordinal={lord})")
            continue
        cords = nmap[name]
        if cords != [lord]:
            now_str = str(cords[0]) if len(cords) == 1 else str(cords)
            fails.append(f"{LOCK_PATH}:{lineno}: enum {ename} {name} renumbered: locked {lord}, now {now_str}")
            continue
        others = [n for n in cur_by_ord[ename].get(lord, []) if n != name]
        if others:
            fails.append(
                f"{LOCK_PATH}:{lineno}: enum {ename} ordinal {lord} (locked to {name}) also used by {', '.join(others)}"
            )

    if not ignore_reserved_ranges:
        for lineno, ename, start, end in reserved:
            for cname, cord in cur_used.get(ename, []):
                if start <= cord <= end:
                    fails.append(
                        f"{LOCK_PATH}:{lineno}: enum {ename} used ordinal {cname} ({cord}) "
                        f"lands in locked reserved range {start}-{end}"
                    )
    return fails


# The four enum spec files read_enums reads. A missing one is a failure (slip rule R9): the
# check must not pass because its input is gone.
ENUM_SPEC_FILES = (
    f"{SPEC_DIR}/events.toml",
    f"{SPEC_DIR}/facets.toml",
    f"{SPEC_DIR}/chars_fields.toml",
    f"{LAYOUTS_DIR}/02-signature.toml",
)


def _problems(root=ROOT, ignore_reserved_ranges=False):
    lock_file = os.path.join(root, LOCK_PATH)
    if not os.path.exists(lock_file):
        return [f"{LOCK_PATH}: missing (run python3 tools/spike/freeze_check.py --write)"]
    absent = [f"{rel}: missing; the enum freeze needs it (a missing spec file is a failure, not a skip)"
              for rel in ENUM_SPEC_FILES if not os.path.exists(os.path.join(root, rel))]
    if absent:
        return absent
    with open(lock_file, encoding="utf-8") as fh:
        raw_lines = fh.read().splitlines()
    records, fields, enums, reserved, locked_names, fails = _parse_lock(raw_lines)
    cur_list = read_records(root)
    cur_records = {rname: (size, flist) for rname, size, flist in cur_list}
    cur_fields = {rname: _by_name_off(flist) for rname, _, flist in cur_list}
    exact = _locked_exact(fields)
    locked_rsv = _locked_reserves(fields)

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
        lexact = exact[rname]
        lrsv = locked_rsv.get(rname, ())
        same = cmap.get((fname, loff))
        if same is not None and same[0] == lbits:
            ckind = same[1]
            if ckind != lkind:
                fails.append(
                    f"{LOCK_PATH}:{lineno}: field {rname}.{fname} kind changed: locked kind={lkind}, now kind={ckind}"
                )
            continue
        # Name a same-named field that is not another locked field, if there is one.
        named = [(off, nb) for n, off, nb, _ in cflist if n == fname]
        named = [(off, nb) for off, nb in named if (fname, off, nb) not in lexact] or named
        if named:
            coff, cbits = named[0]
            if lkind == "reserve" and _carve_fields(
                cflist, loff, lbits, fname, locked_names[rname], lexact, lrsv
            ) is not None:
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
            if lkind == "reserve" and _carve_fields(
                cflist, loff, lbits, fname, locked_names[rname], lexact, lrsv
            ) is not None:
                continue
            fails.append(
                f"{LOCK_PATH}:{lineno}: field {rname}.{fname} is missing (locked off={loff} bits={lbits})"
            )

    fails.extend(_check_enums(enums, reserved, read_enums(root), ignore_reserved_ranges=ignore_reserved_ranges))
    return fails


def problems(root=ROOT):
    """Check current layout and enum TOMLs against docs/hld/spec/layouts.lock; return failure lines."""
    return _problems(root, ignore_reserved_ranges=False)


def write(root=ROOT, carve=False):
    """Create docs/hld/spec/layouts.lock, or append new entries and apply valid carves.

    Refuses with ValueError if any existing locked record, field or enum fails the freeze check.
    With carve=True, rewrites only X (reserved enum range) lines to match current reserved blocks;
    existing R, F and E lines are still never rewritten (except valid reserve-field carves).
    """
    lock_file = os.path.join(root, LOCK_PATH)
    if not os.path.exists(lock_file):
        # A fresh lock is still checked: a negative ordinal, a repeated name or a
        # repeated ordinal must not be frozen into a lockfile problems() rejects.
        enum_probs = _check_enums([], [], read_enums(root))
        if enum_probs:
            raise ValueError("\n".join(enum_probs))
        os.makedirs(os.path.dirname(lock_file), exist_ok=True)
        out = HEADER + lock_lines(root)
        with open(lock_file, "w", encoding="utf-8") as fh:
            fh.write("\n".join(out) + "\n")
        return

    probs = _problems(root, ignore_reserved_ranges=carve)
    if probs:
        raise ValueError("\n".join(probs))

    with open(lock_file, encoding="utf-8") as fh:
        raw_lines = fh.read().splitlines()
    _, lfields, _, _, locked_names, _ = _parse_lock(raw_lines)
    exact = _locked_exact(lfields)
    locked_rsv = _locked_reserves(lfields)
    cur_list = read_records(root)
    cur_records = {rname: (size, flist) for rname, size, flist in cur_list}
    cur_fields = {rname: _by_name_off(flist) for rname, _, flist in cur_list}
    cur_enums = read_enums(root)
    cur_rsv_ranges = {ename: rsv for ename, _, _, rsv in cur_enums}

    emitted_records = set()
    emitted_fields = set()
    emitted_enums = set()
    emitted_x_enums = set()
    locked_x_ords = {}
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
            same = cur_fields[rname].get((fname, loff))
            if same is not None and same[0] == lbits:
                # A locked line keeps its own kind: a kind drift stays visible to problems().
                out.append(raw)
                emitted_fields.add((rname, fname, loff))
            else:
                _, cflist = cur_records[rname]
                carved = _carve_fields(
                    cflist, loff, lbits, fname, locked_names[rname], exact[rname], locked_rsv.get(rname, ())
                )
                for cfname, coff, cbits, ckind in carved:
                    out.append(f"F {rname} {cfname} off={coff} bits={cbits} kind={ckind}")
                    emitted_fields.add((rname, cfname, coff))
            continue
        m = ENUM_RE.match(s)
        if m:
            emitted_enums.add((m.group(1), m.group(2)))
            out.append(raw)
            continue
        m = RSV_RE.match(s)
        if m:
            ename, start, end = m.group(1), int(m.group(2)), int(m.group(3))
            if carve:
                if ename not in emitted_x_enums:
                    emitted_x_enums.add(ename)
                    for rstart, rend in cur_rsv_ranges.get(ename, []):
                        out.append(f"X {ename} {rstart}-{rend} reserved")
            else:
                out.append(raw)
                locked_x_ords.setdefault(ename, set()).update(range(start, end + 1))
            continue
        out.append(raw)

    for rname, size, flist in cur_list:
        if rname not in emitted_records:
            out.append(f"R {rname} size={size}")
            for fname, off, nb, kind in flist:
                out.append(f"F {rname} {fname} off={off} bits={nb} kind={kind}")
        else:
            for fname, off, nb, kind in flist:
                if (rname, fname, off) not in emitted_fields:
                    out.append(f"F {rname} {fname} off={off} bits={nb} kind={kind}")

    for ename, entries, _used, rsv_ranges in cur_enums:
        for name, ordinal in entries:
            if (ename, name) not in emitted_enums:
                out.append(f"E {ename} {name} {ordinal}")
                emitted_enums.add((ename, name))
        if carve:
            if ename not in emitted_x_enums:
                for start, end in rsv_ranges:
                    out.append(f"X {ename} {start}-{end} reserved")
        else:
            covered = locked_x_ords.get(ename, set())
            new_rsv = [o for start, end in rsv_ranges for o in range(start, end + 1) if o not in covered]
            for start, end in _coalesce_ranges(new_rsv):
                out.append(f"X {ename} {start}-{end} reserved")

    with open(lock_file, "w", encoding="utf-8") as fh:
        fh.write("\n".join(out) + "\n")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--write", action="store_true", help="create or append/carve docs/hld/spec/layouts.lock")
    ap.add_argument(
        "--carve",
        action="store_true",
        help="with --write, rewrite only X (reserved enum range) lines to carve claimed ordinals",
    )
    ap.add_argument("--root", default=ROOT, help="repository root (default: this checkout)")
    a = ap.parse_args(argv)
    if a.carve and not a.write:
        ap.error("--carve requires --write")
    if a.write:
        try:
            write(a.root, carve=a.carve)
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
