//! Tests of the coupled sources of a supply (CR 605.1a, 601.2g, 605.3a).

use super::*;

const U: u8 = 1;
const C: u8 = 5;

const fn key(ty: u8) -> u16 {
    mana::key(0, ty, mana::GENERIC)
}

/// `n` units of type `ty` in the first cells, and a coupled source that
/// pays `{U}` to add `{C}{C}{C}`.
fn board(units: &[(u8, u8)]) -> Supply {
    let mut s = Supply::of([0; mana::CELLS]);
    for &(ty, n) in units {
        super::super::merge(&mut s.cells, mana::word(key(ty), n));
    }
    let mut cost: Pips = [0; 8];
    cost[usize::from(U)] = 1;
    assert!(s.coupled.push(cost, mana::word(key(C), 3)));
    s
}

fn pips(u: u8, generic: u8) -> Pips {
    let mut p: Pips = [0; 8];
    p[usize::from(U)] = u;
    p[gx_prog::spell::GENERIC] = generic;
    p
}

/// CR 106.6, 605.3a: a source of two alternatives, `{C}` or one restricted
/// unit, pays the `{1}` of a source that converts it.
#[test]
fn a_multi_source_pays_a_filters_cost_with_its_plain_unit() {
    let mut s = Supply::of([0; mana::CELLS]);
    let restricted = mana::key(1, U, mana::GENERIC);
    assert!(s.multi.push(&[key(C), restricted], &[1, 1]));
    let mut cost: Pips = [0; 8];
    cost[GENERIC] = 1;
    assert!(s.coupled.push(cost, mana::word(key(U), 2)));
    assert!(super::super::pays(&s, &pips(2, 0), 0));
    assert!(!super::super::pays(&s, &pips(3, 0), 0));
}

/// CR 601.2g, 605.3a: one `{U}` into the source, `{C}{C}{C}` and two
/// `{U}` out; the unit it spends pays nothing else.
/// `{B/R}, {T}` costs either half: each pays it alone, a third colour does not.
#[test]
fn a_hybrid_cost_is_paid_by_either_half() {
    let of = |t: usize, n| core::array::from_fn(|i| if i == t { n } else { 0u8 });
    let (b, r): (Pips, Pips) = (of(2, 1), of(3, 1));
    assert_eq!(half_word(&b, &r), 2 | 4 << 4);
    assert_eq!(half_word(&b, &pips(0, 1)), 0);
    assert_eq!(other_half(&b, half_word(&b, &r)), Some(r));
    for (from, pays) in [(2, true), (3, true), (4, false)] {
        let mut s = board(&[(from, 1)]);
        let half = (b, half_word(&b, &r));
        let two = [flex_word(key(2), 0b1100, 2) | INDEPENDENT, 0];
        assert!(s.coupled.push_entry(half, two, 0, 1));
        let bb = WidePips::with_generic(of(2, 2), 0);
        assert_eq!(super::pays(&s, &bb, crate::mana::any::BARE), pays, "{from}");
    }
}

#[test]
fn a_coupled_source_converts_and_spends_its_cost() {
    let s = board(&[(U, 3)]);
    assert!(super::super::pays(&s, &pips(1, 3), 0), "{{3}}{{U}}");
    assert!(
        !super::super::pays(&s, &pips(1, 5), 0),
        "{{5}}{{U}}: five at most"
    );
    assert!(
        !super::super::pays(&s, &pips(3, 1), 0),
        "{{1}}{{U}}{{U}}{{U}}"
    );
    assert_eq!(s.units(), 5);
}

/// A yield never pays its own cost: with no other mana nothing is added.
#[test]
fn a_yield_pays_not_its_own_cost() {
    let s = board(&[]);
    assert!(!super::super::pays(&s, &pips(0, 1), 0));
    let s = board(&[(C, 1)]);
    assert!(
        !super::super::pays(&s, &pips(0, 2), 0),
        "{{C}} pays no {{U}}"
    );
    let (one, mut b, mut ww) = (pips(0, 1), Supply::of([0; mana::CELLS]), [0; mana::CELLS]);
    super::super::merge(&mut b.cells, mana::word(key(2), 1));
    ww[0] = mana::word(key(0), 2);
    assert!(!pays_after(
        &b,
        (&one, &ww),
        &[1, 0, 1, 0, 0, 0, 0, 0],
        (0, COST_ADMIT)
    ));
    assert!(pays_after(
        &b,
        (&one, &ww),
        &[2, 0, 0, 0, 0, 0, 0, 0],
        (0, COST_ADMIT)
    ));
}

/// CR 106.6, 702.73a: a unit restricted to the abilities of one creature type
/// (subtype class 64) pays the cost of a mana ability whose source admits that
/// class, and none other.
#[test]
fn a_subtype_restricted_unit_pays_the_cost_of_a_source_that_admits_it() {
    let (mut b, mut ww) = (Supply::of([0; mana::CELLS]), [0; mana::CELLS]);
    super::super::merge(&mut b.cells, mana::word(mana::key(64, 2, mana::GENERIC), 1));
    ww[0] = mana::word(key(0), 2);
    let (one, two) = (pips(0, 1), [2, 0, 0, 0, 0, 0, 0, 0]);
    assert!(!pays_after(&b, (&one, &ww), &two, (0, COST_ADMIT)));
    assert!(pays_after(&b, (&one, &ww), &two, (0, COST_ADMIT | 1 << 64)));
    assert!(!pays_after(
        &b,
        (&one, &ww),
        &two,
        (0, COST_ADMIT | 1 << 65)
    ));
}

/// CR 601.2g, 605.1a: `{1}, {T}: Add {U}{B}` beside two `{G}` pays `{U}`,
/// `{2}{U}`, and `{1}{U}{B}`, not `{3}{U}`; beside one `{G}` it never pays `{G}{U}`.
#[test]
fn a_two_word_filter_land_pays_exact_costs() {
    let mut one: Pips = [0; 8];
    one[gx_prog::spell::GENERIC] = 1;
    let ub = [mana::word(key(U), 1), mana::word(key(2), 1)];
    let mk = |g: u8| {
        let mut s = Supply::of([0; mana::CELLS]);
        super::super::merge(&mut s.cells, mana::word(key(4), g));
        assert!(s.coupled.push_words(one, ub));
        s
    };
    let two_g = mk(2);
    assert_eq!(two_g.units(), 3);
    assert!(super::super::pays(&two_g, &pips(1, 0), 0));
    assert!(super::super::pays(&two_g, &pips(1, 2), 0));
    assert!(!super::super::pays(&two_g, &pips(1, 3), 0));
    assert!(super::super::pays(&two_g, &[0, 1, 1, 0, 0, 0, 0, 1], 0));
    assert!(!super::super::pays(&mk(1), &[0, 1, 0, 0, 1, 0, 0, 0], 0));
}

/// CR 601.2g, 605.3a (#3820): two `{G}` and one `{W}` sources, and two
/// sources each with `{T}: Add {G}` or `{2}{G}{G}, {T}: Add` six `{G}`
/// only creature spells spend. One of the two converts, its own `{G}`
/// forfeited and the other four paying its cost: `{4}{G}{G}` for a
/// creature, never for anything else, never `{5}{G}{G}`, and both never.
#[test]
fn a_source_that_converts_forfeits_its_own_free_unit() {
    const G: u8 = 4;
    let gx = mana::word(key(G), 1);
    let mut cost: Pips = [0; 8];
    (cost[usize::from(G)], cost[gx_prog::spell::GENERIC]) = (2, 2);
    let six = mana::word(mana::key(1, G, mana::GENERIC), 6);
    let mut s = Supply::of([0; mana::CELLS]);
    super::super::merge(&mut s.cells, mana::word(key(G), 4));
    super::super::merge(&mut s.cells, mana::word(key(0), 1));
    assert!(s.coupled.push_with_free(cost, [six, 0], gx));
    assert!(s.coupled.push_with_free(cost, [six, 0], gx));
    assert_eq!((s.coupled.len, s.coupled.count[0]), (1, 2));
    assert_eq!(s.units(), 7, "an upper bound: 5 + 2 x (6 - 4 - 1)");
    let mut want: Pips = [0; 8];
    (want[usize::from(G)], want[gx_prog::spell::GENERIC]) = (2, 4);
    assert!(super::super::pays(&s, &want, 1 << 1), "creature");
    assert!(!super::super::pays(&s, &want, 0), "not a creature");
    want[gx_prog::spell::GENERIC] = 5;
    assert!(!super::super::pays(&s, &want, 1 << 1), "seven from five");
    // Without the forfeit, the converting source's own {G} would make
    // {5}{G}{G} look payable; with one ramp source and three others, the
    // cost takes all four and nothing else is left.
    let mut one = Supply::of([0; mana::CELLS]);
    super::super::merge(&mut one.cells, mana::word(key(G), 3));
    super::super::merge(&mut one.cells, mana::word(key(0), 1));
    assert!(one.coupled.push_with_free(cost, [six, 0], gx));
    want[gx_prog::spell::GENERIC] = 4;
    assert!(
        !super::super::pays(&one, &want, 1 << 1),
        "its own {{G}} pays no cost"
    );
    assert!(super::super::pays(&one, &pips(0, 4), 0), "four as they are");
}

/// [`search`] without [`refuted`] before it.
fn plain(s: &Supply, pips: &WidePips) -> (bool, u32) {
    let (base, mut search) = Search::new(s, pips, 0);
    let st = (&base, &Yields::EMPTY, &Yields::EMPTY, s.coupled.count);
    let ok = search.entry((0, 1), 0, st, false);
    (ok, BUDGET - search.budget)
}

/// The tests before the search never refuse what it finds, over every small
/// supply of three types of unit, one flexible unit and one or two sources
/// of each shape, and every small cost; and they settle most of what cannot
/// be paid (CR 601.2g, 605.3a).
#[test]
fn what_is_refuted_is_never_found() {
    const G: u8 = 4;
    let word = |ty, n| mana::word(key(ty), n);
    let (one, two, u) = (pips(0, 1), pips(0, 2), pips(1, 0));
    let any = key(0);
    let shapes = [
        (one, [word(U, 1), word(G, 1)], 0, 1),
        (two, [word(G, 3), 0], word(C, 1), 1),
        (u, [word(C, 3), 0], 0, 2),
        (one, [flex_word(any, 0b1_0010, 1), 0], 0, REPEAT),
        (one, [flex_word(any, 0b1_0010, 2), 0], 0, 1),
        (two, [flex_word(any, 0b1_0010, 3) | INDEPENDENT, 0], 0, 1),
    ];
    let (mut no, mut refused, mut yes) = (0, 0, 0);
    for code in 0..3 * 3 * 2 * 6 * 7 {
        let mut left = code;
        let mut next = |n: usize| {
            let v = left % n;
            left /= n;
            v
        };
        let mut s = Supply::of([0; mana::CELLS]);
        super::super::merge(&mut s.cells, word(C, next(3) as u8));
        super::super::merge(&mut s.cells, word(U, next(3) as u8));
        if next(2) == 1 {
            assert!(s.flex.push_counted(any, 0b1_0010));
        }
        for k in [next(6), next(7)] {
            if let Some(&(cost, ws, free, n)) = shapes.get(k) {
                super::super::merge(&mut s.cells, free);
                assert!(s.coupled.push_entry((cost, 0), ws, free, n));
            }
        }
        for (u, g, n) in
            (0..3).flat_map(|u| (0..3).flat_map(move |g| (0..4).map(move |n| (u, g, n))))
        {
            let mut want = pips(u, n);
            want[usize::from(G)] = g;
            let want = want.wide();
            let (found, steps) = plain(&s, &want);
            let refused_now = refuted(&s, &want, 0);
            assert!(!(found && refused_now), "{want:?} from {s:?}");
            if steps < BUDGET {
                assert_eq!(search(&s, &want, 0).0, found, "{want:?} from {s:?}");
            }
            yes += u32::from(found);
            no += u32::from(!found);
            refused += u32::from(refused_now);
        }
    }
    assert!(yes > 1000 && refused * 10 > no * 7, "{yes} {no} {refused}");
}

/// A cost of more pips than there are units, and one of a type nothing
/// adds, take no step of the search.
#[test]
fn a_hopeless_cost_is_not_searched() {
    let s = board(&[(U, 3)]);
    for cost in [pips(1, 5), [0, 0, 0, 1, 0, 0, 0, 1]] {
        let cost = cost.wide();
        assert_eq!(search(&s, &cost, 0), (false, 0), "{cost:?}");
        assert!(plain(&s, &cost).1 > 1);
    }
    assert!(search(&s, &pips(1, 3).wide(), 0).1 > 0);
}

/// CR 702.51a, 605.3a: a creature that convokes or pays `{B}` to add `{B}{B}{B}` gives up its
/// tap-pay unit (one `Multi` alternative) when activated; [`Coupled::units_upper`] counts that
/// one unit, not its word's mask, so `{B}` and the creature pay `{3}` and never `{4}`.
#[test]
fn an_entry_that_forfeits_a_tap_pay_unit_counts_one_unit() {
    let mut s = Supply::of([0; mana::CELLS]);
    super::super::merge(&mut s.cells, mana::word(key(2), 1));
    let gen_only = super::super::multi::GEN_ONLY;
    assert!(s.multi.push_with(&[tap_pay_key(0)], &[1], &[gen_only]));
    let mut cost: Pips = [0; 8];
    cost[2] = 1;
    let tap = tap_forfeit(0, gen_only);
    let bbb = [mana::word(key(2), 3), 0];
    assert!(s.coupled.push_for((cost, 0), bbb, ([tap, 0], 1), 0));
    assert_eq!(
        s.coupled.units_upper(),
        1,
        "3 out, {{B}} and the tap-pay unit in"
    );
    assert!(super::super::pays(&s, &pips(0, 3), 0));
    assert!(!super::super::pays(&s, &pips(0, 4), 0));
}

/// CR 601.2g, 601.2h, 118.3 (#6401): units `{R}{R}` a leg made sacrificing the
/// source of a `{1}, {T}: Add {U}` entry ([`RETURNED`]) pay none of its cost but
/// come back with its yield; with `{W}` and its own `{C}` beside them, `{U}{R}{R}`
/// is paid (the `{W}` into the entry) and `{U}{W}` is not. A helper without the
/// bit is spent.
#[test]
fn a_returned_helper_pays_anything_but_its_own_entry() {
    const W: u8 = 0;
    const R: u8 = 3;
    let rr = mana::word(key(R), 2);
    let mut cost: Pips = [0; 8];
    cost[GENERIC] = 1;
    let want = |typed: &[(u8, u8)]| {
        let mut p: Pips = [0; 8];
        typed.iter().for_each(|&(t, n)| p[usize::from(t)] = n);
        p
    };
    for (helper, urr) in [(rr | RETURNED, true), (rr, false)] {
        let mut s = Supply::of([0; mana::CELLS]);
        for w in [mana::word(key(W), 1), mana::word(key(C), 1), rr] {
            super::super::merge(&mut s.cells, w);
        }
        let free = mana::word(key(C), 1);
        let u = [mana::word(key(U), 1), 0];
        assert!(s.coupled.push_for((cost, 0), u, ([free, helper], 1), 0));
        let ok = |p: &[(u8, u8)]| super::super::pays(&s, &want(p), 0);
        assert_eq!(
            ok(&[(U, 1), (R, 2)]),
            urr,
            "{{U}}{{R}}{{R}} helper {helper:x}"
        );
        assert!(!ok(&[(U, 1), (W, 1)]), "{{U}}{{W}} helper {helper:x}");
        assert!(
            ok(&[(W, 1), (C, 1), (R, 2)]),
            "no activation, helper {helper:x}"
        );
    }
}

/// The seed 7570 shape (#6402): one `{T}` of a source adds `{U}` for artifact
/// spells or `{U}{U}` for abilities of artifacts; both units of the pair pay an
/// artifact's `{2}` (the second stays in the pool, CR 605.3a), whose `{U}{R}`
/// pays the cost.
#[test]
fn both_units_of_a_multi_alternative_pay_a_coupled_cost() {
    let (spells, abilities) = (
        mana::key(3 << 3, U, mana::GENERIC),
        mana::key(3, U, mana::GENERIC),
    );
    let mut s = Supply::of([0; mana::CELLS]);
    assert!(s.multi.push(&[spells, abilities], &[1, 2]));
    let artifact: u128 = (0..64)
        .filter(|c| c & 7 == 1 || c & 7 == 3)
        .fold(0, |m, c| m | 1 << c);
    let (r, two) = (mana::word(key(3), 1), pips(0, 2));
    assert!(
        s.coupled
            .push_for((two, 0), [mana::word(key(U), 1), r], ([0, 0], 1), artifact)
    );
    let mut ur: Pips = [0; 8];
    (ur[usize::from(U)], ur[3]) = (1, 1);
    assert!(super::super::pays(&s, &ur.wide(), 0));
}

/// The seed 8574 shape (#6402): a unit with a rider (class 128 and up) is no
/// restricted unit, so it pays a coupled source's `{1}` like a plain one.
#[test]
fn a_rider_unit_pays_a_coupled_cost() {
    let rider = mana::key(gx_prog::mana_rider::RIDER, C, mana::GENERIC);
    let mut s = Supply::of([0; mana::CELLS]);
    super::super::merge(&mut s.cells, mana::word(rider, 2));
    assert!(s.coupled.push(pips(0, 1), mana::word(key(U), 1)));
    assert!(super::super::pays(&s, &pips(1, 1).wide(), 0));
    assert!(pays_cost(rider, 0) && !pays_cost(mana::key(3, C, mana::GENERIC), 0));
}

/// #6454: every multi-unit alternative kind pays a coupled source's `{1}`
/// with one unit and keeps the rest (CR 106.1, 106.4, 605.3a): three `{C}`
/// of a fixed key keep two, three of one colour chosen keep two of that
/// colour, and one flexible unit keeps none. The `{1}, {T}: add {U}{R}` source
/// then pays `{U}{R}` and as many generic as were kept, never one more.
#[test]
fn every_multi_alternative_kind_keeps_its_rest_paying_a_coupled_cost() {
    const R: u8 = 3;
    let colours = 0x1f;
    let kinds: [(u16, u8, u8, u8); 3] = [
        (key(C), 3, 0, 2),
        (key(0), 3, colours | super::super::multi::ONE_TYPE, 2),
        (key(0), 1, colours, 0),
    ];
    for (k, amt, mask, kept) in kinds {
        let mut s = Supply::of([0; mana::CELLS]);
        assert!(s.multi.push_with(&[k], &[amt], &[mask]));
        let ur = [mana::word(key(U), 1), mana::word(key(R), 1)];
        assert!(s.coupled.push_words(pips(0, 1), ur));
        let mut cost = pips(1, kept);
        cost[usize::from(R)] = 1;
        assert!(
            super::super::pays(&s, &cost.wide(), 0),
            "{mask:#x} keeps {kept}"
        );
        cost[GENERIC] += 1;
        assert!(
            !super::super::pays(&s, &cost.wide(), 0),
            "{mask:#x} keeps only {kept}"
        );
    }
}

/// #6454: the units a colour choice keeps once one of them paid a generic
/// pip are still one colour (CR 106.1): three of any one colour, one into
/// `{1}, {T}: add {U}{R}`, pay `{U}{R}{G}{G}` but not `{U}{R}{W}{G}`; once
/// one paid a `{U}` pip they are blue.
#[test]
fn a_colour_choice_keeps_one_colour_for_its_rest() {
    const R: u8 = 3;
    const G: u8 = 4;
    let one = 0x1f | super::super::multi::ONE_TYPE;
    let mut s = Supply::of([0; mana::CELLS]);
    assert!(s.multi.push_with(&[key(0)], &[3], &[one]));
    let ur = [mana::word(key(U), 1), mana::word(key(R), 1)];
    assert!(s.coupled.push_words(pips(0, 1), ur));
    let mut same = pips(1, 0);
    (same[usize::from(R)], same[usize::from(G)]) = (1, 2);
    assert!(super::super::pays(&s, &same.wide(), 0));
    let mut mixed = pips(1, 0);
    (mixed[0], mixed[usize::from(R)], mixed[usize::from(G)]) = (1, 1, 1);
    assert!(!super::super::pays(&s, &mixed.wide(), 0));
    // A `{U}` cost: one blue pays it, the two left are blue too.
    let mut b = Supply::of([0; mana::CELLS]);
    assert!(b.multi.push_with(&[key(0)], &[3], &[one]));
    assert!(b.coupled.push(pips(1, 0), mana::word(key(C), 3)));
    assert!(super::super::pays(&b, &pips(2, 3).wide(), 0));
    assert!(!super::super::pays(&b, &pips(3, 2).wide(), 0));
}

/// CR 605.3a: two entries of one tap group (one source's `{1}, {T}` for `{R}`
/// and `{2}, {T}` for `{G}`) give one use between them, each forfeiting the
/// source's `{C}`; untied, six `{C}` would make both. Two such sources merge
/// and give one use each.
#[test]
fn a_tap_group_gives_one_use_between_its_entries() {
    let (r, g) = (mana::word(key(3), 1), mana::word(key(4), 1));
    let (one, two) = (pips(0, 1), pips(0, 2));
    let rg: Pips = core::array::from_fn(|i| u8::from(i == 3 || i == 4));
    let c = mana::word(key(C), 1);
    let make = |tie: u8, sources: u8, plain: u8| {
        let mut s = Supply::of([0; mana::CELLS]);
        super::super::merge(&mut s.cells, mana::word(key(C), plain + sources));
        for _ in 0..sources {
            assert!(s.coupled.push_tied((one, 0), [r, 0], ([c, 0], 1), (0, tie)));
            assert!(s.coupled.push_tied((two, 0), [g, 0], ([c, 0], 1), (0, tie)));
        }
        assert_eq!(s.coupled.len, 2);
        s
    };
    let wide = |p: Pips| p.wide();
    assert!(super::super::pays(&make(0, 1, 5), &wide(rg), 0), "untied");
    assert!(!super::super::pays(&make(7, 1, 5), &wide(rg), 0), "tied");
    let g_only: Pips = core::array::from_fn(|i| u8::from(i == 4));
    assert!(
        super::super::pays(&make(7, 1, 2), &wide(g_only), 0),
        "{{G}}"
    );
    assert!(
        super::super::pays(&make(7, 2, 3), &wide(rg), 0),
        "two sources"
    );
    assert!(
        !super::super::pays(&make(7, 2, 2), &wide(rg), 0),
        "two of two"
    );
}

/// A full supply gives up a source's later `{T}` ability ([`TIE_EXTRA`]) for
/// another source's entry, never a first one; a later one finds no room.
#[test]
fn a_full_supply_gives_up_a_later_tap_ability_first() {
    let word = |t: u8| [mana::word(key(t), 1), 0];
    let one = pips(0, 1);
    let mut s = Supply::of([0; mana::CELLS]);
    assert!(s.coupled.push_tied((one, 0), word(0), ([0, 0], 1), (0, 7)));
    assert!(
        s.coupled
            .push_tied((one, 0), word(2), ([0, 0], 1), (0, 7 | TIE_EXTRA))
    );
    assert!(s.coupled.push_tied((one, 0), word(3), ([0, 0], 1), (0, 0)));
    assert!(s.coupled.push_tied((one, 0), word(4), ([0, 0], 1), (0, 0)));
    let extra = (pips(0, 2), word(1), ([0, 0], 1), (0, 9 | TIE_EXTRA));
    assert!(!s.coupled.push_tied((extra.0, 0), extra.1, extra.2, extra.3));
    assert!(s.coupled.push_tied((one, 0), word(1), ([0, 0], 1), (0, 0)));
    assert_eq!(s.coupled.len, 4);
    let words = &s.coupled.words;
    assert!(!words.iter().any(|w| w[0] == word(2)[0]), "{words:?}");
    assert!(!s.coupled.push_tied((one, 0), word(5), ([0, 0], 1), (0, 0)));
}
