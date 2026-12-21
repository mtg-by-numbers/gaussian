#!/usr/bin/env python3
"""Which stage refuses a card, and what a new card release changes.

Reads artefacts only (no engine code runs here):

  --release DIR      a faces release (faces.jsonl.gz, manifest.json, oracle-source.jsonl.gz)
  --verdicts FILE    the census's verdicts.tsv for that release (`gx-census`; see
                     docs/agents/skills/measurements/SKILL.md): oracle id, then refusal words
  --compiled FILE    crates/gx-compile/tests/census.ids (cards that compile), optional
  --print FILE       the release's print-quality.jsonl.gz asset, optional
  --prev-release DIR --prev-verdicts FILE   an older release and its verdicts: the diff
  --set CODE[,CODE]  keep only the cards whose snapshot record is in one of the sets (every table;
                     the oracle-level record names one printing's set, so a reprint in CODE is not
                     counted; a card the new release dropped is placed by the older one's record)
  --set-ids-out FILE with --set and no --verdicts: write the Oracle ids of the sets' records that
                     have a face, one per line (the id list `cards --ids` and `gx-census
                     --pool-ids` take), print the counts and stop
  --queue FILE       with --set: the per-card stages of those ids (`cards --ids`, see
                     tools/cards/setq.sh): print the sets' cards that are not supported yet, each
                     with its stage and reasons, and the reasons by how many cards they hold
                     back (with --verdicts, the pool's census: beside the pool cards each is on);
                     a card before its release is in no pool, so no census counts it
  --json             print one JSON object instead of text
  --ids-out DIR      with the diff, write lost.ids, changed.ids, gained.ids (one oracle id per line)
  --top N            rows per table (default 12)

Origin of a refusal word (the strings crates/gx-front/src/lower.rs and lower/mech.rs make;
test_origin.py checks the prefixes against those files):

  grammar   `Status::*`       the release gave no single reading for the face
  generic   `Operand::Term[`, `Operand::Vocabulary[`, `Ability::Primitive[`, `Change::Primitive[`
            read by the grammar into a generic form we do not take
  layout    `Layout::*`       a card layout the front end does not lower
  kind      anything else     an IR node kind the front end has no lowering for
  shape     `shape:*`         a kind we lower, in an arrangement we do not
  engine    `engine:*`        lowered in principle; the engine lacks the mechanic

The diff compares readings without their `schema_version` stamp: a schema move restamps every
face and changes no reading by that alone.

Stages before the origins: `outside-population` (no face published) and `outside-pool` (a
face exists; our pool rule leaves the card out). A card that lowers but is not in the compiled
id list is `compile`. Card names are never printed: ids only.
"""
import argparse
import collections
import gzip
import hashlib
import json
import os
import sys

GENERIC = ("Operand::Term[", "Operand::Vocabulary[", "Ability::Primitive[", "Change::Primitive[")
PREFIX = {"Status::": "grammar", "Layout::": "layout", "shape:": "shape", "engine:": "engine"}
FORMATS = ("commander", "legacy", "vintage", "pauper", "modern", "pioneer", "standard")  # ogram::LEGALITY_FORMATS
POOL_STATUSES = ("legal", "restricted", "banned")  # a status that puts a card in the pool (ogram::in_pool, D23)
ORDER = ["grammar", "generic", "layout", "kind", "shape", "engine"]


def origin(word):
    for p, o in PREFIX.items():
        if word.startswith(p):
            return o
    return "generic" if word.startswith(GENERIC) else "kind"


def load_json(path):
    with open(path) as f:
        return json.load(f)


def read_text(path):
    with open(path) as f:
        return f.read()


def read_verdicts(path):
    out = {}
    with open(path) as f:
        for i, line in enumerate(f):
            if i == 0 and line.startswith("gx-cache"):
                continue
            parts = line.rstrip("\n").split("\t")
            out[parts[0]] = [w for w in parts[1:] if w]
    return out


def read_faces(release):
    """oracle id -> {face index: hash of the first reading's card}; and the count of faces
    whose reading count is not one."""
    faces, odd = collections.defaultdict(dict), set()
    with gzip.open(os.path.join(release, "faces.jsonl.gz"), "rt") as f:
        for line in f:
            d = json.loads(line)
            rs = d.get("readings") or []
            if len(rs) != 1:
                odd.add(d["identity"]["provider_id"])
            card = dict(rs[0]["card"]) if rs else {}
            card.pop("schema_version", None)  # a stamp, not a reading: a schema move changes every one
            body = json.dumps(card, sort_keys=True) if rs else ""
            ident = d["identity"]
            faces[ident["provider_id"]][ident["face_index"]] = hashlib.sha256(body.encode()).hexdigest()
    return faces, odd


def read_source(release):
    """oracle id -> (layout, set_type, has a pool status in a tracked format, set code)."""
    out = {}
    with gzip.open(os.path.join(release, "oracle-source.jsonl.gz"), "rt") as f:
        for line in f:
            line = line.strip().rstrip(",")
            if not line.startswith("{"):
                continue
            d = json.loads(line)
            oid = d.get("oracle_id") or (d.get("card_faces") or [{}])[0].get("oracle_id")
            if oid:
                leg = d.get("legalities") or {}
                legal = any(leg.get(f) in POOL_STATUSES for f in FORMATS)
                out[oid] = (d.get("layout", "?"), d.get("set_type", "?"), legal, d.get("set", "?"))
    return out


def stage(words, oid, compiled):
    if words:
        return "refused"
    return "compile" if compiled is not None and oid not in compiled else "supported"


def funnel(source, faces, odd, verdicts, compiled):
    in_pop, pool = set(faces), set(verdicts)
    lowered = sum(1 for w in verdicts.values() if not w)
    rows = [
        ("snapshot records", len(source)),
        ("outside the grammar's population (no face published)", len(set(source) - in_pop)),
        ("grammar population (has a face)", len(in_pop)),
        ("faces without exactly one reading", len(odd & in_pop)),
        ("outside our pool", len(in_pop - pool)),
        ("refused by the front end", len(pool) - lowered),
    ]
    last = [("cards", len(pool)), ("lowered", lowered)]
    if compiled is not None:
        last.append(("compiled", sum(1 for o, w in verdicts.items() if stage(w, o, compiled) == "supported")))
    return rows, last


def by_kind(source, ids, only_legal=False):
    c = collections.Counter(f"{source[o][0]}/{source[o][1]}" for o in ids if o in source and (source[o][2] or not only_legal))
    return c.most_common()


def origins(verdicts, top):
    """Per origin: cards with a word of it ("any"), cards with only it ("only"), cards with
    exactly one word ("single"); and the top words of each origin."""
    any_c, only_c, one_c = (collections.Counter() for _ in range(3))
    word_cards, word_one = collections.Counter(), collections.Counter()
    for words in verdicts.values():
        if not words:
            continue
        os_ = {origin(w) for w in words}
        any_c.update(os_)
        if len(os_) == 1:
            only_c.update(os_)
        for w in set(words):
            word_cards[w] += 1
        if len(words) == 1:
            one_c[origin(words[0])] += 1
            word_one[words[0]] += 1
    table = {o: {"any": any_c[o], "only": only_c[o], "single": one_c[o]} for o in ORDER}
    tops = {}
    for o in ORDER:
        rows = sorted(((word_one[w], word_cards[w], w) for w in word_cards if origin(w) == o), key=lambda r: (-r[0], -r[1], r[2]))
        tops[o] = [{"alone": a, "cards": c, "word": w} for a, c, w in rows[:top]]
    return table, tops, sum(one_c.values())


def print_quality(path, stages):
    exact = {}
    with gzip.open(path, "rt") as f:
        for line in f:
            d = json.loads(line)
            oid = d["identity"]["provider_id"]
            ok = all(r.get("status") == "exact" for r in d.get("print_readings", []))
            exact[oid] = exact.get(oid, True) and ok
    c = collections.Counter((s, exact.get(o)) for o, s in stages.items())
    return {s: {"exact": c[(s, True)], "equivalent": c[(s, False)]} for s in ("supported", "compile", "refused")}


def diff(faces, verdicts, pfaces, pver, in_set):
    """Lists of oracle ids and counts for what the new release changes."""
    changed = {o for o in faces if o in pfaces and faces[o] != pfaces[o] and in_set(o)}
    pool = {o for o in verdicts if in_set(o)}
    lowered = {o for o in pool if not verdicts[o]}
    was = {o for o, w in pver.items() if not w and in_set(o)}
    lost = sorted(was - lowered)
    gained = sorted(lowered - was)
    meaning = sorted(changed & lowered & was)
    trans = collections.Counter()
    for o in changed & pool:
        trans[("lowered" if o in was else "refused") + " -> " + ("lowered" if o in lowered else "refused")] += 1
    moved = collections.Counter()
    for o in pool & set(pver):
        if o not in changed and bool(pver[o]) != bool(verdicts[o]):
            moved["refused -> lowered" if pver[o] else "lowered -> refused"] += 1
    new_words = collections.Counter(w for o in changed & pool for w in set(verdicts[o]) - set(pver.get(o, [])))
    gone_words = collections.Counter(w for o in changed & pool for w in set(pver.get(o, [])) - set(verdicts[o]))
    counts = {
        "changed": len(changed), "new": len({o for o in faces if o not in pfaces and in_set(o)}),
        "gone": len({o for o in pfaces if o not in faces and in_set(o)}), "changed_in_pool": len(changed & pool),
        "lost": len(lost), "changed_meaning": len(meaning), "gained": len(gained),
    }
    return {"counts": counts, "transitions": dict(trans), "moved_unchanged": dict(moved),
            "words_new": new_words.most_common(), "words_gone": gone_words.most_common()}, {"lost": lost, "changed": meaning, "gained": gained}


def set_codes(arg):
    """The lower-cased set codes of a `--set` value, or None."""
    return {c.strip().lower() for c in arg.split(",") if c.strip()} if arg else None


def read_cards(path):
    """`cards --ids` lines: oracle id -> (stage, reasons)."""
    out = {}
    with open(path) as f:
        for line in f:
            parts = line.rstrip("\n").split("\t")
            if len(parts) >= 2:
                out[parts[0]] = (parts[1], [w for w in parts[2:] if w])
    return out


def set_ids(a):
    """The sets' records: (ids with a face, ids without), each sorted."""
    code = set_codes(a.set)
    source = read_source(a.release)
    faces, _ = read_faces(a.release)
    ids = sorted(o for o, v in source.items() if v[3].lower() in code)
    return [o for o in ids if o in faces], [o for o in ids if o not in faces], source


def queue(a):
    """What stops each of the sets' cards: the report of --queue."""
    man = load_json(os.path.join(a.release, "manifest.json"))
    faced, bare, source = set_ids(a)
    cards = read_cards(a.queue)
    missing = [o for o in faced if o not in cards]
    if missing:
        sys.exit(f"origin.py: --queue has no line for {len(missing)} of the sets' cards (first {missing[0]}): run it on --set-ids-out's list")
    todo = [(o, cards[o][0], cards[o][1]) for o in faced if cards[o][0] != "supported"]
    pool = read_verdicts(a.verdicts) if a.verdicts else None
    reasons = collections.Counter(w for _, stage, ws in todo if stage == "lower" for w in ws)
    reasons.update(f"compile: {ws[0] if ws else '?'}" for _, stage, ws in todo if stage == "compile")
    on_pool = collections.Counter(w for ws in pool.values() for w in set(ws)) if pool is not None else None
    rep = {
        "release": man["tag"], "schema": man["model"]["schema_version"], "set": a.set,
        "records": len(faced) + len(bare), "with_a_face": len(faced), "supported": len(faced) - len(todo),
        "todo": [{"id": o, "stage": stage, "reasons": ws} for o, stage, ws in todo],
        "reasons": [{"reason": w, "set_cards": n, "pool_cards": None if on_pool is None else on_pool.get(w, 0)} for w, n in reasons.most_common()],
        "without_a_face": [{"id": o, "kind": f"{source[o][0]}/{source[o][1]}"} for o in bare],
    }
    if a.prev_release:
        pfaces, _ = read_faces(a.prev_release)
        rep["new_since"] = {"against": load_json(os.path.join(a.prev_release, "manifest.json"))["tag"], "ids": [o for o in faced if o not in pfaces]}
    return rep


def queue_text(rep):
    p = print
    p(f"release {rep['release']}  schema {rep['schema']}  set {rep['set']}")
    p(f"{rep['records']} records, {rep['with_a_face']} with a face: {rep['supported']} of {rep['with_a_face']} supported, {len(rep['todo'])} not")
    if "new_since" in rep:
        n = rep["new_since"]
        p(f"new since {n['against']}: {len(n['ids'])}")
        for o in n["ids"]:
            p(f"  {o}")
    if rep["todo"]:
        p("\nnot supported (oracle id, stage, reasons)")
        for r in rep["todo"]:
            p(f"  {r['id']}  {r['stage']:<8} {'; '.join(r['reasons'])}")
        p("\nby reason (the sets' cards it is on, pool cards it is on, reason)")
        for r in rep["reasons"]:
            pool = "-" if r["pool_cards"] is None else r["pool_cards"]
            p(f"  {r['set_cards']:>5}  {pool:>7}  {r['reason']}")
    for r in rep["without_a_face"]:
        p(f"no face published: {r['id']} ({r['kind']})")


def build(a):
    man = load_json(os.path.join(a.release, "manifest.json"))
    verdicts = read_verdicts(a.verdicts)
    compiled = set(read_text(a.compiled).split()) if a.compiled else None
    faces, odd = read_faces(a.release)
    source = read_source(a.release)
    known = set(faces) | set(source)  # every card the new release has
    code = set_codes(a.set)
    in_set = (lambda o: o in source and source[o][3].lower() in code) if code else (lambda o: True)
    source = {o: v for o, v in source.items() if in_set(o)}
    faces = {o: v for o, v in faces.items() if in_set(o)}
    odd = {o for o in odd if in_set(o)}
    verdicts = {o: v for o, v in verdicts.items() if in_set(o)}
    rep = {"release": man["tag"], "grammar": man["grammar"]["version"], "schema": man["model"]["schema_version"], "set": a.set}
    rows, last = funnel(source, faces, odd, verdicts, compiled)
    rep["funnel"] = {"rows": rows, "counts": last}
    out_pop = set(source) - set(faces)
    rep["outside_population"] = {
        "by_kind": by_kind(source, out_pop),
        "legal_in_a_tracked_format": sum(n for _, n in by_kind(source, out_pop, True)),
        "legal_by_kind": by_kind(source, out_pop, True),
        "manifest_exclusions": len(man.get("population", {}).get("excluded_oracle_ids", [])),
    }
    rep["outside_pool"] = by_kind(source, set(faces) - set(verdicts))
    rep["origins"], rep["top_words"], rep["one_word_cards"] = origins(verdicts, a.top)
    stages = {o: stage(w, o, compiled) for o, w in verdicts.items()}
    if a.printq:
        rep["print_quality"] = print_quality(a.printq, stages)
    ids = None
    if a.prev_release and a.prev_verdicts:
        pman = load_json(os.path.join(a.prev_release, "manifest.json"))
        pfaces, _ = read_faces(a.prev_release)
        psource = read_source(a.prev_release) if code else {}

        def diff_in_set(o):  # a card the new release dropped is placed by the older release's record
            if not code or o in known:
                return in_set(o)
            return o in psource and psource[o][3].lower() in code

        rep["diff"], ids = diff(faces, verdicts, pfaces, read_verdicts(a.prev_verdicts), diff_in_set)
        rep["diff"]["against"] = pman["tag"]
    return rep, ids


def text(rep):
    p = print
    p(f"release {rep['release']}  grammar {rep['grammar']}  schema {rep['schema']}" + (f"  set {rep['set']}" if rep["set"] else ""))
    p("\n1. Funnel (cards by Oracle id)")
    for k, v in rep["funnel"]["rows"]:
        p(f"  {v:>7}  {k}")
    for k, v in rep["funnel"]["counts"]:  # the census.counts lines
        p(f"{k}\t{v}")
    op = rep["outside_population"]

    def rows(title, items, n):
        p(f"\n{title}")
        for k, c in items[:n]:
            p(f"  {c:>7}  {k}")

    rows("   outside the population, by layout/set_type:", op["by_kind"], 8)
    p(f"   of those, legal, restricted or banned in a tracked format (our pool rule): {op['legal_in_a_tracked_format']}")
    rows("   those, by layout/set_type:", op["legal_by_kind"], 6)
    rows("   has a face but outside our pool, by layout/set_type:", rep["outside_pool"], 5)
    p(f"   (manifest exclusion list: {op['manifest_exclusions']} ids)")
    p("\n2. Refused pool cards by origin")
    p("  origin    cards with a word of it   cards with ONLY it   cards with exactly one word (it)")
    for o in ORDER:
        r = rep["origins"][o]
        p(f"  {o:<8}  {r['any']:>10}  {r['only']:>22}  {r['single']:>22}")
    p(f"  cards with exactly one refusal word: {rep['one_word_cards']} (one fix each)")
    for o in ORDER:
        if rep["top_words"][o]:
            p(f"\n   origin {o}: top words (cards it alone blocks, cards it is on, word)")
            for r in rep["top_words"][o]:
                p(f"  {r['alone']:>7}  {r['cards']:>7}  {r['word']}")
    if "print_quality" in rep:
        p("\n3. Reading-quality signals the release publishes (not proof of a wrong reading)")
        for s, r in rep["print_quality"].items():
            t = r["exact"] + r["equivalent"]
            if t:
                p(f"  {s:<10} cards {t:>6}: exact Oracle text {r['exact']:>6}, equivalent wording {r['equivalent']:>6} ({100 * r['equivalent'] / t:.1f}%)")
    if "diff" in rep:
        d = rep["diff"]
        c = d["counts"]
        p(f"\n4. Diff against {d['against']}")
        p(f"  cards whose reading changed: {c['changed']}; new: {c['new']}; gone: {c['gone']}; changed and in our pool: {c['changed_in_pool']}")
        p(f"  lost (lowered before, not now): {c['lost']}; changed meaning (changed tree, lowered both times): {c['changed_meaning']}; gained (lowered now, not before): {c['gained']}")
        for k, n in sorted(d["transitions"].items()):
            p(f"    {k:<20} {n:>5}")
        p(f"  verdict moved with the reading unchanged (our front end differs): {d['moved_unchanged']}")
        rows("   refusal words that appeared on changed cards:", [(w, n) for w, n in d["words_new"]], 8)
        rows("   refusal words that went away on changed cards:", [(w, n) for w, n in d["words_gone"]], 8)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--release", required=True)
    ap.add_argument("--verdicts")
    ap.add_argument("--compiled")
    ap.add_argument("--print", dest="printq")
    ap.add_argument("--prev-release")
    ap.add_argument("--prev-verdicts")
    ap.add_argument("--set")
    ap.add_argument("--set-ids-out")
    ap.add_argument("--queue")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--ids-out")
    ap.add_argument("--top", type=int, default=12)
    a = ap.parse_args(argv)
    if (a.set_ids_out or a.queue) and not set_codes(a.set):
        sys.exit("origin.py: --set-ids-out and --queue need --set")
    if a.set_ids_out:
        faced, bare, _ = set_ids(a)
        with open(a.set_ids_out, "w") as f:
            f.writelines(o + "\n" for o in faced)
        print(f"set {a.set}: {len(faced) + len(bare)} records, {len(faced)} with a face, {len(bare)} without")
        return
    if a.queue:
        rep = queue(a)
        if a.json:
            print(json.dumps(rep, indent=1, sort_keys=True))
        else:
            queue_text(rep)
        return
    if not a.verdicts:
        sys.exit("origin.py: --verdicts is required (but for --set-ids-out and --queue)")
    rep, ids = build(a)
    if a.ids_out:
        if ids is None:
            sys.exit("origin.py: --ids-out needs --prev-release and --prev-verdicts")
        os.makedirs(a.ids_out, exist_ok=True)
        for name, lst in ids.items():
            with open(os.path.join(a.ids_out, f"{name}.ids"), "w") as f:
                f.writelines(o + "\n" for o in lst)
    if a.json:
        print(json.dumps(rep, indent=1, sort_keys=True))
    else:
        text(rep)


if __name__ == "__main__":
    main()
