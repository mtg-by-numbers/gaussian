"""parity.py: compare per-engine parity traces and write the report data.

    python3 -I tools/xengine/parity/parity.py compare --trace ENGINE=FILE ... [--perf results.json] --out parity.json
    python3 -I tools/xengine/parity/parity.py report parity.json

Design: .spike/design-bot-policy-1202.md section 4; the record formats are in
crates/gx-oracle/src/trace.rs and canon.rs. The canonical policy is a pure function of a `D`
record, so the first line where two traces differ is where a live lockstep run would have
stopped. This tool only reads traces; it never runs an engine. Output is deterministic (sorted
keys, no clock). A measured parity.json or report is never committed.

Classes of the first divergence (a game's pair record stream is its D, S, B, E and X lines in file
order; O, P and U lines are side data keyed by game and k):

  start        the first S (k = 0) differs
  sequence     a different record kind, k, seat, kind or purpose at the same place
  options      same decision, different options hash or count (with O: the options one side lists)
  policy       same decision, options and bot view: the bot copies disagree (detail.repro is the missing golden row)
  projection   decisions equal, an S hash differs (with P: the differing field names)
  botview      the bot's input differs (B), with U: the differing field names
  payment      a projection whose differing fields are only tapped flags or pool
  terminal     the E record differs, or one trace ends where the other goes on

For `policy` when both sides have O and U at k, `detail.repro` carries the inputs of the missing
heuristic.tsv row (the seed comes from game g's start line, which parity.py does not read).

A game is excluded from a pair (never a pass) when an X record of class chance, stall,
unencodable or error sits at or before the divergence (or anywhere in an identical game) on
either side, when an `error` X detail starts with `refused` (class `refused`: a refused deck),
or when one engine has no trace for it (class `missing`).
"""
import json
import struct
import sys

EXCLUDE = ("chance", "stall", "unencodable", "refused", "error", "missing")
CLASSES = ("start", "sequence", "options", "policy", "projection", "botview", "payment", "terminal")
X_CLASSES = ("chance", "stall", "unencodable", "error")
KEEP = 10
SCHEMA = "parity/1"


class ParseError(Exception):
    """A malformed trace line; the message starts with `file:line:`."""


# ---------------------------------------------------------------- parsing

def _int(s, lo, hi):
    if not s.isdigit() and not (s[:1] == "-" and s[1:].isdigit()):
        raise ValueError(f"invalid integer {s!r}")
    v = int(s)
    if not lo <= v <= hi:
        raise ValueError(f"integer {s!r} out of range")
    return v


def _hex(s, digits=16):
    if len(s) != digits or any(c not in "0123456789abcdef" for c in s):
        raise ValueError(f"invalid lowercase hex field {s!r}")
    return s


def _header(rest):
    fields = {}
    for tok in rest.split():
        k, eq, v = tok.partition("=")
        if not eq:
            raise ValueError("invalid trace header")
        fields[k] = v
    for need in ("engine", "commit", "policy", "start", "seats"):
        if need not in fields:
            raise ValueError(f"header lacks {need}=")
    if fields.get("view", "masked") not in ("masked", "clairvoyant"):
        raise ValueError("invalid view mode")
    _int(fields["seats"], 0, 255)
    fields.setdefault("view", "masked")
    return {k: fields[k] for k in ("engine", "commit", "policy", "view", "start", "seats")}


def _decision(f):
    return ("D", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _int(f[2], 0, 255),
            _int(f[3], 0, 255), _hex(f[4]), _int(f[5], 0, 65535), _hex(f[6]),
            _int(f[7], 0, 65535), _hex(f[8]))


def _sync(f):
    return ("S", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _hex(f[2]))


def _end(f):
    return ("E", _int(f[0], 0, 2**32 - 1), _int(f[1], -128, 127), _int(f[2], 0, 2**32 - 1),
            _int(f[3], 0, 2**32 - 1), _int(f[4], 0, 2**32 - 1), _int(f[5], 0, 2**32 - 1))


def _exception(f):
    if f[2] not in X_CLASSES:
        raise ValueError("invalid exception class")
    return ("X", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), f[2], f[3])


def _options(f):
    raw = f[2]
    opts = [_hex(t) for t in raw.split(",")] if raw else []
    return ("O", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), opts)


def _projection(f):
    raw = f[2]
    if len(raw) % 2 or any(c not in "0123456789abcdef" for c in raw):
        raise ValueError("invalid lowercase hex field")
    return ("P", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), bytes.fromhex(raw))


def _botview(f):
    return ("B", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _hex(f[2]))


def _view_bytes(f):
    raw = f[2]
    if len(raw) % 2 or any(c not in "0123456789abcdef" for c in raw):
        raise ValueError("invalid lowercase hex field")
    return ("U", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), bytes.fromhex(raw))


# tag -> (field count after the tag, constructor)
RECORDS = {"D": (9, _decision), "S": (3, _sync), "E": (6, _end), "X": (4, _exception),
           "O": (3, _options), "P": (3, _projection), "B": (3, _botview), "U": (3, _view_bytes)}


def parse_line(line):
    """One trace line (no newline) to a record tuple; ValueError when malformed."""
    if not line:
        raise ValueError("empty trace line")
    if line.startswith("# "):
        return ("#", _header(line[2:]))
    parts = line.split("\t")
    spec = RECORDS.get(parts[0])
    if spec is None:
        raise ValueError("unknown record tag")
    if len(parts) - 1 != spec[0]:
        raise ValueError("wrong number of TSV fields")
    return spec[1](parts[1:])


def parse_trace(path, text=None):
    """Parse a trace file into {"header", "games": {g: game}}; ParseError names file:line."""
    if text is None:
        with open(path, encoding="utf-8") as fh:
            text = fh.read()
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    header = None
    games = {}
    for no, raw in enumerate(lines, 1):
        try:
            rec = parse_line(raw.rstrip("\r"))
            if rec[0] == "#":
                if header is not None or no != 1:
                    raise ValueError("header must be the first line, once")
                header = rec[1]
                continue
            if header is None:
                raise ValueError("record before the header line")
        except ValueError as e:
            raise ParseError(f"{path}:{no}: {e}") from None
        game = games.setdefault(rec[1], {"stream": [], "O": {}, "P": {}, "U": {}})
        if rec[0] in ("O", "P", "U"):
            game[rec[0]][rec[2]] = rec[3]
        else:
            game["stream"].append(rec)
    if header is None:
        raise ParseError(f"{path}:1: no header line")
    return {"header": header, "games": games}


# ---------------------------------------------------------------- projection fields

def _decode_projection(b):
    """Projection bytes (canon.rs layout) to (flat {field name: value} dict, end offset)."""
    pos = 0

    def take(fmt):
        nonlocal pos
        size = struct.calcsize("<" + fmt)
        vals = struct.unpack_from("<" + fmt, b, pos)
        pos += size
        return vals if len(vals) > 1 else vals[0]

    def u16_list():
        n = take("H")
        return [take("H") for _ in range(n)]

    out = {}
    out["turn"], out["step"], out["active"], out["priority"] = take("H"), take("B"), take("B"), take("B")
    for i in range(take("H")):
        s = f"seat{i}."
        out[s + "life"], out[s + "lost"], out[s + "poison"] = take("i"), take("B"), take("B")
        out[s + "hand"], out[s + "library"], out[s + "commander_tax"] = take("H"), take("H"), take("B")
        out[s + "commander_damage"] = tuple(u16_list())
    for zone in ("graveyard", "exile", "command"):
        out[zone] = tuple(u16_list())
    entries = []
    for _ in range(take("H")):
        entries.append(take("HBBHHHHH"))
    out["battlefield"] = entries
    out["stack"] = tuple(u16_list())
    return out, pos


BF_FIELDS = ("ref", "controller", "tapped", "damage", "plus_one", "minus_one", "loyalty", "attached_to")
VIEW_VERSION = 1
PERM_FIELDS = ("power", "toughness", "types", "keywords", "status", "combat")


def _diff_projection(fa, fb):
    names = set()
    for key in set(fa) | set(fb):
        if key == "battlefield":
            continue
        if fa.get(key) != fb.get(key):
            names.add(key)
    ea, eb = fa["battlefield"], fb["battlefield"]
    if [e[0] for e in ea] != [e[0] for e in eb]:
        names.add("battlefield")
    else:
        for x, y in zip(ea, eb):
            for i, name in enumerate(BF_FIELDS):
                if x[i] != y[i]:
                    names.add("battlefield." + name)
    return names


def projection_fields(a, b):
    """Sorted names of the fields in which two projection byte strings differ."""
    try:
        (fa, _), (fb, _) = _decode_projection(a), _decode_projection(b)
    except struct.error:
        return ["bytes"]
    return sorted(_diff_projection(fa, fb))


def _decode_view(b):
    """Bot view bytes (canon/view.rs layout) to a dict of decoded fields."""
    proj, pos = _decode_projection(b)

    def take(fmt):
        nonlocal pos
        size = struct.calcsize("<" + fmt)
        vals = struct.unpack_from("<" + fmt, b, pos)
        pos += size
        return vals if len(vals) > 1 else vals[0]

    version = take("B")
    if version != VIEW_VERSION:
        raise ValueError(f"unsupported bot view version {version}")
    seat, mulligans = take("B"), take("B")
    hand = [take("HBB") for _ in range(take("H"))]
    castable = [take("HBB") for _ in range(take("H"))]
    perm = [take("hhBBBH") for _ in range(take("H"))]
    declared = [take("HH") for _ in range(take("H"))]
    if pos != len(b):
        raise ValueError("trailing bot view bytes")
    return {
        "projection": proj,
        "version": version,
        "seat": seat,
        "mulligans": mulligans,
        "hand": hand,
        "castable": castable,
        "perm": perm,
        "declared": declared,
    }


def view_fields(a, b):
    """Sorted names of the fields in which two bot view byte strings differ."""
    try:
        va, vb = _decode_view(a), _decode_view(b)
    except (struct.error, ValueError):
        return ["bytes"]
    names = _diff_projection(va["projection"], vb["projection"])
    for key in ("seat", "mulligans", "hand", "castable", "declared"):
        if va[key] != vb[key]:
            names.add(key)
    pa, pb = va["perm"], vb["perm"]
    if len(pa) != len(pb):
        names.add("perm")
    else:
        for x, y in zip(pa, pb):
            for i, name in enumerate(PERM_FIELDS):
                if x[i] != y[i]:
                    names.add("perm." + name)
    return sorted(names)


# ---------------------------------------------------------------- one pair, one game

def _pair_field(tag, ra, rb, ga=None, gb=None):
    """Class and field text for the first differing records ra, rb (non-X)."""
    if ra is None or rb is None:
        present = ra or rb
        return ("terminal", "missing-end") if present[0] == "E" else ("sequence", "missing-record")
    if ra[0] != rb[0]:
        return "sequence", "record"
    if tag == "E":
        names = ("game", "winner", "turns", "canonical", "native", "elided")
        return "terminal", ",".join(n for n, x, y in zip(names, ra[1:], rb[1:]) if x != y)
    if ra[2] != rb[2]:
        return "sequence", "k"
    if tag == "S":
        return None
    if tag == "B":
        ua = ga.get("U", {}).get(ra[2]) if ga else None
        ub = gb.get("U", {}).get(rb[2]) if gb else None
        if ua is None or ub is None:
            return "botview", "view_hash"
        return "botview", ",".join(view_fields(ua, ub)) or "bytes"
    seq = [n for n, x, y in zip(("seat", "kind", "purpose"), ra[3:6], rb[3:6]) if x != y]
    if seq:
        return "sequence", ",".join(seq)
    if ra[6] != rb[6] or ra[7] != rb[7]:
        return "options", "options_hash"
    return "policy", "chosen"


def _sync_class(ga, gb, ra, i):
    k = ra[2]
    if k == 0 and not any(r[0] == "S" for r in ga["stream"][:i]):
        return "start", "projection_hash"
    pa, pb = ga["P"].get(k), gb["P"].get(k)
    if pa is None or pb is None:
        return "projection", "projection_hash"
    names = projection_fields(pa, pb)
    if names and all(n in ("battlefield.tapped", "pool") for n in names):
        return "payment", ",".join(names)
    return "projection", ",".join(names) or "bytes"


def _walk(sa, sb):
    """Index of the first differing record of two streams, or None."""
    for i in range(max(len(sa), len(sb))):
        ra = sa[i] if i < len(sa) else None
        rb = sb[i] if i < len(sb) else None
        if ra != rb:
            return i
    return None


def _exclusion(streams, limit):
    """The first X at index <= limit (None: any) on either side, as an excluded class."""
    for s in streams:
        for i, r in enumerate(s):
            if limit is not None and i > limit:
                break
            if r[0] == "X":
                if r[3] == "error" and r[4].startswith("refused"):
                    return "refused"
                return r[3]
    return None


def _decisions_before(stream, i):
    return sum(1 for r in stream[:i] if r[0] == "D")


def _total(*streams):
    return max([1] + [sum(1 for r in s if r[0] == "D") for s in streams])


def compare_game(ga, gb):
    """Result for one game and one engine pair: excluded, identical or the first divergence."""
    sa, sb = ga["stream"], gb["stream"]
    i = _walk(sa, sb)
    ex = _exclusion((sa, sb), i)
    if ex:
        return {"status": "excluded", "reason": ex}
    if i is None:
        return {"status": "identical", "depth": 1.0}
    ra = sa[i] if i < len(sa) else None
    rb = sb[i] if i < len(sb) else None
    tag = (ra or rb)[0]
    found = _pair_field(tag, ra, rb, ga, gb)
    if found is None:
        cls, field = _sync_class(ga, gb, ra, i)
    else:
        cls, field = found
    if tag == "E" or ra is None or rb is None:
        k = min(_decisions_before(sa, i), _decisions_before(sb, i)) if ra and rb else \
            _decisions_before(sa if ra else sb, i)
    else:
        k = ra[2]
    res = {"status": "diverged", "class": cls, "k": k, "field": field}
    if cls == "options":
        detail = _option_detail(ga, gb, ra, rb)
    elif cls == "policy":
        detail = _policy_detail(ga, gb, ra, rb)
    else:
        detail = None
    if detail:
        res["detail"] = detail
    res["depth"] = round(min(1.0, k / _total(sa, sb)), 6)
    res["_idx"] = i
    return res


def _option_detail(ga, gb, ra, rb):
    oa, ob = ga["O"].get(ra[2]), gb["O"].get(rb[2])
    if oa is None or ob is None:
        return None
    return {"only_left": sorted(set(oa) - set(ob)), "only_right": sorted(set(ob) - set(oa))}


def _policy_detail(ga, gb, ra, rb):
    k = ra[2]
    oa, ob = ga.get("O", {}).get(k), gb.get("O", {}).get(k)
    ua, ub = ga.get("U", {}).get(k), gb.get("U", {}).get(k)
    if oa is None or ob is None or ua is None or ub is None:
        return None
    return {"repro": {
        "kind": ra[4],
        "purpose": ra[5],
        "options": ",".join(oa),
        "view_hex": ua.hex(),
        "left_chosen": ra[8],
        "right_chosen": rb[8],
    }}


# ---------------------------------------------------------------- aggregation

class Tally:
    """Counts for one pair (or all engines): games, exclusions, classes, first divergences."""

    def __init__(self):
        self.compared = 0
        self.identical = 0
        self.depths = []
        self.excluded = {}
        self.classes = {}
        self.first = {}

    def add(self, game, res):
        if res["status"] == "excluded":
            self.excluded[res["reason"]] = self.excluded.get(res["reason"], 0) + 1
            return
        self.compared += 1
        self.depths.append(res["depth"])
        if res["status"] == "identical":
            self.identical += 1
            return
        cls = res["class"]
        self.classes[cls] = self.classes.get(cls, 0) + 1
        keep = self.first.setdefault(cls, [])
        if len(keep) < KEEP:
            row = {"game": game, "k": res["k"], "class": cls, "field": res["field"]}
            if "detail" in res:
                row["detail"] = res["detail"]
            keep.append(row)

    def out(self):
        n = self.compared
        return {
            "games_compared": n,
            "games_excluded": sum(self.excluded.values()),
            "excluded_by_reason": dict(sorted(self.excluded.items())),
            "identical": self.identical,
            "identical_rate": round(self.identical / n, 6) if n else None,
            "mean_agreement_depth": round(sum(self.depths) / n, 6) if n else None,
            "class_histogram": dict(sorted(self.classes.items())),
            "first_divergences": {c: self.first[c] for c in sorted(self.first)},
        }


def _stats(values):
    if not values:
        return None
    return {"mean": round(sum(values) / len(values), 6), "min": min(values), "max": max(values)}


def engine_stats(trace):
    ends = [r for g in trace["games"].values() for r in g["stream"] if r[0] == "E"]
    return {
        "header": trace["header"],
        "games": len(trace["games"]),
        "games_ended": len(ends),
        "canonical_per_game": _stats([r[4] for r in ends]),
        "native_per_game": _stats([r[5] for r in ends]),
        "elided_per_game": _stats([r[6] for r in ends]),
    }


def _perf_row(perf, engine):
    """The engine's per-game timing means from a perf-compare results.json, joined by label."""
    row = (perf.get("summary") or {}).get(engine)
    if not row:
        return None
    def mean(key):
        v = row.get(key)
        return v.get("mean") if isinstance(v, dict) else None
    return {"us_per_game": _div(mean("wall_ns_per_game"), 1000.0),
            "instructions_per_game": mean("instructions_per_game")}


def _div(a, b):
    return round(a / b, 6) if (a is not None and b) else None


def join_perf(stats, perf):
    for engine, st in stats.items():
        row = _perf_row(perf, engine)
        for per, key in (("canonical", "canonical_per_game"), ("native", "native_per_game")):
            mean = st[key]["mean"] if st[key] else None
            st[f"us_per_{per}_decision"] = _div(row and row["us_per_game"], mean)
            st[f"instructions_per_{per}_decision"] = _div(row and row["instructions_per_game"], mean)


def compare(traces, perf=None):
    """traces: {engine: parsed trace}. Returns the parity.json document."""
    names = sorted(traces)
    pairs = {}
    all_tally = Tally()
    per_game = {}
    games = sorted({g for t in traces.values() for g in t["games"]})
    for i, a in enumerate(names):
        for b in names[i + 1:]:
            tally = Tally()
            for g in games:
                ga, gb = traces[a]["games"].get(g), traces[b]["games"].get(g)
                res = {"status": "excluded", "reason": "missing"} if ga is None or gb is None \
                    else compare_game(ga, gb)
                per_game.setdefault(g, []).append((f"{a}~{b}", res))
                tally.add(g, res)
            pairs[f"{a}~{b}"] = tally.out()
    for g in games:
        all_tally.add(g, _all_engines(g, traces, names, per_game.get(g, [])))
    stats = {n: engine_stats(traces[n]) for n in names}
    if perf is not None:
        join_perf(stats, perf)
    return {"schema": SCHEMA, "engines": names, "pairs": pairs, "all": all_tally.out(),
            "per_engine": stats, "warnings": _warnings(traces)}


def _all_engines(g, traces, names, pair_results):
    """One result for a game across every engine given: the earliest first divergence."""
    if len(names) < 2:
        return {"status": "excluded", "reason": "missing"}
    if any(g not in traces[n]["games"] for n in names):
        return {"status": "excluded", "reason": "missing"}
    for _key, res in pair_results:
        if res["status"] == "excluded":
            return res
    diverged = [(r["_idx"], key, r) for key, r in pair_results if r["status"] == "diverged"]
    if not diverged:
        return {"status": "identical", "depth": 1.0}
    return min(diverged, key=lambda t: (t[0], t[1]))[2]


def _warnings(traces):
    out = []
    for key in ("policy", "view", "seats", "start"):
        vals = {n: t["header"][key] for n, t in traces.items()}
        if len(set(vals.values())) > 1:
            out.append(f"header {key} differs: " + ", ".join(f"{n}={v}" for n, v in sorted(vals.items())))
    for n, t in sorted(traces.items()):
        if t["header"]["view"] != "masked":
            out.append(f"{n}: view is {t['header']['view']} (parity runs use masked)")
    return out


# ---------------------------------------------------------------- report

def _pct(x):
    return "n/a" if x is None else f"{100.0 * x:.1f}%"


def _num(x, nd=2):
    return "n/a" if x is None else f"{x:.{nd}f}"


def _stat(s, field):
    return "n/a" if s is None else _num(s[field])


def report(doc):
    """Markdown section for the run report."""
    a = doc["all"]
    out = ["## Cross-engine parity", ""]
    out.append(f"All {len(doc['engines'])} engines ({', '.join(doc['engines'])}): "
               f"**{a['identical']}/{a['games_compared']}** games identical ({_pct(a['identical_rate'])}), "
               f"mean agreement depth {_num(a['mean_agreement_depth'], 3)}, "
               f"{a['games_excluded']} excluded.")
    out.append("")
    for w in doc.get("warnings", []):
        out.append(f"- Warning: {w}")
    if doc.get("warnings"):
        out.append("")
    classes = list(CLASSES)
    rows = [("all engines", a)] + sorted(doc["pairs"].items())
    out.append("| Pair | Compared | Excluded | Identical | Rate | Mean depth | " + " | ".join(classes) + " |")
    out.append("|---|---|---|---|---|---|" + "---|" * len(classes))
    for name, p in rows:
        hist = p["class_histogram"]
        out.append(f"| {name} | {p['games_compared']} | {p['games_excluded']} | {p['identical']} | "
                   f"{_pct(p['identical_rate'])} | {_num(p['mean_agreement_depth'], 3)} | "
                   + " | ".join(str(hist.get(c, 0)) for c in classes) + " |")
    out.append("")
    out.append("| Pair | " + " | ".join(EXCLUDE) + " |")
    out.append("|---|" + "---|" * len(EXCLUDE))
    for name, p in rows:
        by = p["excluded_by_reason"]
        out.append(f"| {name} | " + " | ".join(str(by.get(c, 0)) for c in EXCLUDE) + " |")
    out.append("")
    out.append("| Engine | Canonical/game (mean, min, max) | Native/game | Elided/game | "
               "us/canonical | instr/canonical | us/native | instr/native |")
    out.append("|---|---|---|---|---|---|---|---|")
    for name in doc["engines"]:
        s = doc["per_engine"][name]
        cells = [f"{_stat(s[k], 'mean')}, {_stat(s[k], 'min')}, {_stat(s[k], 'max')}"
                 for k in ("canonical_per_game", "native_per_game", "elided_per_game")]
        perf = [_num(s.get(k)) for k in ("us_per_canonical_decision", "instructions_per_canonical_decision",
                                          "us_per_native_decision", "instructions_per_native_decision")]
        out.append(f"| {name} | " + " | ".join(cells + perf) + " |")
    out.append("")
    out.append("First divergences, all engines (game, k, field):")
    out.append("")
    out.append("| Class | First ten |")
    out.append("|---|---|")
    for cls in classes:
        rows_ = a["first_divergences"].get(cls, [])
        out.append(f"| {cls} | " + "; ".join(f"g{r['game']} k{r['k']} {r['field']}" for r in rows_) + " |")
    out.append("")
    return "\n".join(out)


# ---------------------------------------------------------------- command line

def _usage():
    print(__doc__.split("\n\n")[0], file=sys.stderr)
    return 2


def cmd_compare(argv):
    traces, perf_path, out_path = {}, None, None
    it = iter(argv)
    for arg in it:
        if arg == "--trace":
            label, eq, path = next(it, "").partition("=")
            if not eq or not label or not path:
                print("parity: --trace wants ENGINE=FILE", file=sys.stderr)
                return 2
            if label in traces:
                print(f"parity: engine {label} given twice", file=sys.stderr)
                return 2
            traces[label] = path
        elif arg == "--perf":
            perf_path = next(it, None)
        elif arg == "--out":
            out_path = next(it, None)
        else:
            return _usage()
    if not traces or not out_path:
        return _usage()
    try:
        parsed = {n: parse_trace(p) for n, p in traces.items()}
        perf = None
        if perf_path:
            with open(perf_path, encoding="utf-8") as fh:
                perf = json.load(fh)
    except (ParseError, OSError, ValueError) as e:
        print(f"parity: {e}", file=sys.stderr)
        return 2
    doc = compare(parsed, perf)
    try:
        with open(out_path, "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=1, sort_keys=True)
            fh.write("\n")
    except OSError as e:
        print(f"parity: {e}", file=sys.stderr)
        return 2
    a = doc["all"]
    print(f"parity: {a['identical']}/{a['games_compared']} identical; wrote {out_path}")
    return 0


def cmd_report(argv):
    if len(argv) != 1:
        return _usage()
    try:
        with open(argv[0], encoding="utf-8") as fh:
            doc = json.load(fh)
    except (OSError, ValueError) as e:
        print(f"parity: {e}", file=sys.stderr)
        return 2
    print(report(doc))
    return 0


def main(argv):
    if not argv or argv[0] not in ("compare", "report"):
        return _usage()
    return (cmd_compare if argv[0] == "compare" else cmd_report)(argv[1:])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
