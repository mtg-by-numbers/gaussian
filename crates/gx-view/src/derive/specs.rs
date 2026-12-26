//! The view table and its compile-time checks (D4; 00-overview).

use super::*;

/// The views of the module map, in dependency order (D4; 00-overview).
/// `sba_cand` holds only its seat checks today, which read no
/// characteristics, so it depends on nothing yet; its object checks will add
/// `chars` (09 "Read-sets and write-sets"). `cast_cand` reads `chars` and
/// each seat's `mana_potential` (05 "Flow", F2).
pub const SPECS: [Spec; COUNT] = [
    Spec {
        id: ViewId::Ce,
        name: "ce",
        deps: 0,
        slot_inputs: crate::ce::SLOT_INPUTS,
        seat_inputs: 0,
        header_inputs: 0,
        built: true,
    },
    Spec {
        id: ViewId::Chars,
        name: "chars",
        deps: ViewId::Ce.bit(),
        slot_inputs: crate::chars::SLOT_INPUTS,
        seat_inputs: 0,
        header_inputs: crate::chars::HEADER_INPUTS,
        built: true,
    },
    // `trig_index` depends on `ce` and `chars` (08); its sources' triggered
    // abilities are read through `trig_index::stub` until `chars` carries them.
    Spec {
        id: ViewId::TrigIndex,
        name: "trig_index",
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::trig_index::SLOT_INPUTS,
        seat_inputs: crate::trig_index::SEAT_INPUTS,
        header_inputs: 0,
        built: true,
    },
    // `repl_index` depends on `ce` and `chars` (07). Its sources' abilities
    // are still read through `repl_index::stub` until `chars` carries them.
    Spec {
        id: ViewId::ReplIndex,
        name: "repl_index",
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::repl_index::SLOT_INPUTS,
        seat_inputs: crate::repl_index::SEAT_INPUTS,
        header_inputs: 0,
        built: true,
    },
    Spec {
        id: ViewId::SbaCand,
        name: "sba_cand",
        // The object checks read `chars` (09 "Read-sets and write-sets").
        deps: ViewId::Ce.bit() | ViewId::Chars.bit(),
        slot_inputs: crate::sba_cand::SLOT_INPUTS,
        seat_inputs: crate::sba_cand::SEAT_INPUTS,
        header_inputs: 0,
        built: true,
    },
    stub(ViewId::ManaPotential, "mana_potential", ViewId::Chars.bit()),
    stub(
        ViewId::CastCand,
        "cast_cand",
        ViewId::Chars.bit() | ViewId::ManaPotential.bit(),
    ),
    stub(ViewId::SeatView, "seat_view", ViewId::Chars.bit()),
];

/// The views that read view `v`'s output, directly or through others: what
/// a refresh of `v` makes stale (F1).
#[inline]
pub const fn dependents(v: usize) -> u8 {
    let mut m = 0u8;
    let mut rest: &[Spec] = &SPECS;
    while let [s, tail @ ..] = rest {
        if s.id as usize != v && closure(s.id) & (1 << v) != 0 {
            m |= s.id.bit();
        }
        rest = tail;
    }
    m
}

/// The dependents of every view in mask `views`.
#[inline]
pub(super) const fn dependents_of(views: u8) -> u8 {
    let mut m = 0u8;
    let mut i = 0;
    while i < COUNT {
        if views & (1 << i) != 0 {
            m |= dependents(i);
        }
        i += 1;
    }
    m
}

/// Built views that hold back slot dirty bits (no owed set, non-empty slot inputs).
pub(super) const SLOT_HOLDERS: u8 = {
    let mut m = 0u8;
    let mut rest: &[Spec] = &SPECS;
    while let [s, tail @ ..] = rest {
        if s.built && owed_index(s.id).is_none() && s.slot_inputs != 0 {
            m |= s.id.bit();
        }
        rest = tail;
    }
    m
};

/// Built views that hold back seat dirty bits (non-empty seat inputs).
pub(super) const SEAT_HOLDERS: u8 = {
    let mut m = 0u8;
    let mut rest: &[Spec] = &SPECS;
    while let [s, tail @ ..] = rest {
        if s.built && s.seat_inputs != 0 {
            m |= s.id.bit();
        }
        rest = tail;
    }
    m
};

/// The input stamp of `spec` now: the wrapping sum of its input facets'
/// generations and its dependencies' view generations (F1).
#[inline]
pub fn stamp(dr: &DerivedRegions<'_>, spec: &Spec) -> u32 {
    stamp_in(dr, spec)
}

#[inline(always)]
pub(super) fn stamp_in(dr: &DerivedRegions<'_>, spec: &Spec) -> u32 {
    if let Some(gens) = dr.generations.first_chunk::<{ 4 * (64 + VIEWS) }>()
        && let Some(words) = gens.as_chunks::<4>().0.first_chunk::<{ 64 + VIEWS }>()
    {
        return stamp_arr(words, spec.id, spec);
    }
    stamp_words(dr.generations.as_chunks::<4>().0, spec)
}

#[inline(always)]
fn stamp_arr(words: &[[u8; 4]; 64 + VIEWS], id: ViewId, spec: &Spec) -> u32 {
    match id {
        ViewId::Ce => stamp_const::<{ SPECS[0].inputs() }, { SPECS[0].deps }>(words),
        ViewId::Chars => stamp_const::<{ SPECS[1].inputs() }, { SPECS[1].deps }>(words),
        ViewId::TrigIndex => stamp_const::<{ SPECS[2].inputs() }, { SPECS[2].deps }>(words),
        ViewId::ReplIndex => stamp_const::<{ SPECS[3].inputs() }, { SPECS[3].deps }>(words),
        ViewId::SbaCand => stamp_const::<{ SPECS[4].inputs() }, { SPECS[4].deps }>(words),
        _ => stamp_words(words, spec),
    }
}

/// Compile-time index list for [`stamp_const`] so LLVM lowers each view's
/// input-stamp sum into straight-line bounds-check-free loads instead of a
/// runtime `tzcnt` + `slice::get` loop.
const fn build_stamp_indices(mut m: u64, mut deps: u8) -> ([u8; 72], usize) {
    let mut out = [0u8; 72];
    let mut n = 0usize;
    let mut dst: &mut [u8] = &mut out;
    while m != 0 {
        let [head, tail @ ..] = dst else { break };
        *head = m.trailing_zeros() as u8;
        dst = tail;
        n += 1;
        m &= m - 1;
    }
    while deps != 0 {
        let [head, tail @ ..] = dst else { break };
        let d = deps.trailing_zeros() as usize;
        *head = match d {
            c if c == ViewId::Ce as usize => CE_OUT_WORD as u8,
            c if c == ViewId::Chars as usize => (64 + CHARS_OUT) as u8,
            other => (64 + other) as u8,
        };
        dst = tail;
        n += 1;
        deps &= deps - 1;
    }
    (out, n)
}

#[inline(always)]
fn word_at(words: &[[u8; 4]; 64 + VIEWS], idx: u8) -> u32 {
    words
        .get(usize::from(idx))
        .map_or(0, |b| u32::from_le_bytes(*b))
}

#[inline(always)]
fn stamp_const<const M: u64, const DEPS: u8>(words: &[[u8; 4]; 64 + VIEWS]) -> u32 {
    const fn indices<const M: u64, const DEPS: u8>() -> ([u8; 72], usize) {
        build_stamp_indices(M, DEPS)
    }
    let (idx, n) = const { indices::<M, DEPS>() };
    let used = idx.get(..n).unwrap_or(&[]);
    let (chunks, rem) = used.as_chunks::<4>();
    let mut s0 = 0u32;
    let mut s1 = 0u32;
    let mut s2 = 0u32;
    let mut s3 = 0u32;
    for &[i0, i1, i2, i3] in chunks {
        s0 = s0.wrapping_add(word_at(words, i0));
        s1 = s1.wrapping_add(word_at(words, i1));
        s2 = s2.wrapping_add(word_at(words, i2));
        s3 = s3.wrapping_add(word_at(words, i3));
    }
    let mut sum = s0.wrapping_add(s1).wrapping_add(s2.wrapping_add(s3));
    for &i in rem {
        sum = sum.wrapping_add(word_at(words, i));
    }
    sum
}

#[inline(always)]
fn stamp_words(words: &[[u8; 4]], spec: &Spec) -> u32 {
    let mut m = spec.inputs();
    let mut sum = 0u32;
    while m != 0 {
        let bit = m.trailing_zeros() as usize;
        sum = sum.wrapping_add(words.get(bit).map_or(0, |b| u32::from_le_bytes(*b)));
        m &= m - 1;
    }
    let mut deps = spec.deps;
    while deps != 0 {
        // Dependents of `ce` and `chars` stamp their output generations, not
        // when they last ran, so a quiet refresh leaves dependents fresh.
        let idx = match deps.trailing_zeros() as usize {
            c if c == ViewId::Ce as usize => CE_OUT_WORD,
            c if c == ViewId::Chars as usize => 64 + CHARS_OUT,
            d => 64 + d,
        };
        sum = sum.wrapping_add(words.get(idx).map_or(0, |b| u32::from_le_bytes(*b)));
        deps &= deps - 1;
    }
    sum
}

/// The generation a view refreshed at stamp `s` holds: `s + 1`, never 0.
pub const fn sealed(s: u32) -> u32 {
    match s.wrapping_add(1) {
        0 => 1,
        g => g,
    }
}

/// Whether `v` itself is fresh: built in this epoch and no input or direct
/// dependency's generation changed since its refresh (F1).
pub(super) fn own_fresh(dr: &DerivedRegions<'_>, v: ViewId) -> bool {
    let g = dr.view_generation(v as usize);
    g != 0 && g == sealed(stamp(dr, v.spec()))
}

/// Whether `v` and every view it depends on were built in this epoch and
/// match their current input stamps (the postcondition of [`pull`], even
/// when [`DYN`] is set so [`is_fresh`] conservatively returns `false`).
pub fn stamps_fresh(dr: &DerivedRegions<'_>, v: ViewId) -> bool {
    let need = closure(v);
    if dr.fresh() & u32::from(need) == u32::from(need) {
        return true;
    }
    ViewId::ALL
        .iter()
        .all(|&x| need & x.bit() == 0 || own_fresh(dr, x))
}

/// Whether a read of `v` now is current: `v` and every view it depends on are
/// fresh, so [`pull`] of `v` would do nothing (F8). A `ce` build that recorded
/// a dynamic static condition ([`DYN`], CR 611.3a) never takes the fast path,
/// since its condition reads a facet no stamp carries: neither does this.
pub fn is_fresh(dr: &DerivedRegions<'_>, v: ViewId) -> bool {
    let need = closure(v);
    if need & ViewId::Ce.bit() != 0 && dr.fresh_mask() & DYN != 0 {
        return false;
    }
    stamps_fresh(dr, v)
}

/// Facets of `inputs` whose slot (`seat` false) or seat (`seat` true) dirty
/// bits `v` may take now: those no other built view reads on the same side
/// while stale. A view never built yet or with an owed set holds none back (F9).
pub fn takeable(dr: &DerivedRegions<'_>, v: ViewId, inputs: FacetSet, seat: bool) -> FacetSet {
    takeable_fresh(dr, dr.fresh() as u8, v, inputs, seat)
}

#[inline(always)]
pub(super) fn takeable_fresh(
    dr: &DerivedRegions<'_>,
    fresh: u8,
    v: ViewId,
    inputs: FacetSet,
    seat: bool,
) -> FacetSet {
    if inputs == 0 {
        return 0;
    }
    // Only non-fresh views that can hold bits on this side need checking.
    let holders = if seat { SEAT_HOLDERS } else { SLOT_HOLDERS } & !v.bit() & !fresh;
    if holders == 0 {
        return inputs;
    }
    takeable_slow(dr, holders, inputs, seat)
}

#[inline(never)]
fn takeable_slow(
    dr: &DerivedRegions<'_>,
    mut holders: u8,
    inputs: FacetSet,
    seat: bool,
) -> FacetSet {
    let words = dr
        .generations
        .first_chunk::<{ 4 * (64 + VIEWS) }>()
        .and_then(|g| g.as_chunks::<4>().0.first_chunk::<{ 64 + VIEWS }>());
    let mut t = inputs;
    while holders != 0 && t != 0 {
        let i = holders.trailing_zeros() as usize;
        holders &= holders - 1;
        let Some(spec) = SPECS.get(i) else {
            continue;
        };
        let reads = if seat {
            spec.seat_inputs
        } else {
            spec.slot_inputs
        };
        if reads & t != 0 {
            let (g, st) = match words {
                Some(w) => (
                    w.get(64 + i).map_or(0, |b| u32::from_le_bytes(*b)),
                    stamp_arr(w, spec.id, spec),
                ),
                None => (dr.view_generation(i), stamp_in(dr, spec)),
            };
            if g != 0 && g != sealed(st) {
                t &= !reads;
            }
        }
    }
    t
}

const _: () = {
    let mut i = 0;
    let mut rest: &[Spec] = &SPECS;
    while let [s, tail @ ..] = rest {
        assert!(s.id as usize == i);
        // Dependency order: every dependency has a lower id.
        assert!((s.deps as u32) >> i == 0);
        // A view not built reads nothing, so it never holds a dirty bit back.
        assert!(s.built || s.inputs() == 0);
        // A trial puts the `CONTROL` generation back (`put_back_control`): no view may be keyed by it.
        assert!(s.inputs() & gx_state::event::facet::CONTROL == 0);
        i += 1;
        rest = tail;
    }
    assert!(i == COUNT);
    // View generations, the chars epoch and the fresh mask fit the 16 view
    // generations (D11) without overlapping.
    assert!(CHARS_EPOCH < FRESH_WORD && FRESH_WORD < VIEWS);
    assert!(CHARS_OUT < FRESH_WORD && CHARS_OUT != CHARS_EPOCH);
    assert!(CE_RECORDS == CHARS_OUT + 1 && CE_SEEN == CE_RECORDS + 1);
    assert!(TRIG_SEEN == CE_SEEN + 1 && REPL_SEEN == TRIG_SEEN + 1);
    assert!(REPL_SEEN < FRESH_WORD);
    assert!(gx_state::event::emit::SLOT_HIGH == REPL_SEEN + 1);
    assert!(gx_state::event::emit::SLOT_HIGH < FRESH_WORD);
    // gx-state's owed sets are the slot inputs of the views that own one.
    let [owed_trig, owed_repl, owed_sba] = gx_state::event::emit::OWED_READS;
    assert!(owed_index(ViewId::TrigIndex).is_some() && owed_index(ViewId::ReplIndex).is_some());
    assert!(owed_trig == ViewId::TrigIndex.spec().slot_inputs);
    assert!(owed_repl == ViewId::ReplIndex.spec().slot_inputs);
    assert!(owed_index(ViewId::SbaCand).is_some());
    assert!(owed_sba == ViewId::SbaCand.spec().slot_inputs);
    // gx-state's table of what each view reads (the fresh mask's source,
    // 03 "Incremental behaviour") is exactly these specs' inputs.
    let (mut reads, mut specs): (&[FacetSet], &[Spec]) = (&VIEW_READS, &SPECS);
    while let [r, reads_tail @ ..] = reads {
        let mine = match specs {
            [s, specs_tail @ ..] => {
                specs = specs_tail;
                s.inputs()
            }
            [] => 0,
        };
        assert!(*r == mine);
        reads = reads_tail;
    }
};

#[cfg(test)]
mod stamp_const_tests {
    use super::{SPECS, VIEWS, ViewId, stamp_arr, stamp_words};

    #[test]
    fn stamp_const_matches_stamp_words_for_every_view() {
        let mut words = [[0u8; 4]; 64 + VIEWS];
        let mut x = 0x9e37_79b9u32;
        for w in &mut words {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *w = x.to_le_bytes();
        }
        for spec in &SPECS {
            assert_eq!(
                stamp_arr(&words, spec.id, spec),
                stamp_words(&words, spec),
                "stamp_arr disagreed with stamp_words for {:?}",
                spec.id
            );
        }
        // Also verify all-zero and all-0xFF boundary arrays.
        let zeros = [[0u8; 4]; 64 + VIEWS];
        let ones = [[0xFFu8; 4]; 64 + VIEWS];
        for id in ViewId::ALL {
            let spec = id.spec();
            assert_eq!(stamp_arr(&zeros, id, spec), stamp_words(&zeros, spec));
            assert_eq!(stamp_arr(&ones, id, spec), stamp_words(&ones, spec));
        }
    }
}
