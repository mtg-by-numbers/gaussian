//! Exact multi-unit mana alternative buckets in `gx-core::mana::multi`
//! (05 "Mana potential"; CR 601.2g, 106.1, 106.6; issue #444).
//!
//! A source whose mana abilities add multi-unit, unequal, or differently
//! restricted yields is held as a counted bucket in [`gx_core::mana::Multi`]:
//! each source in a bucket picks one alternative and adds its full yield as
//! one indivisible unit group, so a `{R}{R}` / `{G}{G}` source cannot split
//! into `{R}{G}` (unlike unit-per-unit flow).

gx_alloc::install!();

use gx_core::mana::multi::GEN_ONLY;
use gx_core::mana::{self, ALTS, MULTI, Multi, Supply, pays};
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::mana as unit;

const W_TY: u8 = 0;
const U_TY: u8 = 1;
const B_TY: u8 = 2;
const R_TY: u8 = 3;
const G_TY: u8 = 4;
const C_TY: u8 = 5;

const W_BIT: u8 = 1 << W_TY;
const U_BIT: u8 = 1 << U_TY;

/// A cost: coloured/colourless pips W U B R G C, then generic.
fn cost(c: [u8; 6], generic: u8) -> Pips {
    let mut p = [0u8; 8];
    p[..6].copy_from_slice(&c);
    p[GENERIC] = generic;
    p
}

/// Unrestricted generic-able mana key of type `ty`.
const fn key(ty: u8) -> u16 {
    unit::key(0, ty, unit::GENERIC)
}

/// Restricted generic-able mana key of `class` and type `ty`.
const fn rkey(class: u8, ty: u8) -> u16 {
    unit::key(class, ty, unit::GENERIC)
}

/// CR 601.2g, 106.1: two sources each offering `{R}{R}` or `{G}{G}` pay
/// `{R}{R}{R}{R}` and `{R}{R}{G}{G}`, and do NOT pay `{R}{R}{R}{G}` (a source
/// cannot split its two units across red and green; a unit-per-unit flow
/// shortcut would falsely accept `{R}{R}{R}{G}`).
#[test]
fn two_double_sources_pay_four_of_one_type() {
    let mut s = Supply::of([0; unit::CELLS]);
    // Two distinct buckets of count 1 each with `{R}{R}` / `{G}{G}`.
    s.multi.len = 2;
    s.multi.count[0] = 1;
    s.multi.n_alts[0] = 2;
    s.multi.alt_key[0][0] = key(R_TY);
    s.multi.alt_key[0][1] = key(G_TY);
    s.multi.alt_amt[0][0] = 2;
    s.multi.alt_amt[0][1] = 2;
    s.multi.count[1] = 1;
    s.multi.n_alts[1] = 2;
    s.multi.alt_key[1][0] = key(R_TY);
    s.multi.alt_key[1][1] = key(G_TY);
    s.multi.alt_amt[1][0] = 2;
    s.multi.alt_amt[1][1] = 2;

    let rrrr = cost([0, 0, 0, 4, 0, 0], 0);
    let rrgg = cost([0, 0, 0, 2, 2, 0], 0);
    let rrrg = cost([0, 0, 0, 3, 1, 0], 0);

    let armed = gx_alloc::check::arm();
    assert!(pays(&s, &rrrr, 0), "both sources choose {{R}}{{R}}");
    assert!(pays(&s, &rrgg, 0), "one chooses R, one chooses G");
    assert!(
        !pays(&s, &rrrg, 0),
        "a double source cannot split into one R and one G"
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(s.units(), 4);

    // The same two sources merged into one bucket of count 2 via `push`.
    let mut merged = Supply::of([0; unit::CELLS]);
    assert!(merged.multi.push(&[key(R_TY), key(G_TY)], &[2, 2]));
    assert!(merged.multi.push(&[key(R_TY), key(G_TY)], &[2, 2]));
    assert_eq!((merged.multi.len, merged.multi.count[0]), (1, 2));
    assert!(pays(&merged, &rrrr, 0));
    assert!(pays(&merged, &rrgg, 0));
    assert!(!pays(&merged, &rrrg, 0));
}

/// CR 601.2g, 106.1: one source offering `{G}` or `{R}{R}` pays `{R}{R}` and
/// `{G}`, and does NOT pay `{G}{R}`.
#[test]
fn unequal_alternatives() {
    let mut s = Supply::of([0; unit::CELLS]);
    assert!(s.multi.push(&[key(G_TY), key(R_TY)], &[1, 2]));
    assert_eq!(s.units(), 2, "upper bound is count * max(alt_amt)");

    let rr = cost([0, 0, 0, 2, 0, 0], 0);
    let g = cost([0, 0, 0, 0, 1, 0], 0);
    let gr = cost([0, 0, 0, 1, 1, 0], 0);
    let rrr = cost([0, 0, 0, 3, 0, 0], 0);

    assert!(pays(&s, &rr, 0));
    assert!(pays(&s, &g, 0));
    assert!(!pays(&s, &gr, 0));
    assert!(!pays(&s, &rrr, 0));
}

/// CR 601.2g, 106.1: one bucket of count 3 of `{R}{R}` / `{G}{G}` pays
/// `{R}{R}{R}{R}{G}{G}` (two take R, one takes G) and does NOT pay
/// `{R}{R}{R}{G}{G}{G}`.
#[test]
fn a_bucket_of_three_is_one_node() {
    let mut s = Supply::of([0; unit::CELLS]);
    for _ in 0..3 {
        assert!(s.multi.push(&[key(R_TY), key(G_TY)], &[2, 2]));
    }
    assert_eq!((s.multi.len, s.multi.count[0]), (1, 3));
    assert_eq!(s.units(), 6);

    let r4g2 = cost([0, 0, 0, 4, 2, 0], 0);
    let r3g3 = cost([0, 0, 0, 3, 3, 0], 0);
    let g6 = cost([0, 0, 0, 0, 6, 0], 0);
    let r4g3 = cost([0, 0, 0, 4, 3, 0], 0);

    assert!(pays(&s, &r4g2, 0));
    assert!(pays(&s, &g6, 0));
    assert!(!pays(&s, &r3g3, 0));
    assert!(!pays(&s, &r4g3, 0));

    // Three alternatives in one bucket of count 3: `{W}{W}` / `{R}{R}` / `{G}{G}`.
    let mut tri = Supply::of([0; unit::CELLS]);
    for _ in 0..3 {
        assert!(
            tri.multi
                .push(&[key(W_TY), key(R_TY), key(G_TY)], &[2, 2, 2])
        );
    }
    assert_eq!(
        (tri.multi.len, tri.multi.count[0], tri.multi.n_alts[0]),
        (1, 3, 3)
    );
    assert!(pays(&tri, &cost([2, 0, 0, 2, 2, 0], 0), 0));
    assert!(!pays(&tri, &cost([2, 0, 0, 3, 1, 0], 0), 0));
}

/// CR 106.6, 601.2g: alternative keys carry restriction classes and `admit`
/// filters them as for fixed cells. Also exercises mixing cells, flex, multi,
/// and amounts over 255 split across merges.
#[test]
fn restricted_alternative() {
    let mut s = Supply::of([0; unit::CELLS]);
    // Alternative 0: `{R}{R}` restricted to class 3; alternative 1: `{G}{G}` unrestricted.
    assert!(s.multi.push(&[rkey(3, R_TY), key(G_TY)], &[2, 2]));

    let rr = cost([0, 0, 0, 2, 0, 0], 0);
    let gg = cost([0, 0, 0, 0, 2, 0], 0);

    let armed = gx_alloc::check::arm();
    assert!(!pays(&s, &rr, 0), "class 3 refused when admit is 0");
    assert!(pays(&s, &gg, 0), "unrestricted alternative still pays");
    assert!(pays(&s, &rr, 1 << 3), "class 3 admitted when bit 3 is set");
    assert!(!pays(&s, &rr, 1 << 4), "wrong restriction class refused");
    assert_eq!(armed.disarm(), 0);

    // Combine fixed cell `{B}`, flex `{W|U}`, and restricted multi `{R}{R}`(3)/`{G}{G}`(0).
    s.cells[0] = unit::word(key(B_TY), 1);
    assert!(s.flex.push_counted(key(0), W_BIT | U_BIT));
    let brrw = cost([1, 0, 1, 2, 0, 0], 0);
    let bggu = cost([0, 1, 1, 0, 2, 0], 0);
    let brgw = cost([1, 0, 1, 1, 1, 0], 0);
    assert!(!pays(&s, &brrw, 0));
    assert!(pays(&s, &brrw, 1 << 3));
    assert!(pays(&s, &bggu, 0));
    assert!(!pays(&s, &brgw, 1 << 3));

    // Amount > 255 splits cleanly across `mana::merge` calls (200 * 2 = 400).
    let mut big = Supply::of([0; unit::CELLS]);
    for _ in 0..200 {
        assert!(big.multi.push(&[key(R_TY), key(G_TY)], &[2, 2]));
    }
    let big_ok = cost([0, 0, 0, 200, 0, 0], 200);
    let big_no = cost([0, 0, 0, 201, 0, 0], 200);
    assert!(pays(&big, &big_ok, 0));
    assert!(!pays(&big, &big_no, 0));
}

/// With `multi.len == 0`, `pays` matches `mana::plan` and 1000 calls allocate
/// zero bytes.
#[test]
fn no_multi_costs_nothing() {
    let mut s = Supply::of([0; unit::CELLS]);
    s.cells[0] = unit::word(key(R_TY), 2);
    s.cells[1] = unit::word(key(G_TY), 1);
    assert_eq!(s.multi.len, 0);

    let ok = cost([0, 0, 0, 1, 1, 0], 1);
    let no = cost([0, 0, 0, 2, 2, 0], 0);
    assert_eq!(pays(&s, &ok, 0), mana::plan(&s.cells, &ok, 0).is_some());
    assert_eq!(pays(&s, &no, 0), mana::plan(&s.cells, &no, 0).is_some());

    let armed = gx_alloc::check::arm();
    let mut hits = 0u32;
    for i in 0..1000u32 {
        let p = if i % 2 == 0 { &ok } else { &no };
        if pays(&s, p, 0) {
            hits += 1;
        }
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(hits, 500);
}

/// `Multi::push` merges equal buckets (up to 255), drops amount-0 alternatives,
/// rejects invalid inputs, and refuses a ninth distinct bucket without
/// mutating state.
#[test]
fn push_merges_equal_buckets_and_refuses_the_ninth() {
    let mut m = Multi::NONE;
    // Invalid shapes return false and leave Multi untouched.
    assert!(!m.push(&[], &[]));
    assert!(!m.push(&[key(R_TY)], &[2, 2]));
    assert!(!m.push(&[key(R_TY); ALTS + 1], &[2; ALTS + 1]));
    assert_eq!(m, Multi::NONE);

    // All-zero amounts drop cleanly without opening an empty bucket.
    assert!(m.push(&[key(R_TY), key(G_TY)], &[0, 0]));
    assert_eq!(m, Multi::NONE);

    // Amount-0 alternatives are dropped before comparison and storage.
    assert!(m.push(&[key(R_TY), key(G_TY)], &[2, 0]));
    assert_eq!((m.len, m.count[0], m.n_alts[0]), (1, 1, 1));
    assert_eq!((m.alt_key[0][0], m.alt_amt[0][0]), (key(R_TY), 2));
    // Pushing the same effective alternative merges into bucket 0.
    assert!(m.push(&[key(R_TY)], &[2]));
    assert_eq!((m.len, m.count[0]), (1, 2));

    // Bucket count caps at u8::MAX (255); 256th returns false unchanged.
    for expected in 3..=u8::MAX {
        assert!(m.push(&[key(R_TY)], &[2]));
        assert_eq!(m.count[0], expected);
    }
    let at_cap = m;
    assert!(!m.push(&[key(R_TY)], &[2]));
    assert_eq!(m, at_cap);

    // Fill MULTI (8) distinct buckets; the 9th is refused unchanged.
    let mut distinct = Multi::NONE;
    let types = [W_TY, U_TY, B_TY, R_TY, G_TY, C_TY];
    for i in 0..MULTI {
        let t0 = types[i % types.len()];
        let t1 = types[(i + 1) % types.len()];
        let amt = (i / types.len() + 2) as u8;
        assert!(distinct.push(&[key(t0), key(t1)], &[amt, amt]));
    }
    assert_eq!(usize::from(distinct.len), MULTI);
    let before = distinct;
    assert!(!distinct.push(&[key(W_TY), key(R_TY)], &[4, 4]));
    assert_eq!(distinct, before);

    // `Multi` and `Supply` stay `Copy` with fixed stack sizes.
    fn assert_copy<T: Copy>() {}
    assert_copy::<Multi>();
    assert_copy::<Supply>();
    assert_eq!(core::mem::size_of::<Multi>(), 146);
    assert_eq!(core::mem::size_of::<Supply>(), 444);
}

/// CR 601.2g, 106.1, 106.6: twelve cells of restricted mana the payment does
/// not admit fill the pool array, yet a multi-unit source's admitted yield
/// still pays: unadmitted keys take no cell in the exact check.
#[test]
fn unadmitted_cells_do_not_crowd_out_a_multi_yield() {
    let mut cells = [0u32; unit::CELLS];
    for (i, c) in cells.iter_mut().enumerate() {
        *c = u32::from(rkey(i as u8 + 1, W_TY)) | 1 << 16;
    }
    let mut s = Supply::of(cells);
    s.multi.len = 1;
    s.multi.count[0] = 1;
    s.multi.n_alts[0] = 2;
    s.multi.alt_key[0][0] = key(W_TY);
    s.multi.alt_key[0][1] = key(U_TY);
    s.multi.alt_amt[0][0] = 2;
    s.multi.alt_amt[0][1] = 2;
    let ww = cost([2, 0, 0, 0, 0, 0], 0);
    assert!(pays(&s, &ww, 0), "{{W}}{{W}} from the unrestricted double");
    let uu = cost([0, 2, 0, 0, 0, 0], 0);
    assert!(pays(&s, &uu, 0), "{{U}}{{U}} from the other alternative");
}

/// #1615: a cost that no alternative of any bucket can pay (`{U}` with only
/// red, green, black and white yields) is refused from the per-type upper
/// bound, not after enumerating every split of four counted buckets
/// (`C(8,3)^4` of them, about ten seconds unoptimised on the old code). The
/// bound itself is pinned by the unit test in `mana/multi.rs`.
#[test]
fn an_unpayable_type_is_refused_without_enumerating_splits() {
    let mut s = Supply::of([0; unit::CELLS]);
    s.multi.len = 4;
    for b in 0..4 {
        s.multi.count[b] = 5;
        s.multi.n_alts[b] = 4;
        for (j, ty) in [R_TY, G_TY, B_TY, W_TY].into_iter().enumerate() {
            s.multi.alt_key[b][j] = key(ty);
            // Distinct first yields keep the four buckets from merging.
            s.multi.alt_amt[b][j] = if j == 0 { 4 + b as u8 } else { 4 };
        }
    }
    let blue = cost([0, 1, 0, 0, 0, 0], 0);
    assert!(!pays(&s, &blue, 0), "no source yields {{U}}");
    // A payable cost over the same supply still pays.
    assert!(pays(&s, &cost([0, 0, 0, 1, 0, 0], 0), 0));
}

/// #1615: a cost two demand groups compete for the same buckets with is refused
/// from the group-set upper bound, not after enumerating every split. Four
/// counted buckets of five sources yield red or green (never both at once,
/// and the colourless cell pays neither), so `{R}{R}...{G}{G}` that needs more
/// than the buckets' best total is unpayable. The bound itself is pinned by the
/// unit test in `mana/multi.rs`.
#[test]
fn types_that_share_one_bucket_are_refused_without_enumerating_splits() {
    let mut s = Supply::of([0; unit::CELLS]);
    s.multi.len = 4;
    for b in 0..4 {
        s.multi.count[b] = 5;
        s.multi.n_alts[b] = 4;
        for (j, ty) in [R_TY, G_TY, B_TY, W_TY].into_iter().enumerate() {
            s.multi.alt_key[b][j] = key(ty);
            // Distinct first yields keep the four buckets from merging.
            s.multi.alt_amt[b][j] = if j == 0 { 4 + b as u8 } else { 4 };
        }
    }
    // Fifty colourless units pay neither red nor green pips (CR 106.6).
    s.cells[0] = unit::word(key(C_TY), 50);
    let red_green = cost([0, 0, 0, 60, 60, 0], 0);
    assert!(
        !pays(&s, &red_green, 0),
        "the buckets yield at most 110 red-or-green units, never 120"
    );
    // A payable cost over the same supply still pays.
    assert!(pays(&s, &cost([0, 0, 0, 1, 0, 0], 0), 0));
}

/// CR 702.51a, 601.2h: an alternative can be one flexible unit (a tap-pay
/// unit that pays any of its mask's types) instead of fixed mana. A source
/// with `{R}{R}` or a flexible green-or-white unit pays `{G}`, but not `{R}{G}`.
#[test]
fn flexible_alternative_pays_as_any_of_its_types() {
    let mut s = Supply::of([0; unit::CELLS]);
    let g_or_w = [key(W_TY), key(G_TY)];
    assert!(
        s.multi
            .push_with(&[key(R_TY), g_or_w[0]], &[2, 1], &[0, W_BIT | (1 << G_TY)])
    );
    assert!(
        pays(&s, &cost([0, 0, 0, 0, 1, 0], 0), 0),
        "flex unit pays G"
    );
    assert!(pays(&s, &cost([0, 0, 0, 2, 0, 0], 0), 0), "RR alternative");
    assert!(
        !pays(&s, &cost([0, 0, 0, 1, 1, 0], 0), 0),
        "one source is one alternative, never R and G"
    );
}

/// CR 702.126a: a `GEN_ONLY` alternative pays a generic pip and never a
/// coloured or colourless one.
#[test]
fn generic_only_alternative_pays_generic_never_colourless() {
    let mut s = Supply::of([0; unit::CELLS]);
    assert!(s.multi.push_with(&[key(C_TY), 0], &[2, 1], &[0, GEN_ONLY]));
    assert!(pays(&s, &cost([0; 6], 1), 0), "the unit pays {{1}}");
    assert!(
        pays(&s, &cost([0, 0, 0, 0, 0, 2], 0), 0),
        "the CC alternative"
    );
    assert!(
        !pays(&s, &cost([0, 0, 0, 0, 0, 2], 1), 0),
        "one source is {{C}}{{C}} or {{1}}, never {{C}}{{C}}{{1}} together"
    );
    let mut t = Supply::of([0; unit::CELLS]);
    assert!(t.multi.push_with(&[0], &[1], &[GEN_ONLY]));
    assert!(pays(&t, &cost([0; 6], 1), 0));
    assert!(
        !pays(&t, &cost([0, 0, 0, 0, 0, 1], 0), 0),
        "the generic-only unit never pays {{C}}"
    );
}

/// `remove_one` decrements an equal bucket, removes it at 0 and keeps the
/// order of the later buckets; masks take part in equality.
#[test]
fn remove_one_decrements_removes_and_keeps_order() {
    let mut m = Multi::NONE;
    let (a, b, c) = ([key(R_TY), key(G_TY)], [key(U_TY), key(W_TY)], [key(C_TY)]);
    assert!(m.push(&a, &[2, 2]));
    assert!(m.push(&a, &[2, 2]));
    assert!(m.push(&b, &[1, 1]));
    assert!(m.push(&c, &[2]));
    assert_eq!((m.len, m.count[0]), (3, 2));
    assert!(!m.remove_one(&a, &[2, 2], &[1, 0]), "masks must match");
    assert!(!m.remove_one(&a, &[2, 3], &[0, 0]), "amounts must match");
    assert!(m.remove_one(&a, &[2, 2], &[0, 0]));
    assert_eq!((m.len, m.count[0]), (3, 1));
    assert!(m.remove_one(&a, &[2, 2], &[0, 0]));
    assert_eq!(m.len, 2);
    assert_eq!(
        (m.alt_key[0][0], m.count[0]),
        (key(U_TY), 1),
        "b shifted down"
    );
    assert_eq!(
        (m.alt_key[1][0], m.count[1]),
        (key(C_TY), 1),
        "c kept order"
    );
    assert_eq!((m.count[2], m.n_alts[2], m.alt_key[2][0]), (0, 0, 0));
    assert!(!m.remove_one(&a, &[2, 2], &[0, 0]), "gone");
}
