#!/usr/bin/env python3
"""Generate the event kinds, write-sets, facets and chars field ids from docs/hld/spec/.

  python3 tools/gen/events.py --out DIR          # DIR/gx-state/events.rs
  python3 tools/gen/events.py --list             # the output path
  python3 tools/gen/events.py --out DIR --check  # exit 1 if missing or stale

Reads docs/hld/spec/events.toml, facets.toml and chars_fields.toml (kept equal to 03 and
the glossary by tools/spike/spec_check.py) and writes, for `gx-state::event`:

- `facet`: one `u64` bit per store facet (D12), `facet::bit` numbers, `facet::NAMES`;
- `chars_field`: one `u16` bit per chars field, `chars_field::bit`, `chars_field::NAMES`;
- `EventGroup` and `EventKind` (`#[repr(u8)]`, the catalogue's ordinals, D5, D24);
- `WRITES: [u64; 256]`, each kind's static write-set as a facet mask (0 at a free ordinal);
- kind masks (`u128`): `USED`, `DEFERRED` (ordinals below 128 only), `INTERNAL_USED` (bit `ordinal - 128`; an
  internal kind, ordinal 128 up, has an empty `mask()` and no bit in any other mask, D5), and const asserts for 03's invariants
  (ZONE implies INCARNATION, at most 112 ordinary kinds, each below 96 or in 104 to 119, every write a known facet).

Deterministic (spec order, no timestamps), `no_std` (core only), meant for `include!`.
"""
import argparse, os, sys, tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = "gx-state/events.rs"


def load_toml(path):
    with open(path, "rb") as fh:
        return tomllib.load(fh)



def load(spec_dir):
    return [load_toml(os.path.join(spec_dir, n + ".toml"))
            for n in ("events", "facets", "chars_fields")]


def expand(writes, sets):
    out = []
    for w in writes:
        for f in sets.get(w, [w]):
            if f not in out:
                out.append(f)
    return out


def camel(s):
    return "".join(w[:1].upper() + w[1:] for w in s.replace("-", " ").split())


def doc(lines, indent=""):
    return [f"{indent}///{(' ' + ln) if ln else ''}" for ln in lines]


def mask_expr(names, mod):
    return " | ".join(f"{mod}::{n}" for n in names) if names else "0"


def check_kinds(kinds, row):
    """03 and D24: at most `max_used` ordinary (not deferred, not internal) kinds, each below
    `reserved_from` or in `ordinary_from` to `ordinary_to`; every other ordinal from
    `reserved_from` up to 127 is for deferred kinds only. D5: an internal kind sits at
    `internal_from` to 255 and is never deferred; no other kind does."""
    lo_int = row.get("internal_from", 128)
    for k in kinds:
        o = k["ordinal"]
        if k.get("internal"):
            if not lo_int <= o <= 255:
                raise SystemExit(f"events.py: internal kind {k['name']} at {o}, outside {lo_int} to 255 (D5)")
            if k.get("deferred"):
                raise SystemExit(f"events.py: internal kind {k['name']} is also deferred (D5)")
        elif o >= lo_int:
            raise SystemExit(f"events.py: kind {k['name']} at {o} is not internal, at or above {lo_int} (D5)")
    kinds = [k for k in kinds if not k.get("internal")]
    ordinary = [k for k in kinds if not k.get("deferred")]
    if len(ordinary) > row["max_used"]:
        raise SystemExit(f"events.py: {len(ordinary)} ordinary kinds, at most {row['max_used']} (D24)")
    for k in ordinary:
        if k["ordinal"] >= row["reserved_from"] and not row["ordinary_from"] <= k["ordinal"] <= row["ordinary_to"]:
            raise SystemExit(f"events.py: ordinary kind {k['name']} at {k['ordinal']}, in the reserved range (D24)")
    for k in kinds:
        if k.get("deferred") and row["ordinary_from"] <= k["ordinal"] <= row["ordinary_to"]:
            raise SystemExit(f"events.py: deferred kind {k['name']} at {k['ordinal']}, in the ordinary range (D24)")


def unlistened_warnings(kinds, row):
    """Report tier (#2841, D5): a new ordinary kind below `internal_from` that does not state
    `listened = true` is probably a journal-only row; it belongs at 128 up with `internal = true`.
    Kinds in the row's `listened_unchecked` are exempt. Never fails the build."""
    lo_int = row.get("internal_from", 128)
    exempt = set(row.get("listened_unchecked", []))
    return [
        f"events.py: warning: kind {k['name']} at {k['ordinal']} is not marked `listened = true`; "
        f"a journal-only kind goes to {lo_int}+ with `internal = true` (D5)"
        for k in kinds
        if k["ordinal"] < lo_int and not k.get("deferred") and not k.get("internal")
        and k["ordinal"] not in exempt and k.get("listened") is not True
    ]


def generate(spec_dir):
    ev, fa, cf = load(spec_dir)
    facets, fields, kinds = fa["facet"], cf["field"], sorted(ev["kind"], key=lambda k: k["ordinal"])
    sets = ev.get("sets", {})
    check_kinds(kinds, ev["row"])
    for w in unlistened_warnings(kinds, ev["row"]):
        print(w, file=sys.stderr)
    if len(facets) > 64 or len(fields) > 16:
        raise SystemExit("events.py: more than 64 facets or 16 chars fields")
    fnames = [f["name"] for f in facets]
    for k in kinds:
        for f in expand(k["writes"], sets):
            if f not in fnames:
                raise SystemExit(f"events.py: {k['name']} writes {f}, not a facet")
    groups = []
    for k in kinds:
        if k["group"] not in groups:
            groups.append(k["group"])
    o = ["// @generated by tools/gen/events.py from docs/hld/spec/{events,facets,chars_fields}.toml. Do not edit.",
         "// Event kinds, write-sets, store facets and chars fields for gx-state::event",
         "// (docs/hld/03-events-journal.md, docs/glossary.md; D5, D12, D24). no_std: core only.",
         "// Include with include!(concat!(env!(\"OUT_DIR\"), \"/gx-state/events.rs\")).", ""]

    # facets
    o += doc([f"Store facets (D12): {sum(1 for f in facets if not f['reserved'])} in use and "
              f"{sum(1 for f in facets if f['reserved'])} reserved for deferred groups, at most 64.",
              "A facet set is a `u64`; each constant is that facet's bit. Spec: `docs/hld/spec/facets.toml`."])
    o += ["#[allow(dead_code)]", "pub mod facet {", "    /// A set of store facets.", "    pub type FacetSet = u64;",
          "    /// Facets defined, reserved ones included.", f"    pub const COUNT: usize = {len(facets)};"]
    for f in facets:
        o.append("")
        o += doc([f"`{f['name']}` (bit {f['bit']}): {f['holds']}. Owner: "
                  + ", ".join(f"docs/hld/{x}" for x in f["owner"]) + "." + (" Reserved (15)." if f["reserved"] else "")], "    ")
        o.append(f"    pub const {f['name']}: FacetSet = 1 << {f['bit']};")
    o += ["", "    /// Every facet, reserved ones included.",
          f"    pub const ALL: FacetSet = {' | '.join(fnames)};",
          "    /// The facets reserved for deferred groups (15); no live kind writes them.",
          f"    pub const RESERVED: FacetSet = {' | '.join(f['name'] for f in facets if f['reserved']) or '0'};",
          "    /// Names by bit.", f"    pub const NAMES: [&str; COUNT] = [{', '.join(chr(34) + n + chr(34) for n in fnames)}];",
          "", "    /// Bit numbers.", "    pub mod bit {"]
    o += [f"        pub const {f['name']}: u8 = {f['bit']};" for f in facets]
    o += ["    }", "}", ""]

    # chars fields
    o += doc([f"Chars fields (D12): the {len(fields)} outputs of the layer walk in `derived`; never written by",
              "an event. A field set is a `u16` (at most 16). Spec: `docs/hld/spec/chars_fields.toml`. Owner: docs/hld/06."])
    o += ["#[allow(dead_code)]", "pub mod chars_field {", "    /// A set of chars fields.", "    pub type FieldMask = u16;",
          "    /// Fields defined.", f"    pub const COUNT: usize = {len(fields)};"]
    for f in fields:
        o.append("")
        o += doc([f"`{f['name']}` (bit {f['bit']}): {f['holds']}."], "    ")
        o.append(f"    pub const {f['name']}: FieldMask = 1 << {f['bit']};")
    o += ["", "    /// Every field.", f"    pub const ALL: FieldMask = {' | '.join(f['name'] for f in fields)};",
          "    /// Names by bit.", f"    pub const NAMES: [&str; COUNT] = [{', '.join(chr(34) + f['name'] + chr(34) for f in fields)}];",
          "", "    /// Bit numbers (the field ids).", "    pub mod bit {"]
    o += [f"        pub const {f['name']}: u8 = {f['bit']};" for f in fields]
    o += ["    }", "}", ""]

    # named write-sets
    o += doc(["Named write-sets from 03 (`MOVE` is the full write-set of `ZoneMove`)."])
    o += ["#[allow(dead_code)]", "pub mod write_set {", "    use super::facet;"]
    for n in sorted(sets):
        o.append(f"    pub const {n}: facet::FacetSet = {mask_expr(sets[n], 'facet')};")
    o += ["}", ""]

    # groups
    o += doc(["Event groups, in their first appearance in 03's catalogue."])
    o += ["#[repr(u8)]", "#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]", "pub enum EventGroup {"]
    o += [f"    {camel(g)} = {i}," for i, g in enumerate(groups)]
    o += ["}", ""]

    # kinds
    row = ev["row"]
    internal = [k for k in kinds if k.get("internal")]
    kinds_lo = [k for k in kinds if not k.get("internal")]
    ifrom = row.get("internal_from", 128)
    # the kinds 0..lead, with no free ordinal between them
    lead = next((i for i, k in enumerate(kinds) if k["ordinal"] != i), len(kinds))
    o += doc(["An event kind: the `kind` byte of the 16-byte event row (docs/hld/layouts/03-event.toml).",
              f"Ordinals are frozen and append-only; at most {row['max_used']} ordinary, below {row['reserved_from']} or in "
              f"{row['ordinary_from']} to {row['ordinary_to']}; the rest of {row['reserved_from']} to 127 is reserved for deferred mechanics (D24).",
              f"An internal kind (ordinal {ifrom} to 255, D5) is a journal row no trigger, replacement, bucket key,",
              "`emits` set or routine `events` mask can name: its `mask()` is empty."])
    o += ["#[repr(u8)]", "#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]", "pub enum EventKind {"]
    for k in kinds:
        pl = "; ".join(f"{p['operand']} ({p['width']} bits)" + (f" {p['means']}" if p["means"] else "") for p in k["payload"]) or "none"
        lines = [f"`{k['ordinal']}`, group {k['group']}. Payload: {pl}.", f"Writes: {', '.join(k['writes'])}."]
        if k.get("internal"):
            lines.append("Internal (D5): no kind mask holds it.")
        if k.get("deferred"):
            lines.append(f"Reserved for {k['deferred']} (CR {k['deferred_cr']}); emitted only once its group lands (15).")
        o += doc(lines, "    ")
        o.append(f"    {k['name']} = {k['ordinal']},")
    o += ["}", ""]
    o += ["#[allow(dead_code)]", "impl EventKind {", "    /// Kinds defined, reserved-for-deferred ones included.",
          f"    pub const COUNT: usize = {len(kinds)};", "    /// Internal kinds defined (D5).",
          f"    pub const INTERNAL_COUNT: usize = {len(internal)};", "    /// First internal ordinal (D5).",
          f"    pub const INTERNAL_FROM: u8 = {ifrom};", "    /// First reserved ordinal.",
          f"    pub const RESERVED_FROM: u8 = {row['reserved_from']};",
          "    /// First and last ordinal at or above `RESERVED_FROM` that ordinary kinds may use (D24).",
          f"    pub const ORDINARY_HIGH: (u8, u8) = ({row['ordinary_from']}, {row['ordinary_to']});", "    /// Every kind in ordinal order.",
          f"    pub const ALL: [EventKind; Self::COUNT] = [{', '.join('EventKind::' + k['name'] for k in kinds)}];",
          "", "    /// The kind with this ordinal, if one is defined.", "    #[inline]", "    pub const fn from_u8(v: u8) -> Option<Self> {",
          f"        if v >= {lead} {{", "            return Self::from_high(v);", "        }", "        match v {"]
    o += [f"            {k['ordinal']} => Some(EventKind::{k['name']})," for k in kinds[:lead]]
    o += ["            _ => None,", "        }", "    }",
          f"    /// [`Self::from_u8`] from ordinal {lead}, the first free one, on. Apart, so that a kind added past the gap",
          "    /// does not turn the test of the common kinds into a table read.",
          "    const fn from_high(v: u8) -> Option<Self> {", "        match v {"]
    o += [f"            {k['ordinal']} => Some(EventKind::{k['name']})," for k in kinds[lead:]]
    o += ["            _ => None,", "        }", "    }", "",
          "    /// The ordinal.", "    pub const fn ordinal(self) -> u8 { self as u8 }",
          "    /// This kind's bit in a kind mask; empty for an internal kind (D5), never an aliased bit.",
          "    #[inline]", "    pub const fn mask(self) -> u128 {",
          "        match 1u128.checked_shl(self as u32) {", "            Some(m) => m,", "            None => 0,", "        }", "    }",
          "    /// An internal kind (D5): a journal row no kind mask, trigger, replacement or bucket names.",
          "    pub const fn is_internal(self) -> bool { self as u8 >= Self::INTERNAL_FROM }",
          "    /// The `kind` byte of a trigger or replacement entry; an internal kind has none (D5), so it asserts.",
          "    pub const fn entry_byte(self) -> u8 {",
          "        assert!(!self.is_internal(), \"an internal event kind cannot key an entry (D5)\");",
          "        self as u8", "    }",
          "    /// The static write-set.", "    pub const fn writes(self) -> facet::FacetSet { match WRITES.split_at_checked(self as usize) { Some((_, [w, ..])) => *w, _ => 0 } }",
          "    /// Reserved for a deferred group: named now, emitted only once the group lands (15).",
          "    pub const fn is_deferred(self) -> bool { DEFERRED & self.mask() != 0 }",
          "    /// The event group.", "    pub const fn group(self) -> EventGroup {", "        match self {"]
    o += [f"            EventKind::{k['name']} => EventGroup::{camel(k['group'])}," for k in kinds]
    o += ["        }", "    }", "", "    /// The name in 03's catalogue.", "    pub const fn name(self) -> &'static str {", "        match self {"]
    o += [f"            EventKind::{k['name']} => \"{k['name']}\"," for k in kinds]
    o += ["        }", "    }", "}", ""]

    # WRITES
    by = {k["ordinal"]: k for k in kinds}
    o += doc(["Each kind's static write-set, indexed by ordinal; 0 at a free ordinal (03, D12)."])
    o += ["pub const WRITES: [facet::FacetSet; 256] = {", "    let mut w = [0; 256];"]
    for k in kinds:
        o.append(f"    w[{k['ordinal']}] = {_writes_expr(k['writes'], sets)}; // {k['name']}")
    o += ["    w", "};", ""]

    used = [k["ordinal"] for k in kinds_lo]
    deferred = [k["ordinal"] for k in kinds_lo if k.get("deferred")]
    o += doc(["Every defined kind below 128 as a kind mask (an internal kind has no bit, D5)."]) + [f"pub const USED: u128 = {_bits128(used)};"]
    o += doc([f"Every internal kind (D5): bit `ordinal - {ifrom}`."]) + [f"pub const INTERNAL_USED: u128 = {_bits128([k['ordinal'] - ifrom for k in internal])};"]
    o += doc(["The reserved-for-deferred kinds (96 to 103 today)."]) + [f"pub const DEFERRED: u128 = {_bits128(deferred)};"]
    o += doc(["The free ordinal ranges (start, end, reserved for a deferred group)."])
    o.append(f"pub const FREE: [(u8, u8, bool); {len(ev.get('free', []))}] = ["
             + ", ".join(f"({r['start']}, {r['end']}, {str(r['reserved']).lower()})" for r in ev.get("free", [])) + "];")
    o.append("")
    o += doc(["Payload operand widths in bits, from the event row."])
    o += ["#[allow(dead_code)]", "pub mod payload_bits {"]
    widths = {}
    for k in kinds:
        for p in k["payload"]:
            widths[p["operand"]] = p["width"]
    o += [f"    pub const {n.upper()}: u8 = {w};" for n, w in sorted(widths.items())]
    o += ["}", ""]
    o += ["// 03's invariants, checked at compile time.",
          "#[allow(clippy::bad_bit_mask)]", "const _: () = {", "    let mut i = 0;", "    let mut rest: &[facet::FacetSet] = &WRITES;", "    while let Some((&w, tail)) = rest.split_first() {",
          "        rest = tail;",
          "        assert!(i < 128 || w == 0 || INTERNAL_USED & (1u128 << (i - 128)) != 0, \"a write-set at a free internal ordinal\");",
          "        assert!(w & !facet::ALL == 0, \"a write-set names an unknown facet\");",
          "        assert!(w & facet::ZONE == 0 || w & facet::INCARNATION != 0, \"ZONE without INCARNATION (CR 400.7)\");",
          "        if i >= 128 { i += 1; continue; }",
          "        assert!(w == 0 || USED & (1u128 << i) != 0, \"a write-set at a free ordinal\");",
          f"        if i >= EventKind::RESERVED_FROM as usize && !(i >= {ev['row']['ordinary_from']} && i <= {ev['row']['ordinary_to']}) {{ assert!(USED & (1u128 << i) == DEFERRED & (1u128 << i)); }}",
          f"        if i >= {ev['row']['ordinary_from']} && i <= {ev['row']['ordinary_to']} {{ assert!(DEFERRED & (1u128 << i) == 0, \"a deferred kind in the ordinary range (D24)\"); }}",
          "        i += 1;", "    }",
          f"    assert!((USED & !DEFERRED).count_ones() <= {ev['row']['max_used']}, \"more than {ev['row']['max_used']} ordinary kinds (D24)\");",
          f"    assert!(((USED & !DEFERRED) >> {ev['row']['reserved_from']}) & !({(1 << (ev['row']['ordinary_to'] - ev['row']['ordinary_from'] + 1)) - 1:#x}u128 << {ev['row']['ordinary_from'] - ev['row']['reserved_from']}) == 0, \"an ordinary kind in the reserved range (D24)\");",
          "    assert!(EventKind::COUNT == USED.count_ones() as usize + INTERNAL_USED.count_ones() as usize);",
          "    assert!(EventKind::INTERNAL_COUNT == INTERNAL_USED.count_ones() as usize);",
          "    let mut kinds: &[EventKind] = &EventKind::ALL;", "    while let Some((&kind, tail)) = kinds.split_first() {", "        kinds = tail;",
          "        assert!((kind.mask() == 0) == kind.is_internal(), \"an internal kind's mask must be empty, no other\");",
          "        assert!(!kind.is_internal() || kind.writes() != 0, \"an internal kind with an empty write-set\");",
          "    }",
          "    assert!(core::mem::size_of::<EventKind>() == 1);", "};", ""]
    return {OUT: "\n".join(o)}


def _writes_expr(writes, sets):
    parts = [f"write_set::{w}" if w in sets else f"facet::{w}" for w in writes]
    return " | ".join(parts) if parts else "0"


def _bits128(ords):
    v = 0
    for x in ords:
        v |= 1 << x
    return f"{v:#x}"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--out", help="output directory; the file goes to OUT/gx-state/events.rs")
    ap.add_argument("--spec", default=os.path.join(ROOT, "docs/hld/spec"), help="spec directory")
    ap.add_argument("--list", action="store_true", help="print the output path and exit")
    ap.add_argument("--check", action="store_true", help="exit 1 if the file under --out is missing or differs")
    a = ap.parse_args(argv)
    files = generate(a.spec)
    if a.list:
        print("\n".join(sorted(files)))
        return 0
    if not a.out:
        ap.error("--out is required")
    stale = []
    for rel, text in sorted(files.items()):
        dst = os.path.join(a.out, rel)
        cur = open(dst).read() if os.path.exists(dst) else None
        if cur == text:
            continue
        if a.check:
            stale.append(dst)
            continue
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        with open(dst, "w") as fh:
            fh.write(text)
    if stale:
        print("stale or missing (run tools/gen/events.py):", *stale, sep="\n  ")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
