#!/usr/bin/env python3
"""Mana base, exact hypergeometric coloured-source check, splash rules, repair and estimators.

Design: tools/xengine/README.md ("Fuzzed corpora"), epic #3685 / F4 #3691.
Uses exact integer and Fraction arithmetic only (no floats, no stdlib random).
"""
import math, sys
from fractions import Fraction
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import seed  # noqa: E402

SOURCE_THRESHOLD, SCREW_DEGENERATE_THRESHOLD = Fraction(4, 5), Fraction(1, 4)
MAX_UTILITY_LANDS, MAX_REPAIR_SWAPS, MAX_DECK_ATTEMPTS, SPLASH_MIN_MV = 2, 12, 16, 3
TYPE_CREATURE, TYPE_LAND, SUPER_BASIC, SUPER_LEGENDARY, SUPER_SNOW = 1 << 3, 1 << 8, 1, 2, 8
BUCKETS, LAND_BIAS, _REQ_CACHE = (1, 2, 3, 4, 5), {"aggro": -2, "midrange": 0, "control": 2, "ramp": 1, "chaos": 0}, {}
DECKS_TSV_HEADER = ("pair\tseat\tindex\tprofile\tarchetype\tcolours\tdeck_size\tland_count\t"
                    "src_w\tsrc_u\tsrc_b\tsrc_r\tsrc_g\tneed_w\tneed_u\tneed_b\tneed_r\tneed_g\t"
                    "screw_est\tland_screw\tcolour_screw\tswaps\tsplash_demoted\trejected_attempts")

def _is_land(c): return bool(c["types"] & TYPE_LAND)
def _is_creature(c): return bool(c["types"] & TYPE_CREATURE)
def _is_basic(c): return _is_land(c) and bool(c["supertypes"] & SUPER_BASIC)
def _is_mana_producer(c): return not _is_land(c) and c["produced"] != 0 and c["mana_value"] <= 3
def _bucket_of(mv): return 1 if mv <= 1 else (5 if mv >= 5 else mv)
def _land_produced(c): return c["produced"] or (c["identity"] if _is_basic(c) else 0)
def _round_half_up(f): return (f.numerator * 2 + f.denominator) // (2 * f.denominator)
def _spell_turn(c): return max(1, c["mana_value"]) + 1 if c["mana_value"] > 0 else 1
def _pure_hybrid(c): return max(0, c.get("hybrid", 0) - c.get("phyrexian", 0))
def _hybrid_options(c): return [i for i in range(5) if (c["colours"] or c["identity"]) & (1 << i)]
def splash_cap(deck_size=60): return (8 * deck_size + 30) // 60
def new_stats(): return {"attempts": 0, "emitted": 0, "swaps": 0, "splash_demotions": 0, "rejected": 0, "degenerate": 0}
def degenerate_share(st): return Fraction(0, 1) if st["attempts"] <= 0 else Fraction(st["rejected"] + st["degenerate"], st["attempts"])
def _copy_cap(c): return None if _is_basic(c) else min(max(1, min(4, c["copy_limit"])) if isinstance(c.get("copy_limit"), int) else 4, 2 if (c["supertypes"] & SUPER_LEGENDARY) else 4)
def is_splash_legal_spell(c, sp): return sp is None or not (c["pips"][sp] >= 2 or (c["pips"][sp] == 1 and c["mana_value"] < SPLASH_MIN_MV))
def count_sources(lands, cards): return tuple(sum(n for o, n in lands.items() if n > 0 and (_land_produced(cards[o]) & (1 << i))) for i in range(5))
def source_table(deck_size=60, max_pips=4, max_turn=8, threshold=SOURCE_THRESHOLD): return {(p, t): required_sources(p, t, deck_size, threshold) for p in range(1, max_pips + 1) for t in range(1, max_turn + 1)}
def _deck_curve(spells, cards): return {b: sum(n for o, n in spells.items() if n > 0 and _bucket_of(cards[o]["mana_value"]) == b) for b in BUCKETS}

def format_fraction_4dp(frac):
    """Format an exact Fraction to 4 decimal places using integer arithmetic only."""
    f = frac if isinstance(frac, Fraction) else Fraction(frac)
    bp = _round_half_up(abs(f) * 10000)
    return f"{'-' if f < 0 else ''}{bp // 10000}.{bp % 10000:04d}"

def _weighted_pick(state, items, weights):
    fracs = [w if isinstance(w, Fraction) else Fraction(w) for w in weights]
    denom = math.lcm(*(f.denominator for f in fracs))
    scaled = [int(f * denom) for f in fracs]
    pick, acc = seed.below(state, sum(scaled)), 0
    for item, w in zip(items, scaled):
        acc += w
        if pick < acc:
            return item
    return items[-1]

def hypergeom_at_most(deck_size, sources, draws, count):
    """Exact P(X <= count) drawing `draws` cards without replacement from `deck_size`."""
    if count < 0:
        return Fraction(0, 1)
    if count >= draws or sources <= count:
        return Fraction(1, 1)
    lo, hi = max(0, draws - (deck_size - sources)), min(count, sources, draws)
    return Fraction(sum(math.comb(sources, i) * math.comb(deck_size - sources, draws - i) for i in range(lo, hi + 1)), math.comb(deck_size, draws))

def hypergeom_at_least(deck_size, sources, draws, pips):
    """Exact P(X >= pips) drawing `draws` cards without replacement from `deck_size`."""
    if pips <= 0:
        return Fraction(1, 1)
    return Fraction(0, 1) if (sources < pips or draws < pips) else Fraction(1, 1) - hypergeom_at_most(deck_size, sources, draws, pips - 1)

def required_sources(pips, turn, deck_size=60, threshold=SOURCE_THRESHOLD):
    """Smallest source count S with P(X >= pips in 6 + turn draws) >= threshold."""
    if pips <= 0:
        return 0
    key = (deck_size, pips, turn, threshold)
    if key not in _REQ_CACHE:
        draws = min(deck_size, 6 + max(1, turn))
        _REQ_CACHE[key] = next((s for s in range(pips, deck_size + 1) if hypergeom_at_least(deck_size, s, draws, pips) >= threshold), deck_size)
    return _REQ_CACHE[key]

def compute_land_count(spells, cards, archetype, deck_size=60):
    """Land count L from average mana value, archetype bias and cheap producers, scaled to deck_size."""
    total = sum(spells.values())
    avg_mv = Fraction(sum(n * cards[o]["mana_value"] for o, n in spells.items()), total) if total > 0 else Fraction(3, 1)
    cheap = sum(n for o, n in spells.items() if _is_mana_producer(cards[o]))
    raw = (Fraction(19) + Fraction(2) * avg_mv + Fraction(LAND_BIAS.get(archetype, 0))) * Fraction(deck_size, 60) - Fraction(min(cheap, 8), 4)
    return max((20 * deck_size + 40) // 60, min((28 * deck_size + 30) // 60, _round_half_up(raw)))

def spell_need(card, sources, deck_size=60):
    """Per-colour source need for one spell; hybrid met if either colour met, Phyrexian as zero."""
    turn, h = _spell_turn(card), _pure_hybrid(card)
    req = [required_sources(card["pips"][i], turn, deck_size) for i in range(5)]
    opts = _hybrid_options(card) if h > 0 else ()
    if len(opts) >= 2:
        h_req = {i: required_sources(card["pips"][i] + h, turn, deck_size) for i in opts}
        met = [i for i in opts if sources[i] >= h_req[i]]
        pick = max(met, key=lambda i: (sources[i] - h_req[i], -i)) if met else min(opts, key=lambda i: (h_req[i] - sources[i], h_req[i], i))
        req[pick] = max(req[pick], h_req[pick])
    return tuple(req)

def compute_needs(spells, cards, sources=(0, 0, 0, 0, 0), deck_size=60):
    """Aggregate per-colour source requirements across all spells in the deck."""
    need = [0, 0, 0, 0, 0]
    for oid, n in spells.items():
        if n > 0:
            sn = spell_need(cards[oid], sources, deck_size)
            for i in range(5):
                need[i] = max(need[i], sn[i])
    return tuple(need)

def needs_met(spells, cards, lands, deck_size=60):
    """True iff every colour meets need(c) <= sources(c)."""
    src = count_sources(lands, cards)
    return all(compute_needs(spells, cards, src, deck_size)[i] <= src[i] for i in range(5))

def _basics_by_colour(cards):
    found = {}
    for oid in sorted(cards):
        c, bits = cards[oid], _land_produced(cards[oid]) if _is_basic(cards[oid]) else 0
        if bits.bit_count() == 1:
            idx, cur = bits.bit_length() - 1, found.get(bits.bit_length() - 1)
            if cur is None or (bool(c["supertypes"] & SUPER_SNOW), oid) < (bool(cur["supertypes"] & SUPER_SNOW), cur["oracle_id"]):
                found[idx] = c
    return found

def build_manabase(dseed, colours, land_count, spells, cards, deck_size=60, card_uses=None):
    """Select fixing lands first, at most 2 utility lands (never off-identity), then basics by deficit."""
    uses, basics, bits = card_uses or {}, _basics_by_colour(cards), [i for i in range(5) if colours & (1 << i)]
    if not bits or any(i not in basics for i in bits):
        raise ValueError(f"pool lacks basic lands for colours mask {colours:#x}")
    lands, sources, rem = {}, [0, 0, 0, 0, 0], land_count

    def add_land(c, n):
        nonlocal rem
        lands[c["oracle_id"]], prod, rem = lands.get(c["oracle_id"], 0) + n, _land_produced(c), rem - n
        for i in range(5):
            sources[i] += n if (prod & (1 << i)) else 0

    nonbasics = [cards[o] for o in sorted(cards) if _is_land(cards[o]) and not _is_basic(cards[o])
                 and (cards[o]["identity"] & ~colours) == 0 and (cards[o]["produced"] & ~colours) == 0]
    fixers = [c for c in nonbasics if (c["produced"] & colours).bit_count() >= 2]
    utilities = [c for c in nonbasics if (c["produced"] & colours).bit_count() < 2]

    if len(bits) >= 2 and fixers and rem > 0:
        fb, fseed, step = min(max(0, land_count - len(bits)), (land_count * 2) // 3), seed.child(dseed, seed.tag_u64("fixland")), 0
        while fb > 0 and rem > 0:
            avail = [c for c in fixers if lands.get(c["oracle_id"], 0) < _copy_cap(c)]
            if not avail:
                break
            nd = compute_needs(spells, cards, tuple(sources), deck_size)
            defs = [max(0, nd[i] - sources[i]) for i in range(5)]
            cand = [c for c in avail if any(defs[i] > 0 for i in bits if c["produced"] & (1 << i))] or avail
            w = [Fraction(1 + 2 * sum(defs[i] for i in bits if c["produced"] & (1 << i))
                          + 4 * sum(1 for i in bits if defs[i] > 0 and (c["produced"] & (1 << i)))
                          + (c["produced"] & colours).bit_count()) * Fraction(1, 1 + uses.get(c["oracle_id"], 0)) for c in cand]
            pick = _weighted_pick(seed.stream(fseed, seed.tag_u64("fpick"), step), cand, w)
            take = min(_copy_cap(pick) - lands.get(pick["oracle_id"], 0), fb, rem)
            add_land(pick, take)
            fb, step = fb - take, step + 1

    if utilities and rem > 0:
        useed = seed.child(dseed, seed.tag_u64("utilland"))
        for u in range(MAX_UTILITY_LANDS):
            if rem <= 0:
                break
            nd = compute_needs(spells, cards, tuple(sources), deck_size)
            defs = [max(0, nd[i] - sources[i]) for i in range(5)]
            spare = rem - sum(defs[i] for i in bits)
            cand = [c for c in utilities if lands.get(c["oracle_id"], 0) < _copy_cap(c) and (spare > 0 or any(defs[i] > 0 for i in bits if c["produced"] & (1 << i)))]
            if not cand:
                break
            w = [Fraction(2 if any(defs[i] > 0 for i in bits if c["produced"] & (1 << i)) else 1) * Fraction(1, 1 + uses.get(c["oracle_id"], 0)) for c in cand]
            add_land(_weighted_pick(seed.stream(useed, seed.tag_u64("upick"), u), cand, w), 1)

    pw = [sum(n * cards[o]["pips"][i] for o, n in spells.items()) + sum(n for o, n in spells.items() if cards[o]["identity"] & (1 << i)) for i in range(5)]
    if sum(pw[i] for i in bits) == 0:
        pw = [1 if i in bits else 0 for i in range(5)]
    tot_pw = sum(pw[i] for i in bits)
    while rem > 0:
        nd = compute_needs(spells, cards, tuple(sources), deck_size)
        defs, s_tot = {i: nd[i] - sources[i] for i in bits}, max(1, sum(sources[i] for i in bits))
        best = max(bits, key=(lambda i: (defs[i], pw[i], -i)) if any(d > 0 for d in defs.values())
                   else (lambda i: (Fraction(pw[i], tot_pw) - Fraction(sources[i], s_tot), defs[i], pw[i], -i)))
        add_land(basics[best], 1)
    return lands

def choose_splash(dseed, colours, cards):
    """For a 3-colour deck, deterministically designate one splash colour; None for 1..2 colours."""
    bits = [i for i in range(5) if colours & (1 << i)]
    if len(bits) < 3:
        return None
    w = [Fraction(1, 1 + sum(1 for c in cards.values() if not _is_land(c) and (c["identity"] & ~colours) == 0 and c["pips"][i] > 0)) for i in bits]
    return _weighted_pick(seed.child(dseed, seed.tag_u64("splash")), bits, w)

def identify_splash(colours, spells, cards):
    """Identify the splash colour index (0..4) of a 3-colour deck, or None for 1..2 colours."""
    bits = [i for i in range(5) if colours & (1 << i)]
    return None if len(bits) < 3 else min(bits, key=lambda i: (
        sum(n for o, n in spells.items() if cards[o]["identity"] & (1 << i)),
        sum(n * cards[o]["pips"][i] for o, n in spells.items()), -i))

def splash_violations(spells, cards, colours, splash, deck_size=60):
    """Return sorted list of spell oracle_ids violating strict splash rules."""
    if splash is None or not (colours & (1 << splash)):
        return []
    bad = [o for o in sorted(spells) if spells[o] > 0 and not is_splash_legal_spell(cards[o], splash)]
    if sum(n for o, n in spells.items() if n > 0 and (cards[o]["pips"][splash] > 0 or (cards[o]["identity"] & (1 << splash)))) > splash_cap(deck_size):
        bad.extend(sorted((o for o in spells if spells[o] > 0 and o not in bad and (cards[o]["identity"] & (1 << splash))), key=lambda o: (cards[o]["mana_value"], o)))
    return bad

def _pick_offender(spells, cards, sources, needs, splash_bad, splash, deck_size):
    if splash_bad:
        return min(splash_bad, key=lambda o: (-cards[o]["pips"][splash], cards[o]["mana_value"], o)), splash
    deficits = [(needs[i] - sources[i], int(i == splash), -i, i) for i in range(5) if needs[i] > sources[i]]
    if not deficits:
        return None, None
    bad_c = max(deficits)[3]
    culprits = [o for o, n in spells.items() if n > 0 and spell_need(cards[o], sources, deck_size)[bad_c] > sources[bad_c]]
    return (None, bad_c) if not culprits else (max(culprits, key=lambda o: (
        spell_need(cards[o], sources, deck_size)[bad_c], cards[o]["pips"][bad_c], -cards[o]["mana_value"], o)), bad_c)

def _swap_spell(spells, cards, oid, bad_c, colours, splash, sources, needs, c_targets, c_floor, deck_size):
    off, cnt = cards[oid], spells[oid]
    b0, off_req, cv = _bucket_of(off["mana_value"]), spell_need(off, sources, deck_size)[bad_c], _deck_curve(spells, cards)
    need_cr = max(0, c_floor - (sum(n for o, n in spells.items() if _is_creature(cards[o])) - (cnt if _is_creature(off) else 0)))
    ok_b = [b0] + [b for b in BUCKETS if b != b0 and cv[b0] - cnt >= c_targets[b0] - 2 and cv[b] + cnt <= c_targets[b] + 2]

    def valid(c):
        if _bucket_of(c["mana_value"]) not in ok_b or (splash is not None and bad_c == splash and (c["identity"] & (1 << splash))):
            return False
        sn = spell_need(c, sources, deck_size)
        return (sn[bad_c] < off_req or (splash is not None and bad_c == splash)) and all(sn[i] <= max(sources[i], needs[i]) for i in range(5))

    def score(c):
        sn = spell_need(c, sources, deck_size)
        return (int(_bucket_of(c["mana_value"]) != b0), sum(max(0, sn[i] - sources[i]) for i in range(5)), sn[bad_c],
                c["pips"][bad_c], int(splash is not None and bool(c["identity"] & (1 << splash))), spells.get(c["oracle_id"], 0), c["oracle_id"])

    pool_c = sorted((cards[o] for o in sorted(cards) if o != oid and not _is_land(cards[o])
                     and (cards[o]["identity"] & ~colours) == 0 and is_splash_legal_spell(cards[o], splash) and valid(cards[o])), key=score)
    plan, rem, cr_need = [], cnt, need_cr
    for pass_cr in (True, False):
        for c in pool_c:
            if rem <= 0 or (pass_cr and (cr_need <= 0 or not _is_creature(c))):
                continue
            cap = _copy_cap(c) - spells.get(c["oracle_id"], 0) - sum(k for x, k in plan if x == c["oracle_id"])
            take = min(rem, cap, cr_need) if pass_cr else min(rem, cap)
            if take > 0:
                plan.append((c["oracle_id"], take))
                rem, cr_need = rem - take, max(0, cr_need - (take if _is_creature(c) else 0))
    if rem > 0 or cr_need > 0:
        return False
    del spells[oid]
    for roid, k in plan:
        spells[roid] = spells.get(roid, 0) + k
    return True

def _refill_demoted(spells, cards, new_colours, c_targets, c_floor, target_spells):
    removed = {b: 0 for b in BUCKETS}
    for o in [o for o in list(spells) if cards[o]["identity"] & ~new_colours]:
        removed[_bucket_of(cards[o]["mana_value"])] += spells.pop(o)
    elig = sorted((cards[o] for o in sorted(cards) if not _is_land(cards[o]) and (cards[o]["identity"] & ~new_colours) == 0),
                  key=lambda c: (max(c["pips"]), sum(c["pips"]), c["oracle_id"]))
    cv, creatures = _deck_curve(spells, cards), sum(n for o, n in spells.items() if _is_creature(cards[o]))

    def fill_b(b, want, cr_only):
        nonlocal creatures
        for c in elig:
            if want <= 0 or _bucket_of(c["mana_value"]) != b or (cr_only and not _is_creature(c)):
                continue
            take = min(want, _copy_cap(c) - spells.get(c["oracle_id"], 0))
            if take > 0:
                spells[c["oracle_id"]] = spells.get(c["oracle_id"], 0) + take
                cv[b], creatures, want = cv[b] + take, creatures + (take if _is_creature(c) else 0), want - take
        return want

    for b in BUCKETS:
        rem = fill_b(b, removed[b], True) if (removed[b] > 0 and creatures < c_floor) else removed[b]
        if rem > 0:
            fill_b(b, rem, False)
    short = target_spells - sum(spells.values())
    for surplus in (2, target_spells):
        for b in BUCKETS:
            want = min(short, max(0, (c_targets[b] + surplus) - cv[b]))
            if short > 0 and want > 0:
                short -= want - fill_b(b, want, False)
    return sum(spells.values()) == target_spells and creatures >= c_floor and all(abs(cv[b] - c_targets[b]) <= 2 for b in BUCKETS)

def repair_deck(dseed, archetype, colours, spells, cards, deck_size, c_targets, c_floor, card_uses=None, stats=None, splash=None):
    """Build mana base and repair: up to 12 swaps, then splash demotion, then reject with counter."""
    st = stats if stats is not None else new_stats()
    st["attempts"] += 1
    cur_spells, cur_colours = dict(spells), colours
    target_spells, land_count = sum(cur_spells.values()), deck_size - sum(cur_spells.values())
    cur_splash = splash if splash is not None else identify_splash(cur_colours, cur_spells, cards)
    lands, swaps, demoted = build_manabase(dseed, cur_colours, land_count, cur_spells, cards, deck_size, card_uses=card_uses), 0, False

    def run_swaps(budget):
        nonlocal lands, swaps
        while swaps < budget:
            src = count_sources(lands, cards)
            nd, sbad = compute_needs(cur_spells, cards, src, deck_size), splash_violations(cur_spells, cards, cur_colours, cur_splash, deck_size)
            if not sbad and all(nd[i] <= src[i] for i in range(5)):
                return True
            oid, bad_c = _pick_offender(cur_spells, cards, src, nd, sbad, cur_splash, deck_size)
            if oid is None or not _swap_spell(cur_spells, cards, oid, bad_c, cur_colours, cur_splash, src, nd, c_targets, c_floor, deck_size):
                break
            swaps += 1
            lands = build_manabase(dseed, cur_colours, land_count, cur_spells, cards, deck_size, card_uses=card_uses)
        src = count_sources(lands, cards)
        return not splash_violations(cur_spells, cards, cur_colours, cur_splash, deck_size) and all(compute_needs(cur_spells, cards, src, deck_size)[i] <= src[i] for i in range(5))

    ok = run_swaps(MAX_REPAIR_SWAPS)
    if not ok and cur_splash is not None and cur_colours.bit_count() >= 3:
        new_colours = cur_colours & ~(1 << cur_splash)
        if _refill_demoted(cur_spells, cards, new_colours, c_targets, c_floor, target_spells):
            cur_colours, cur_splash, demoted = new_colours, None, True
            lands = build_manabase(dseed, cur_colours, land_count, cur_spells, cards, deck_size, card_uses=card_uses)
            ok = run_swaps(MAX_REPAIR_SWAPS)

    st["swaps"], st["splash_demotions"] = st["swaps"] + swaps, st["splash_demotions"] + int(demoted)
    if not ok:
        st["rejected"] += 1
        return False, {"colours": cur_colours, "spells": cur_spells, "lands": lands, "swaps": swaps, "splash_demoted": demoted, "rejected": True}
    est = estimate_deck(cur_spells, lands, cards, deck_size)
    st["emitted"], st["degenerate"] = st["emitted"] + 1, st["degenerate"] + int(est["degenerate"])
    return True, {"colours": cur_colours, "spells": cur_spells, "lands": lands, "swaps": swaps, "splash_demoted": demoted, "rejected": False, "estimates": est}

def worst_colour_screw(spells, cards, sources, deck_size=60):
    """Worst-case per-spell exact probability of missing coloured pips by turn = mv + 1."""
    worst = Fraction(0, 1)
    for oid, n in spells.items():
        if n <= 0:
            continue
        c, draws = cards[oid], min(deck_size, 6 + _spell_turn(cards[oid]))
        for i in range(5):
            if c["pips"][i] > 0:
                worst = max(worst, Fraction(1, 1) - hypergeom_at_least(deck_size, sources[i], draws, c["pips"][i]))
        h = _pure_hybrid(c)
        opts = _hybrid_options(c) if h > 0 else ()
        if len(opts) >= 2:
            worst = max(worst, min(Fraction(1, 1) - hypergeom_at_least(deck_size, sources[i], draws, c["pips"][i] + h) for i in opts))
    return worst

def estimate_deck(spells, lands, cards, deck_size=60):
    """Compute exact Fraction static estimators: sources, needs, land count and screw estimates."""
    sources, land_count = count_sources(lands, cards), sum(lands.values())
    needs, land_screw = compute_needs(spells, cards, sources, deck_size), hypergeom_at_most(deck_size, land_count, min(7, deck_size), 1)
    colour_screw = worst_colour_screw(spells, cards, sources, deck_size)
    screw_est = max(land_screw, colour_screw)
    return {"sources": sources, "needs": needs, "land_count": land_count, "land_screw": land_screw, "colour_screw": colour_screw,
            "screw_est": screw_est, "degenerate": any(needs[i] > sources[i] for i in range(5)) or screw_est > SCREW_DEGENERATE_THRESHOLD}

def format_decks_tsv(rows):
    """Serialise per-deck static estimator rows (no card names) into TSV text."""
    return "\n".join([DECKS_TSV_HEADER] + ["\t".join(map(str, (
        r["pair"], r["seat"], r["index"], r["profile"], r["archetype"], r["colours"], r["deck_size"], r["land_count"],
        *r["sources"], *r["needs"], format_fraction_4dp(r["screw_est"]), format_fraction_4dp(r["land_screw"]),
        format_fraction_4dp(r["colour_screw"]), r["swaps"], int(bool(r["splash_demoted"])), r["rejected_attempts"],
    ))) for r in rows]) + "\n"
