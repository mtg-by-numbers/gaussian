//! Canonical order (docs/hld/12-state-blob.md "Algorithms": canonical order,
//! "Decisions": ties in canonical order, "Scenarios"; issue #94): stores that
//! differ only in slots export the same bytes, ranks keep timestamp order
//! (CR 613.7) and are never merged, references follow their objects, and a
//! canonical blob round trips. `canon` and encode run armed and allocate
//! nothing.

gx_alloc::install!();

use gx_blob::{CanonError, StoreCodec};
use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, ability_group, bytes_to_words, pend, pending_to_bytes, stack_word,
    trig_put,
};
use gx_state::event::{Event, EventKind, emit, open_mark};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// A small seeded generator for the test's choices (not the engine's).
struct Pick(u64);
impl Pick {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A reference with its slot moved by `to` (incarnation 0: not an object).
fn moved(v: u32, to: &[u16]) -> u32 {
    let r = ObjRef::from_u32(v);
    if r.incarnation == 0 {
        return v;
    }
    ObjRef {
        slot: to[r.slot as usize],
        incarnation: r.incarnation,
    }
    .to_u32()
}

macro_rules! suite {
    ($m:ident, $n:literal) => {
        mod $m {
            use super::*;
            use gx_blob::canon::$m::{Work, canon};
            use gx_state::store::$m;

            type St = $m::Store;
            type Dv = $m::Derived;
            const N: usize = $n;
            const BF: u8 = zone::battlefield(N);

            fn em(g: &mut St, d: &mut Dv, ev: Event) {
                emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
            }

            /// A store with each seat's library and hand.
            fn base() -> (Box<St>, Box<Dv>) {
                let mut g = Box::new(St::EMPTY);
                g.set_rng(&Xoshiro256::from_seed(1));
                let mut d = Box::new(Dv::ZERO);
                let mut slot = 0u32;
                for s in 0..N {
                    for (z, k) in [(zone::library(s), 8), (zone::hand(s), 2)] {
                        for _ in 0..k {
                            create(&mut g, &mut d, slot, z, 100 + slot, s);
                            slot += 1;
                        }
                    }
                }
                (g, d)
            }

            /// The first slot `base` leaves free.
            const FIRST: u32 = 10 * N as u32;

            fn create(g: &mut St, d: &mut Dv, slot: u32, z: u8, card: u32, owner: usize) {
                let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b(card | (owner as u32) << 24);
                em(g, d, ev);
            }

            fn obj(g: &St, slot: u32) -> u32 {
                g.obj(slot as u16).unwrap().to_u32()
            }

            /// `canon` then encode, armed; also returns the CIx of each slot.
            fn export(g: &St) -> (Vec<u8>, Vec<usize>) {
                let mut w = Box::new(Work::ZERO);
                let mut out = Box::new(St::EMPTY);
                let mut buf = vec![0u8; St::BYTES];
                let armed = gx_alloc::check::arm();
                let c = canon(g, &mut w, &mut out).unwrap();
                let n = c.encode(&mut buf).unwrap();
                assert_eq!(armed.disarm(), 0, "canon and encode allocate nothing");
                buf.truncate(n);
                let cix = (0..$m::S).map(|s| w.cix(s).unwrap()).collect();
                (buf, cix)
            }

            /// Two identical tokens with different counters swap slots in a
            /// fork: equal blobs (12 "Scenarios": canonical order ignores slots).
            #[test]
            fn tokens_that_swap_slots_export_the_same_blob() {
                let blob = |first: u32, second: u32| {
                    let (mut g, mut d) = base();
                    for (slot, n) in [(first, 1), (second, 2)] {
                        create(&mut g, &mut d, slot, BF, 500, 0);
                        let ev = Event::new(EventKind::AddCounters, 1)
                            .with_a(obj(&g, slot))
                            .with_c(1 | n << 8);
                        em(&mut g, &mut d, ev);
                    }
                    export(&g).0
                };
                let a = blob(FIRST, FIRST + 1);
                let b = blob(FIRST + 1, FIRST);
                assert!(a == b, "a slot swap is invisible in the blob");
            }

            /// Two identical creatures entering at different times: the earlier
            /// sorts first, whatever its slot (CR 613.7).
            #[test]
            fn the_earlier_of_two_identical_creatures_sorts_first() {
                let run = |early: u32, late: u32| {
                    let (mut g, mut d) = base();
                    create(&mut g, &mut d, early, BF, 7, 1);
                    create(&mut g, &mut d, late, BF, 7, 1);
                    let (blob, cix) = export(&g);
                    assert!(cix[early as usize] < cix[late as usize], "earlier first");
                    blob
                };
                assert!(run(FIRST + 3, FIRST + 1) == run(FIRST + 1, FIRST + 3));
            }

            /// Timestamps of a creature pair and an effect between them, all after
            /// the base store's own stamps.
            fn with_effect(ts: [u32; 3]) -> (Box<St>, Vec<u8>, Vec<usize>) {
                let (mut g, mut d) = base();
                let (src, a, b) = (FIRST, FIRST + 1, FIRST + 2);
                create(&mut g, &mut d, src, BF, 99, 0);
                create(&mut g, &mut d, a, BF, 7, 1);
                create(&mut g, &mut d, b, BF, 7, 1);
                g.slots[src as usize].timestamp = 1;
                g.slots[a as usize].timestamp = ts[0];
                g.slots[b as usize].timestamp = ts[2];
                let mut r = gx_state::store::d06_layers::CeRecord::ZERO;
                r.src = obj(&g, src);
                r.ts = ts[1];
                r.routine = 3;
                r.layer = 6;
                g.ce[0] = r;
                g.ce_free[0] &= !1;
                let (blob, cix) = export(&g);
                (g, blob, cix)
            }

            /// Two creatures alike but for timestamps either side of an
            /// ability-removing effect keep their ranks relative to it: ranks
            /// are never merged (12 "Decisions": ties; CR 613.7).
            #[test]
            fn ranks_keep_their_place_around_an_effect() {
                let (_, a, cix) = with_effect([1000, 2000, 3000]);
                let (_, b, _) = with_effect([5000, 6000, 9000]);
                let (_, c, _) = with_effect([3000, 2000, 1000]);
                assert!(a == b, "only the order of timestamps reaches the blob");
                assert!(
                    a == c,
                    "identical creatures: which slot is earlier is noise"
                );
                let (_, d, _) = with_effect([3000, 1000, 4000]);
                assert!(a != d, "both after the effect is another game");
                let mut f = Box::new(St::EMPTY);
                f.decode(&a).unwrap();
                let ts = |s: u32| f.slots[cix[s as usize]].timestamp;
                let eff = f.ce[0].ts;
                assert!(
                    ts(FIRST + 1) < eff && eff < ts(FIRST + 2),
                    "ranks either side"
                );
                assert_eq!(f.header.next_ts, ts(FIRST + 2).max(eff) + 1);
            }

            /// An Aura on one of two identical creatures: refinement separates
            /// them, and the Aura's reference names its host's CIx.
            #[test]
            fn an_aura_separates_identical_creatures() {
                let run = |host: u32| {
                    let (mut g, mut d) = base();
                    let (x, y, aura) = (FIRST, FIRST + 1, FIRST + 2);
                    for s in [x, y] {
                        create(&mut g, &mut d, s, BF, 7, 2 % N);
                    }
                    create(&mut g, &mut d, aura, BF, 9, 2 % N);
                    for s in [x, y] {
                        g.slots[s as usize].timestamp = 50;
                    }
                    g.slots[aura as usize].attached = obj(&g, host);
                    g.slots[host as usize].attach_head = aura as u16 + 1;
                    let mut w = Box::new(Work::ZERO);
                    let mut out = Box::new(St::EMPTY);
                    canon(&g, &mut w, &mut out).unwrap();
                    assert_ne!(w.key(x as usize), w.key(y as usize), "refinement splits");
                    assert_eq!(w.rounds(), 4);
                    let (blob, cix) = export(&g);
                    let mut f = Box::new(St::EMPTY);
                    f.decode(&blob).unwrap();
                    let (h, a) = (cix[host as usize], cix[aura as usize]);
                    assert_eq!(
                        f.slots[a].attached as u16 as usize, h,
                        "Aura names its host"
                    );
                    assert_eq!(
                        f.slots[h].attach_head as usize,
                        a + 1,
                        "host names its Aura"
                    );
                    blob
                };
                assert!(run(FIRST) == run(FIRST + 1), "which twin wears it is noise");
            }

            /// Two creatures alike but for the turn their "until the end of your next turn" was made in
            /// (CR 611.2a) are not alike: one ends a turn cycle before the other. Nor are two whose effects
            /// last until different steps.
            #[test]
            fn the_turn_an_effect_was_made_in_separates_identical_creatures() {
                let run = |kind: u8, turns: [u32; 2]| {
                    let (mut g, mut d) = base();
                    for (k, until) in turns.into_iter().enumerate() {
                        let s = FIRST + k as u32;
                        create(&mut g, &mut d, s, BF, 7, 1);
                        g.slots[s as usize].timestamp = 50;
                        let mut r = gx_state::store::d06_layers::CeRecord::ZERO;
                        (r.src, r.scope, r.until) = (obj(&g, s), obj(&g, s), until);
                        (r.ts, r.routine, r.layer) = (60, 3, 6);
                        r.dur_kind = kind;
                        g.ce[k] = r;
                        g.ce_free[0] &= !(1 << k);
                    }
                    let mut w = Box::new(Work::ZERO);
                    let mut out = Box::new(St::EMPTY);
                    canon(&g, &mut w, &mut out).unwrap();
                    w.key(FIRST as usize) != w.key(FIRST as usize + 1)
                };
                use gx_state::event::emit::dur;
                for kind in [
                    dur::END_OF_YOUR_NEXT_TURN,
                    dur::UNTIL_STEP,
                    dur::END_OF_COMBAT_OF,
                    dur::DURING_NEXT_TURN_OF,
                    dur::DURING_ADDED_COMBAT,
                ] {
                    assert!(run(kind, [5, 9]) && run(kind, [9, 5]), "{kind}: the number tells them apart");
                    assert!(!run(kind, [5, 5]), "{kind}: and nothing else does");
                }
            }

            /// A random event of a folded kind (as tests/codec.rs).
            fn random_event(g: &St, p: &mut Pick) -> Event {
                let live = p.below(10 * N as u64 + 8) as u16;
                let a = g.obj(live).map_or(0, |r| r.to_u32());
                let seat = p.below(N as u64) as u8;
                let owner = g.slots[live as usize].owner() as usize;
                match p.below(8) {
                    0..=2 => {
                        let to = [
                            zone::hand(owner),
                            zone::graveyard(owner),
                            BF,
                            zone::exile(N),
                        ][p.below(4) as usize];
                        let pos = pack_dest(to, Pos::FromTop(p.below(4) as u16));
                        Event::zone_move(1, a, pos, Cause::Effect)
                    }
                    3 => Event::tap(1, a),
                    4 => Event::new(EventKind::MarkDamage, 1)
                        .with_a(a)
                        .with_c(p.below(6) as u32),
                    5 => Event::new(EventKind::AddCounters, 1)
                        .with_a(a)
                        .with_c((1 + p.below(6) as u32) | ((1 + p.below(4) as u32) << 8)),
                    6 => Event::shuffle(1, seat, 0, gx_state::event::SourceFlag::Rng),
                    _ => match g.obj(live) {
                        None => Event::zone_move(
                            1,
                            live as u32,
                            pack_dest(BF, Pos::Bottom),
                            Cause::Create,
                        )
                        .with_b(900 | (seat as u32) << 24),
                        Some(_) => {
                            Event::zone_move(1, a, pack_dest(zone::NONE, Pos::Top), Cause::Cease)
                        }
                    },
                }
            }

            /// `g` with its slots below the high-water mark permuted at random,
            /// every reference rewritten, and each unordered zone's segment
            /// shuffled (engine noise).
            fn permuted(g: &St, p: &mut Pick) -> Box<St> {
                let hi = g.header.slot_high as usize;
                let mut to: Vec<u16> = (0..$m::S as u16).collect();
                for i in (1..hi).rev() {
                    to.swap(i, p.below(i as u64 + 1) as usize);
                }
                let mut q = Box::new(*g);
                for s in 0..$m::S {
                    let mut r = g.slots[s];
                    r.attached = moved(r.attached, &to);
                    r.stack_source = moved(r.stack_source, &to);
                    for l in [&mut r.attach_head, &mut r.attach_next] {
                        if *l != 0 {
                            *l = to[*l as usize - 1] + 1;
                        }
                    }
                    q.slots[to[s] as usize] = r;
                    let free = zone::bit(&g.free, s);
                    zone::set_bit(&mut q.free, to[s] as usize, free);
                }
                for x in q.order.iter_mut().filter(|x| **x != zone::END) {
                    *x = to[*x as usize];
                }
                for z in 0..=255u8 {
                    let Some(h) = zone::header_of(&$m::ZONE_HEADER_IDX, z) else {
                        continue;
                    };
                    if zone::repositions(z, N) {
                        continue;
                    }
                    let (s, n) = (q.zones[h].start as usize, q.zones[h].len as usize);
                    for i in (1..n).rev() {
                        q.order.swap(s + i, s + p.below(i as u64 + 1) as usize);
                    }
                }
                for l in q.lki.iter_mut() {
                    (l.old, l.new_ref, l.attached) = (
                        moved(l.old, &to),
                        moved(l.new_ref, &to),
                        moved(l.attached, &to),
                    );
                }
                for t in q.targets.iter_mut() {
                    *t = ObjRef::from_u32(moved(t.to_u32(), &to));
                }
                for (i, c) in q.counter_spill.iter_mut().enumerate() {
                    if !zone::bit(&g.counter_free, i) {
                        c.slot = to[c.slot as usize];
                    }
                }
                // The targets of a held spell's image are references too, and so are the
                // objects a departed object had attached or was blocking.
                for (i, l) in g.lki.iter().enumerate() {
                    if zone::bit(&g.lki_free, i) {
                        continue;
                    }
                    let sp = &mut q.lki_spill;
                    gx_state::event::emit::lki_row_spell_retarget(l, sp, |v| moved(v, &to));
                    gx_state::event::emit::lki_row_objects_retarget(l, sp, |v| moved(v, &to));
                    gx_state::event::emit::lki_row_attacked_retarget(l, sp, |v| moved(v, &to));
                }
                q
            }

            /// A spell that left the stack under a copy ability is held in an
            /// `Lki` row whose `SPELL` entries name its targets (CR 608.2h): the
            /// canonical form renumbers the object target and leaves the player.
            #[test]
            fn a_held_spells_targets_follow_canonical_renumbering() {
                let build = |obj_slot: u32| {
                    let (mut g, mut d) = base();
                    for (slot, card) in [(FIRST, 7), (FIRST + 1, 8), (FIRST + 2, 9)] {
                        create(&mut g, &mut d, slot, BF, card, 0);
                    }
                    let target = ObjRef::from_u32(obj(&g, obj_slot)).to_u32();
                    let mut row = Lki::ZERO;
                    row.from = zone::stack(N);
                    row.to = zone::graveyard(0);
                    // The chain: entry 0 then entry 1, named as `id + 1`.
                    let at = core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, spill);
                    row.chars_copy[at..at + 2].copy_from_slice(&1u16.to_le_bytes());
                    g.lki[0] = row;
                    zone::set_bit(&mut g.lki_free, 0, false);
                    // Words: X and flags, routine and counts (two targets, no
                    // choices), a player (seat 2), then the object.
                    let w = [3u32 | 0x21 << 16, 7 | 2 << 22, 2, target];
                    for (i, chunk) in w.chunks(3).enumerate() {
                        let mut e = gx_state::store::d06_layers::LkiSpill {
                            next: if i == 0 { 1 } else { zone::END },
                            kind: gx_state::facts::lki_spill_kind::SPELL,
                            count: chunk.len() as u8,
                            items: [0; 6],
                        };
                        for (j, x) in chunk.iter().enumerate() {
                            e.items[2 * j] = *x as u16;
                            e.items[2 * j + 1] = (*x >> 16) as u16;
                        }
                        g.lki_spill[i] = e;
                    }
                    g.lki_spill_pool.used = 2;
                    g
                };
                let g = build(FIRST + 1);
                let (blob, cix) = export(&g);
                let mut p = Pick(0x1234_5678_9ABC_DEF1);
                let q = permuted(&g, &mut p);
                assert!(
                    export(&q).0 == blob,
                    "a permuted store with a held spell exports the same bytes"
                );
                let mut f = Box::new(St::EMPTY);
                f.decode(&blob).unwrap();
                let img = gx_state::event::emit::lki_row_spell(&f.lki[0], &f.lki_spill)
                    .expect("the image survives the blob");
                assert_eq!(img.targets()[0], 2, "a player stays a seat");
                assert_eq!(
                    gx_state::store::resolve(&f.slots, ObjRef::from_u32(img.targets()[1])),
                    Some(cix[(FIRST + 1) as usize] as u16),
                    "the object target resolves to its canonical slot"
                );
            }

            /// The image of an ability that left the stack names its source, and its choices and targets may
            /// name objects (CR 113.7a, 608.2h): the canonical form renumbers all three. Its rows keep their
            /// numbers, as those an ability on the stack holds do.
            #[test]
            fn a_held_abilitys_source_choices_and_targets_follow_canonical_renumbering() {
                use gx_state::facts::lki_spill_kind::{ABILITY, SPELL};
                let named = [FIRST + 1, FIRST, FIRST + 2];
                let (mut g, mut d) = base();
                for (slot, card) in [(FIRST, 7), (FIRST + 1, 8), (FIRST + 2, 9)] {
                    create(&mut g, &mut d, slot, BF, card, 0);
                }
                let [source, choice, target] =
                    named.map(|s| ObjRef::from_u32(obj(&g, s)).to_u32());
                let at = core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, spill);
                let mut row = Lki { from: zone::stack(N), refs: 1, ..Lki::ZERO };
                row.chars_copy[at..at + 2].copy_from_slice(&1u16.to_le_bytes());
                g.lki[0] = row;
                g.lki[1] = Lki { from: BF, refs: 1, ..Lki::ZERO };
                let half = |w: u32| [w as u16, (w >> 16) as u16];
                let entry = |next, kind, count, w: [u32; 3]| {
                    let [[a, b], [c, d], [e, f]] = w.map(half);
                    gx_state::store::d06_layers::LkiSpill {
                        next,
                        kind,
                        count,
                        items: [a, b, c, d, e, f],
                    }
                };
                // The paid object is row 1, named as 2. One target, one choice.
                g.lki_spill[0] = entry(1, ABILITY, 5, [source, 5, 2]);
                g.lki_spill[1] = entry(2, SPELL, 3, [3, 7 | 1 << 22 | 1 << 27, choice]);
                g.lki_spill[2] = entry(zone::END, SPELL, 1, [target, 0, 0]);
                g.lki_spill_pool.used = 3;
                for r in 0..2 {
                    zone::set_bit(&mut g.lki_free, r, false);
                }
                let (blob, cix) = export(&g);
                for seed in 1..=8u64 {
                    let mut p = Pick(0x1234_5678_9ABC_DEF1 ^ seed << 32);
                    let q = permuted(&g, &mut p);
                    assert!(export(&q).0 == blob, "the order of the slots is noise");
                }
                let mut f = Box::new(St::EMPTY);
                f.decode(&blob).unwrap();
                let a = gx_state::event::emit::lki_row_ability(&f.lki[0], &f.lki_spill)
                    .expect("the ability survives the blob");
                assert_eq!((a.amount, a.paid), (5, 2));
                let img = gx_state::event::emit::lki_row_spell(&f.lki[0], &f.lki_spill)
                    .expect("the image survives the blob");
                let slot = |v: u32| gx_state::store::resolve(&f.slots, ObjRef::from_u32(v));
                assert_eq!(
                    [a.source, img.choices()[0], img.targets()[0]].map(slot),
                    named.map(|s| Some(cix[s as usize] as u16))
                );
            }

            /// What was attached to an object that left, or what it was blocking, is held in
            /// its `Lki` row's spill entries by reference (CR 608.2h). Two equal stores with
            /// other slot orders export the same bytes, which of two twins is named is
            /// noise, and the decoded row names the same objects.
            #[test]
            fn objects_named_by_a_departed_object_follow_canonical_renumbering() {
                use gx_state::event::emit::{lki_row_attached, lki_row_blocked_by, lki_row_blocking};
                use gx_state::facts::lki_spill_kind::{ATTACHED, BLOCKED_BY, BLOCKING};
                for kind in [ATTACHED, BLOCKING, BLOCKED_BY] {
                    let build = |twin: u32| {
                        let (mut g, mut d) = base();
                        for (slot, card) in [(FIRST, 7), (FIRST + 1, 7), (FIRST + 2, 9)] {
                            create(&mut g, &mut d, slot, BF, card, 0);
                            g.slots[slot as usize].timestamp = 50;
                        }
                        let mut row = Lki::ZERO;
                        row.from = BF;
                        row.to = zone::graveyard(0);
                        let at = core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, spill);
                        row.chars_copy[at..at + 2].copy_from_slice(&1u16.to_le_bytes());
                        g.lki[0] = row;
                        zone::set_bit(&mut g.lki_free, 0, false);
                        let mut e = gx_state::store::d06_layers::LkiSpill {
                            next: zone::END,
                            kind,
                            count: 2,
                            items: [0; 6],
                        };
                        for (j, s) in [twin, FIRST + 2].into_iter().enumerate() {
                            let v = obj(&g, s);
                            (e.items[2 * j], e.items[2 * j + 1]) = (v as u16, (v >> 16) as u16);
                        }
                        g.lki_spill[0] = e;
                        g.lki_spill_pool.used = 1;
                        g
                    };
                    let g = build(FIRST);
                    let (blob, cix) = export(&g);
                    let mut p = Pick(0x1234_5678_9ABC_DEF1);
                    let q = permuted(&g, &mut p);
                    assert_ne!(
                        q.slots[FIRST as usize].card, g.slots[FIRST as usize].card,
                        "the permutation moved the twin"
                    );
                    assert!(export(&q).0 == blob, "kind {kind}: another slot order");
                    assert!(export(&build(FIRST + 1)).0 == blob, "kind {kind}: the twin");
                    let mut f = Box::new(St::EMPTY);
                    f.decode(&blob).unwrap();
                    let read = match kind {
                        ATTACHED => lki_row_attached,
                        _ => lki_row_blocking,
                    };
                    let (mut words, mut n, _) = read(&f.lki[0], &f.lki_spill);
                    if kind == BLOCKED_BY {
                        n = 0;
                        for w in lki_row_blocked_by(&f.lki[0], &f.lki_spill) {
                            (words[n], n) = (w, n + 1);
                        }
                    }
                    let at = |w: u32| gx_state::store::resolve(&f.slots, ObjRef::from_u32(w));
                    let want = [FIRST, FIRST + 2].map(|s| Some(cix[s as usize] as u16));
                    assert_eq!((n, [at(words[0]), at(words[1])]), (2, want), "kind {kind}");
                }
            }

            /// What an object that left was attacking is held beside its facts word (CR
            /// 608.2h): a planeswalker follows the canonical slots, a player stays a seat, and a
            /// row saved with no word, though it says whom the object was declared to attack,
            /// says nothing is known.
            #[test]
            fn what_a_departed_attacker_attacked_follows_canonical_renumbering() {
                use gx_state::event::emit::lki_row_attacked;
                let build = |hit: Option<u32>| {
                    let (mut g, mut d) = base();
                    for (slot, card) in [(FIRST, 7), (FIRST + 1, 9)] {
                        create(&mut g, &mut d, slot, BF, card, 0);
                    }
                    let mut row = Lki::ZERO;
                    row.from = BF;
                    row.to = zone::graveyard(0);
                    let at = core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, spill);
                    row.chars_copy[at..at + 2].copy_from_slice(&1u16.to_le_bytes());
                    g.lki[0] = row;
                    zone::set_bit(&mut g.lki_free, 0, false);
                    let facts = gx_state::facts::put(0, gx_state::facts::ATTACKED_SEAT, 2);
                    let word = |i: usize| (facts >> (16 * i)) as u16;
                    let w = match hit {
                        None => 0,
                        Some(s) if s < 4 => s + 1,
                        Some(s) => obj(&g, s) + 1,
                    };
                    g.lki_spill[0] = gx_state::store::d06_layers::LkiSpill {
                        next: zone::END,
                        kind: gx_state::facts::lki_spill_kind::FACTS,
                        count: 4,
                        items: [word(0), word(1), word(2), word(3), w as u16, (w >> 16) as u16],
                    };
                    g.lki_spill_pool.used = 1;
                    g
                };
                for hit in [None, Some(1), Some(FIRST + 1)] {
                    let g = build(hit);
                    let (blob, cix) = export(&g);
                    let mut p = Pick(0x1234_5678_9ABC_DEF1);
                    assert!(export(&permuted(&g, &mut p)).0 == blob, "{hit:?}: another order");
                    let mut f = Box::new(St::EMPTY);
                    f.decode(&blob).unwrap();
                    let got = lki_row_attacked(&f.lki[0], &f.lki_spill);
                    match hit {
                        Some(s) if s >= 4 => assert_eq!(
                            got.and_then(|w| gx_state::store::resolve(&f.slots, ObjRef::from_u32(w))),
                            Some(cix[s as usize] as u16),
                        ),
                        _ => assert_eq!(got, hit),
                    }
                }
            }

            /// A stack ability whose source has left holds an `Lki` row whose
            /// `attached` host is a reference edge: canon follows it and
            /// rewrites it to the host's CIx.
            #[test]
            fn stack_ability_lki_row_host_follows_canon_and_rewrites() {
                let build = |host: u32| {
                    let (mut g, mut d) = base();
                    let (x, y, src, abil) = (FIRST, FIRST + 1, FIRST + 2, FIRST + 3);
                    create(&mut g, &mut d, x, BF, 7, 0);
                    create(&mut g, &mut d, y, BF, 7, 0);
                    g.slots[x as usize].timestamp = 50;
                    g.slots[y as usize].timestamp = 50;
                    create(&mut g, &mut d, src, BF, 9, 0);
                    let old_src = obj(&g, src);
                    let host_ref = obj(&g, host);
                    // Source leaves the battlefield, then the ability naming it
                    // goes on the stack (CR 602.2a, 113.7a).
                    let leave = Event::zone_move(
                        1,
                        old_src,
                        pack_dest(zone::graveyard(0), Pos::Top),
                        Cause::Effect,
                    );
                    em(&mut g, &mut d, leave);
                    let push = Event::new(EventKind::PushAbility, 1)
                        .with_seat(0)
                        .with_a(abil)
                        .with_b(old_src)
                        .with_c(1);
                    em(&mut g, &mut d, push);
                    // The departure's row, attached to the host's old reference,
                    // held by the ability in `cast_flags` bits 0 to 12.
                    let mut row = Lki::ZERO;
                    row.old = old_src;
                    row.attached = host_ref;
                    row.from = BF;
                    row.to = zone::graveyard(0);
                    g.lki[0] = row;
                    zone::set_bit(&mut g.lki_free, 0, false);
                    g.slots[abil as usize].cast_flags = 1;
                    (g, x, y, abil)
                };

                let (g, x, y, abil) = build(FIRST);
                let (blob, cix) = export(&g);

                let mut p = Pick(0x9E37_79B9_7F4A_7C15);
                let q = permuted(&g, &mut p);
                assert_ne!(
                    q.slots[FIRST as usize].card, g.slots[FIRST as usize].card,
                    "permutation moved the host slot"
                );
                assert!(
                    export(&q).0 == blob,
                    "permuted store exports the same canonical bytes"
                );

                // Decode and read the row's host the way `held_lki_host` does.
                let mut f = Box::new(St::EMPTY);
                f.decode(&blob).unwrap();
                let row = (f.slots[cix[abil as usize]].cast_flags & 0x1FFF)
                    .checked_sub(1)
                    .expect("the ability holds a row");
                assert_eq!(
                    gx_state::store::resolve(
                        &f.slots,
                        ObjRef::from_u32(f.lki[usize::from(row)].attached)
                    ),
                    Some(cix[x as usize] as u16),
                    "the decoded row's host resolves to the host's canonical slot"
                );

                // Refinement splits identical twins by the row's host edge.
                let mut w = Box::new(Work::ZERO);
                let mut out = Box::new(St::EMPTY);
                canon(&g, &mut w, &mut out).unwrap();
                assert_ne!(
                    w.key(x as usize),
                    w.key(y as usize),
                    "refinement separates identical twins by the row's host"
                );
                let (g2, _, _, _) = build(FIRST + 1);
                assert!(
                    export(&g2).0 == blob,
                    "which twin is the row's host is noise"
                );
            }

            /// A stack ability about 33 objects, more than a short run word holds
            /// (CR 603.2c): the canonical order renames the entries where they are,
            /// so the word still names them, and the save reads back as the same 33.
            #[test]
            fn a_group_of_33_follows_canonical_renumbering() {
                let (mut g, mut d) = base();
                let ids: Vec<u32> = (FIRST..FIRST + 33).collect();
                for &i in &ids {
                    create(&mut g, &mut d, i, BF, 500 + (i * 7) % 33, 0);
                }
                let (src, abil) = (FIRST + 33, FIRST + 34);
                create(&mut g, &mut d, src, BF, 9, 0);
                let p = Pending {
                    source: obj(&g, src),
                    subject: obj(&g, FIRST),
                    ability: 1,
                    source_lki: NO_LKI,
                    subject_lki: NO_LKI,
                    ..Pending::ZERO
                };
                let mut w = [0u16; 128];
                assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
                w[TRIG_RECORD_WORDS] = 33;
                for (k, &i) in ids.iter().enumerate() {
                    let (raw, at) = (obj(&g, i), TRIG_RECORD_WORDS + 1 + 2 * k);
                    (w[at], w[at + 1]) = (raw as u16, (raw >> 16) as u16);
                }
                let ev = Event::new(EventKind::TriggerPend, 1).with_cause(pend::GROUP);
                let words = &w[..TRIG_RECORD_WORDS + 1 + 66];
                emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, words).unwrap();

                // Pending, then on the stack: each is saved and read back.
                for on_stack in [false, true] {
                    if on_stack {
                        let push = Event::new(EventKind::PushAbility, 2)
                            .with_seat(0)
                            .with_a(abil)
                            .with_b(obj(&g, src))
                            .with_c(1);
                        em(&mut g, &mut d, push);
                        let put = Event::new(EventKind::TriggerPut, 2)
                            .with_a(obj(&g, abil))
                            .with_cause(trig_put::PUT);
                        em(&mut g, &mut d, put);
                    }
                    let (blob, cix) = export(&g);
                    let mut f = Box::new(St::EMPTY);
                    f.decode(&blob).unwrap();
                    let word = if on_stack {
                        ability_group(&f.slots, &f.choices, cix[abil as usize]).unwrap().0
                    } else {
                        f.pending[0].group_at
                    };
                    let (first, n) = stack_word::run(word).unwrap();
                    assert_eq!(n, 33);
                    for (t, &i) in f.targets[first..first + n].iter().zip(&ids) {
                        assert_eq!(usize::from(t.slot), cix[i as usize]);
                        assert_eq!(f.slots[usize::from(t.slot)].card, g.slots[i as usize].card);
                        assert_eq!(f.slots[usize::from(t.slot)].incarnation, t.incarnation);
                    }
                    assert!(export(&f).0 == blob, "export(import(b)) == b");
                }
            }

            /// A spell with 40 targets, its run grown past 32 entries (CR 601.2c, #6670): the
            /// saved word names the same 40 in the same order.
            #[test]
            fn a_spell_with_40_targets_follows_canonical_renumbering() {
                let (mut g, mut d) = base();
                let ids: Vec<u32> = (FIRST..FIRST + 40).collect();
                let spell = FIRST + 40;
                for i in FIRST..=spell {
                    create(&mut g, &mut d, i, BF, 500, 0);
                }
                let a = obj(&g, spell);
                let push = Event::new(EventKind::PushSpell, 1).with_a(a);
                let o = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &push, &[]).unwrap();
                for (k, &i) in ids.iter().enumerate() {
                    let n = if k < 32 { 32 } else { 40 };
                    let ev = Event::new(EventKind::StackWord, 1)
                        .with_a(o.to_u32())
                        .with_b(obj(&g, i))
                        .with_c(stack_word::c(stack_word::TARGETS, k as u8, n));
                    em(&mut g, &mut d, ev);
                }
                let (blob, cix) = export(&g);
                let mut f = Box::new(St::EMPTY);
                f.decode(&blob).unwrap();
                let (first, n) = stack_word::run(f.slots[cix[spell as usize]].targets_at).unwrap();
                assert_eq!(n, 40);
                for (t, &i) in f.targets[first..first + n].iter().zip(&ids) {
                    assert_eq!(usize::from(t.slot), cix[i as usize]);
                    assert_eq!(f.slots[usize::from(t.slot)].incarnation, t.incarnation);
                }
                assert!(export(&f).0 == blob, "export(import(b)) == b");
                for k in 1..=3 {
                    let q = permuted(&g, &mut Pick(k));
                    assert!(export(&q).0 == blob, "a permutation is invisible");
                }
            }

            /// Generated stores (tests/codec.rs's events) with their slots
            /// permuted export the same bytes; a canonical blob imported into a
            /// fresh store exports the same bytes again (12 "Invariants":
            /// round trip, fork-blind).
            #[test]
            fn permuted_generated_stores_export_the_same_bytes() {
                for seed in 1..=4u64 {
                    let (mut g, mut d) = base();
                    let mut p = Pick(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    for _ in 0..300 {
                        let ev = random_event(&g, &mut p);
                        let _ = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]);
                    }
                    let (a, _) = export(&g);
                    for _ in 0..3 {
                        let q = permuted(&g, &mut p);
                        assert!(*q != *g || g.header.slot_high < 2);
                        assert!(export(&q).0 == a, "seed {seed}: a permutation is invisible");
                    }
                    let mut f = Box::new(St::EMPTY);
                    f.decode(&a).unwrap();
                    assert!(export(&f).0 == a, "seed {seed}: export(import(b)) == b");
                }
            }

            /// An L1 store is refused: its frames and undo records carry slot
            /// references whose rewrite is not built.
            #[test]
            fn an_open_mark_is_refused() {
                let (mut g, _) = base();
                open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                let mut w = Box::new(Work::ZERO);
                let mut out = Box::new(St::EMPTY);
                assert_eq!(canon(&g, &mut w, &mut out).err(), Some(CanonError::Mark));
            }

            /// The codec's order hook takes `canon`'s order only for the store
            /// it rewrote: the same order on the source is refused (F33).
            #[test]
            fn the_canonical_order_fits_only_its_store() {
                let (mut g, mut d) = base();
                create(&mut g, &mut d, FIRST + 1, BF, 7, 0);
                create(&mut g, &mut d, FIRST, BF, 7, 0);
                let mut w = Box::new(Work::ZERO);
                let mut out = Box::new(St::EMPTY);
                let c = canon(&g, &mut w, &mut out).unwrap();
                let mut buf = vec![0u8; St::BYTES];
                assert!(c.encode(&mut buf).is_ok());
                assert!(matches!(
                    g.encode_with(&c, &mut buf),
                    Err(gx_blob::CodecError::Order { .. })
                ));
            }

            /// CR 607.2a, 400.7, 607.2d: `LINK` (owner = exiled card, value = source tag),
            /// `HIDEAWAY` (owner = source, value = exiled card tag) and `CHOSEN_OBJECT`
            /// (owner = source, value = chosen creature tag) rows must rewrite the 12-bit
            /// slot inside `value` through canonical order while keeping its 4-bit
            /// incarnation; non-tag link rows and zero tags stay untouched.
            #[test]
            fn a_link_rows_source_tag_follows_canonical_renumbering() {
                use gx_blob::canon::link_tag;
                let exile = zone::exile(N);
                let (mut g, mut d) = base();
                // Place exiled cards in lower slots than battlefield permanents:
                // battlefield sorts before exile in canonical order, so both `src`
                // and `card_b` are guaranteed to move to different CIx slots.
                let (card_b, card_a, src, filler) = (FIRST, FIRST + 1, FIRST + 2, FIRST + 3);
                create(&mut g, &mut d, card_b, exile, 601, 1);
                create(&mut g, &mut d, card_a, exile, 600, 1);
                create(&mut g, &mut d, src, BF, 500, 0);
                create(&mut g, &mut d, filler, BF, 900, 0);
                // Also exercise incarnation 16 (low 4 bits == 0, non-zero slot).
                g.slots[src as usize].incarnation = 16;
                let filler_ref = obj(&g, filler);
                let src_ref = obj(&g, src);
                let card_a_ref = obj(&g, card_a);
                let card_b_ref = obj(&g, card_b);
                // Row 0: LINK orientation (card-link id 0) -> value holds src's tag.
                em(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::LinkSet, 1)
                        .with_a(card_a_ref)
                        .with_b(0u32 | u32::from(link_tag(src_ref)) << 16),
                );
                // Row 1: HIDEAWAY orientation (card-link id 1) -> value holds card_b's tag.
                em(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::LinkSet, 1)
                        .with_a(src_ref)
                        .with_b(1u32 | u32::from(link_tag(card_b_ref)) << 16),
                );
                // Row 2: tag-valued link id with zero tag -> stays 0.
                em(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::LinkSet, 1)
                        .with_a(filler_ref)
                        .with_b(2u32),
                );
                // Rows 3..=6: non-tag link ids (per-turn DAMAGE_SEAT, engine EXERT,
                // once-per-turn activation key, LOYALTY) -> value must not be rewritten.
                let raw_val = link_tag(src_ref);
                for (id, val) in [
                    (0x7E02u16, 0x102A),
                    (0x7F43u16, raw_val),
                    (0x8003u16, 0x0042),
                    (0xFFFFu16, 0x0007),
                ] {
                    em(
                        &mut g,
                        &mut d,
                        Event::new(EventKind::LinkSet, 1)
                            .with_a(src_ref)
                            .with_b(u32::from(id) | u32::from(val) << 16),
                    );
                }
                // Row 7: CHOSEN_OBJECT (id 0x7FCA) -> value holds card_a's tag.
                em(
                    &mut g,
                    &mut d,
                    Event::new(EventKind::LinkSet, 1)
                        .with_a(src_ref)
                        .with_b(0x7FCAu32 | u32::from(link_tag(card_a_ref)) << 16),
                );

                let (blob, cix) = export(&g);
                assert_ne!(cix[src as usize], src as usize, "source moved to a new CIx");
                assert_ne!(
                    cix[card_b as usize], card_b as usize,
                    "hidden card moved to a new CIx"
                );
                let mut f = Box::new(St::EMPTY);
                f.decode(&blob).unwrap();

                let want_src_tag = link_tag(
                    ObjRef {
                        slot: cix[src as usize] as u16,
                        incarnation: ObjRef::from_u32(src_ref).incarnation,
                    }
                    .to_u32(),
                );
                let want_card_b_tag = link_tag(
                    ObjRef {
                        slot: cix[card_b as usize] as u16,
                        incarnation: ObjRef::from_u32(card_b_ref).incarnation,
                    }
                    .to_u32(),
                );
                let want_card_a_tag = link_tag(
                    ObjRef {
                        slot: cix[card_a as usize] as u16,
                        incarnation: ObjRef::from_u32(card_a_ref).incarnation,
                    }
                    .to_u32(),
                );
                // Row 0: LINK
                assert_eq!(
                    ObjRef::from_u32(f.links[0].owner).slot as usize,
                    cix[card_a as usize]
                );
                assert_eq!(
                    f.links[0].value, want_src_tag,
                    "LINK row value names source's canonical slot and incarnation"
                );
                // Row 1: HIDEAWAY
                assert_eq!(
                    ObjRef::from_u32(f.links[1].owner).slot as usize,
                    cix[src as usize]
                );
                assert_eq!(
                    f.links[1].value, want_card_b_tag,
                    "HIDEAWAY row value names exiled card's canonical slot and incarnation"
                );
                // Row 2: zero tag stays zero
                assert_eq!(f.links[2].value, 0, "zero tag stays zero");
                // Rows 3..=6: non-tag ids keep their exact values
                assert_eq!(f.links[3].value, 0x102A);
                assert_eq!(f.links[4].value, raw_val);
                assert_eq!(f.links[5].value, 0x0042);
                assert_eq!(f.links[6].value, 0x0007);
                // Row 7: CHOSEN_OBJECT
                assert_eq!(
                    ObjRef::from_u32(f.links[7].owner).slot as usize,
                    cix[src as usize]
                );
                assert_eq!(
                    f.links[7].value, want_card_a_tag,
                    "CHOSEN_OBJECT row value names the chosen creature's canonical slot and incarnation"
                );
            }

            /// CR 400.7, 611.2a: a row about a player's next untap step outlives the object that wrote
            /// it, whose slot another object takes. Which slot that was is no part of the game: the
            /// canonical bytes are the same, once and after a save and a load, with two such rows too.
            #[test]
            fn a_row_about_the_game_forgets_the_slot_of_its_gone_writer() {
                let build = |writers: [u32; 2]| {
                    let (mut g, mut d) = base();
                    for (i, s) in [FIRST, FIRST + 1, FIRST + 2].into_iter().enumerate() {
                        create(&mut g, &mut d, s, BF, 500 + i as u32, 0);
                    }
                    for (w, value) in writers.into_iter().zip([0x0008u32, 0x8011]) {
                        let owner = obj(&g, w);
                        em(
                            &mut g,
                            &mut d,
                            Event::new(EventKind::LinkSet, 1)
                                .with_a(owner)
                                .with_b(0x7C02 | value << 16)
                                .with_cause(gx_state::event::emit::LINK_BY_VALUE),
                        );
                    }
                    // Another object is in each writer's old slot.
                    for s in [FIRST, FIRST + 1, FIRST + 2] {
                        g.slots[s as usize].incarnation = 7;
                    }
                    export(&g).0
                };
                let a = build([FIRST, FIRST + 1]);
                assert!(a == build([FIRST + 2, FIRST]), "the writers' slots");
                assert!(a == build([FIRST + 1, FIRST + 1]), "one slot for both");
                let mut f = Box::new(St::EMPTY);
                f.decode(&a).unwrap();
                assert_eq!((f.links[0].value, f.links[1].value), (0x0008, 0x8011));
                assert!(export(&f).0 == a, "after a load");
            }

            /// CR 607.2a: two slot layouts of one linked state (both `LINK` and
            /// `HIDEAWAY` orientations, plus a twin permanent distinguished only by
            /// its link) export byte-for-byte identical canonical blobs.
            #[test]
            fn canonical_bytes_equal_for_two_slot_layouts_of_one_linked_state() {
                use gx_blob::canon::link_tag;
                let exile = zone::exile(N);
                let build = |src: u32, twin: u32, card_a: u32, card_b: u32| {
                    let (mut g, mut d) = base();
                    create(&mut g, &mut d, src, BF, 500, 0);
                    create(&mut g, &mut d, twin, BF, 500, 0);
                    g.slots[src as usize].timestamp = 50;
                    g.slots[twin as usize].timestamp = 50;
                    create(&mut g, &mut d, card_a, exile, 600, 1);
                    create(&mut g, &mut d, card_b, exile, 600, 1);
                    g.slots[card_a as usize].timestamp = 60;
                    g.slots[card_b as usize].timestamp = 60;
                    let src_ref = obj(&g, src);
                    let card_a_ref = obj(&g, card_a);
                    let card_b_ref = obj(&g, card_b);
                    // LINK row: card_a -> src
                    em(
                        &mut g,
                        &mut d,
                        Event::new(EventKind::LinkSet, 1)
                            .with_a(card_a_ref)
                            .with_b(0u32 | u32::from(link_tag(src_ref)) << 16),
                    );
                    // HIDEAWAY row: src -> card_b
                    em(
                        &mut g,
                        &mut d,
                        Event::new(EventKind::LinkSet, 1)
                            .with_a(src_ref)
                            .with_b(1u32 | u32::from(link_tag(card_b_ref)) << 16),
                    );
                    export(&g).0
                };
                let a = build(FIRST, FIRST + 1, FIRST + 2, FIRST + 3);
                let b = build(FIRST + 3, FIRST + 2, FIRST + 1, FIRST);
                assert!(
                    a == b,
                    "two slot layouts of one linked state export the same canonical bytes"
                );
                let mut f = Box::new(St::EMPTY);
                f.decode(&a).unwrap();
                assert!(export(&f).0 == a, "canonical linked blob round-trips");
            }
        }
    };
}

suite!(n2, 2);
suite!(n4, 4);
suite!(n8, 8);

/// About 400 objects at four seats: libraries, hands, a battlefield with
/// Auras, graveyards. `GX_CANON_RUNS` (default 1) repeats `canon` so an
/// instruction counter can difference two run counts (12 "Cost and
/// allocation": about 200,000 instructions).
#[test]
fn canon_of_four_hundred_objects() {
    use gx_blob::canon::n4::{Work, canon};
    use gx_state::store::n4::{Derived, Store};
    let mut g = Box::new(Store::EMPTY);
    let mut d = Box::new(Derived::ZERO);
    let mut slot = 0u32;
    let mut put = |g: &mut Store, z: u8, card: u32, s: usize| {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card | (s as u32) << 24);
        emit::<NoJournal, (), Store>(g, &mut d, &mut (), &ev, &[]).unwrap();
        slot += 1;
        slot - 1
    };
    for s in 0..4 {
        for i in 0..60 {
            put(&mut g, zone::library(s), 1000 + i, s);
        }
        for i in 0..7 {
            put(&mut g, zone::hand(s), 2000 + i, s);
        }
        for i in 0..8 {
            put(&mut g, zone::graveyard(s), 3000 + i, s);
        }
        for i in 0..25 {
            let c = put(&mut g, zone::battlefield(4), 4000 + i % 5, s);
            if i % 5 == 4 {
                let host = g.obj((c - 1) as u16).unwrap().to_u32();
                g.slots[c as usize].attached = host;
                g.slots[c as usize - 1].attach_head = c as u16 + 1;
            }
        }
    }
    assert_eq!(gx_blob::schema::n4::objects(&g), 400);
    let runs: usize = std::env::var("GX_CANON_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let mut w = Box::new(Work::ZERO);
    let mut out = Box::new(Store::EMPTY);
    let armed = gx_alloc::check::arm();
    for _ in 0..runs {
        canon(std::hint::black_box(&g), &mut w, &mut out).unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.edges(), 20);
}

/// Per-turn granted activated ability marks (`ACT_ONCE_TURN_GRANT`,
/// `ACT_COUNT_GRANT`, `ACT_TALLY_GRANT`) rewrite their low 13 timestamp
/// bits to canonical ranks, clear ended grants' timestamp bits, and export
/// identical canonical bytes across raw timestamp shifts (CR 602.5c, 613.7).
#[test]
fn per_turn_grant_links_rewrite_timestamps_to_ranks() {
    use gx_blob::canon::n4::{Work, canon};
    use gx_state::store::n4::{Derived, Store};

    let build = |shift: u32| -> (Vec<u8>, Box<Store>) {
        let mut g = Box::new(Store::EMPTY);
        let mut d = Box::new(Derived::ZERO);
        let put = |g: &mut Store, d: &mut Derived, id: u32, card: u32| {
            let ev = Event::zone_move(0, id, pack_dest(zone::battlefield(4), Pos::Bottom), Cause::Create)
                .with_b(card);
            emit::<NoJournal, (), Store>(g, d, &mut (), &ev, &[]).unwrap()
        };
        let holder = put(&mut g, &mut d, 1, 100);
        let giver = put(&mut g, &mut d, 2, 101);
        g.slots[usize::from(holder.slot)].timestamp = 10u32.wrapping_add(shift);
        g.slots[usize::from(giver.slot)].timestamp = 25u32.wrapping_add(shift);
        let live_ts = (g.slots[usize::from(giver.slot)].timestamp as u16) & 0x1FFF;
        let dead_ts = (99u32.wrapping_add(shift) as u16) & 0x1FFF;
        let older_ts = (98u32.wrapping_add(shift) as u16) & 0x1FFF;
        // Write one live and one ended row for each per-turn ts-valued grant id class.
        let rows: [(u16, u16); 7] = [
            (0x7E0F, (1u16 << 13) | live_ts),  // ACT_ONCE_TURN_GRANT live
            (0x7E0F, (1u16 << 13) | dead_ts),  // ACT_ONCE_TURN_GRANT ended
            (0x7E28, (2u16 << 13) | live_ts),  // ACT_COUNT_GRANT_0 live
            (0x7E2F, (2u16 << 13) | dead_ts),  // ACT_COUNT_GRANT_7 ended
            (0x7EB0, (3u16 << 13) | live_ts),  // ACT_TALLY_GRANT_0 live
            (0x7EB3, (3u16 << 13) | dead_ts),  // ACT_TALLY_GRANT_3 ended
            (0x7EC0, (3u16 << 13) | older_ts), // ACT_TALLY_OF, ended before it
        ];
        for (link, value) in rows {
            let ev = Event::new(gx_state::event::EventKind::LinkSet, 0)
                .with_a(holder.to_u32())
                .with_b(u32::from(link) | (u32::from(value) << 16))
                .with_cause(gx_state::event::emit::LINK_BY_VALUE);
            emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        }
        let mut w = Box::new(Work::ZERO);
        let mut out = Box::new(Store::EMPTY);
        let mut buf = vec![0u8; 1 << 20];
        let n = {
            let order = canon(&g, &mut w, &mut out).unwrap();
            order.encode(&mut buf).unwrap()
        };
        buf.truncate(n);
        (buf, out)
    };

    let (base, out) = build(0);
    // Live giver got canonical rank 2 (holder rank 1, giver rank 2); ended rows got 0.
    let vals: Vec<(u16, u16)> = out
        .links
        .iter()
        .enumerate()
        .filter(|(i, _)| (out.links_free[i / 32] >> (i % 32)) & 1 == 0)
        .map(|(_, r)| (r.link, r.value))
        .collect();
    assert!(vals.contains(&(0x7E0F, (1 << 13) | 2)), "{vals:?}");
    assert!(vals.contains(&(0x7E0F, 1 << 13)), "{vals:?}");
    assert!(vals.contains(&(0x7E28, (2 << 13) | 2)), "{vals:?}");
    assert!(vals.contains(&(0x7E2F, 2 << 13)), "{vals:?}");
    assert!(vals.contains(&(0x7EB0, (3 << 13) | 2)), "{vals:?}");
    // Two ended grants whose uses are counted stay apart (CR 602.2, 113.7a): the youngest is the highest.
    assert!(vals.contains(&(0x7EB3, (3 << 13) | 0x1FFF)), "{vals:?}");
    assert!(vals.contains(&(0x7EC0, (3 << 13) | 0x1FFE)), "{vals:?}");

    for shift in [1u32, 0x2345, 0x12345] {
        let (other, _) = build(shift);
        assert!(base == other, "shift {shift:#x} must export identical canonical bytes");
    }
}

/// CR 707.10, 608.2h: save and load (`encode` + `decode`) while a copy trigger waits on a
/// countered spell's held image preserves the paid-cost LKI row and its reference count, and
/// copying from the loaded state transfers the paid row and frees everything cleanly.
#[test]
fn held_spell_paid_row_survives_save_and_load() {
    use gx_state::event::emit::{
        TRIG_LKI_WORDS, copies::copy_cause, group_lki_cause, lki_row_ability, lki_to_bytes,
    };
    use gx_state::event::EventKind as K;
    use gx_state::store::n4::{Derived, Store};

    let mut g = Box::new(Store::EMPTY);
    let mut d = Box::new(Derived::ZERO);
    let ev = Event::zone_move(
        0,
        ObjRef {
            slot: 2,
            incarnation: 0,
        }
        .to_u32(),
        pack_dest(zone::stack(4), Pos::Top),
        Cause::Create,
    )
    .with_b(7);
    let spell = emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    g.slots[2].pile = 6; // paid LKI row 5 (1-based)
    g.slots[2].cast_flags = 0x0005;
    g.lki_free[0] &= !(1u32 << 5);
    g.lki[5] = Lki {
        old: 0x0001_0007,
        from: zone::battlefield(4),
        to: zone::graveyard(0),
        refs: 1,
        ..Lki::ZERO
    };
    // Pending copy trigger watching `spell` via a 1-entry targets run.
    g.targets_free[0] &= !1;
    g.targets[0] = spell;
    g.pending_free[0] &= !1;
    g.pending[0] = Pending {
        source: 0x0001_0001,
        ability: 1,
        subject: spell.to_u32(),
        group_at: stack_word::at(0, 1),
        controller: 0,
        ..Pending::ZERO
    };
    // Original spell leaves the stack (countered) while copy trigger is waiting.
    let rec = Lki {
        old: spell.to_u32(),
        from: zone::stack(4),
        ..Lki::ZERO
    };
    let mut w = [0u16; TRIG_LKI_WORDS];
    assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
    let leave = Event::new(K::GroupLki, 1)
        .with_cause(group_lki_cause::PENDING | group_lki_cause::SPELL)
        .with_c(0);
    emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &leave, &w).unwrap();
    let pop = Event::zone_move(
        2,
        spell.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Counter,
    );
    emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &pop, &[]).unwrap();
    assert_eq!(g.lki[5].refs, 1, "held spell image holds paid row before save");

    // Save and load in the middle, with the copy trigger still waiting.
    let mut buf = vec![0u8; 1 << 20];
    let n = Store::encode(&g, &mut buf).unwrap();
    let mut loaded = Box::new(Store::EMPTY);
    Store::decode(&mut loaded, &buf[..n]).unwrap();
    assert_eq!(loaded.lki[5].refs, 1, "paid row held after load");
    let extra = lki_row_ability(&loaded.lki[0], &loaded.lki_spill).expect("held spell extra");
    assert_eq!((extra.source, extra.paid), (0, 6));

    // Copy from the loaded state's held image, then drop trigger and resolve copy.
    let dst = ObjRef {
        slot: 3,
        incarnation: loaded.slots[3].incarnation,
    };
    let copy_ev = Event::new(K::CopyStack, 3)
        .with_a(dst.to_u32())
        .with_b(spell.to_u32())
        .with_seat(0)
        .with_cause(copy_cause::HELD);
    let copy_obj =
        emit::<NoJournal, (), Store>(&mut loaded, &mut d, &mut (), &copy_ev, &[]).unwrap();
    assert_eq!(loaded.slots[3].pile, 6);
    assert_eq!(loaded.lki[5].refs, 2);
    let drop = Event::new(K::TriggerPut, 4)
        .with_cause(trig_put::DROP)
        .with_c(0);
    emit::<NoJournal, (), Store>(&mut loaded, &mut d, &mut (), &drop, &[]).unwrap();
    assert_eq!(loaded.lki[5].refs, 1);
    let pop_copy = Event::zone_move(
        5,
        copy_obj.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Resolve,
    );
    emit::<NoJournal, (), Store>(&mut loaded, &mut d, &mut (), &pop_copy, &[]).unwrap();
    assert_ne!(loaded.lki_free[0] & (1u32 << 5), 0, "paid row freed");
    assert_eq!(loaded.lki_spill_pool.used, 0, "no spill entry leaked");
}
