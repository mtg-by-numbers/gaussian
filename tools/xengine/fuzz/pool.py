#!/usr/bin/env python3
"""Card pool builder, partner-B evidence reader and public-table cross-check.

    python3 -I tools/xengine/fuzz/pool.py build --facts FACTS.tsv --out DIR \\
        [--compiled IDS] [--partner-ids IDS] [--format FMT] [--format-ids IDS] \\
        [--profile sister|partner-a|partner-b] [--pin KEY=VALUE ...]
    python3 -I tools/xengine/fuzz/pool.py partner-b --evidence FILE [--evidence FILE ...] [--out FILE]
    python3 -I tools/xengine/fuzz/pool.py diff --facts FACTS.tsv --oracle-source FILE \\
        [--pool DIR | --ids FILE] [--compiled FILE] [--format FMT] [--json-out FILE]

Design: docs/hld/12-state-blob.md (X13) and tools/xengine/README.md ("Fuzzed corpora").
Pools live outside the repository and hold Oracle ids and counts only (never card names or paths).
"""
import argparse, gzip, hashlib, json, re, sys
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
_LAYOUT_CANON = {"transforming": "transform", "modal": "modal_dfc"}
_SYMBOL_RE, _TOKEN_RE = re.compile(r"\{([^{}]+)\}"), re.compile(r"[\s,;|/]+")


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
            rows[oid] = {
                "oracle_id": oid,
                "face_count": _parse_int(_pick(m, "face_count", "faces"), 1),
                "layout": (_pick(m, "layout", "layout_class") or "normal").lower(),
                "snow": _parse_int(_pick(m, "snow", "snow_pips", "snow_cost"), 0),
                "hybrid": _parse_int(_pick(m, "hybrid", "hybrid_pips", "hybrid_count"), 0),
                "phyrexian": _parse_int(_pick(m, "phyrexian", "phyrexian_pips", "phyrexian_count"), 0),
                "x": _parse_int(_pick(m, "x", "x_cost", "x_pips", "x_count", "has_x"), 0),
                "no_cost": _parse_bool(_pick(m, "no_cost", "no-cost")),
                "types": _pick(m, "types") or "",
                "legality": _parse_int(leg) if leg not in (None, "") else None,
            }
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


def diff_against_public(facts, oracle_source_path, scope_ids=None, compiled_ids=None, fmt=None):
    """Warn-only cross-check of facts TSV against oracle-source.jsonl[.gz] and optional compiled ids."""
    source = {}
    with open_text(oracle_source_path) as fh:
        for raw in fh:
            if raw.strip():
                rec = json.loads(raw)
                oid = _source_field(rec, "oracle_id", default=None)
                if oid:
                    source[oid] = rec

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
        src_layout = (rec.get("layout") or "normal").lower()
        src_faces = len(rec["card_faces"]) if isinstance(rec.get("card_faces"), list) else 1
        src_multi = src_faces > 1 or src_layout in MULTI_FACE_LAYOUTS
        if is_multi_face(row) != src_multi or _LAYOUT_CANON.get(row["layout"], row["layout"]) != src_layout:
            warn(oid, "layout", f"facts={row['layout']}({row['face_count']}) public={src_layout}({src_faces})")
        if fmt_low in LEGALITY_FIELDS and row["legality"] is not None:
            got = legality_status(row["legality"], fmt_low)
            leg = rec.get("legalities") if isinstance(rec.get("legalities"), dict) else {}
            want = status_code.get(leg.get("commander" if fmt_low == "brawl" else fmt_low), 0)
            if got != want:
                warn(oid, "legality", f"format={fmt_low} facts={got} public={want}")
        if not src_multi and ("mana_cost" in rec or isinstance(rec.get("card_faces"), list)):
            feats = _cost_features(_source_field(rec, "mana_cost"))
            pub_land = "land" in _source_field(rec, "type_line").lower().split()
            for key in ("snow", "hybrid", "phyrexian", "x"):
                if (row[key] > 0) != (feats[key] > 0):
                    warn(oid, key, f"facts={row[key]} public={feats[key]}")
            if not pub_land and not is_land(row) and row["no_cost"] != feats["no_cost"]:
                warn(oid, "no_cost", f"facts={int(row['no_cost'])} public={int(feats['no_cost'])}")
    return len(target_ids), warnings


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
    df = sub.add_parser("diff", help="warn-only cross-check against public card-data tables")
    df.add_argument("--facts", required=True)
    df.add_argument("--oracle-source", required=True)
    for flag in ("--pool", "--ids", "--compiled", "--format", "--json-out"):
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
            checked, warnings = diff_against_public(facts, a.oracle_source, scope_ids=scope, compiled_ids=compiled, fmt=a.format)
            for w in warnings:
                print(f"WARN {w['oracle_id']} {w['field']}: {w['detail']}")
            if a.json_out:
                Path(a.json_out).parent.mkdir(parents=True, exist_ok=True)
                Path(a.json_out).write_text(json.dumps({"checked": checked, "warnings": warnings}, indent=2, sort_keys=True) + "\n", encoding="utf-8")
            print(f"pool diff: {checked} checked, {len(warnings)} warnings")
    except (OSError, ValueError, json.JSONDecodeError) as err:
        print(f"pool {a.cmd}: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
