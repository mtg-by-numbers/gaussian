#!/usr/bin/env python3
"""Check the machine-readable specs in docs/hld/spec/ against the docs they come from.

  python3 tools/spike/spec_check.py        # print problems, exit 1 on any

The prose docs stay the source of truth; the spec files are what tools/gen/
reads. This check fails when they drift:

- docs/hld/spec/events.toml against 03's event catalogue table: every kind, its
  ordinal, its event group and its write-set (with MOVE as 03 defines it), the
  free and reserved ordinal ranges, and the deferred group each reserved kind
  is held for.
- docs/hld/spec/facets.toml against 03's store facet list: names, order (the bit
  numbers), the five reserved facets, at most 64.
- docs/hld/spec/chars_fields.toml against the glossary's chars fields table.

check.py calls problems(); it is also runnable alone. Standard library only.
"""
import os, re, sys, tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOC03 = "docs/hld/03-events-journal.md"
GLOSSARY = "docs/glossary.md"
SPEC = "docs/hld/spec"


def load_toml(path):
    with open(path, "rb") as fh:
        return tomllib.load(fh)


OPERANDS = ("a", "b", "c", "seat", "cause", "flags")


def _cells(line):
    return [c.strip() for c in line.strip().strip("|").split("|")]


def _ticks(s):
    return re.findall(r"`([^`]+)`", s)


def _section(text, start, end):
    a = text.index(start)
    b = text.index(end, a + len(start))
    return text[a:b]


def parse_writes(cell):
    """A write-set cell to facet or set names in order. 'X or Y' keeps both
    (a static write-set is the union of what the kind can write)."""
    out = []
    for tok in re.split(r",|\bor\b", cell):
        tok = tok.strip().strip("`").strip()
        if tok:
            out.append(tok)
    return out


def parse_payload(cell):
    """'a obj, c to zone and position, cause' to [(operand, meaning)]; an item
    that does not start with an operand name continues the previous one."""
    cell = cell.strip()
    if cell in ("", "none"):
        return []
    out = []
    for item in [i.strip() for i in re.split(r"[,;]", cell)]:
        word = item.split(" ", 1)
        if word[0] in OPERANDS:
            out.append([word[0], word[1] if len(word) > 1 else ""])
        elif out:
            out[-1][1] = (out[-1][1] + ", " + item) if out[-1][1] else item
        else:
            raise ValueError(f"payload item without an operand: {item!r}")
    return [tuple(x) for x in out]


def parse_03(text):
    """03's catalogue: kinds, free ranges, MOVE, facet lists."""
    cat = _section(text, "### The event catalogue", "**ZoneMove causes**")
    kinds, ranges = [], []
    for line in cat.split("\n"):
        if not line.startswith("|"):
            continue
        c = _cells(line)
        if len(c) != 6 or c[0] in ("#", "---:"):
            continue
        m = re.fullmatch(r"(\d+) to (\d+)", c[0])
        if m:
            ranges.append(dict(start=int(m.group(1)), end=int(m.group(2)),
                               reserved="reserved" in c[2], note=c[5]))
            continue
        name = c[2].strip("`")
        dm = re.search(r"reserved for (.+?) \(([^)]*)\)", c[5])
        kinds.append(dict(ordinal=int(c[0]), group=c[1], name=name,
                          payload=parse_payload(c[3]), writes=parse_writes(c[4]),
                          deferred=dm.group(1) if dm else None,
                          deferred_cr=dm.group(2) if dm else None, names=c[5]))
    mv = _section(text, "**MOVE** names the full write-set", "The slot reset")
    move = _ticks(mv.split(":", 1)[1])
    fs = _section(text, "**Store facets** that write-sets name", "**Zone numbers**")
    head, tail = fs.split(": 41.", 1)
    used = _ticks(head.split("D12):", 1)[1])
    tail, _, appended = tail.partition("**Appended facets**")
    reserved = re.findall(r"`([A-Z_]+)`\s+\(", tail)
    appended = _ticks(appended.split("):", 1)[1].split("(", 1)[0]) if appended else []
    return dict(kinds=kinds, ranges=ranges, move=move, facets=used, reserved_facets=reserved,
                appended_facets=appended)


def parse_glossary(text):
    sec = _section(text, "## Chars fields", "\n## Frames")
    fields = []
    for line in sec.split("\n"):
        if line.startswith("| `CHARS_"):
            c = _cells(line)
            fields.append((c[0].strip("`"), c[1]))
    fac = _section(text, "## Facet catalogue", "\n## Chars fields")
    facets = []
    for line in fac.split("\n"):
        if line.startswith("| `"):
            c = _cells(line)
            facets += _ticks(c[0])
    return dict(chars_fields=fields, facets=facets)


def load_specs(root=ROOT):
    d = os.path.join(root, SPEC)
    return {n: load_toml(os.path.join(d, n + ".toml"))
            for n in ("events", "facets", "chars_fields")}


def expand(writes, sets):
    out = []
    for w in writes:
        for f in sets.get(w, [w]):
            if f not in out:
                out.append(f)
    return out


def problems(root=ROOT):
    fails = []
    try:
        doc = parse_03(open(os.path.join(root, DOC03)).read())
        glo = parse_glossary(open(os.path.join(root, GLOSSARY)).read())
        spec = load_specs(root)
    except (OSError, ValueError, KeyError, tomllib.TOMLDecodeError) as e:
        return [f"spec: cannot read the specs or their docs: {e}"]
    ev, fa, cf = spec["events"], spec["facets"], spec["chars_fields"]
    where = f"{SPEC}/events.toml"

    # kinds, ordinals, groups, write-sets, deferred groups, payload operands
    sk = {k["name"]: k for k in ev.get("kind", [])}
    dk = {k["name"]: k for k in doc["kinds"]}
    for n in sorted(set(dk) - set(sk)):
        fails.append(f"{where}: kind {n} is in 03's catalogue but not in the spec")
    for n in sorted(set(sk) - set(dk)):
        fails.append(f"{where}: kind {n} is in the spec but not in 03's catalogue")
    for n in sorted(set(sk) & set(dk)):
        s, d = sk[n], dk[n]
        if s.get("ordinal") != d["ordinal"]:
            fails.append(f"{where}: {n} ordinal {s.get('ordinal')}, 03 says {d['ordinal']}")
        if s.get("group") != d["group"]:
            fails.append(f"{where}: {n} group {s.get('group')!r}, 03 says {d['group']!r}")
        if list(s.get("writes", [])) != d["writes"]:
            fails.append(f"{where}: {n} write-set {s.get('writes')}, 03 says {d['writes']}")
        if s.get("deferred") != d["deferred"]:
            fails.append(f"{where}: {n} deferred {s.get('deferred')!r}, 03 says {d['deferred']!r}")
        ops = [p["operand"] for p in s.get("payload", [])]
        if ops != [p[0] for p in d["payload"]]:
            fails.append(f"{where}: {n} payload operands {ops}, 03 says {[p[0] for p in d['payload']]}")
    ords = [k.get("ordinal") for k in ev.get("kind", [])]
    if len(set(ords)) != len(ords):
        fails.append(f"{where}: duplicate ordinals")
    if any(not isinstance(o, int) or not 0 <= o < 256 for o in ords):
        fails.append(f"{where}: an ordinal outside 0 to 255")
    row = ev.get("row", {})
    ifrom = row.get("internal_from", 128)
    for k in ev.get("kind", []):
        o = k.get("ordinal")
        if isinstance(o, int) and bool(k.get("internal")) != (o >= ifrom):
            fails.append(f"{where}: {k.get('name')} at {o} must be internal exactly from {ifrom} (D5)")
    lo, hi = row.get("ordinary_from", 128), row.get("ordinary_to", 127)
    ordinary = [k for k in ev.get("kind", []) if not k.get("deferred") and not k.get("internal")]
    if len(ordinary) > row.get("max_used", 96):
        fails.append(f"{where}: more than {row.get('max_used', 96)} ordinary kinds (D24)")
    for k in ev.get("kind", []):
        o = k.get("ordinal")
        if not isinstance(o, int):
            continue
        if 96 <= o < ifrom and not k.get("deferred") and not lo <= o <= hi:
            fails.append(f"{where}: {k['name']} sits in 96 to 127 outside {lo} to {hi} with no deferred group")
        if k.get("deferred") and lo <= o <= hi:
            fails.append(f"{where}: deferred {k['name']} sits in the ordinary range {lo} to {hi}")
    sr = [(r["start"], r["end"], bool(r.get("reserved"))) for r in ev.get("free", [])]
    dr = [(r["start"], r["end"], r["reserved"]) for r in doc["ranges"]]
    if sr != dr:
        fails.append(f"{where}: free ranges {sr}, 03 says {dr}")
    move = ev.get("sets", {}).get("MOVE")
    if move != doc["move"]:
        fails.append(f"{where}: MOVE is {move}, 03 says {doc['move']}")

    # facets
    fw = f"{SPEC}/facets.toml"
    facets = fa.get("facet", [])
    names = [f["name"] for f in facets]
    want = doc["facets"] + doc["reserved_facets"] + doc["appended_facets"]
    if names != want:
        fails.append(f"{fw}: facets {names}, 03 lists {want}")
    if [f.get("bit") for f in facets] != list(range(len(facets))):
        fails.append(f"{fw}: bits must be 0, 1, 2 ... in listing order")
    if len(facets) > 64:
        fails.append(f"{fw}: {len(facets)} facets, at most 64 (D12)")
    if [f["name"] for f in facets if f.get("reserved")] != doc["reserved_facets"]:
        fails.append(f"{fw}: reserved facets differ from 03's {doc['reserved_facets']}")
    if sorted(glo["facets"]) != sorted(want):
        fails.append(f"{GLOSSARY}: facet catalogue {sorted(set(glo['facets']) ^ set(want))} differs from 03")
    known = set(names)
    for k in ev.get("kind", []):
        for f in expand(k.get("writes", []), ev.get("sets", {})):
            if f not in known:
                fails.append(f"{where}: {k['name']} writes {f}, not a facet in {fw}")
        full = expand(k.get("writes", []), ev.get("sets", {}))
        if "ZONE" in full and "INCARNATION" not in full:
            fails.append(f"{where}: {k['name']} writes ZONE without INCARNATION (CR 400.7)")

    # chars fields
    cw = f"{SPEC}/chars_fields.toml"
    fields = cf.get("field", [])
    if [f["name"] for f in fields] != [n for n, _ in glo["chars_fields"]]:
        fails.append(f"{cw}: fields {[f['name'] for f in fields]}, glossary lists {[n for n, _ in glo['chars_fields']]}")
    if [f.get("bit") for f in fields] != list(range(len(fields))) or len(fields) > 16:
        fails.append(f"{cw}: bits must be 0, 1, 2 ... and at most 16 (a 16-bit field mask)")
    if known & {f["name"] for f in fields}:
        fails.append(f"{cw}: a chars field shares a name with a store facet (D12)")
    return fails


def main():
    fails = problems()
    print(f"spec: {len(fails)} problems")
    for f in fails:
        print("  " + f)
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
