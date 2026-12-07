#!/usr/bin/env python3
"""Generate Rust record structs from the layout specs (docs/hld/layouts/*.toml).

  python3 tools/gen/layouts.py --out DIR                  # every crate: DIR/<crate>/layouts.rs
  python3 tools/gen/layouts.py --out DIR --crate gx-state # one crate
  python3 tools/gen/layouts.py --list                     # the output paths, one per line
  python3 tools/gen/layouts.py --out DIR --check          # exit 1 if DIR is missing or stale

Each [record] spec becomes one `#[repr(C)]` struct, fields in spec order:

- a field of 1, 2, 4 or 8 bytes is a `u8`/`u16`/`u32`/`u64` (or the `iN` its type names)
  when its offset is a multiple of its size; a `uN x K` type is `[uN; K]` on the same terms;
- every other field is a `[u8; N]`, with a const little-endian getter and setter when its
  type names one unsigned integer of at most 8 bytes (`u24`, a misaligned `u32`); an array
  type (`u8 x 8`) names no single integer and takes none;
- consecutive sub-byte (`bits`) fields share one backing integer named `bits_<first>`;
  the first listed field takes the lowest bits; each has a const getter and setter;
- a size assert, `assert!(size_of::<T>() == N)`, and one `offset_of!` assert per field;
- with `offsets = true` in its [record], a `pub mod <record>_at` of `usize` byte offsets,
  one per spec field (`counters[0]` is `COUNTERS_0`; a bit field takes its backing bytes'
  offset) and `SIZE`, so code that reads the record as little-endian bytes never
  hand-writes an offset. Records without the key generate exactly as before.

A record whose natural alignment would pad its size demotes its widest fields to byte
arrays until it does not, so the asserts always hold. The output is `no_std` (core only),
deterministic (sorted, no timestamps) and meant for `include!`.

Each file holds one module per owner doc. The target crate comes from the spec file's
prefix (its owner doc) through OWNERS below, which follows docs/hld/00-overview.md's
module map: gx-state holds the store and derived layouts and store records
(`gx-state::store`), the event row and journal records (`gx-state::event`, `journal`);
gx-prog holds program records (`gx-prog::op`, `card`, `filter`); gx-blob holds the state
blob (`gx-blob::schema`). An unknown prefix is an error.
"""
import argparse, glob, os, re, sys, tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

# prefix: (owner doc, crate, module map row)
OWNERS = {
    "01": ("01-store-identity-zones.md", "gx-state", "gx-state::store"),
    "02": ("02-ir-program-filters.md", "gx-prog", "gx-prog::op, card, filter"),
    "03": ("03-events-journal.md", "gx-state", "gx-state::event, journal"),
    "04": ("04-control-stack.md", "gx-state", "gx-state::store (the control stack is store bytes)"),
    "05": ("05-cast-resolve.md", "gx-state", "gx-state::store (store and derived layouts)"),
    "06": ("06-layers.md", "gx-state", "gx-state::store (store and derived layouts)"),
    "07": ("07-replacement.md", "gx-state", "gx-state::store (store and derived layouts)"),
    "08": ("08-triggers.md", "gx-state", "gx-state::store (store and derived layouts)"),
    "09": ("09-sba.md", "gx-state", "gx-state::store (store and derived layouts)"),
    "10": ("10-combat.md", "gx-state", "gx-state::store"),
    "11": ("11-copy-faces.md", "gx-state", "gx-state::store"),
    "12": ("12-state-blob.md", "gx-blob", "gx-blob::schema"),
    "13": ("13-multiplayer.md", "gx-state", "gx-state::store"),
    "15": ("15-everything-in.md", "gx-state", "gx-state::store, nest"),
}
# specs with no numeric prefix: their owner doc's prefix (the doc that embeds them)
UNPREFIXED = {"slot": "01", "lki": "01", "store-map": "01"}


def load_toml(path):
    with open(path, "rb") as fh:
        return tomllib.load(fh)


KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while",
    "async", "await", "dyn", "abstract", "become", "box", "do", "final", "macro", "override",
    "priv", "typeof", "unsized", "virtual", "yield", "try", "gen",
}
PRIM = {1: "u8", 2: "u16", 4: "u32", 8: "u64"}
# types that name a sub-record, a list of non-integers or a magic: always `[u8; N]`
OPAQUE = re.compile(r"^see |record|frame header|kind, size, pc|GXB1|part u8 \| count u8|^\[(?!(?:[iu](?:8|16|32|64)|CIx);)")


def prefix_of(path):
    base = os.path.basename(path)[:-5]
    m = re.match(r"(\d\d)-", base)
    if m:
        p = m.group(1)
    elif base in UNPREFIXED:
        p = UNPREFIXED[base]
    else:
        raise SystemExit(f"layouts.py: {base}.toml has no owner prefix and is not in UNPREFIXED")
    if p not in OWNERS:
        raise SystemExit(f"layouts.py: unknown prefix {p!r} ({base}.toml); add it to OWNERS")
    return p


def camel(name):
    name = re.sub(r"^\d\d-", "", name)
    return "".join(w[:1].upper() + w[1:] for w in re.split(r"[^A-Za-z0-9]+", name) if w)


def ident(raw, siblings):
    m = re.fullmatch(r"([A-Za-z_]\w*)\[(\d+)\]", raw)
    if m and sum(1 for s in siblings if s.split("[")[0] == m.group(1)) == 1:
        raw = m.group(1)  # a lone `ring[8]` is the array `ring`
    s = re.sub(r"[^a-z0-9]+", "_", raw.lower()).strip("_") or "field"
    if s[0].isdigit():
        s = "f_" + s
    return s


def rid(s):
    return "r#" + s if s in KEYWORDS else s


def doc(lines, indent=""):
    out = []
    for ln in lines:
        for part in str(ln).split("\n"):
            out.append(f"{indent}///{(' ' + part) if part else ''}")
    return out


def uint_for(bits):
    for n in (8, 16, 32, 64):
        if bits <= n:
            return f"u{n}"
    raise ValueError(bits)


def plan(rec, where):
    """Rust members for one record: plain fields and bit groups, with offsets."""
    fields, off = [], 0
    for f in rec["fields"]:
        nb = f.get("bits", 8 * f.get("bytes", 0))
        fields.append(dict(f, off=off, nbits=nb))
        off += nb
    if off != rec["size"] * 8:
        raise SystemExit(f"{where}: fields total {off} bits, size says {rec['size']} bytes")
    raw = [f["name"] for f in rec["fields"]]
    used, members, i = {}, [], 0

    def unique(s):
        if s in used:
            used[s] += 1
            s = f"{s}_{used[s]}"
        used.setdefault(s, 1)
        return s

    while i < len(fields):
        f = fields[i]
        if "bits" in f and (f["off"] % 8 or f["nbits"] % 8):
            group, start = [], f["off"]
            while i < len(fields) and "bits" in fields[i]:
                group.append(fields[i])
                i += 1
                if (group[-1]["off"] + group[-1]["nbits"]) % 8 == 0:
                    break
            if start % 8 or (group[-1]["off"] + group[-1]["nbits"]) % 8:
                raise SystemExit(f"{where}: bit fields from bit {start} do not end on a byte")
            nbytes = (group[-1]["off"] + group[-1]["nbits"] - start) // 8
            subs = [dict(g, ident=unique(ident(g["name"], raw)), shift=g["off"] - start) for g in group]
            members.append(dict(kind="bits", ident=unique("bits_" + subs[0]["ident"]), off=start // 8,
                                size=nbytes, subs=subs))
            continue
        nbytes = f["nbits"] // 8
        t = f.get("type", "")
        elem, count, signed = nbytes, 1, False
        m = re.fullmatch(r"([iu])(8|16|32|64) x (\d+)", t) or re.fullmatch(r"\[([iu])(8|16|32|64); (\d+)\]", t.replace("CIx", "u16"))
        if OPAQUE.search(t):
            elem = 1 if nbytes == 1 else 0  # a sub-record or a magic: bytes, whatever its size
        elif m and int(m.group(2)) // 8 * int(m.group(3)) == nbytes:
            elem, count, signed = int(m.group(2)) // 8, int(m.group(3)), m.group(1) == "i"
        else:
            m = re.match(r"([iu])(8|16|32|64)\b", t)
            if m and int(m.group(2)) == 8 * nbytes:
                signed = m.group(1) == "i"
        members.append(dict(kind="field", ident=unique(ident(f["name"], raw)), off=f["off"] // 8, size=nbytes,
                            elem=elem, count=count, signed=signed, spec=f))
        i += 1
    for mb in members:  # natural type when aligned
        e = mb.get("elem", mb["size"]) if mb["kind"] == "field" else mb["size"]
        mb["align"] = e if e in PRIM and mb["off"] % e == 0 and (mb["kind"] == "bits" or e * mb.get("count", 1) == mb["size"]) else 1
    while True:  # no trailing padding: demote the widest fields until size % align == 0
        al = max(m["align"] for m in members)
        if rec["size"] % al == 0:
            break
        for m in members:
            if m["align"] == al:
                m["align"] = 1
    for m in members:
        if m["kind"] == "bits":
            m["rust"] = PRIM[m["size"]] if m["align"] > 1 or m["size"] == 1 else f"[u8; {m['size']}]"
        elif m["align"] > 1 or m["size"] == 1:
            base = ("i" if m["signed"] else "u") + str(8 * m["elem"])
            m["rust"] = base if m["count"] == 1 else f"[{base}; {m['count']}]"
        else:
            m["rust"] = f"[u8; {m['size']}]"
    return members


def _bytes(ty):
    return int(ty[1:]) // 8


def le_get(field, n, ty):
    if n == _bytes(ty):
        return [f"            let v = {ty}::from_le_bytes(self.{field});", "            v"]
    return [f"            let mut v: {ty} = 0;", "            let mut i = 0;", f"            let mut rest: &[u8] = &self.{field};",
            "            while let Some((&b, tail)) = rest.split_first() { v |= (b as " + ty + ") << (8 * i); i += 1; rest = tail; }",
            "            v"]


def le_set(field, n, ty, val):
    if n == _bytes(ty):
        return [f"            self.{field} = {val}.to_le_bytes();"]
    return ["            let mut i = 0;", f"            let mut rest: &mut [u8] = &mut self.{field};",
            f"            while let Some((b, tail)) = rest.split_first_mut() {{ *b = ({val} >> (8 * i)) as u8; i += 1; rest = tail; }}"]


def record_rs(path, rel, owner, crate):
    rec = load_toml(path)["record"]
    where = rel
    name = camel(rec["name"])
    members = plan(rec, where)
    o = doc([rec["title"], "", f"Spec: `{rel}`. Owner: `docs/hld/{owner}`. Crate: `{crate}`.",
             f"Size: {rec['size']} bytes. Generated by `tools/gen/layouts.py`; do not edit."], "    ")
    o += ["    #[repr(C)]", "    #[derive(Clone, Copy, PartialEq, Eq, Debug)]", f"    pub struct {name} {{"]
    for m in members:
        if m["kind"] == "bits":
            o += doc([f"Bytes {m['off']}..{m['off'] + m['size']}: packed bit fields, low bits first: "
                      + ", ".join(f"`{s['ident']}` ({s['nbits']} bits at {s['shift']})" for s in m["subs"]) + "."], "        ")
        else:
            f = m["spec"]
            head = f"Bytes {m['off']}..{m['off'] + m['size']}"
            if f.get("type"):
                head += f", `{f['type']}`"
            if f["name"] != m["ident"]:
                head += f" (spec name `{f['name']}`)"
            o += doc([head + (": " + f["note"] if f.get("note") else ".")], "        ")
        o.append(f"        pub {rid(m['ident'])}: {m['rust']},")
    o.append("    }")
    o.append("")
    zero = ", ".join(f"{rid(m['ident'])}: " + ("0" if not m["rust"].startswith("[") else f"[0; {m['rust'].rsplit(';', 1)[1].strip(' ]')}]")
                     for m in members)
    o += [f"    impl {name} {{", "        /// Size in bytes, from the spec.", f"        pub const SIZE: usize = {rec['size']};",
          "        /// Every byte zero.", f"        pub const ZERO: Self = Self {{ {zero} }};"]
    for m in members:
        if m["kind"] == "bits":
            bt = "u64"
            for s in m["subs"]:
                st = uint_for(s["nbits"])
                mask = (1 << s["nbits"]) - 1
                fid = rid(s["ident"])
                note = f": {s['note']}" if s.get("note") else "."
                o.append("")
                o += doc([f"`{s['name']}`, {s['nbits']} bits at bit {s['shift']} of `{m['ident']}`" + (f", `{s['type']}`" if s.get("type") else "") + note], "        ")
                if m["rust"].startswith("["):
                    o.append(f"        pub const fn {fid}(&self) -> {st} {{")
                    o += le_get(m["ident"], m["size"], bt)[:-1]
                    o += [f"            ((v >> {s['shift']}) & {mask:#x}) as {st}", "        }", ""]
                    o += doc([f"Sets `{s['name']}`; bits above {s['nbits']} are dropped."], "        ")
                    o.append(f"        pub const fn set_{s['ident']}(&mut self, x: {st}) {{")
                    o += le_get(m["ident"], m["size"], bt)[:-1]
                    o.append(f"            let v = (v & !({mask:#x} << {s['shift']})) | (((x as {bt}) & {mask:#x}) << {s['shift']});")
                    o += le_set(m["ident"], m["size"], bt, "v")
                    o.append("        }")
                else:
                    o.append(f"        pub const fn {fid}(&self) -> {st} {{ ((self.{m['ident']} >> {s['shift']}) & {mask:#x}) as {st} }}")
                    o += doc([f"Sets `{s['name']}`; bits above {s['nbits']} are dropped."], "        ")
                    o.append(f"        pub const fn set_{s['ident']}(&mut self, x: {st}) {{")
                    o.append(f"            self.{m['ident']} = (self.{m['ident']} & !({mask:#x} << {s['shift']})) | (((x as {m['rust']}) & {mask:#x}) << {s['shift']});")
                    o.append("        }")
        elif (
            m["rust"].startswith("[u8;")
            and m["size"] <= 8
            and re.match(r"u(8|16|24|32|40|48|56|64)\b", m["spec"].get("type", ""))
            and " x " not in m["spec"].get("type", "")
        ):
            st = uint_for(8 * m["size"])
            fid = rid(m["ident"])
            o.append("")
            o += doc([f"`{m['spec']['name']}` read as a little-endian `{m['spec']['type'].split()[0]}`."], "        ")
            o.append(f"        pub const fn {fid}(&self) -> {st} {{")
            o += le_get(m["ident"], m["size"], st)
            o.append("        }")
            o += doc([f"Writes `{m['spec']['name']}` little-endian; bits above {8 * m['size']} are dropped."], "        ")
            o.append(f"        pub const fn set_{m['ident']}(&mut self, x: {st}) {{")
            o += le_set(m["ident"], m["size"], st, "x")
            o.append("        }")
    o.append("    }")
    o.append("")
    o.append(f"    const _: () = assert!(core::mem::size_of::<{name}>() == {rec['size']});")
    for m in members:
        o.append(f"    const _: () = assert!(core::mem::offset_of!({name}, {rid(m['ident'])}) == {m['off']});")
    if rec.get("offsets"):
        o += offsets_rs(rec, name, members, rel)
    kws = load_toml(path).get("keyword")
    if kws:
        o += keywords_rs(rec, members, kws, rel)
    return name, o


def keywords_rs(rec, members, kws, rel):
    """`pub mod <record>_keywords`: one `u64` mask per `[[keyword]]` row, its bit inside
    the record's `keywords` field, plus `AT` (the field's bit offset in the record),
    `COUNT` and `NAMES` (by bit). Bits must be 0 .. n - 1, once each, inside the field."""
    field = next((m for m in members if m["kind"] != "bits" and m["spec"]["name"] == "keywords"), None)
    if field is None:
        raise SystemExit(f"{rel}: [[keyword]] rows need a `keywords` field")
    width = 8 * field["size"]
    bits = [k["bit"] for k in kws]
    if sorted(bits) != list(range(len(kws))) or len(kws) > width:
        raise SystemExit(f"{rel}: keyword bits must be 0 to {len(kws) - 1} once each, at most {width}")
    mod = re.sub(r"[^a-z0-9]+", "_", re.sub(r"^\d\d-", "", rec["name"]).lower()).strip("_") + "_keywords"
    o = [""] + doc([f"Keyword bits of `keywords`, from `{rel}`. Generated by `tools/gen/layouts.py`;",
                    "do not edit."], "    ")
    o.append(f"    pub mod {mod} {{")
    o += doc(["Bit offset of the `keywords` field in the record."], "        ")
    o.append(f"        pub const AT: u32 = {8 * field['off']};")
    o += doc(["Keywords with a bit."], "        ")
    o.append(f"        pub const COUNT: usize = {len(kws)};")
    for k in sorted(kws, key=lambda k: k["bit"]):
        o += doc([f"`{k['name']}` (CR {k['cr']}): {k['cards']} cards, {k['asks']} asking; {k['reads']}."], "        ")
        o.append(f"        pub const {k['name'].upper()}: u64 = 1 << {k['bit']};")
    o += doc(["Names by bit."], "        ")
    names = ", ".join(f'"{k["name"]}"' for k in sorted(kws, key=lambda k: k["bit"]))
    o += [f"        pub const NAMES: [&str; {len(kws)}] = [{names}];", "    }"]
    return o


def offsets_rs(rec, name, members, rel):
    """`pub mod <record>_at`: each spec field's byte offset (a bit field: its backing
    byte's), for code that reads or writes the record as little-endian bytes."""
    mod = re.sub(r"[^a-z0-9]+", "_", re.sub(r"^\d\d-", "", rec["name"]).lower()).strip("_") + "_at"
    o = [""] + doc([f"Byte offsets of `{name}`'s fields, from `{rel}` (a bit field: the offset of its",
                    "backing bytes). Generated by `tools/gen/layouts.py`; do not edit."], "    ")
    o.append(f"    pub mod {mod} {{")
    seen = set()
    for m in members:
        for f, off in ([(s, m["off"]) for s in m["subs"]] if m["kind"] == "bits" else [(m["spec"], m["off"])]):
            c = (f.get("ident") or m["ident"]).upper()
            if c in seen:
                raise SystemExit(f"{rel}: two fields map to offset constant {c}")
            seen.add(c)
            o += doc([f"`{f['name']}`."], "        ")
            o.append(f"        pub const {c}: usize = {off};")
    o += doc(["Bytes in the record."], "        ")
    if "SIZE" in seen:
        raise SystemExit(f"{rel}: a field named size clashes with the offset module's SIZE")
    o += [f"        pub const SIZE: usize = {rec['size']};", "    }"]
    return o


def specs(spec_dir):
    out = []
    for p in sorted(glob.glob(os.path.join(spec_dir, "*.toml"))):
        pre = prefix_of(p)
        if "record" in load_toml(p):
            out.append((pre, p))
    return out


def generate(spec_dir):
    """{crate: source text}"""
    by_crate = {}
    for pre, p in specs(spec_dir):
        owner, crate, _ = OWNERS[pre]
        by_crate.setdefault(crate, {}).setdefault(pre, []).append(p)
    files = {}
    for crate in sorted(by_crate):
        o = [f"// @generated by tools/gen/layouts.py from docs/hld/layouts/*.toml. Do not edit.",
             f"// Record layouts for {crate}, one module per owner doc (docs/hld/00-overview.md module map).",
             "// no_std: uses core only. Include with include!(concat!(env!(\"OUT_DIR\"), \"/" + crate + "/layouts.rs\")).", ""]
        for pre in sorted(by_crate[crate]):
            owner, _, row = OWNERS[pre]
            mod = "d" + re.sub(r"[^a-z0-9]+", "_", owner[:-3].lower())
            o += doc([f"Records owned by `docs/hld/{owner}` (module map: {row})."])
            o += ["#[allow(dead_code, clippy::all)]", f"pub mod {mod} {{"]
            first = True
            for p in sorted(by_crate[crate][pre]):
                rel = "docs/hld/layouts/" + os.path.basename(p)
                _, body = record_rs(p, rel, owner, crate)
                if not first:
                    o.append("")
                o += body
                first = False
            o += ["}", ""]
        files[f"{crate}/layouts.rs"] = "\n".join(o)
    return files


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--out", help="output directory; files go to OUT/<crate>/layouts.rs")
    ap.add_argument("--crate", action="append", help="only this crate (repeatable)")
    ap.add_argument("--specs", default=os.path.join(ROOT, "docs/hld/layouts"), help="layout spec directory")
    ap.add_argument("--list", action="store_true", help="print the output paths and exit")
    ap.add_argument("--check", action="store_true", help="exit 1 if a file under --out is missing or differs")
    a = ap.parse_args(argv)
    files = generate(a.specs)
    if a.crate:
        unknown = set(a.crate) - {k.split("/")[0] for k in files}
        if unknown:
            raise SystemExit(f"layouts.py: no records for crate(s) {sorted(unknown)}")
        files = {k: v for k, v in files.items() if k.split("/")[0] in a.crate}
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
        print("stale or missing (run tools/gen/layouts.py):", *stale, sep="\n  ")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
