#!/usr/bin/env python3
"""Card pool builder, partner-B evidence reader and public-table cross-check.

    python3 -I tools/xengine/fuzz/pool.py build --facts FACTS.tsv --out DIR \\
        [--compiled IDS] [--partner-ids IDS] [--format FMT] [--format-ids IDS] \\
        [--profile sister|partner-a|partner-b] [--pin KEY=VALUE ...]
    python3 -I tools/xengine/fuzz/pool.py partner-b --evidence FILE [--evidence FILE ...] [--out FILE]
    python3 -I tools/xengine/fuzz/pool.py diff --facts FACTS.tsv --oracle-source FILE \\
        [--pool DIR | --ids FILE] [--compiled FILE] [--format FMT] [--ledger FILE] [--json-out FILE]

Design: docs/hld/12-state-blob.md (X13) and tools/xengine/README.md ("Fuzzed corpora").
Pools live outside the repository and hold Oracle ids and counts only (never card names or paths).
"""
import argparse, gzip, hashlib, json, re, sys, zipfile
from pathlib import Path

SCHEMA, PROFILE_VERSION = "fuzz/pool/1", 1
PROFILES = ("sister", "partner-a", "partner-b")
# Bit field indices matching crates/gx-prog/src/format/legality.rs.
LEGALITY_FIELDS = {"commander": 0, "brawl": 0, "legacy": 1, "vintage": 2,
                   "pauper": 3, "modern": 4, "pioneer": 5, "standard": 6}
MULTI_FACE_LAYOUTS = frozenset({
    "split", "flip", "transform", "transforming", "modal", "modal_dfc", "meld",
    "adventure", "omen", "room", "reversible_card", "double_faced_token",
    "art_series", "prototype", "prepare", "station", "aftermath",
})
_LAYOUT_CANON = {"transforming": "transform", "modal": "modal_dfc", "bestow": "normal"}
_SYMBOL_RE, _TOKEN_RE = re.compile(r"\{([^{}]+)\}"), re.compile(r"[\s,;|/]+")
_TYPE_BITS = {k: 1 << i for i, k in enumerate("artifact battle conspiracy creature dungeon enchantment instant kindred land phenomenon plane planeswalker scheme sorcery vanguard".split())}
_TYPE_BITS["tribal"] = _TYPE_BITS["kindred"]
_SUPER_BITS = {k: 1 << i for i, k in enumerate("basic legendary ongoing snow world".split())}
_COLOUR_BITS, _COLOUR_ORDER = {c: 1 << i for i, c in enumerate("WUBRG")}, {c: i for i, c in enumerate("WUBRG")}
# Exact 48 signature keyword bits (docs/hld/layouts/02-signature.toml).
SIG_KEYWORDS = tuple(("flying reach first_strike double_strike deathtouch lifelink trample vigilance haste menace defender indestructible hexproof shroud flash infect wither ward protection landwalk fear intimidate shadow horsemanship skulk flanking banding hexproof_from toxic split_second phasing decayed changeling devoid prowess exalted morph disguise kicker convoke affinity suspend cumulative_upkeep unearth madness foretell cascade flashback").split())
_SIG_KW_BIT = {k: i for i, k in enumerate(SIG_KEYWORDS)}


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def open_text(path):
    p = Path(path)
    with p.open("rb") as raw:
        is_gz = raw.read(2) == b"\x1f\x8b"
    return gzip.open(p, "rt", encoding="utf-8") if is_gz else p.open("r", encoding="utf-8")


def _parse_int(val, default=0):
    s = (val or "").strip().lower()
    if not s:
        return default
    if s in ("true", "yes", "false", "no"):
        return int(s in ("true", "yes"))
    return int(s, 16) if s.startswith("0x") else int(s, 10)


def _parse_bool(val):
    s = (val or "").strip().lower()
    return False if s in ("", "0", "false", "no", "n") else (True if s in ("1", "true", "yes", "y") else _parse_int(s) != 0)


def _pick(row_map, *names):
    for n in names:
        if n in row_map:
            return row_map[n]
    return None


TYPE_LAND = 1 << 8


def is_land(row):
    raw = (row["types"] or "").strip()
    if raw and (raw.isdigit() or raw.lower().startswith("0x")):
        return bool(_parse_int(raw) & TYPE_LAND)
    return "land" in [t.lower() for t in _TOKEN_RE.split(raw) if t]


def is_multi_face(row):
    return row["face_count"] > 1 or row["layout"].lower() in MULTI_FACE_LAYOUTS


def legality_status(word, fmt):
    return (word >> (2 * LEGALITY_FIELDS[fmt])) & 3


def load_id_list(path):
    """Read an id list file (plain text or TSV with oracle_id/id header) into a set."""
    ids, col, seen = set(), 0, False
    with open_text(path) as fh:
        for raw in fh:
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split("\t") if "\t" in line else line.split()
            if not seen:
                seen = True
                low = [p.strip().lower() for p in parts]
                if "oracle_id" in low:
                    col = low.index("oracle_id")
                    continue
                if low[0] == "id" and (len(low) == 1 or "\t" in line):
                    continue
            if col < len(parts) and parts[col].strip():
                ids.add(parts[col].strip())
    return ids


def load_facts_tsv(path):
    """Parse a per-card facts TSV into {oracle_id: dict}; never stores card names."""
    rows, header = {}, None
    with open_text(path) as fh:
        for lineno, raw in enumerate(fh, 1):
            line = raw.rstrip("\r\n")
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            cols = line.split("\t")
            if header is None:
                header = [c.strip().lower() for c in cols]
                if "oracle_id" not in header:
                    raise ValueError(f"{path}:{lineno}: missing required 'oracle_id' column")
                continue
            m = {header[i]: (cols[i].strip() if i < len(cols) else "") for i in range(len(header))}
            oid = m.get("oracle_id", "")
            if not oid or oid in rows:
                raise ValueError(f"{path}:{lineno}: {'empty' if not oid else 'duplicate'} oracle_id {oid}")
            leg = _pick(m, "legality", "legality_word")
            mv = _pick(m, "mana_value")
            row = {
                "oracle_id": oid,
                "face_count": _parse_int(_pick(m, "face_count", "faces"), 1),
                "layout": (_pick(m, "layout", "layout_class") or "normal").lower(),
                "mana_value": _parse_int(mv) if mv not in (None, "") else None,
                "snow": _parse_int(_pick(m, "snow", "snow_pips", "snow_cost"), 0),
                "hybrid": _parse_int(_pick(m, "hybrid", "hybrid_pips", "hybrid_count"), 0),
                "phyrexian": _parse_int(_pick(m, "phyrexian", "phyrexian_pips", "phyrexian_count"), 0),
                "x": _parse_int(_pick(m, "x", "x_cost", "x_pips", "x_count", "has_x"), 0),
                "no_cost": _parse_bool(_pick(m, "no_cost", "no-cost")),
                "types": _pick(m, "types") or "",
                "legality": _parse_int(leg) if leg not in (None, "") else None,
            }
            for k in ("colours", "identity", "supertypes", "keywords"):
                if k in m and m[k] != "":
                    row[k] = _parse_int(m[k])
            for k in ("mana_cost", "subtypes", "power_str", "toughness_str", "loyalty", "defense"):
                if k in m:
                    row[k] = m[k]
            rows[oid] = row
    if header is None:
        raise ValueError(f"{path}: empty facts TSV")
    return rows


def profile_filters(profile):
    """Ordered (name, drop_predicate) list for a filter profile."""
    if profile not in PROFILES:
        raise ValueError(f"unknown profile {profile!r}; expected one of {', '.join(PROFILES)}")
    filters = [("multi_face", is_multi_face), ("snow_cost", lambda r: r["snow"] > 0),
               ("no_cost", lambda r: r["no_cost"] and not is_land(r))]
    if profile == "partner-a":
        filters += [("hybrid", lambda r: r["hybrid"] > 0), ("phyrexian", lambda r: r["phyrexian"] > 0),
                    ("x_cost", lambda r: r["x"] > 0)]
    return filters


def build_pool(facts, profile, fmt="legacy", compiled_ids=None, partner_ids=None, format_ids=None,
               pins=None, input_digests=None):
    """Intersect id sets, apply filter profile, return (sorted_ids, ids_bytes, pool_meta)."""
    fmt_low, active = fmt.lower(), set(facts)
    counts = {"facts": len(facts), "compiled": len(facts)}
    if compiled_ids is not None:
        active &= compiled_ids
        counts.update(compiled=len(compiled_ids), after_compiled=len(active))
    if partner_ids is not None:
        active &= partner_ids
        counts.update(partner_ids=len(partner_ids), after_partner=len(active))
    if format_ids is not None:
        active &= format_ids
        counts.update(format_source="format_ids", format_ids=len(format_ids))
    elif fmt_low in LEGALITY_FIELDS and any(facts[oid]["legality"] is not None for oid in active):
        counts["format_source"] = "legality_word"
        active = {oid for oid in active if facts[oid]["legality"] is not None
                  and legality_status(facts[oid]["legality"], fmt_low) in (1, 2)}
    else:
        counts["format_source"] = "none"
    counts["after_format"] = len(active)

    filter_stats = []
    for name, drop_fn in profile_filters(profile):
        before = len(active)
        active = {oid for oid in active if not drop_fn(facts[oid])}
        filter_stats.append({"name": name, "before": before, "dropped": before - len(active), "after": len(active)})
    counts.update(filters=filter_stats, final=len(active))

    sorted_ids = sorted(active)
    ids_bytes = "".join(f"{oid}\n" for oid in sorted_ids).encode("utf-8")
    digest = sha256_bytes(ids_bytes)
    meta = {"schema": SCHEMA, "pool_hash": digest, "pool_hash8": digest[:8], "format": fmt_low,
            "profile": profile, "profile_version": PROFILE_VERSION, "pins": dict(sorted((pins or {}).items())),
            "inputs": dict(sorted((input_digests or {}).items())), "counts": counts}
    return sorted_ids, ids_bytes, meta


def _extract_json_ids(obj, out):
    if isinstance(obj, list):
        for item in obj:
            if isinstance(item, str) and item.strip():
                out.add(item.strip())
            elif isinstance(item, dict):
                _extract_json_ids(item, out)
    elif isinstance(obj, dict):
        for k in ("oracle_id", "id"):
            if isinstance(obj.get(k), str) and obj[k].strip():
                out.add(obj[k].strip())
        for k in ("oracle_ids", "supported_ids", "ids", "cards"):
            if isinstance(obj.get(k), (list, dict)):
                _extract_json_ids(obj[k], out)


def read_partner_b_evidence(paths):
    """Read partner-B supported-card evidence files strictly as data; run nothing."""
    ids = set()
    for path in paths:
        with open_text(path) as fh:
            text = fh.read()
        stripped = text.lstrip()
        if not stripped:
            continue
        if stripped[0] in ("{", "["):
            try:
                _extract_json_ids(json.loads(text), ids)
            except json.JSONDecodeError:
                for raw in text.splitlines():
                    if raw.strip():
                        _extract_json_ids(json.loads(raw), ids)
            continue
        ids |= load_id_list(path)
    return sorted(ids)


def _cost_features(mana_cost):
    syms = _SYMBOL_RE.findall(mana_cost or "")
    snow = phyrexian = hybrid = x = 0
    for s in syms:
        parts = s.split("/")
        snow, x, phyrexian = snow + (s == "S"), x + (s == "X"), phyrexian + ("P" in parts)
        hybrid += sum(p != "P" for p in parts) >= 2
    return {"snow": snow, "hybrid": hybrid, "phyrexian": phyrexian, "x": x, "no_cost": not syms}


def _source_field(rec, key, default=""):
    val = rec.get(key)
    if isinstance(val, str) and (val or default == ""):
        return val
    faces = rec.get("card_faces")
    if isinstance(faces, list) and faces and isinstance(faces[0], dict) and isinstance(faces[0].get(key), str):
        return faces[0][key]
    return default


_LANDWALK_KWS = frozenset("landwalk plainswalk islandwalk swampwalk mountainwalk forestwalk nonbasic_landwalk basic_landwalk legendary_landwalk artifact_landwalk desertwalk snow_landwalk snow_plainswalk snow_islandwalk snow_swampwalk snow_mountainwalk snow_forestwalk".split())


def _canon_mana_cost(mana_cost):
    syms = _SYMBOL_RE.findall(mana_cost or "")
    if not syms:
        return ""
    generic, other = 0, []
    for raw in syms:
        p = [x.strip().upper() for x in raw.split("/") if x.strip()]
        c = "/".join(sorted(p, key=lambda x: (0 if x.isdigit() else (1 if x in _COLOUR_ORDER else (3 if x == "P" else 2)), _COLOUR_ORDER.get(x, 0), x)))
        if c.isdigit():
            generic += int(c)
        elif c:
            other.append(c)
    if not other and not generic:
        return "{0}"
    return "".join(["{X}"] * other.count("X") + ([f"{{{generic}}}"] if generic else []) + [f"{{{s}}}" for s in sorted(s for s in other if s != "X")])


def _kw_mask(names):
    m = 0
    for raw in (names or ()):
        s = raw.strip().lower().replace("-", "_").replace(" ", "_")
        s = "landwalk" if s in _LANDWALK_KWS else ("hexproof_from" if s.startswith("hexproof_from") else s)
        m |= (1 << _SIG_KW_BIT[s]) if s in _SIG_KW_BIT else 0
    return m


def _norm_atomic(faces):
    faces = sorted(faces, key=lambda f: f.get("side") or "")
    f0, lay = faces[0], (faces[0].get("layout") or "normal").lower()
    src = faces if (lay in ("split", "aftermath") and len(faces) > 1) else [f0]
    mv = f0.get("manaValue", 0) if len(src) > 1 else (f0["faceManaValue"] if f0.get("faceManaValue") is not None else f0.get("manaValue", 0))
    fl = lambda k: [x for f in src for x in (f.get(k) or ())]
    cb = lambda xs: sum(_COLOUR_BITS[n] for n in {x.strip().upper() for x in (xs or ())} if n in _COLOUR_BITS)
    pt = lambda k: "" if f0.get(k) is None else str(f0[k]).strip()
    nn = lambda xs, al=None: sorted({(al or {}).get(x.strip().lower(), x.strip().lower()) for x in xs if x and x.strip()})
    return {
        "source_kind": "atomic", "has_full": True, "has_mana_cost": True, "layout": lay, "face_count": len(faces),
        "mana_cost": "".join(f.get("manaCost") or "" for f in src), "mana_value": int(round(mv)),
        "colours": cb(fl("colors")), "colour_identity": cb([c for f in faces for c in (f.get("colorIdentity") or ())]),
        "supertypes": nn(fl("supertypes")), "types": nn(fl("types"), {"tribal": "kindred"}),
        "subtypes": sorted({s.strip() for s in fl("subtypes") if s and s.strip()}),
        "power": pt("power"), "toughness": pt("toughness"), "loyalty": pt("loyalty"), "defense": pt("defense"),
        "keywords": _kw_mask(fl("keywords")), "legalities": {k.lower(): str(v).lower() for k, v in (f0.get("legalities") or {}).items()},
    }


def _norm_lines(rec):
    faces = rec.get("card_faces") if isinstance(rec.get("card_faces"), list) and rec["card_faces"] else None
    lay = (rec.get("layout") or "normal").lower()
    mc = "".join((f.get("mana_cost") or "") for f in faces) if (lay in ("split", "aftermath", "room") and faces) else _source_field(rec, "mana_cost")
    return {
        "source_kind": "lines", "has_full": False, "has_mana_cost": "mana_cost" in rec or faces is not None,
        "layout": lay, "face_count": len(faces) if faces else 1, "mana_cost": mc or "",
        "types": ["land"] if "land" in _source_field(rec, "type_line").lower() else [],
        "legalities": {k.lower(): str(v).lower() for k, v in (rec.get("legalities") or {}).items()},
    }


def _ident_oid(ids):
    """The oracle id in an identifiers map (the key whose name ends in OracleId)."""
    return next((v for k, v in ids.items() if k.endswith("OracleId")), None)


def load_public_table(path):
    """Load printed card data (oracle-source.jsonl[.gz] or an atomic-cards .json[.gz|.zip]) by oracle_id."""
    p = Path(path)
    if zipfile.is_zipfile(p):
        with zipfile.ZipFile(p) as zf:
            text = zf.read(next((n for n in zf.namelist() if n.endswith(".json")), zf.namelist()[0])).decode("utf-8")
    else:
        with open_text(p) as fh:
            text = fh.read()
    if not text.strip():
        return {}
    try:
        doc = json.loads(text)
    except json.JSONDecodeError:
        return {oid: _norm_lines(r) for ln in text.splitlines() if ln.strip()
                for r in (json.loads(ln),) if (oid := _source_field(r, "oracle_id", default=None))}
    if isinstance(doc, dict) and isinstance(doc.get("data"), dict):
        by_oid = {}
        for faces in doc["data"].values():
            grouped = {}
            for f in (faces if isinstance(faces, list) else ()):
                if oid := _ident_oid(f.get("identifiers") or {}):
                    grouped.setdefault(oid, []).append(f)
            for oid, group in grouped.items():
                norm = _norm_atomic(group)
                if oid not in by_oid or (by_oid[oid]["layout"] == "reversible_card" and norm["layout"] != "reversible_card"):
                    by_oid[oid] = norm
        return by_oid
    return {oid: _norm_lines(doc)} if (isinstance(doc, dict) and (oid := _source_field(doc, "oracle_id", default=None))) else {}


def load_ledger(path):
    """Read a two-way explained-differences ledger TSV keyed by (oracle_id, field)."""
    entries = {}
    with open_text(path) as fh:
        for lineno, raw in enumerate(fh, 1):
            line = raw.rstrip("\r\n")
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            cols = [c.strip() for c in line.split("\t")]
            if lineno == 1 and len(cols) >= 2 and (cols[0].lower(), cols[1].lower()) == ("oracle_id", "field"):
                continue
            if len(cols) < 2 or not cols[0] or not cols[1] or (cols[0], cols[1]) in entries:
                raise ValueError(f"{path}:{lineno}: invalid or duplicate ledger row")
            entries[(cols[0], cols[1])] = {"owner": cols[2] if len(cols) > 2 else "", "reason": cols[3] if len(cols) > 3 else ""}
    return entries


def _diff_view_fields(oid, row, rec, warn):
    mset = lambda mask, tbl: sorted({k for k, b in tbl.items() if (mask & b) and k != "tribal"})
    if row["mana_value"] is not None and row["mana_value"] != rec["mana_value"]:
        warn(oid, "mana_value", f"facts={row['mana_value']} public={rec['mana_value']}")
    for rk, pk in (("colours", "colours"), ("identity", "colour_identity")):
        if rk in row and row[rk] != rec[pk]:
            warn(oid, pk, f"facts={','.join(mset(row[rk], _COLOUR_BITS)) or 'C'} public={','.join(mset(rec[pk], _COLOUR_BITS)) or 'C'}")
    for rk, tbl in (("supertypes", _SUPER_BITS), ("types", _TYPE_BITS)):
        if rk in row and (mask := row[rk] if isinstance(row[rk], int) else (int(row[rk].strip()) if row[rk].strip().isdigit() else None)) is not None:
            if (got := mset(mask, tbl)) != rec[rk]:
                warn(oid, rk, f"facts={','.join(got) or 'none'} public={','.join(rec[rk]) or 'none'}")
    if "subtypes" in row and (got := sorted(s.strip() for s in row["subtypes"].split(",") if s.strip())) != rec["subtypes"]:
        warn(oid, "subtypes", f"facts={','.join(got) or 'none'} public={','.join(rec['subtypes']) or 'none'}")
    for rk, pk in (("power_str", "power"), ("toughness_str", "toughness"), ("loyalty", "loyalty"), ("defense", "defense")):
        if rk in row and row[rk] != rec[pk]:
            warn(oid, pk, f"facts={row[rk] or 'none'} public={rec[pk] or 'none'}")
    if "keywords" in row and row["keywords"] != rec["keywords"]:
        kw_s = lambda m: ",".join(SIG_KEYWORDS[i] for i in range(len(SIG_KEYWORDS)) if m & (1 << i)) or "none"
        warn(oid, "keywords", f"facts={kw_s(row['keywords'])} public={kw_s(rec['keywords'])}")


def diff_against_public(facts, oracle_source_path, scope_ids=None, compiled_ids=None, fmt=None, ledger=None):
    """Cross-check facts TSV against printed card data."""
    source = load_public_table(oracle_source_path)

    target_ids = sorted(scope_ids) if scope_ids is not None else sorted(facts)
    warnings, fmt_low = [], (fmt.lower() if fmt else None)
    status_code = {"legal": 1, "restricted": 2, "banned": 3}

    def warn(oid, field, detail):
        warnings.append({"oracle_id": oid, "field": field, "detail": detail})

    for oid in target_ids:
        row = facts.get(oid)
        if row is None:
            warn(oid, "facts", "missing in facts TSV")
            continue
        if compiled_ids is not None and oid not in compiled_ids:
            warn(oid, "compiled", "missing in compiled id list")
        rec = source.get(oid)
        if rec is None:
            warn(oid, "oracle_source", "missing in public table")
            continue
        f_lay, p_lay = _LAYOUT_CANON.get(row["layout"], row["layout"]), rec["layout"]
        lay_ok = (f_lay == p_lay or (f_lay == "normal" and p_lay == "saga") or (f_lay == "room" and p_lay == "split" and "Room" in rec["subtypes"])
                  or (f_lay == "omen" and p_lay == "adventure") or (f_lay == "split" and p_lay == "aftermath")) if rec["source_kind"] == "atomic" else (
            is_multi_face(row) == (rec["face_count"] > 1 or p_lay in MULTI_FACE_LAYOUTS) and f_lay == p_lay)
        if not lay_ok:
            warn(oid, "layout", f"facts={row['layout']}({row['face_count']}) public={rec['layout']}({rec['face_count']})")
        if fmt_low in LEGALITY_FIELDS and row["legality"] is not None:
            got = legality_status(row["legality"], fmt_low)
            want = status_code.get(rec["legalities"].get("commander" if fmt_low == "brawl" else fmt_low), 0)
            if got != want:
                warn(oid, "legality", f"format={fmt_low} facts={got} public={want}")
        has_view = "mana_cost" in row
        if has_view and rec["has_mana_cost"]:
            got_mc, want_mc = _canon_mana_cost(row["mana_cost"]), _canon_mana_cost(rec["mana_cost"])
            if got_mc != want_mc:
                warn(oid, "mana_cost", f"facts={got_mc or 'none'} public={want_mc or 'none'}")
        elif not (rec["face_count"] > 1 or rec["layout"] in MULTI_FACE_LAYOUTS) and rec["has_mana_cost"]:
            feats = _cost_features(rec["mana_cost"])
            for key in ("snow", "hybrid", "phyrexian", "x"):
                if (row[key] > 0) != (feats[key] > 0):
                    warn(oid, key, f"facts={row[key]} public={feats[key]}")
            if "land" not in (rec["types"] or ()) and not is_land(row) and row["no_cost"] != feats["no_cost"]:
                warn(oid, "no_cost", f"facts={int(row['no_cost'])} public={int(feats['no_cost'])}")
        if has_view and rec["has_full"]:
            _diff_view_fields(oid, row, rec, warn)
    if ledger is None:
        return len(target_ids), warnings
    seen = {(d["oracle_id"], d["field"]) for d in warnings}
    unexp = [d for d in warnings if (d["oracle_id"], d["field"]) not in ledger]
    exp = [d for d in warnings if (d["oracle_id"], d["field"]) in ledger]
    stale = [{"oracle_id": o, "field": f, "detail": "stale ledger entry"}
             for o, f in sorted(ledger) if (scope_ids is None or o in scope_ids) and (o, f) not in seen]
    return len(target_ids), unexp, exp, stale


def _parse_pins(items):
    pins = {}
    for item in items:
        key, sep, val = item.partition("=")
        if not sep or not key.strip():
            raise ValueError(f"--pin must be KEY=VALUE, got {item!r}")
        pins[key.strip()] = val.strip()
    return pins


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build", help="intersect id lists, apply filter profile, write ids.txt + POOL.json")
    b.add_argument("--facts", required=True)
    b.add_argument("--out", required=True)
    b.add_argument("--format", default="legacy")
    b.add_argument("--profile", choices=PROFILES, default="sister")
    b.add_argument("--pin", action="append", default=[])
    for flag in ("--compiled", "--partner-ids", "--format-ids"):
        b.add_argument(flag)
    pb = sub.add_parser("partner-b", help="read partner-B supported-card evidence as data only")
    pb.add_argument("--evidence", action="append", required=True)
    pb.add_argument("--out")
    df = sub.add_parser("diff", help="cross-check against public card-data tables (two-way with --ledger)")
    df.add_argument("--facts", required=True)
    df.add_argument("--oracle-source", required=True)
    for flag in ("--pool", "--ids", "--compiled", "--format", "--ledger", "--json-out"):
        df.add_argument(flag)

    a = ap.parse_args(argv)
    try:
        if a.cmd == "build":
            facts = load_facts_tsv(a.facts)
            digests = {"facts_sha256": sha256_bytes(Path(a.facts).read_bytes())}
            loaded = {}
            for key, path in (("compiled", a.compiled), ("partner_ids", a.partner_ids), ("format_ids", a.format_ids)):
                if path:
                    loaded[key] = load_id_list(path)
                    digests[f"{key}_sha256"] = sha256_bytes(Path(path).read_bytes())
            sorted_ids, ids_bytes, meta = build_pool(
                facts, a.profile, fmt=a.format, compiled_ids=loaded.get("compiled"),
                partner_ids=loaded.get("partner_ids"), format_ids=loaded.get("format_ids"),
                pins=_parse_pins(a.pin), input_digests=digests)
            out_dir = Path(a.out)
            out_dir.mkdir(parents=True, exist_ok=True)
            (out_dir / "ids.txt").write_bytes(ids_bytes)
            (out_dir / "POOL.json").write_text(json.dumps(meta, indent=2, sort_keys=True) + "\n", encoding="utf-8")
            print(f"pool build: {len(sorted_ids)} ids (profile={meta['profile']}, format={meta['format']}, hash={meta['pool_hash8']}...)")
        elif a.cmd == "partner-b":
            ids = read_partner_b_evidence(a.evidence)
            payload = "".join(f"{oid}\n" for oid in ids).encode("utf-8")
            digest = sha256_bytes(payload)
            if a.out:
                Path(a.out).parent.mkdir(parents=True, exist_ok=True)
                Path(a.out).write_bytes(payload)
                print(f"partner-b: {len(ids)} ids (sha256={digest}) -> {a.out}")
            else:
                sys.stdout.write(payload.decode("utf-8"))
                print(f"partner-b: {len(ids)} ids (sha256={digest})", file=sys.stderr)
        elif a.cmd == "diff":
            facts = load_facts_tsv(a.facts)
            scope = load_id_list(Path(a.pool) / "ids.txt") if a.pool else (load_id_list(a.ids) if a.ids else None)
            compiled = load_id_list(a.compiled) if a.compiled else None
            if a.ledger:
                checked, unexp, exp, stale = diff_against_public(
                    facts, a.oracle_source, scope_ids=scope, compiled_ids=compiled, fmt=a.format, ledger=load_ledger(a.ledger))
                for tag, items in (("DIFF", unexp), ("STALE", stale)):
                    for w in items:
                        print(f"{tag} {w['oracle_id']} {w['field']}: {w['detail']}")
                payload, summary, rc = {"checked": checked, "unexplained": unexp, "explained": exp, "stale": stale}, (
                    f"pool diff: {checked} checked, {len(unexp)} unexplained, {len(exp)} explained, {len(stale)} stale"), int(bool(unexp or stale))
            else:
                checked, warnings = diff_against_public(facts, a.oracle_source, scope_ids=scope, compiled_ids=compiled, fmt=a.format)
                for w in warnings:
                    print(f"WARN {w['oracle_id']} {w['field']}: {w['detail']}")
                payload, summary, rc = {"checked": checked, "warnings": warnings}, f"pool diff: {checked} checked, {len(warnings)} warnings", 0
            if a.json_out:
                Path(a.json_out).parent.mkdir(parents=True, exist_ok=True)
                Path(a.json_out).write_text(json.dumps(payload, indent=2, sort_keys=True) + "\n", encoding="utf-8")
            print(summary)
            return rc
    except (OSError, ValueError, json.JSONDecodeError) as err:
        print(f"pool {a.cmd}: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
