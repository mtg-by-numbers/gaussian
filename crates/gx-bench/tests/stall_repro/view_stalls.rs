//! #3883: the three lockstep round-19 two-seat View capacity stalls, replayed
//! from their pre-stall state blobs (`stall_repro/blob.rs`), with exact demand
//! measurements for the three overflowing view capacities:
//!
//! - `r19-g000600345` (k=226, turn 17): `View(chars)` — started multi-part
//!   continuous effects (`Walk::fixed`, cap 63; demand 64, +1 over cap;
//!   64 `CeRecord` effects with L6 + L7c parts, 129 `ce` entries total).
//! - `r19-g000601081` (k=450, turn 42): `View(chars)` — layer-4 dependency
//!   ordering (`dep::MAX`, cap 32; demand 34 L4 entries, +2 over cap, from
//!   only 12 distinct effects: 11 records x 3 L4 parts + 1 static).
//! - `r19-g000601106` (k=13, turn 5): `View(sbacand)` — per-permanent activated
//!   abilities (`act_sets::INLINE_ABILITIES`, cap 8; demand up to 12 on one
//!   permanent — 2 own + 10 granted mana abilities, +4 over cap; four
//!   battlefield permanents exceed cap 8 with 10..=12 abilities).

use std::collections::BTreeSet;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::Pool as CardPool;
use gx_view::act_sets::{INLINE_ABILITIES, granted_abilities, own_count};
use gx_view::ce;
use gx_view::ce::part::layer;
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

use super::blob;

/// The three #3883 round-19 view-stall regression blobs.
const BLOBS: [(&str, &[u8]); 3] = [
    ("r19-g000600345", include_bytes!("r19-g000600345.blob")),
    ("r19-g000601081", include_bytes!("r19-g000601081.blob")),
    ("r19-g000601106", include_bytes!("r19-g000601106.blob")),
];

#[test]
fn issue_3883_view_stalls_reach_next_decision() {
    let pool = match CardPool::load() {
        Ok(p) => p,
        Err(Missing::Absent) => {
            println!("stall_repro: SKIP: card data is absent");
            return;
        }
        Err(e) => panic!("{e:?}"),
    };

    // 1. g000600345: View(chars) — started multi-part continuous effects vs Walk::fixed (63).
    {
        let r = blob::read(BLOBS[0].1).expect("r19-g000600345 reads");
        let l = blob::program(&pool, &r.ids).expect("r19-g000600345 links");
        let out = blob::replay_derived(&r, &l).expect("r19-g000600345 replays");
        let again = blob::replay_derived(&r, &l).expect("r19-g000600345 replays twice");
        assert_eq!(out.outcome, Err("it posed the next decision".to_owned()));
        assert_eq!(again.outcome, out.outcome);
        let v = out.derived.view();
        let total_entries = ce::count(&v);
        let mut multi_effects = BTreeSet::new();
        let mut multi_from_records = BTreeSet::new();
        let mut multi_from_statics = BTreeSet::new();
        let mut layer_counts = [0usize; 16];
        for e in ce::entries(&v) {
            if let Some(c) = layer_counts.get_mut(usize::from(e.layer)) {
                *c += 1;
            }
            if e.flags & ce::flag::MULTI != 0 {
                multi_effects.insert(e.effect);
                if e.record == ce::NO_RECORD {
                    multi_from_statics.insert(e.effect);
                } else {
                    multi_from_records.insert(e.effect);
                }
            }
        }
        println!(
            "r19-g000600345: ce_entries={total_entries} multi_effects={} (records={}, statics={}) cap=63 layers={layer_counts:?}",
            multi_effects.len(),
            multi_from_records.len(),
            multi_from_statics.len(),
        );
        assert!(
            multi_effects.len() > 63,
            "expected >63 multi-part effects, got {}",
            multi_effects.len()
        );
    }

    // 2. g000601081: View(chars) — layer-4 dependency ordering vs dep::MAX (32).
    {
        let r = blob::read(BLOBS[1].1).expect("r19-g000601081 reads");
        let l = blob::program(&pool, &r.ids).expect("r19-g000601081 links");
        let out = blob::replay_derived(&r, &l).expect("r19-g000601081 replays");
        let again = blob::replay_derived(&r, &l).expect("r19-g000601081 replays twice");
        assert_eq!(out.outcome, Err("it posed the next decision".to_owned()));
        assert_eq!(again.outcome, out.outcome);
        let v = out.derived.view();
        let total_entries = ce::count(&v);
        let mut l4_total = 0usize;
        let mut l4_cda = 0usize;
        let mut l4_effects = BTreeSet::new();
        let mut l4_records = 0usize;
        let mut l4_statics = 0usize;
        let mut layer_counts = [0usize; 16];
        for e in ce::entries(&v) {
            if let Some(c) = layer_counts.get_mut(usize::from(e.layer)) {
                *c += 1;
            }
            if e.layer == layer::L4 {
                l4_total += 1;
                if e.flags & ce::flag::CDA != 0 {
                    l4_cda += 1;
                }
                l4_effects.insert(e.effect);
                if e.record == ce::NO_RECORD {
                    l4_statics += 1;
                } else {
                    l4_records += 1;
                }
            }
        }
        println!(
            "r19-g000601081: ce_entries={total_entries} L4_entries={l4_total} (cda={l4_cda}, non_cda={}, distinct_effects={}, records={l4_records}, statics={l4_statics}) cap=32 layers={layer_counts:?}",
            l4_total - l4_cda,
            l4_effects.len(),
        );
        assert!(
            l4_total > 32,
            "expected >32 L4 entries, got {l4_total}"
        );
    }

    // 3. g000601106: View(sbacand) — per-permanent activated abilities vs INLINE_ABILITIES (8).
    {
        let r = blob::read(BLOBS[2].1).expect("r19-g000601106 reads");
        let l = blob::program(&pool, &r.ids).expect("r19-g000601106 links");
        let out = blob::replay_derived(&r, &l).expect("r19-g000601106 replays");
        let again = blob::replay_derived(&r, &l).expect("r19-g000601106 replays twice");
        assert_eq!(out.outcome, Err("it posed the next decision".to_owned()));
        assert_eq!(again.outcome, out.outcome);
        let f = out.store.facts();
        let v = out.derived.view();
        let mut max_total = 0usize;
        for si in 0..f.slot_high {
            let s = &f.slots[si];
            if s.zone != gx_state::zone::battlefield(f.n) {
                continue;
            }
            let face = chars::ability_face(&l.book, chars::copies(v.ce_orders), s, v.chars, si);
            let own = face.map_or(0, |(card, f_idx)| own_count(&l.book, card, f_idx));
            let granted: Vec<_> = granted_abilities(&l.book, &v, si).collect();
            let total = usize::from(own) + granted.len();
            if total > usize::from(INLINE_ABILITIES) {
                let mana = granted.iter().filter(|a| a.mana).count();
                let nonmana = granted.len() - mana;
                println!(
                    "r19-g000601106: slot={si} own={own} granted={} (mana={mana}, nonmana={nonmana}) total={total} cap={}",
                    granted.len(),
                    INLINE_ABILITIES,
                );
            }
            max_total = max_total.max(total);
        }
        assert!(
            max_total > usize::from(INLINE_ABILITIES),
            "expected >{} abilities on a permanent, got {max_total}",
            INLINE_ABILITIES
        );
    }
}
