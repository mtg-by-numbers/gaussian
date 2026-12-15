#!/usr/bin/env python3
"""Deterministic, colour-aware fuzzed deck generator core.

    python3 -I tools/xengine/fuzz/fuzzdeck.py corpus --facts FACTS.tsv --out DIR \\
        [--pool POOL_OR_IDS] [--pairs N] [--seed S] [--profile mixed|aggro|midrange|control|ramp|chaos] \\
        [--deck-size 60|40] [--partner NAME] [--games-per-pair G] [--weights WEIGHTS.tsv]
        [--screen-hands] [--judge CMD ...]
    python3 -I tools/xengine/fuzz/fuzzdeck.py self-check [--no-subprocess] [--dump-digests]

Design: tools/xengine/README.md ("Fuzzed corpora"), epic #3685 / F3 #3690 / F4 #3691.
Uses tools/xengine/fuzz/{seed,pool,manabase}.py; no stdlib random and no floats decide a choice.
"""
import argparse, hashlib, json, math, os, subprocess, sys
from fractions import Fraction
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import manabase  # noqa: E402
import pool  # noqa: E402
import seed  # noqa: E402

FUZZ_VERSION, CORPUS_SCHEMA = 2, "fuzz/corpus/1"
DEFAULT_DECK_SIZE, ALLOWED_DECK_SIZES = 60, (40, 60)
BUCKETS, COLOURS, WUBRG_MASK = (1, 2, 3, 4, 5), ("W", "U", "B", "R", "G"), 0x1F
POLICIES = ("canon-fixed", "canon-random", "canon-heuristic")

# Bit positions matching crates/gx-compile/src/layout/types.rs and gx-ir/src/filter.rs.
TYPE_ARTIFACT, TYPE_CREATURE, TYPE_ENCHANTMENT = 1 << 0, 1 << 3, 1 << 5
TYPE_INSTANT, TYPE_LAND, TYPE_PLANESWALKER, TYPE_SORCERY = 1 << 6, 1 << 8, 1 << 11, 1 << 13
_TYPE_BITS = {"artifact": TYPE_ARTIFACT, "battle": 1 << 1, "creature": TYPE_CREATURE, "enchantment": TYPE_ENCHANTMENT,
              "instant": TYPE_INSTANT, "land": TYPE_LAND, "planeswalker": TYPE_PLANESWALKER, "sorcery": TYPE_SORCERY}
SUPER_BASIC, SUPER_LEGENDARY, SUPER_SNOW = 1, 2, 8
_SUPER_BITS = {"basic": SUPER_BASIC, "legendary": SUPER_LEGENDARY, "ongoing": 4, "snow": SUPER_SNOW, "world": 16}
_COLOUR_BITS = {c: 1 << i for i, c in enumerate(COLOURS)}

# Archetype specs at 60 cards; scaled to 40 via exact Fraction arithmetic.
ARCHETYPES = {
    "aggro": {"mix": 30, "lands_60": 21, "land_bias": -2, "creatures_60": 22, "curve_60": (11, 13, 9, 4, 2), "k_weights": (3, 5, 1)},
    "midrange": {"mix": 30, "lands_60": 24, "land_bias": 0, "creatures_60": 18, "curve_60": (5, 10, 10, 7, 4), "k_weights": (2, 6, 3)},
    "control": {"mix": 20, "lands_60": 26, "land_bias": 2, "creatures_60": 8, "curve_60": (5, 9, 8, 6, 6), "k_weights": (1, 6, 4)},
    "ramp": {"mix": 20, "lands_60": 25, "land_bias": 1, "creatures_60": 14, "curve_60": (5, 8, 8, 6, 8), "k_weights": (2, 5, 4)},
}
ARCHETYPE_NAMES, PROFILES = tuple(ARCHETYPES), ("mixed",) + tuple(ARCHETYPES) + ("chaos",)
COLOUR_MASKS = tuple(m for m in range(1, 32) if 1 <= m.bit_count() <= 3)
_COPY_WEIGHTS = {1: (1, 3, 4, 4), 2: (1, 3, 4, 4), 3: (1, 3, 4, 3), 4: (2, 4, 3, 2), 5: (3, 4, 2, 1)}
_LEGEND_COPY_WEIGHTS = (3, 2)


def validate_deck_size(deck_size):
    if isinstance(deck_size, bool) or not isinstance(deck_size, int) or deck_size not in ALLOWED_DECK_SIZES:
        raise ValueError(f"deck_size must be one of {ALLOWED_DECK_SIZES}, got {deck_size!r}")
    return deck_size


def colour_code(mask): return "".join(c for i, c in enumerate(COLOURS) if mask & (1 << i)) or "C"
def bucket_of(mv): return 1 if mv <= 1 else (5 if mv >= 5 else mv)
def is_land(c): return bool(c["types"] & TYPE_LAND)
def is_creature(c): return bool(c["types"] & TYPE_CREATURE)
def is_basic_land(c): return is_land(c) and bool(c["supertypes"] & SUPER_BASIC)
def is_legendary(c): return bool(c["supertypes"] & SUPER_LEGENDARY)
def is_mana_producer(c): return not is_land(c) and c["produced"] != 0 and c["mana_value"] <= 3
def card_copy_limit(c): return None if is_basic_land(c) else (max(1, min(4, c.get("copy_limit"))) if isinstance(c.get("copy_limit"), int) else 4)
def _spell_copy_cap(c): return min(4 if card_copy_limit(c) is None else card_copy_limit(c), 2 if is_legendary(c) else 4)
def format_deck_txt(entries, cards): return "".join(f"{n} {cards[o]['name']}\n" for o, n in entries)
def format_deck_ids_tsv(entries): return "".join(f"{n}\t{o}\tmain\n" for o, n in entries)
def canonical_entries(counts, cards): return [(o, counts[o]) for o in sorted(counts, key=lambda o: (int(is_land(cards[o])), cards[o]["mana_value"], o)) if counts[o] > 0]
def stub_land_count(arch, deck_size): return (ARCHETYPES[arch]["lands_60"] * validate_deck_size(deck_size) + 30) // 60
def creature_floor_for(arch, deck_size, spells): return min((ARCHETYPES[arch]["creatures_60"] * validate_deck_size(deck_size) + 30) // 60, spells)
def curve_targets_for(arch, spells): return dict(zip(BUCKETS, scale_counts(ARCHETYPES[arch]["curve_60"], spells)))


def _parse_mask(val, table, limit=0xFFFF):
    s = (val or "").strip()
    if not s:
        return 0
    try:
        return (int(s, 16) if s.lower().startswith("0x") else int(s, 10)) & limit
    except ValueError:
        mask = 0
        for tok in s.replace(",", " ").replace("|", " ").split():
            if tok.lower() in table:
                mask |= table[tok.lower()]
            elif table is _COLOUR_BITS:
                for ch in tok.upper():
                    mask |= _COLOUR_BITS.get(ch, 0)
        return mask & limit


def parse_facts_lines(lines, source="<memory>"):
    """Parse 28-column xengine facts TSV lines into {oracle_id: dict}."""
    cards, header = {}, None
    for lineno, raw in enumerate(lines, 1):
        line = raw.rstrip("\r\n")
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        cols = line.split("\t")
        if header is None:
            header = [c.strip().lower() for c in cols]
            if "oracle_id" not in header:
                raise ValueError(f"{source}:{lineno}: missing 'oracle_id' column")
            continue
        m = {header[i]: (cols[i].strip() if i < len(cols) else "") for i in range(len(header))}
        oid = m.get("oracle_id", "")
        if not oid or oid in cards:
            raise ValueError(f"{source}:{lineno}: {'empty' if not oid else 'duplicate'} oracle_id {oid}")
        lim = (m.get("copy_limit") or "row").strip().lower()
        cards[oid] = {
            "oracle_id": oid, "name": m.get("name") or oid,
            "faces": pool._parse_int(m.get("faces") or m.get("face_count"), 1),
            "layout": (m.get("layout") or m.get("layout_class") or "normal").lower(),
            "pips": tuple(pool._parse_int(m.get(f"pip_{c.lower()}"), 0) for c in COLOURS),
            "no_cost": bool(pool._parse_int(m.get("no_cost"), 0)),
            "colours": _parse_mask(m.get("colours"), _COLOUR_BITS, WUBRG_MASK),
            "identity": _parse_mask(m.get("identity"), _COLOUR_BITS, WUBRG_MASK),
            "produced": _parse_mask(m.get("produced"), _COLOUR_BITS, WUBRG_MASK),
            "types": _parse_mask(m.get("types"), _TYPE_BITS, 0xFFFF),
            "supertypes": _parse_mask(m.get("supertypes"), _SUPER_BITS, 0xFF),
            "timing": (m.get("timing") or "sorcery").lower(),
            "legality": pool._parse_int(m.get("legality")) if m.get("legality") else None,
            "copy_limit": "row" if lim in ("", "row") else ("any" if lim == "any" else int(lim, 10)),
            **{k: pool._parse_int(m.get(k), 0) for k in ("mana_value", "pip_c", "generic", "snow", "hybrid", "phyrexian", "x", "power", "toughness", "keywords")},
        }
    if header is None:
        raise ValueError(f"{source}: empty facts TSV")
    return cards


def load_weights(path):
    """`oracle_id<TAB>weight` lines (cardledger.py's weights.tsv) as {oracle_id: int >= 1}."""
    out = {}
    for n, ln in enumerate(Path(path).read_text().splitlines(), 1):
        if ln.strip():
            oid, _, w = ln.partition("\t")
            if not w.strip().isdigit() or int(w) < 1:
                raise ValueError(f"{path}:{n}: weight must be an integer >= 1")
            out[oid] = int(w)
    return out


def load_facts_and_pool(facts_path, pool_path=None, weights_path=None):
    """Load facts TSV and optional pool dir/id-list; return (cards, pool_hash, facts_hash).

    With `weights_path` each listed card's spell weight is multiplied by its weight (deal toward what the soak has
    not played), and the weights' bytes enter `facts_hash`, so the same files give the same decks."""
    facts_hash = pool.sha256_bytes(Path(facts_path).read_bytes())
    weights = load_weights(weights_path) if weights_path else {}
    if weights_path:
        facts_hash = pool.sha256_bytes((facts_hash + "\n").encode() + Path(weights_path).read_bytes())
    with pool.open_text(facts_path) as fh:
        all_cards = parse_facts_lines(fh, source=str(facts_path))
    p = Path(pool_path) if pool_path is not None else None
    keep = sorted(pool.load_id_list(p / "ids.txt" if p.is_dir() else p)) if p is not None else sorted(all_cards)
    cards = {oid: {**all_cards[oid], "weight": weights.get(oid, 1)} if weights else all_cards[oid] for oid in keep if oid in all_cards}
    return cards, pool.sha256_bytes("".join(f"{o}\n" for o in keep).encode("utf-8")), facts_hash


def _hash_u64(*parts):
    h = hashlib.sha256()
    for p in parts:
        raw = str(p).encode("utf-8")
        h.update(len(raw).to_bytes(4, "big") + raw)
    return int.from_bytes(h.digest()[:8], "big")


def deck_seed(pool_hash, facts_hash, profile, run_seed, index, deck_size=DEFAULT_DECK_SIZE, version=FUZZ_VERSION):
    """Pure deterministic u64 seed from pool, facts, version, profile, seed, index and size."""
    base = _hash_u64("fuzzdeck", version, pool_hash, facts_hash, profile, validate_deck_size(deck_size))
    return seed.stream(seed.mix(base, int(run_seed)), seed.tag_u64("deck"), int(index))


def weighted_pick(state, items, weights):
    """Exact integer/Fraction weighted pick via SplitMix64 rejection sampling."""
    if not items or len(items) != len(weights):
        raise ValueError("items and weights must be non-empty and same length")
    fracs = [w if isinstance(w, Fraction) else Fraction(w) for w in weights]
    denom = 1
    for f in fracs:
        if f < 0:
            raise ValueError(f"negative weight: {f}")
        denom = math.lcm(denom, f.denominator)
    scaled = [int(f * denom) for f in fracs]
    total = sum(scaled)
    if total <= 0:
        raise ValueError("total weight must be positive")
    pick, acc = seed.below(state, total), 0
    for item, w in zip(items, scaled):
        acc += w
        if pick < acc:
            return item
    return items[-1]


def scale_counts(weights, total):
    """Exact Hamilton (largest-remainder) integer allocation of `total` across `weights`."""
    wsum = sum(weights)
    if total < 0 or wsum <= 0:
        raise ValueError("invalid total or weights for scale_counts")
    quotas = [Fraction(w * total, wsum) for w in weights]
    floors = [q.numerator // q.denominator for q in quotas]
    for i in sorted(range(len(weights)), key=lambda i: (quotas[i] - floors[i], -i), reverse=True)[:total - sum(floors)]:
        floors[i] += 1
    return floors


def choose_archetype(dseed, profile):
    if profile not in PROFILES:
        raise ValueError(f"unknown profile {profile!r}; expected one of {', '.join(PROFILES)}")
    return profile if profile != "mixed" else weighted_pick(
        seed.child(dseed, seed.tag_u64("arch")), ARCHETYPE_NAMES, [ARCHETYPES[a]["mix"] for a in ARCHETYPE_NAMES])


def _basic_by_colour(cards):
    found = {}
    for oid in sorted(cards):
        c = cards[oid]
        bits = (c["produced"] or c["identity"]) if is_basic_land(c) else 0
        if bits.bit_count() == 1:
            idx, cur = bits.bit_length() - 1, found.get(bits.bit_length() - 1)
            if cur is None or (bool(c["supertypes"] & SUPER_SNOW), oid) < (bool(cur["supertypes"] & SUPER_SNOW), cur["oracle_id"]):
                found[idx] = c
    return found


def choose_colours(dseed, archetype, cards, spell_count, creature_floor, colour_uses=None):
    """Pick 1..3 colours weighted by pool depth, fixing and prior colour-set usage."""
    basics, uses = _basic_by_colour(cards), colour_uses or {}
    spells = [cards[o] for o in sorted(cards) if not is_land(cards[o])]
    nonbasics = [cards[o] for o in sorted(cards) if is_land(cards[o]) and not is_basic_land(cards[o])]
    k_weights, candidates, weights = ARCHETYPES[archetype]["k_weights"], [], []
    for mask in COLOUR_MASKS:
        bits = [i for i in range(5) if mask & (1 << i)]
        if any(i not in basics for i in bits):
            continue
        elig = [c for c in spells if (c["identity"] & ~mask) == 0]
        if sum(_spell_copy_cap(c) for c in elig) < spell_count or sum(_spell_copy_cap(c) for c in elig if is_creature(c)) < creature_floor:
            continue
        min_c = min(sum(1 for c in elig if c["identity"] & (1 << i)) for i in bits)
        if min_c == 0:
            continue
        k = len(bits)
        fixers = sum(1 for c in nonbasics if (c["identity"] & ~mask) == 0 and (c["produced"] & ~mask) == 0 and (c["produced"] & mask).bit_count() >= 2)
        fixers += sum(1 for c in elig if is_mana_producer(c) and (c["produced"] & mask).bit_count() >= 2)
        fix_mult = Fraction(1, 1) if k == 1 else (Fraction(2 + min(fixers, 12), 6) if k == 2 else Fraction(1 + min(fixers, 16), 8))
        candidates.append(mask)
        weights.append(Fraction(k_weights[k - 1] * (len(elig) + 4 * min_c)) * fix_mult * Fraction(1, 1 + 2 * uses.get(mask, 0)))
    if not candidates:
        raise ValueError("pool cannot support any 1..3-colour deck meeting size and creature floor")
    return weighted_pick(seed.child(dseed, seed.tag_u64("colour")), candidates, weights)


def _spell_weight(c, archetype, colours, colour_present, card_uses):
    mv, cr = c["mana_value"], is_creature(c)
    if archetype == "aggro":
        base = (6 if mv <= 3 else 3) + (2 if c["power"] >= mv else 0) if cr else (4 if mv <= 2 else 1)
    elif archetype == "midrange":
        base = 4 if cr else 3
    elif archetype == "control":
        base = 6 if (c["types"] & TYPE_INSTANT or c["timing"] == "instant") else ((3 if (c["toughness"] > c["power"] or mv >= 4) else 2) if cr else 4)
    else:
        base = 8 if is_mana_producer(c) else ((7 if cr else 6) if mv >= 5 else 3)
    cid, missing = c["identity"], colours & ~colour_present
    cfit = Fraction(6, 1) if (missing and (cid & missing)) else (Fraction(3, 2) if cid else Fraction(1, 1))
    return Fraction(base) * cfit * Fraction(c.get("weight", 1), 1 + card_uses.get(c["oracle_id"], 0))


def _choose_copies(copy_seed, step, c, rem):
    hi = min(_spell_copy_cap(c), rem)
    if hi <= 1:
        return hi
    w = _LEGEND_COPY_WEIGHTS[:hi] if is_legendary(c) else _COPY_WEIGHTS[bucket_of(c["mana_value"])][:hi]
    return weighted_pick(seed.stream(copy_seed, seed.tag_u64("copy"), step), range(1, hi + 1), w)


def fill_spells(dseed, archetype, colours, cards, curve_targets, creature_floor, card_uses=None, splash=None, splash_limit=None):
    """Fill spell slots by curve bucket with freshness, archetype weights, legend cap, splash rules and creature floor."""
    uses, spell_seed, copy_seed = card_uses or {}, seed.child(dseed, seed.tag_u64("spells")), seed.child(dseed, seed.tag_u64("copies"))
    elig = [cards[o] for o in sorted(cards) if not is_land(cards[o]) and (cards[o]["identity"] & ~colours) == 0
            and manabase.is_splash_legal_spell(cards[o], splash)]
    by_b = {b: [c for c in elig if bucket_of(c["mana_value"]) == b] for b in BUCKETS}
    cr_cap = {b: min(curve_targets[b], sum(_spell_copy_cap(c) for c in by_b[b] if is_creature(c))) for b in BUCKETS}
    raw_cr = scale_counts([curve_targets[b] for b in BUCKETS], creature_floor) if creature_floor else [0] * 5
    ctarget = {b: min(raw_cr[i], cr_cap[b]) for i, b in enumerate(BUCKETS)}
    left_cr = creature_floor - sum(ctarget.values())
    for b in BUCKETS:
        add = min(max(0, left_cr), cr_cap[b] - ctarget[b])
        ctarget[b], left_cr = ctarget[b] + add, left_cr - add
    chosen, filled, colour_present, step, splash_cnt = {}, {b: 0 for b in BUCKETS}, 0, 0, 0

    def is_sp(c): return splash is not None and bool(c["identity"] & (1 << splash))
    def sp_rem(): return None if (splash is None or splash_limit is None) else max(0, splash_limit - splash_cnt)

    def add_card(c, n):
        nonlocal colour_present, splash_cnt
        chosen[c["oracle_id"]], filled[bucket_of(c["mana_value"])] = chosen.get(c["oracle_id"], 0) + n, filled[bucket_of(c["mana_value"])] + n
        colour_present |= c["identity"] & colours
        splash_cnt += n if is_sp(c) else 0

    def fill_bucket(b, rem, cr_only):
        nonlocal step
        while rem > 0:
            srem = sp_rem()
            avail = [c for c in by_b[b] if c["oracle_id"] not in chosen and (not cr_only or is_creature(c)) and (srem is None or srem > 0 or not is_sp(c))]
            if not avail:
                break
            pick = weighted_pick(seed.stream(spell_seed, seed.tag_u64("pick"), step), avail,
                                 [_spell_weight(c, archetype, colours, colour_present, uses) for c in avail])
            n = _choose_copies(copy_seed, step, pick, min(rem, srem) if (srem is not None and is_sp(pick)) else rem)
            add_card(pick, n)
            rem, step = rem - n, step + 1
        for c in by_b[b]:
            cur, srem = chosen.get(c["oracle_id"], 0), sp_rem()
            lim = min(_spell_copy_cap(c) - cur, srem) if (srem is not None and is_sp(c)) else _spell_copy_cap(c) - cur
            take = min(rem, lim) if (cur > 0 and (not cr_only or is_creature(c))) else 0
            if take > 0:
                add_card(c, take)
                rem -= take
        return rem

    for b in BUCKETS:
        if ctarget[b] > 0:
            fill_bucket(b, ctarget[b], True)
    for b in BUCKETS:
        if curve_targets[b] > filled[b]:
            fill_bucket(b, curve_targets[b] - filled[b], False)
    total = sum(curve_targets.values())
    for surplus in (2, total):
        short = total - sum(filled.values())
        for b in BUCKETS:
            want = min(short, (curve_targets[b] + surplus) - filled[b])
            if short > 0 and want > 0:
                short -= want - fill_bucket(b, want, False)
    need = creature_floor - sum(n for o, n in chosen.items() if is_creature(cards[o]))
    for b in BUCKETS:
        for oid in [o for o in sorted(chosen) if bucket_of(cards[o]["mana_value"]) == b and not is_creature(cards[o])]:
            for c in by_b[b]:
                if need <= 0 or not is_creature(c) or oid not in chosen:
                    break
                take = min(need, chosen[oid], _spell_copy_cap(c) - chosen.get(c["oracle_id"], 0))
                if take > 0:
                    chosen[oid] -= take
                    if chosen[oid] == 0:
                        del chosen[oid]
                    chosen[c["oracle_id"]] = chosen.get(c["oracle_id"], 0) + take
                    need -= take
    return chosen


def check_deck_legality(entries, cards, colours, deck_size, creature_floor, curve_targets=None):
    """Verify size, copy limits (basics excepted), identity within colours, creature floor and curve."""
    errs = [] if deck_size in ALLOWED_DECK_SIZES else [f"size: disallowed deck_size {deck_size}"]
    seen, total, creatures, curve = set(), 0, 0, {b: 0 for b in BUCKETS}
    for oid, n in entries:
        if oid in seen:
            errs.append(f"duplicate: {oid}")
        seen.add(oid)
        c = cards.get(oid)
        if not isinstance(n, int) or n <= 0 or c is None:
            errs.append(f"invalid: {oid} count={n}")
            continue
        total += n
        lim = card_copy_limit(c)
        if lim is not None and n > lim:
            errs.append(f"copy_limit: {oid} has {n} > {lim}")
        if c["identity"] & ~colours:
            errs.append(f"identity: {oid} outside {colour_code(colours)}")
        if is_land(c) and c["produced"] and (c["produced"] & ~colours):
            errs.append(f"land_produced: {oid} outside {colour_code(colours)}")
        if not is_land(c):
            curve[bucket_of(c["mana_value"])] += n
            creatures += n if is_creature(c) else 0
    if total != deck_size:
        errs.append(f"size: got {total}, expected {deck_size}")
    if creatures < creature_floor:
        errs.append(f"creature_floor: got {creatures}, need >= {creature_floor}")
    if curve_targets is not None:
        errs += [f"curve[{b}]: got {curve[b]}, target {curve_targets[b]}" for b in BUCKETS if abs(curve[b] - curve_targets[b]) > 2]
    return errs


def record_deck_usage(deck, colour_uses, card_uses):
    colour_uses[deck["colours"]] = colour_uses.get(deck["colours"], 0) + 1
    for oid, _ in deck["entries"]:
        card_uses[oid] = card_uses.get(oid, 0) + 1


def _generate_chaos_deck(dseed, cards, index, deck_size, card_uses=None, stats=None):
    uses, land_count = card_uses or {}, stub_land_count("midrange", deck_size)
    sp_s, cp_s, ln_s = (seed.child(dseed, seed.tag_u64(t)) for t in ("cspells", "ccopies", "clands"))
    all_sp = [cards[o] for o in sorted(cards) if not is_land(cards[o])]
    all_ln = [cards[o] for o in sorted(cards) if is_land(cards[o])]
    if sum(_spell_copy_cap(c) for c in all_sp) < deck_size - land_count or not all_ln:
        raise ValueError("pool cannot support chaos deck of requested size")
    spells, lands, rem, step = {}, {}, deck_size - land_count, 0
    while rem > 0:
        avail = [c for c in all_sp if spells.get(c["oracle_id"], 0) < _spell_copy_cap(c)]
        pick = weighted_pick(seed.stream(sp_s, seed.tag_u64("pick"), step), avail, [Fraction(1, 1 + uses.get(c["oracle_id"], 0)) for c in avail])
        n = _choose_copies(cp_s, step, pick, min(rem, _spell_copy_cap(pick) - spells.get(pick["oracle_id"], 0)))
        spells[pick["oracle_id"]], rem, step = spells.get(pick["oracle_id"], 0) + n, rem - n, step + 1
    for lstep in range(land_count):
        avail = [c for c in all_ln if card_copy_limit(c) is None or lands.get(c["oracle_id"], 0) < _spell_copy_cap(c)]
        pick = weighted_pick(seed.stream(ln_s, seed.tag_u64("lpick"), lstep), avail, [Fraction(1, 1 + uses.get(c["oracle_id"], 0)) for c in avail])
        lands[pick["oracle_id"]] = lands.get(pick["oracle_id"], 0) + 1
    est = manabase.estimate_deck(spells, lands, cards, deck_size)
    if stats is not None:
        stats["attempts"], stats["emitted"], stats["degenerate"] = stats["attempts"] + 1, stats["emitted"] + 1, stats["degenerate"] + int(est["degenerate"])
    return _finish_deck(index, "chaos", WUBRG_MASK, spells, lands, cards, deck_size, 0, None, est, 0, False, 0)


def _finish_deck(index, arch, colours, spells, lands, cards, deck_size, c_floor, c_targets, est, swaps, demoted, rej_att):
    entries = canonical_entries({**spells, **{o: spells.get(o, 0) + n for o, n in lands.items()}}, cards)
    errs = check_deck_legality(entries, cards, colours, deck_size, c_floor, c_targets)
    if errs:
        raise ValueError(f"generated deck failed legality: {'; '.join(errs)}")
    curve = {b: sum(n for o, n in entries if not is_land(cards[o]) and bucket_of(cards[o]["mana_value"]) == b) for b in BUCKETS}
    txt_b, ids_b = format_deck_txt(entries, cards).encode("utf-8"), format_deck_ids_tsv(entries).encode("utf-8")
    return {"index": index, "archetype": arch, "colours": colours, "colour_code": colour_code(colours), "deck_size": deck_size,
            "land_count": sum(lands.values()), "spell_count": sum(spells.values()), "creature_floor": c_floor,
            "creature_count": sum(n for o, n in entries if not is_land(cards[o]) and is_creature(cards[o])),
            "curve": curve, "curve_targets": c_targets, "entries": entries, "swaps": swaps, "splash_demoted": demoted,
            "rejected_attempts": rej_att, "txt_bytes": txt_b, "ids_bytes": ids_b, "txt_sha256": pool.sha256_bytes(txt_b),
            "ids_sha256": pool.sha256_bytes(ids_b), **{k: est[k] for k in ("sources", "needs", "screw_est", "land_screw", "colour_screw", "degenerate")}}


def generate_deck(cards, pool_hash, facts_hash, profile="mixed", run_seed=1, index=0,
                  deck_size=DEFAULT_DECK_SIZE, colour_uses=None, card_uses=None, manabase_fn=None, stats=None):
    """Generate one deterministic legal deck with mana base, source check, repair and static estimators."""
    dseed = deck_seed(pool_hash, facts_hash, profile, run_seed, index, deck_size=validate_deck_size(deck_size))
    if profile == "chaos":
        return _generate_chaos_deck(dseed, cards, index, deck_size, card_uses=card_uses, stats=stats)
    slim = manabase.splash_cap(deck_size)
    for attempt in range(manabase.MAX_DECK_ATTEMPTS):
        aseed = dseed if attempt == 0 else seed.stream(dseed, seed.tag_u64("retry"), attempt)
        arch = choose_archetype(aseed, profile)
        est_l = stub_land_count(arch, deck_size)
        c_targets, c_floor = curve_targets_for(arch, deck_size - est_l), creature_floor_for(arch, deck_size, deck_size - est_l)
        colours = choose_colours(aseed, arch, cards, deck_size - est_l, c_floor, colour_uses=colour_uses)
        splash = manabase.choose_splash(aseed, colours, cards)
        spells = fill_spells(aseed, arch, colours, cards, c_targets, c_floor, card_uses=card_uses, splash=splash, splash_limit=slim)
        max_sp = sum(_spell_copy_cap(c) for c in cards.values()
                     if not is_land(c) and (c["identity"] & ~colours) == 0 and manabase.is_splash_legal_spell(c, splash))
        lc = max(manabase.compute_land_count(spells, cards, arch, deck_size), deck_size - max_sp)
        if lc != est_l:
            c_targets, c_floor = curve_targets_for(arch, deck_size - lc), creature_floor_for(arch, deck_size, deck_size - lc)
            spells = fill_spells(aseed, arch, colours, cards, c_targets, c_floor, card_uses=card_uses, splash=splash, splash_limit=slim)
        if manabase_fn is not None:
            lands = manabase_fn(colours, deck_size - sum(spells.values()), spells, cards)
            return _finish_deck(index, arch, colours, spells, lands, cards, deck_size, c_floor, c_targets,
                                manabase.estimate_deck(spells, lands, cards, deck_size), 0, False, attempt)
        ok, res = manabase.repair_deck(aseed, arch, colours, spells, cards, deck_size, c_targets, c_floor,
                                       card_uses=card_uses, stats=stats, splash=splash)
        if ok:
            return _finish_deck(index, arch, res["colours"], res["spells"], res["lands"], cards, deck_size,
                                c_floor, c_targets, res["estimates"], res["swaps"], res["splash_demoted"], attempt)
    raise ValueError(f"deck index={index} profile={profile} rejected after {manabase.MAX_DECK_ATTEMPTS} attempts")


MAX_JUDGE_ROUNDS, HAND_SIZE, HAND_LANDS, SCREEN_SPAN = 6, 7, (2, 5), 64


def hand_lands(entries, cards, game_seed, seat):
    """Lands in a seven-card hand drawn from the deck by a seeded shuffle (a stand-in: it is not either engine's shuffle)."""
    cs = [is_land(cards[o]) for o, n in entries for _ in range(n)]
    st = seed.seat_seed(game_seed, seat)
    for i in range(len(cs) - 1, len(cs) - 1 - HAND_SIZE, -1):
        st = seed.splitmix64(st)
        j = seed.below(st, i + 1)
        cs[i], cs[j] = cs[j], cs[i]
    return sum(cs[-HAND_SIZE:])


def screen_seeds(decks, cards, first, count):
    """The first `count` seeds from `first` up whose opening hands hold between 2 and 5 lands for both seats."""
    got, s = [], first
    while len(got) < count and s < first + SCREEN_SPAN * count:
        if all(HAND_LANDS[0] <= hand_lands(d["entries"], cards, s, k) <= HAND_LANDS[1] for k, d in enumerate(decks)):
            got.append(s)
        s += 1
    if len(got) < count:
        raise ValueError(f"hand screen found {len(got)} of {count} seeds from {first}")
    return got


def write_corpus(cards, pool_hash, facts_hash, out_dir, pairs=4, run_seed=1, profile="mixed",
                 deck_size=DEFAULT_DECK_SIZE, partner="sister", games_per_pair=8, screen_hands=False, rounds=None):
    """Write corpus: decks/pXX/{a,b}-<COL>.{txt,ids.tsv}, decks.tsv, corpus.toml and CORPUS.json.

    Each pair lists its `seeds`: pair i plays i*G+1 ..= i*G+G (lockstep.py's rule), or with `screen_hands`
    the first G seeds from there whose opening hands pass `screen_seeds`. `rounds` maps a pair id to the
    judge round that regenerated it (0 when absent): that round is part of the deck index, so a pair
    judged out is dealt different decks.
    """
    rounds = rounds or {}
    if validate_deck_size(deck_size) and pairs < 1:
        raise ValueError(f"pairs must be >= 1, got {pairs}")
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    name, family, width = f"fuzz-{partner}-{pool_hash[:8]}-{profile}-s{run_seed}", f"fuzz-{partner}", max(2, len(str(pairs - 1)))
    c_uses, u_uses, decks_meta, tsv_rows, stats = {}, {}, [], [], manabase.new_stats()
    toml = [f'name = "{name}"', f'family = "{family}"', "seats = 2", f"games_per_pair = {int(games_per_pair)}",
            "policies = [" + ", ".join(f'"{p}"' for p in POLICIES) + "]", f"fuzz_version = {FUZZ_VERSION}",
            f'profile = "{profile}"', f"seed = {int(run_seed)}", f"deck_size = {deck_size}",
            f'pool_hash = "{pool_hash}"', f'facts_hash = "{facts_hash}"', ""]
    for p in range(pairs):
        pid, pdir = f"p{p:0{width}d}", out / "decks" / f"p{p:0{width}d}"
        pdir.mkdir(parents=True, exist_ok=True)
        pair_kv, pair_decks = [], []
        for seat_idx, prefix in enumerate(("a", "b")):
            deck = generate_deck(cards, pool_hash, facts_hash, profile=profile, run_seed=run_seed,
                                 index=2 * p + seat_idx + 4096 * rounds.get(pid, 0), deck_size=deck_size, colour_uses=c_uses,
                                 card_uses=u_uses, stats=stats)
            record_deck_usage(deck, c_uses, u_uses)
            stem = f"{prefix}-{deck['colour_code']}"
            (pdir / f"{stem}.txt").write_bytes(deck["txt_bytes"])
            (pdir / f"{stem}.ids.tsv").write_bytes(deck["ids_bytes"])
            pair_decks.append(deck)
            pair_kv.append(f'"{stem}.txt" = "{deck["txt_sha256"]}"')
            tsv_rows.append({**deck, "pair": pid, "seat": seat_idx, "profile": profile, "colours": deck["colour_code"]})
            decks_meta.append({"pair": pid, "seat": seat_idx, "index": deck["index"], "filename": f"{stem}.txt",
                               "archetype": deck["archetype"], "colours": deck["colour_code"], "deck_size": deck["deck_size"],
                               "land_count": deck["land_count"], "spell_count": deck["spell_count"], "creature_count": deck["creature_count"],
                               "sources": list(deck["sources"]), "needs": list(deck["needs"]),
                               "screw_est": manabase.format_fraction_4dp(deck["screw_est"]),
                               "swaps": deck["swaps"], "splash_demoted": deck["splash_demoted"],
                               "rejected_attempts": deck["rejected_attempts"],
                               "curve": {str(k): v for k, v in deck["curve"].items()},
                               "curve_targets": ({str(k): v for k, v in deck["curve_targets"].items()} if deck["curve_targets"] else None),
                               "txt_sha256": deck["txt_sha256"], "ids_sha256": deck["ids_sha256"]})
        first = p * games_per_pair + 1
        seeds = screen_seeds(pair_decks, cards, first, games_per_pair) if screen_hands else list(range(first, first + games_per_pair))
        toml += ["[[pair]]", f'id = "{pid}"', f"decks = {{ {', '.join(pair_kv)} }}", f"seeds = [{', '.join(map(str, seeds))}]", ""]
    (out / "corpus.toml").write_text("\n".join(toml), encoding="utf-8")
    (out / "decks.tsv").write_text(manabase.format_decks_tsv(tsv_rows), encoding="utf-8")
    dshare = manabase.degenerate_share(stats)
    meta = {"schema": CORPUS_SCHEMA, "name": name, "family": family, "fuzz_version": FUZZ_VERSION, "profile": profile,
            "seed": int(run_seed), "deck_size": deck_size, "screen_hands": bool(screen_hands),
            "judge_rounds": {k: v for k, v in sorted(rounds.items()) if v}, "pool_hash": pool_hash, "facts_hash": facts_hash, "pairs": pairs,
            "stats": {**stats, "degenerate_share": manabase.format_fraction_4dp(dshare)}, "decks": decks_meta}
    (out / "CORPUS.json").write_text(json.dumps(meta, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return meta


def run_judge(cmd, out_dir):
    """Pairs one engine's deck check refuses: `cmd` plus the corpus directory, one pair id per stdout line."""
    r = subprocess.run([*cmd, str(out_dir)], capture_output=True, text=True, check=True)
    return {ln.strip() for ln in r.stdout.splitlines() if ln.strip()}


def judge_loop(write, judges, out_dir, max_rounds=MAX_JUDGE_ROUNDS):
    """Write the corpus, ask every judge, regenerate the pairs refused, and ask again: at most `max_rounds` rounds.

    `write(rounds)` writes the corpus and returns its meta; a judge is `judge(out_dir)` returning refused pair
    ids. Raises ValueError naming the pairs still refused after the last round.
    """
    rounds, refused = {}, set()
    for rnd in range(max_rounds):
        meta = write(dict(rounds))
        refused = set().union(*(j(out_dir) for j in judges)) if judges else set()
        if not refused:
            return meta
        known = {d["pair"] for d in meta["decks"]}
        if refused - known:
            raise ValueError(f"judge named pairs not in the corpus: {sorted(refused - known)}")
        for pid in refused:
            rounds[pid] = rounds.get(pid, 0) + 1
    raise ValueError(f"{len(refused)} pairs still refused after {max_rounds} rounds: {sorted(refused)}")


SYNTH_HEADER = ("oracle_id\tname\tfaces\tlayout\tmana_value\tpip_w\tpip_u\tpip_b\tpip_r\tpip_g\tpip_c\tgeneric\tsnow\thybrid\t"
                "phyrexian\tx\tno_cost\tcolours\tidentity\tproduced\ttypes\tsupertypes\tpower\ttoughness\tkeywords\ttiming\tlegality\tcopy_limit")


def synthetic_pool():
    """Build deterministic invented-card synthetic pool (no real card names)."""
    rows, n = [SYNTH_HEADER], 1

    def add(name, mv, pips, gen, col, cid, prod, ty, sup, pw, tg, timing="sorcery", lim="row", nc=0):
        nonlocal n
        rows.append("\t".join(map(str, (f"00000000-0000-0000-0000-{n:012d}", name, 1, "normal", mv, *pips, 0, gen, 0, 0, 0, 0, nc, col, cid, prod, ty, sup, pw, tg, 0, timing, "0x0005", lim))))
        n += 1

    for i, c in enumerate(COLOURS):
        add(f"Synth {c} Basic", 0, (0, 0, 0, 0, 0), 0, 0, 0, 1 << i, TYPE_LAND, SUPER_BASIC, 0, 0, nc=1)
    for i in range(5):
        for j in range(i + 1, 5):
            add(f"Synth {COLOURS[i]}{COLOURS[j]} Dual", 0, (0, 0, 0, 0, 0), 0, 0, 0, (1 << i) | (1 << j), TYPE_LAND, 0, 0, 0, nc=1)
    for i, c in enumerate(COLOURS):
        bit = 1 << i
        for mv in (1, 2, 3, 4, 5, 6):
            p = tuple((2 if mv >= 4 else 1) if k == i else 0 for k in range(5))
            gen = max(0, mv - sum(p))
            add(f"Synth {c}{mv} Unit A", mv, p, gen, bit, bit, bit if (c == "G" and mv <= 2) else 0, TYPE_CREATURE, 0, mv + 1, mv)
            add(f"Synth {c}{mv} Unit B", mv, p, gen, bit, bit, 0, TYPE_CREATURE, SUPER_LEGENDARY if mv in (3, 5) else 0, mv, mv + 1)
            add(f"Synth {c}{mv} Bolt", mv, p, gen, bit, bit, 0, TYPE_INSTANT, 0, 0, 0, timing="instant")
            add(f"Synth {c}{mv} Rite", mv, p, gen, bit, bit, 0, TYPE_SORCERY if mv % 2 else TYPE_ENCHANTMENT, 0, 0, 0)
    for i in range(5):
        for j in range(i + 1, 5):
            mask, p = (1 << i) | (1 << j), tuple(1 if k in (i, j) else 0 for k in range(5))
            add(f"Synth {COLOURS[i]}{COLOURS[j]} Pair Unit", 3, p, 1, mask, mask, 0, TYPE_CREATURE, 0, 3, 3)
            add(f"Synth {COLOURS[i]}{COLOURS[j]} Pair Charm", 2, p, 0, mask, mask, 0, TYPE_INSTANT, 0, 0, 0, timing="instant")
    for mv in (1, 2, 3, 4, 5):
        add(f"Synth Gear {mv}", mv, (0, 0, 0, 0, 0), mv, 0, 0, WUBRG_MASK if mv == 2 else 0,
            TYPE_ARTIFACT | (TYPE_CREATURE if mv % 2 else 0), 0, mv if mv % 2 else 0, mv if mv % 2 else 0)
    tsv_text = "\n".join(rows) + "\n"
    cards = parse_facts_lines(rows, source="<synthetic>")
    return tsv_text, cards, pool.sha256_bytes("".join(f"{o}\n" for o in sorted(cards)).encode("utf-8")), pool.sha256_bytes(tsv_text.encode("utf-8"))


SELF_CHECK_CASES = (("mixed", 1, 60, 0), ("mixed", 1, 60, 1), ("aggro", 2, 60, 0), ("control", 3, 60, 0),
                    ("mixed", 1, 40, 0), ("mixed", 1, 40, 1), ("midrange", 2, 40, 0), ("ramp", 3, 40, 0),
                    ("chaos", 1, 60, 0), ("chaos", 1, 40, 0))
GOLDEN_VERSION = 2
GOLDEN_POOL_HASH = "667c1540a3b2c9fdcf5c44e5bd019bdc0af25d5aeea6884b6bf4ef6cfa661d20"
GOLDEN_FACTS_HASH = "77980e7fb17b34055ed77bb131d4de20039f3a6a724c71ca0ace7c0cefa5401a"
GOLDEN_SELF_CHECK = (
    ("mixed", 1, 60, 0, "ramp", "WR", "1aa67fceabe8041455f6f92336f116a9036f578b80c332592845418f086c72f2", "03ba3cb0dfde7309d87d882f176a3bbbdb519492f0b7fd2bfe43ce14dc144c41"),
    ("mixed", 1, 60, 1, "ramp", "WG", "5f1cf0fc5952fd4454ed34bfee9510686a1b0f85110ceb9eb94c512dac910354", "3ba14c6132816afb4e8b47ad17a40eadbeff6b3f7a0a05e23e7f454ff9d99809"),
    ("aggro", 2, 60, 0, "aggro", "WB", "fd06d7de3ac32a7a5de38c29e5141f8ca96a31f9dd7ce8f030a13b4c11135dc7", "0b289534b2570803c1b14122f76da8c4cb71e76080aab701c88b11730842e6df"),
    ("control", 3, 60, 0, "control", "WU", "d52cb6a930f932d7191900b3e3ffd555a21f6fe6aec66e34e5e6620b1c14babe", "cf7e2cd0717eff9e0c039657f059c9ec5d75097a0e3930aceb7ca517c5c69dad"),
    ("mixed", 1, 40, 0, "control", "WG", "d032b277985f88ec9ec906e86b7573ca90d6f67134c20faedc402221fde0fa5e", "bab20bdcf6690128c26f5ced2b9ddbf8476fd1873f6e9af663ee8cdd189234f3"),
    ("mixed", 1, 40, 1, "aggro", "RG", "8197f1a8dea0bc70850776412deb1403451afe04a9e669512dce0fa6bdabc009", "eeaf4da19e22ac99a9013c2fa8fba3eee4e93e9de5a4eab168f8e296a177f030"),
    ("midrange", 2, 40, 0, "midrange", "WB", "475a52abc2815a62bfe927ba4ce3900756aba5268ae9a1bd1ae1ac38c2fd4b5a", "0be7ad4185249886a41bb649ea9727ff8e1d05f7c115d2d106f69d40830cb0d6"),
    ("ramp", 3, 40, 0, "ramp", "BR", "e1331b3dbd1db182d05825e756562b172b68ad9e2774e6b6cf4ad6d87d650fb4", "757e46813a4d5b34d3573d5620bd538127e42a47565e9350fd88a6f2dd7c1afa"),
    ("chaos", 1, 60, 0, "chaos", "WUBRG", "0b09a40beaa9f8870830fd08c9e3a9af8c3b43c7d2b562ea4dafed5b003d0398", "b963837bae18cec6a200651a31cfdef1dd27304d6a97e306fa08119842d024d4"),
    ("chaos", 1, 40, 0, "chaos", "WUBRG", "134f11fa25cf8653bc4bb222419c7bb61ffe2facc378f8fb01dec1fc0ca51238", "11729bf0198d6f18cdf6d08a483e4715f5d01b3846900a25b6dbe012155442c2"),
)


def self_check_digests():
    _, cards, ph, fh = synthetic_pool()
    return {"fuzz_version": FUZZ_VERSION, "pool_hash": ph, "facts_hash": fh, "decks": [
        [p, s, sz, i, d["archetype"], d["colour_code"], d["txt_sha256"], d["ids_sha256"]]
        for p, s, sz, i in SELF_CHECK_CASES
        for d in (generate_deck(cards, ph, fh, profile=p, run_seed=s, index=i, deck_size=sz),)]}


def run_self_check(run_subprocess=True):
    d1, d2 = self_check_digests(), self_check_digests()
    if d1 != d2:
        raise ValueError("in-process determinism failure")
    if GOLDEN_VERSION != FUZZ_VERSION or d1["pool_hash"] != GOLDEN_POOL_HASH or d1["facts_hash"] != GOLDEN_FACTS_HASH:
        raise ValueError("synthetic pool or FUZZ_VERSION disagrees with GOLDEN pins")
    if [tuple(r) for r in d1["decks"]] != list(GOLDEN_SELF_CHECK):
        raise ValueError("self-check digests disagree with GOLDEN_SELF_CHECK")
    if run_subprocess:
        env = {**{k: v for k, v in os.environ.items() if k != "PYTHONHASHSEED"}, "PYTHONHASHSEED": "424242"}
        proc = subprocess.run([sys.executable, "-I", str(Path(__file__).resolve()), "self-check", "--no-subprocess", "--dump-digests"],
                              env=env, capture_output=True, text=True, check=True)
        if json.loads(proc.stdout) != d1:
            raise ValueError("subprocess PYTHONHASHSEED=424242 produced different digests")
    return d1


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    cp = sub.add_parser("corpus", help="generate skeleton corpus (.txt, .ids.tsv, corpus.toml, CORPUS.json)")
    for f, kw in (("--facts", {"required": True}), ("--pool", {}), ("--out", {"required": True}),
                  ("--pairs", {"type": int, "default": 4}), ("--seed", {"type": int, "default": 1}),
                  ("--profile", {"choices": PROFILES, "default": "mixed"}), ("--deck-size", {"type": int, "default": DEFAULT_DECK_SIZE}),
                  ("--weights", {}), ("--partner", {"default": "sister"}), ("--judge", {"action": "append", "default": []}), ("--games-per-pair", {"type": int, "default": 8})):
        cp.add_argument(f, **kw)
    cp.add_argument("--screen-hands", action="store_true")
    sc = sub.add_parser("self-check", help="verify golden digests and determinism across PYTHONHASHSEED")
    for f in ("--no-subprocess", "--dump-digests"):
        sc.add_argument(f, action="store_true")
    a = ap.parse_args(argv)
    try:
        if a.cmd == "corpus":
            validate_deck_size(a.deck_size)
            cards, ph, fh = load_facts_and_pool(a.facts, a.pool, a.weights)
            write = lambda rounds: write_corpus(cards, ph, fh, a.out, pairs=a.pairs, run_seed=a.seed, profile=a.profile,
                                                deck_size=a.deck_size, partner=a.partner, games_per_pair=a.games_per_pair,
                                                screen_hands=a.screen_hands, rounds=rounds)
            meta = judge_loop(write, [lambda d, c=c: run_judge(c.split(), d) for c in a.judge], a.out)
            print(f"fuzzdeck corpus: {meta['name']} ({meta['pairs']} pairs, deck_size={meta['deck_size']}, hash={ph[:8]})")
        elif a.dump_digests:
            print(json.dumps(self_check_digests(), sort_keys=True))
        else:
            d = run_self_check(run_subprocess=not a.no_subprocess)
            print(f"fuzzdeck self-check: OK (version={d['fuzz_version']}, decks={len(d['decks'])}, sizes=60,40, "
                  f"{'hashseed-verified' if not a.no_subprocess else 'in-process'})")
    except (OSError, ValueError, json.JSONDecodeError, subprocess.CalledProcessError) as err:
        print(f"fuzzdeck {a.cmd}: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
