#!/usr/bin/env python3
"""Deterministic, colour-aware fuzzed deck generator core.

    python3 -I tools/xengine/fuzz/fuzzdeck.py corpus --facts FACTS.tsv --out DIR \\
        [--pool POOL_OR_IDS] [--pairs N] [--seed S] [--profile mixed|aggro|midrange|control|ramp] \\
        [--deck-size 60|40] [--partner NAME] [--games-per-pair G]
    python3 -I tools/xengine/fuzz/fuzzdeck.py self-check [--no-subprocess] [--dump-digests]

Design: tools/xengine/README.md ("Fuzzed corpora"), epic #3685 / F3 #3690.
Uses tools/xengine/fuzz/{seed,pool}.py; no stdlib random and no floats decide a choice.
"""
import argparse, hashlib, json, math, os, subprocess, sys
from fractions import Fraction
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import pool  # noqa: E402
import seed  # noqa: E402

FUZZ_VERSION, CORPUS_SCHEMA = 1, "fuzz/corpus/1"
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
ARCHETYPE_NAMES, PROFILES = tuple(ARCHETYPES), ("mixed",) + tuple(ARCHETYPES)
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


def load_facts_and_pool(facts_path, pool_path=None):
    """Load facts TSV and optional pool dir/id-list; return (cards, pool_hash, facts_hash)."""
    facts_hash = pool.sha256_bytes(Path(facts_path).read_bytes())
    with pool.open_text(facts_path) as fh:
        all_cards = parse_facts_lines(fh, source=str(facts_path))
    p = Path(pool_path) if pool_path is not None else None
    keep = sorted(pool.load_id_list(p / "ids.txt" if p.is_dir() else p)) if p is not None else sorted(all_cards)
    cards = {oid: all_cards[oid] for oid in keep if oid in all_cards}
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
    return Fraction(base) * cfit * Fraction(1, 1 + card_uses.get(c["oracle_id"], 0))


def _choose_copies(copy_seed, step, c, rem):
    hi = min(_spell_copy_cap(c), rem)
    if hi <= 1:
        return hi
    w = _LEGEND_COPY_WEIGHTS[:hi] if is_legendary(c) else _COPY_WEIGHTS[bucket_of(c["mana_value"])][:hi]
    return weighted_pick(seed.stream(copy_seed, seed.tag_u64("copy"), step), range(1, hi + 1), w)


def fill_spells(dseed, archetype, colours, cards, curve_targets, creature_floor, card_uses=None):
    """Fill spell slots by curve bucket with freshness, archetype weights, legend cap and creature floor."""
    uses = card_uses or {}
    spell_seed, copy_seed = seed.child(dseed, seed.tag_u64("spells")), seed.child(dseed, seed.tag_u64("copies"))
    elig = [cards[o] for o in sorted(cards) if not is_land(cards[o]) and (cards[o]["identity"] & ~colours) == 0]
    by_b = {b: [c for c in elig if bucket_of(c["mana_value"]) == b] for b in BUCKETS}
    cr_cap = {b: min(curve_targets[b], sum(_spell_copy_cap(c) for c in by_b[b] if is_creature(c))) for b in BUCKETS}
    raw_cr = scale_counts([curve_targets[b] for b in BUCKETS], creature_floor) if creature_floor else [0] * 5
    ctarget = {b: min(raw_cr[i], cr_cap[b]) for i, b in enumerate(BUCKETS)}
    left_cr = creature_floor - sum(ctarget.values())
    for b in BUCKETS:
        add = min(max(0, left_cr), cr_cap[b] - ctarget[b])
        ctarget[b], left_cr = ctarget[b] + add, left_cr - add
    chosen, filled, colour_present, step = {}, {b: 0 for b in BUCKETS}, 0, 0

    def add_card(c, n):
        nonlocal colour_present
        chosen[c["oracle_id"]] = chosen.get(c["oracle_id"], 0) + n
        filled[bucket_of(c["mana_value"])] += n
        colour_present |= c["identity"] & colours

    def fill_bucket(b, rem, cr_only):
        nonlocal step
        while rem > 0:
            avail = [c for c in by_b[b] if c["oracle_id"] not in chosen and (not cr_only or is_creature(c))]
            if not avail:
                break
            pick = weighted_pick(seed.stream(spell_seed, seed.tag_u64("pick"), step), avail,
                                 [_spell_weight(c, archetype, colours, colour_present, uses) for c in avail])
            n = _choose_copies(copy_seed, step, pick, rem)
            add_card(pick, n)
            rem, step = rem - n, step + 1
        for c in by_b[b]:
            cur = chosen.get(c["oracle_id"], 0)
            take = min(rem, _spell_copy_cap(c) - cur) if (cur > 0 and (not cr_only or is_creature(c))) else 0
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


def build_stub_manabase(colours, land_count, spells, cards):
    """Stub mana base (F3): pool basics split proportionally to spell coloured pips (F4 replaces this)."""
    basics, bits = _basic_by_colour(cards), [i for i in range(5) if colours & (1 << i)]
    if not bits or any(i not in basics for i in bits):
        raise ValueError(f"pool lacks basic lands for colours {colour_code(colours)}")
    pips = [max(1, sum(n * cards[o]["pips"][i] for o, n in spells.items())
                or sum(n for o, n in spells.items() if cards[o]["identity"] & (1 << i))) for i in bits]
    counts = scale_counts(pips, land_count)
    if land_count >= len(bits):
        for j, cnt in enumerate(counts):
            if cnt == 0:
                hi = max(range(len(counts)), key=lambda k: (counts[k], -k))
                counts[hi], counts[j] = counts[hi] - 1, 1
    return {basics[i]["oracle_id"]: n for i, n in zip(bits, counts) if n > 0}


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


def generate_deck(cards, pool_hash, facts_hash, profile="mixed", run_seed=1, index=0,
                  deck_size=DEFAULT_DECK_SIZE, colour_uses=None, card_uses=None, manabase_fn=None):
    """Generate one deterministic legal deck and its canonical serialisations."""
    dseed = deck_seed(pool_hash, facts_hash, profile, run_seed, index, deck_size=validate_deck_size(deck_size))
    arch = choose_archetype(dseed, profile)
    land_count = stub_land_count(arch, deck_size)
    spell_count = deck_size - land_count
    c_targets, c_floor = curve_targets_for(arch, spell_count), creature_floor_for(arch, deck_size, spell_count)
    colours = choose_colours(dseed, arch, cards, spell_count, c_floor, colour_uses=colour_uses)
    spells = fill_spells(dseed, arch, colours, cards, c_targets, c_floor, card_uses=card_uses)
    lands = (manabase_fn or build_stub_manabase)(colours, land_count, spells, cards)
    merged = {**spells, **{o: spells.get(o, 0) + n for o, n in lands.items()}}
    entries = canonical_entries(merged, cards)
    errs = check_deck_legality(entries, cards, colours, deck_size, c_floor, c_targets)
    if errs:
        raise ValueError(f"generated deck failed legality: {'; '.join(errs)}")
    curve = {b: sum(n for o, n in entries if not is_land(cards[o]) and bucket_of(cards[o]["mana_value"]) == b) for b in BUCKETS}
    txt_b, ids_b = format_deck_txt(entries, cards).encode("utf-8"), format_deck_ids_tsv(entries).encode("utf-8")
    return {"index": index, "archetype": arch, "colours": colours, "colour_code": colour_code(colours), "deck_size": deck_size,
            "land_count": sum(lands.values()), "spell_count": sum(spells.values()),
            "creature_count": sum(n for o, n in entries if not is_land(cards[o]) and is_creature(cards[o])),
            "creature_floor": c_floor, "curve": curve, "curve_targets": c_targets, "entries": entries,
            "txt_bytes": txt_b, "ids_bytes": ids_b, "txt_sha256": pool.sha256_bytes(txt_b), "ids_sha256": pool.sha256_bytes(ids_b)}


def write_corpus(cards, pool_hash, facts_hash, out_dir, pairs=4, run_seed=1, profile="mixed",
                 deck_size=DEFAULT_DECK_SIZE, partner="sister", games_per_pair=8):
    """Write skeleton corpus: decks/pXX/{a,b}-<COL>.{txt,ids.tsv}, corpus.toml and CORPUS.json."""
    if validate_deck_size(deck_size) and pairs < 1:
        raise ValueError(f"pairs must be >= 1, got {pairs}")
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    name, family, width = f"fuzz-{partner}-{pool_hash[:8]}-{profile}-s{run_seed}", f"fuzz-{partner}", max(2, len(str(pairs - 1)))
    c_uses, u_uses, decks_meta = {}, {}, []
    toml = [f'name = "{name}"', f'family = "{family}"', "seats = 2", f"games_per_pair = {int(games_per_pair)}",
            "policies = [" + ", ".join(f'"{p}"' for p in POLICIES) + "]", f"fuzz_version = {FUZZ_VERSION}",
            f'profile = "{profile}"', f"seed = {int(run_seed)}", f"deck_size = {deck_size}",
            f'pool_hash = "{pool_hash}"', f'facts_hash = "{facts_hash}"', ""]
    for p in range(pairs):
        pid, pdir = f"p{p:0{width}d}", out / "decks" / f"p{p:0{width}d}"
        pdir.mkdir(parents=True, exist_ok=True)
        pair_kv = []
        for seat_idx, prefix in enumerate(("a", "b")):
            deck = generate_deck(cards, pool_hash, facts_hash, profile=profile, run_seed=run_seed,
                                 index=2 * p + seat_idx, deck_size=deck_size, colour_uses=c_uses, card_uses=u_uses)
            record_deck_usage(deck, c_uses, u_uses)
            stem = f"{prefix}-{deck['colour_code']}"
            (pdir / f"{stem}.txt").write_bytes(deck["txt_bytes"])
            (pdir / f"{stem}.ids.tsv").write_bytes(deck["ids_bytes"])
            pair_kv.append(f'"{stem}.txt" = "{deck["txt_sha256"]}"')
            decks_meta.append({"pair": pid, "seat": seat_idx, "index": deck["index"], "filename": f"{stem}.txt",
                               "archetype": deck["archetype"], "colours": deck["colour_code"], "deck_size": deck["deck_size"],
                               "land_count": deck["land_count"], "spell_count": deck["spell_count"], "creature_count": deck["creature_count"],
                               "curve": {str(k): v for k, v in deck["curve"].items()},
                               "curve_targets": {str(k): v for k, v in deck["curve_targets"].items()},
                               "txt_sha256": deck["txt_sha256"], "ids_sha256": deck["ids_sha256"]})
        toml += ["[[pair]]", f'id = "{pid}"', f"decks = {{ {', '.join(pair_kv)} }}", ""]
    (out / "corpus.toml").write_text("\n".join(toml), encoding="utf-8")
    meta = {"schema": CORPUS_SCHEMA, "name": name, "family": family, "fuzz_version": FUZZ_VERSION, "profile": profile,
            "seed": int(run_seed), "deck_size": deck_size, "pool_hash": pool_hash, "facts_hash": facts_hash, "pairs": pairs, "decks": decks_meta}
    (out / "CORPUS.json").write_text(json.dumps(meta, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return meta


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
                    ("mixed", 1, 40, 0), ("mixed", 1, 40, 1), ("midrange", 2, 40, 0), ("ramp", 3, 40, 0))
GOLDEN_VERSION = 1
GOLDEN_POOL_HASH = "667c1540a3b2c9fdcf5c44e5bd019bdc0af25d5aeea6884b6bf4ef6cfa661d20"
GOLDEN_FACTS_HASH = "77980e7fb17b34055ed77bb131d4de20039f3a6a724c71ca0ace7c0cefa5401a"
GOLDEN_SELF_CHECK = (
    ("mixed", 1, 60, 0, "control", "WRG", "c0c454a696378cb2132bf806695ac77a7f2384b80f50ebdc8f8cf69ae0e8e3f7", "ba5a6a2b4bb39e16a60d64246d567ecddf25ae5a050b30d1574a8265d2ab2178"),
    ("mixed", 1, 60, 1, "control", "WR", "b2c1f93a029a8a8c6884b68d855f7365e5aa04323506984cd5a8c237286ba0f9", "785669a5a3d10ddffc4d9a2fbfdaae6719d24065904d13d27ab9b8953f33cc12"),
    ("aggro", 2, 60, 0, "aggro", "WUG", "a4d56aaf2e62544382becec049fc07a960d21a1c91899ef09983979f63581b49", "936a938575fa9b5e9807bca96d8e3d9ae727d0ec2b2e0aa723ac95b01e65269b"),
    ("control", 3, 60, 0, "control", "WRG", "7c72d511e45e44da29e8a1e4fc620417e292570c5e450dc3d546f933ab9ce419", "0ba934eee6a09a56810de45082d7c059df522a6b26dca08a9eaecfe494d0d9d0"),
    ("mixed", 1, 40, 0, "midrange", "UBR", "c1e8be23f2e32bce8be7a603b5e46bddf6ce09c3910e7901a47ce11226290d5d", "7f32640fb3263f2023bcfa7b3217ca8d805ccd45dcd3c8103e82843f1b243a10"),
    ("mixed", 1, 40, 1, "control", "WB", "4f6b51265f6909b2c04a9588130397f6cdd304a624b3536b2a2986f04e30bc63", "fad3475f56ec0d5913a1fbb30fee3ea04dd605e436d1b3562e967bf1913a8a40"),
    ("midrange", 2, 40, 0, "midrange", "WBG", "7c31609463ccef35be2bf88c6a1820f39279b36e96f0eff94bffba96636218d0", "369e36a0ce0f7e8204e06445fcce5690213fb8b23071cef61ac0f4043fd9b0df"),
    ("ramp", 3, 40, 0, "ramp", "U", "81ce95bffda93c7a388c3c8581641ca5be5a4ab0f65b5ab560974e79105a9cb1", "8b85a7ab726e7c898671d4091001d5b8fc6c1db0862254fed1371ef8c88c0946"),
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
                  ("--partner", {"default": "sister"}), ("--games-per-pair", {"type": int, "default": 8})):
        cp.add_argument(f, **kw)
    sc = sub.add_parser("self-check", help="verify golden digests and determinism across PYTHONHASHSEED")
    for f in ("--no-subprocess", "--dump-digests"):
        sc.add_argument(f, action="store_true")
    a = ap.parse_args(argv)
    try:
        if a.cmd == "corpus":
            validate_deck_size(a.deck_size)
            cards, ph, fh = load_facts_and_pool(a.facts, a.pool)
            meta = write_corpus(cards, ph, fh, a.out, pairs=a.pairs, run_seed=a.seed, profile=a.profile,
                                deck_size=a.deck_size, partner=a.partner, games_per_pair=a.games_per_pair)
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
