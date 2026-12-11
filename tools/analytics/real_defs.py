#!/usr/bin/env python3
"""Rank synthetic-only CR ids by real-card usage in the pinned Oracle release (#3483).

  python3 -I tools/analytics/real_defs.py rank [--top N] [--families] [--zero-oracle-only]
  python3 -I tools/analytics/real_defs.py markdown [--top 20] [--commit SHA] [--out PATH]
"""
import argparse
from collections import defaultdict
import gzip
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FORMATS = ("commander", "legacy", "vintage", "pauper", "modern", "pioneer", "standard")
POOL_STATUSES = frozenset(("legal", "restricted", "banned"))
DEFAULT_ORACLE = os.path.join(".cards", "oracle-grammar", "oracle-source.jsonl.gz")
DEFAULT_CENSUS = os.path.join("crates", "gx-compile", "tests", "census.ids")
KW_ALIASES = {"morph and megamorph": "morph"}

# Card-feature specs: (prefix, label, basis, mode, arg). Longer prefixes match first.
SPECS = [
    *[(p, l, f"{k}:{','.join(w)}", "type", w) for p, l, k, w in (
        ("205.4c", "Basic supertype", "type", ("Basic",)), ("205.4d", "Legendary permanent", "type", ("Legendary",)),
        ("205.4f", "World supertype", "type", ("World",)), ("205.4g", "Snow supertype", "type", ("Snow",)),
        ("208", "Power and toughness", "type", ("Creature", "Vehicle")), ("209", "Loyalty", "type", ("Planeswalker",)),
        ("210", "Defense", "type", ("Battle",)), ("301.5", "Equipment", "subtype", ("Equipment",)),
        ("301.6", "Fortification", "subtype", ("Fortification",)), ("301.7", "Vehicle", "subtype", ("Vehicle",)),
        ("301", "Artifact", "type", ("Artifact",)), ("302", "Creature", "type", ("Creature",)),
        ("303.4", "Aura", "subtype", ("Aura",)), ("303.5", "Saga", "subtype", ("Saga",)),
        ("303.6", "Class", "subtype", ("Class",)), ("303", "Enchantment", "type", ("Enchantment",)),
        ("304", "Instant", "type", ("Instant",)), ("305", "Land", "type", ("Land",)),
        ("306", "Planeswalker", "type", ("Planeswalker",)), ("307", "Sorcery", "type", ("Sorcery",)),
        ("308", "Kindred", "type", ("Kindred", "Tribal")), ("310", "Battle", "type", ("Battle",)),
        ("606", "Loyalty ability", "type", ("Planeswalker",)), ("715", "Saga", "subtype", ("Saga",)),
    )],
    *[(p, l, f"layout:{t}", "layout", ls) for p, l, t, ls in (
        ("709", "Split card", "split", ("split",)), ("710", "Flip card", "flip", ("flip",)),
        ("711", "Leveler", "leveler", ("leveler",)), ("712", "Double-faced card", "dfc", ("transform", "modal_dfc")),
        ("716", "Adventure", "adventure", ("adventure",)), ("717", "Class", "class", ("class",)),
        ("719", "Prototype", "prototype", ("prototype",)),
    )],
    *[(p, l, f"text:{t}", "re", rx) for p, l, t, rx in (
        ("111", "Token", "token", r"\btokens?\b"), ("115", "Target", "target", r"\btarget\b"),
        ("119", "Life", "life", r"\blife\b"), ("120", "Damage", "damage", r"\bdamage\b"),
        ("121", "Draw", "draw", r"\bdraws?\b"), ("122", "Counter (object)", "counter", r"\bcounters?\b"),
        ("303.7", "Role", "role-token", r"\brole token\b"), ("602", "Activated ability", "activated", r":"),
        ("603", "Triggered ability", "triggered", r"\b(when|whenever|at the beginning of)\b"),
        ("605", "Mana ability", "add-mana", r"\badd (\{|one|two|three|an amount|mana)"),
        ("614", "Replacement effect", "replacement", r"\binstead\b|\benters tapped\b|\benters .* with\b"),
        ("615", "Prevention effect", "prevent", r"\bprevent\b"),
        ("700.2", "Modal spell/ability", "modal", r"\bchoose (one|two|three|up to)\b.*—"),
        ("701.6", "Counter (spell/ability)", "counter-spell", r"\bcounter target\b|\bcounter (it|that|all)\b"),
        ("701.7", "Create token", "create-token", r"\bcreate\b.*\btokens?\b"),
        ("701.8", "Destroy", "destroy", r"\bdestroy\b"), ("701.9", "Discard", "discard", r"\bdiscard\b"),
        ("701.12", "Exchange", "exchange", r"\bexchange\b"), ("701.13", "Exile", "exile", r"\bexile\b"),
        ("701.20", "Reveal", "reveal", r"\breveal\b"), ("701.21", "Sacrifice", "sacrifice", r"\bsacrifice\b"),
        ("701.23", "Search", "search-library", r"\bsearch .* library\b"), ("701.24", "Shuffle", "shuffle", r"\bshuffle\b"),
        ("701.26", "Tap and untap", "tap-untap", r"\{t\}|\b(tap|untap)\b"), ("701.38", "Vote", "vote", r"\bvotes?\b"),
        ("701.54", "The Ring tempts you", "ring-tempts", r"the ring tempts you"),
        ("701.55", "Villainous choice", "villainous-choice", r"villainous choice"),
        ("707", "Copy", "copy", r"\b(copy|copies)\b"),
    )],
    ("107.3", "X in mana cost", "mana:{X}", "mana", "{X}"),
    ("205.4e", "Legendary instant/sorcery", "type:Legendary+Spell", "type_all", (("Legendary",), ("Instant", "Sorcery"))),
    ("701.3", "Attach", "text:attach", "re_kw", (r"\battach\b", ("equip", "enchant"))),
    ("708", "Face-down", "text:face-down", "re_kw", (r"face down", ("morph", "disguise"))),
]
SPECS_BY_LEN = sorted(SPECS, key=lambda x: -len(x[0]))
SPEC_MAP = {s[0]: (s[3], re.compile(s[4]) if s[3] == "re" else (re.compile(s[4][0]), s[4][1]) if s[3] == "re_kw" else s[4]) for s in SPECS}


def matches_spec(mode, arg, tl, mc, lay, kws, low):
    if mode == "type": return any(w in tl for w in arg)
    if mode == "type_all": return all(any(w in tl for w in g) for g in arg)
    if mode == "layout": return lay in arg
    if mode == "mana": return arg in mc
    return bool(arg.search(low)) if mode == "re" else (bool(arg[0].search(low)) or any(k in kws for k in arg[1]))


def read_pin(root):
    with open(os.path.join(root, "tools", "spike", "cr-ids.txt"), encoding="utf-8") as fh:
        order = [l.strip() for l in fh if l.strip() and not l.startswith("#")]
    pos = {cid: i for i, cid in enumerate(order)}
    bare = {c for c in order if re.match(r"^\d{3}$", c)}
    bare |= {m.group(1) for c in order if (m := re.match(r"^(\d{3}\.\d+)[a-z]+$", c)) and m.group(1) in pos}
    return order, pos, bare


def read_subjects(root, order, pos):
    subjects, d = {}, os.path.join(root, "docs", "rules")
    for name in (sorted(os.listdir(d)) if os.path.isdir(d) else ()):
        if not name.endswith(".md"): continue
        in_map = False
        with open(os.path.join(d, name), encoding="utf-8") as fh:
            for line in fh:
                if not line.startswith("|"): in_map = False; continue
                c = [x.strip() for x in line.strip().strip("|").split("|")]
                if c and c[0] == "CR": in_map = True
                elif in_map and not (set(c[0]) <= set("-: ")) and len(c) >= 2:
                    for part in re.split(r",\s*", c[0].replace("`", "").replace("–", "-").replace("—", "-")):
                        part = part.strip()
                        m = re.fullmatch(r"(\d{3}(?:\.\d+[a-z]?)?)\s*-\s*(\d{3}(?:\.\d+[a-z]?)?|[a-z])", part)
                        if m:
                            a, b = m.group(1), (re.sub(r"[a-z]$", "", m.group(1)) + m.group(2) if len(m.group(2)) == 1 else m.group(2))
                            for cid in (order[pos[a]:pos[b] + 1] if a in pos and b in pos else ()): subjects[cid] = c[1]
                        elif part in pos: subjects[part] = c[1]
    return subjects


def load_synthetic_tsv(text):
    lines = [l for l in text.splitlines() if l.strip()]
    if not lines or lines[0] != "cr\tsynthetic\tno_def\tscenarios": raise ValueError("unexpected synthetic-ids TSV header")
    return {cr: {"synthetic": int(s), "no_def": int(nd), "scenarios": [x for x in sc.split(",") if x]}
            for cr, s, nd, sc in (l.split("\t", 3) for l in lines[1:])}


def scan_scenarios(root, order):
    summary = dict.fromkeys(("total_scenarios", "oracle_scenarios", "synthetic_def_scenarios",
                             "no_def_scenarios", "cited_ids", "oracle_ids", "synthetic_only_ids"), 0)
    by_id = defaultdict(lambda: {"oracle": 0, "synthetic": 0, "no_def": 0, "scenarios": []})
    for path in sorted(os.path.join(b, n) for b, _, ns in os.walk(os.path.join(root, "scenarios")) for n in ns if n.endswith(".scn")):
        rel, cites, has_oracle, has_def = os.path.relpath(path, root).replace(os.sep, "/"), [], False, False
        with open(path, encoding="utf-8") as fh:
            for line in fh:
                s = line.split("#", 1)[0].strip()
                if s.startswith("cites "): cites.extend(s.split()[1:])
                elif re.match(r'^def\s+"[^"]+"\s+oracle\s+', s): has_oracle = has_def = True
                elif re.match(r'^def\s+"', s): has_def = True
        summary["total_scenarios"] += 1
        summary["oracle_scenarios" if has_oracle else "synthetic_def_scenarios" if has_def else "no_def_scenarios"] += 1
        for cid in dict.fromkeys(cites):
            acc = by_id[cid]
            if has_oracle: acc["oracle"] += 1
            else: acc["synthetic"] += 1; acc["no_def"] += 0 if has_def else 1; acc["scenarios"].append(rel)
    for cid in order:
        if cid in by_id:
            summary["cited_ids"] += 1
            summary["oracle_ids" if by_id[cid]["oracle"] > 0 else "synthetic_only_ids"] += 1
    return summary, by_id


def classify_id(cid, subjects):
    for pref, label, basis, _, _ in SPECS_BY_LEN:
        if cid == pref or (cid.startswith(pref + ".") if len(pref) == 3 else cid.startswith(pref) and cid[len(pref)] in ".abcdefghijklmnopqrstuvwxyz"):
            return pref, label, basis, "static", pref
    m = re.match(r"^(70[12]\.\d+)", cid)
    if m and m.group(1) not in ("701.1", "702.1"):
        fam = m.group(1)
        raw = re.sub(r"\s+(n|on a permanent)$", "", (subjects.get(fam) or subjects.get(fam + "a") or "").split(":", 1)[0].strip().lower())
        kw = KW_ALIASES.get(raw, raw)
        if kw and len(kw) <= 32: return fam, kw.capitalize(), f"keyword:{kw}", "keyword", kw
    return cid[:3], "Game / turn / zone / format rule", "game-rule", "game", None


def count_pool_features(oracle_source, census_ids_path, needed_static, needed_kw):
    compiled = set()
    if census_ids_path and os.path.isfile(census_ids_path):
        with open(census_ids_path, encoding="utf-8") as fh: compiled = {l.strip() for l in fh if l.strip()}
    active, scount, kcount = {p: SPEC_MAP[p] for p in needed_static}, {p: [0, 0] for p in needed_static}, {k: [0, 0] for k in needed_kw}
    pool_total, seen = 0, set()
    with (gzip.open if oracle_source.endswith(".gz") else open)(oracle_source, "rt", encoding="utf-8") as fh:
        for line in fh:
            if not line.strip(): continue
            r = json.loads(line)
            oid = r.get("oracle_id") or ((r.get("card_faces") or [{}])[0].get("oracle_id"))
            leg = r.get("legalities") or {}
            if not oid or oid in seen or not any(leg.get(f) in POOL_STATUSES for f in FORMATS): continue
            seen.add(oid); pool_total += 1; is_c = 1 if oid in compiled else 0
            tl, faces = r.get("type_line") or "", r.get("card_faces") or []
            mc = r.get("mana_cost") or " ".join((fc.get("mana_cost") or "") for fc in faces)
            lay, kws = r.get("layout") or "", frozenset(k.lower() for k in (r.get("keywords") or []))
            txt = r.get("oracle_text")
            if txt is None: txt = "\n//\n".join(dict.fromkeys(fc.get("oracle_text") or "" for fc in faces if fc.get("oracle_text")))
            low = txt.lower()
            for p, (mode, arg) in active.items():
                if matches_spec(mode, arg, tl, mc, lay, kws, low): scount[p][0] += 1; scount[p][1] += is_c
            for k in kws:
                if k in kcount: kcount[k][0] += 1; kcount[k][1] += is_c
    return pool_total, scount, kcount


def analyze_repo(root=ROOT, oracle_source=None, census_ids=None, synthetic_tsv=None):
    order, pos, bare = read_pin(root)
    subjects = read_subjects(root, order, pos)
    summary, by_id = scan_scenarios(root, order)
    if synthetic_tsv:
        with open(synthetic_tsv, encoding="utf-8") as fh: syn_map = load_synthetic_tsv(fh.read())
        synthetic_ids = [cid for cid in order if cid in syn_map]
    else:
        syn_map = {cid: by_id[cid] for cid in order if cid in by_id and by_id[cid]["oracle"] == 0}
        synthetic_ids = list(syn_map)
    classified = {cid: classify_id(cid, subjects) for cid in synthetic_ids}
    pool_total, scount, kcount = count_pool_features(
        oracle_source or os.path.join(root, DEFAULT_ORACLE), census_ids or os.path.join(root, DEFAULT_CENSUS),
        {a for _, _, _, k, a in classified.values() if k == "static"},
        {a for _, _, _, k, a in classified.values() if k == "keyword"},
    )
    summary["pool_cards"] = pool_total
    fam_oracle = defaultdict(int)
    for cid, acc in by_id.items():
        if acc["oracle"] > 0: fam_oracle[classify_id(cid, subjects)[0]] += 1
    id_rows, fam_groups = [], defaultdict(list)
    for cid in synthetic_ids:
        fam, label, basis, kind, arg = classified[cid]
        pc, cc = scount[arg] if kind == "static" else kcount[arg] if kind == "keyword" else (0, 0)
        reason = ("universal game/turn/zone/format rule" if basis == "game-rule"
                  else "no pool card matches rule feature" if pc == 0 else "no compiled card in census" if cc == 0 else "")
        entry = {"cr": cid, "family": fam, "label": label, "basis": basis, "pool_cards": pc, "compiled_cards": cc,
                 "synthetic": syn_map[cid]["synthetic"], "no_def": syn_map[cid]["no_def"],
                 "family_oracle_ids": fam_oracle[fam], "reason": reason}
        id_rows.append(entry)
        if basis != "game-rule": fam_groups[(fam, label, basis)].append(entry)
    id_rows.sort(key=lambda r: (-r["pool_cards"], -r["compiled_cards"], -r["synthetic"], pos.get(r["cr"], 999999)))
    families = []
    for (fam, label, basis), items in fam_groups.items():
        rep = sorted([it for it in items if it["cr"] not in bare] or items,
                     key=lambda it: (-it["synthetic"], pos.get(it["cr"], 999999)))[0]
        families.append({"family": fam, "representative": rep["cr"], "label": label, "basis": basis,
                         "pool_cards": rep["pool_cards"], "compiled_cards": rep["compiled_cards"],
                         "synthetic_ids": len(items), "family_oracle_ids": rep["family_oracle_ids"],
                         "reason": rep["reason"], "ids": [it["cr"] for it in sorted(items, key=lambda x: pos.get(x["cr"], 999999))]})
    families.sort(key=lambda f: (-f["pool_cards"], -f["compiled_cards"], pos.get(f["representative"], 999999)))
    return {"summary": summary, "ids": id_rows, "families": families,
            "zero_oracle_families": [f for f in families if f["family_oracle_ids"] == 0 and f["pool_cards"] > 0]}


def render_tsv(rows, families=False):
    if families:
        head = "rank\tcr\tfamily\tlabel\tpool_cards\tcompiled_cards\tsynthetic_ids\tfamily_oracle_ids\tbasis\treason"
        body = [f"{i}\t{f['representative']}\t{f['family']}\t{f['label']}\t{f['pool_cards']}\t{f['compiled_cards']}\t"
                f"{f['synthetic_ids']}\t{f['family_oracle_ids']}\t{f['basis']}\t{f['reason']}" for i, f in enumerate(rows, 1)]
    else:
        head = "cr\tfamily\tlabel\tpool_cards\tcompiled_cards\tsynthetic\tno_def\tfamily_oracle_ids\tbasis\treason"
        body = [f"{r['cr']}\t{r['family']}\t{r['label']}\t{r['pool_cards']}\t{r['compiled_cards']}\t{r['synthetic']}\t"
                f"{r['no_def']}\t{r['family_oracle_ids']}\t{r['basis']}\t{r['reason']}" for r in rows]
    return "\n".join([head, *body]) + "\n"


def render_markdown(rep, commit="unknown", top=20):
    s, zero = rep["summary"], rep["zero_oracle_families"]
    opct = 100.0 * s["oracle_scenarios"] / s["total_scenarios"] if s["total_scenarios"] else 0.0
    spct = 100.0 * s["synthetic_only_ids"] / s["cited_ids"] if s["cited_ids"] else 0.0
    card_ids = sum(1 for r in rep["ids"] if r["basis"] != "game-rule")
    return "\n".join([
        "# Scenario real-Oracle definition coverage", "",
        f"Measured at commit `{commit}` over the pinned Oracle release ({s['pool_cards']:,} census-pool cards).",
        "Generated by `python3 -I tools/analytics/real_defs.py markdown` (Issue #3483, PR 1).", "",
        "## Summary", "",
        f"- **Scenarios with real Oracle defs**: {s['oracle_scenarios']:,} of {s['total_scenarios']:,} scenarios ({opct:.1f}%), measured at `{commit}`.",
        f"- **Synthetic scenarios**: {s['synthetic_def_scenarios']:,} with invented `def` lines plus {s['no_def_scenarios']:,} with no `def` lines ({s['synthetic_def_scenarios'] + s['no_def_scenarios']:,} total), measured at `{commit}`.",
        f"- **Synthetic-only CR ids**: {s['synthetic_only_ids']:,} of {s['cited_ids']:,} cited CR ids ({spct:.1f}%) have zero real-Oracle scenarios ({s['oracle_ids']:,} ids have at least one), measured at `{commit}`.",
        f"- **Rule classification**: {card_ids:,} synthetic-only ids map to card-level Oracle features across {len(rep['families']):,} rule families ({len(zero):,} families have zero real-Oracle scenarios on any subrule); {len(rep['ids']) - card_ids:,} are universal game/turn/zone/format rules.", "",
        f"## Top {top} synthetic-only rule families by real-card usage", "",
        "Each row is a distinct card-feature rule family whose every citing scenario across all its subrules is synthetic",
        "(zero real-Oracle scenarios anywhere in the family), ranked by census-pool cards using the rule.",
        "PRs 2–5 of #3483 take five rows each (ranks 1–5, 6–10, 11–15, 16–20).", "",
        "| Rank | Representative CR | Family | Rule | Pool cards | Compiled cards | Synthetic-only ids | Basis | Status |",
        "|---:|---|---|---|---:|---:|---:|---|---|",
        *[f"| {i} | `{f['representative']}` | `{f['family']}` | {f['label']} | {f['pool_cards']:,} | "
          f"{f['compiled_cards']:,} | {f['synthetic_ids']} | `{f['basis']}` | {f['reason'] or 'ready'} |"
          for i, f in enumerate(zero[:top], 1)],
        "", "## Reproducing", "", "```sh",
        "cargo run -q -p gx-scenario --bin gx-ledger -- --synthetic-ids > .spike/synthetic-ids.tsv",
        "python3 -I tools/analytics/real_defs.py rank --families --zero-oracle-only --top 20 --synthetic-tsv .spike/synthetic-ids.tsv",
        "```", "",
    ])


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name in ("rank", "markdown"):
        p = sub.add_parser(name)
        for flag in ("--root", "--oracle-source", "--census-ids", "--synthetic-tsv"):
            p.add_argument(flag, default=ROOT if flag == "--root" else None)
        p.add_argument("--top", type=int, default=20 if name == "markdown" else 0)
        if name == "rank": p.add_argument("--families", action="store_true"); p.add_argument("--zero-oracle-only", action="store_true")
        else: p.add_argument("--commit"); p.add_argument("--out")
    a = ap.parse_args(argv)
    rep = analyze_repo(a.root, a.oracle_source, a.census_ids, a.synthetic_tsv)
    s = rep["summary"]
    sys.stderr.write(f"real-defs: {s['oracle_scenarios']}/{s['total_scenarios']} oracle scenarios; "
                     f"{s['synthetic_only_ids']}/{s['cited_ids']} synthetic-only CR ids; "
                     f"{len(rep['zero_oracle_families'])} zero-oracle card-feature families\n")
    if a.cmd == "rank":
        rows = (rep["zero_oracle_families"] if a.zero_oracle_only else rep["families"]) if a.families else rep["ids"]
        sys.stdout.write(render_tsv(rows[:a.top] if a.top > 0 else rows, families=a.families))
        return 0
    commit = a.commit or subprocess.run(["git", "-C", a.root, "rev-parse", "--short=9", "HEAD"], capture_output=True, text=True).stdout.strip() or "unknown"
    md = render_markdown(rep, commit=commit, top=a.top)
    if a.out:
        with open(a.out, "w", encoding="utf-8") as fh: fh.write(md)
    else: sys.stdout.write(md)
    return 0


if __name__ == "__main__":
    sys.exit(main())
