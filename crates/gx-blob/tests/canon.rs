//! Canonical order (docs/hld/12-state-blob.md "Algorithms": canonical order,
//! "Decisions": ties in canonical order, "Scenarios"; issue #94): stores that
//! differ only in slots export the same bytes, ranks keep timestamp order
//! (CR 613.7) and are never merged, references follow their objects, and a
//! canonical blob round trips. `canon` and encode run armed and allocate
//! nothing.

gx_alloc::install!();

use gx_blob::{CanonError, StoreCodec};
use gx_state::event::emit::stack_word;
use gx_state::event::{Event, EventKind, emit, open_mark};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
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
                        create(&mut g, &mut d, s, BF, 7, 2);
                    }
                    create(&mut g, &mut d, aura, BF, 9, 2);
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
                for (i, c) in q.counter_spill.iter_mut().enumerate() {
                    if !zone::bit(&g.counter_free, i) {
                        c.slot = to[c.slot as usize];
                    }
                }
                for s in g.slots.iter() {
                    if s.stack_source != 0
                        && let Some((first, count)) = stack_word::run(s.choice_at)
                        && matches!(count, 13 | 14)
                        && let Some(w) = q.choices.get_mut(first + 12)
                    {
                        *w = moved(*w, &to);
                    }
                }
                q
            }

            /// A stack ability's source-LKI snapshot in `choices` (13 words, or
            /// 14 with a trailing event-group word) stores the departed source's
            /// `attached` host in word 12: canon follows it as an edge and
            /// rewrites it to the host's CIx (issue #1268 finding 1).
            #[test]
            fn stack_ability_snap_host_follows_canon_and_rewrites() {
                let build = |host: u32, run_len: usize| {
                    let (mut g, mut d) = base();
                    let (x, y, src, abil) = (FIRST, FIRST + 1, FIRST + 2, FIRST + 3);
                    create(&mut g, &mut d, x, BF, 7, 0);
                    create(&mut g, &mut d, y, BF, 7, 0);
                    g.slots[x as usize].timestamp = 50;
                    g.slots[y as usize].timestamp = 50;
                    create(&mut g, &mut d, src, BF, 9, 0);
                    let old_src = obj(&g, src);
                    let host_ref = obj(&g, host);
                    // Source leaves the battlefield before the ability resolves.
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
                    let abil_ref = obj(&g, abil);
                    for i in 0..run_len {
                        let word = match i {
                            12 => host_ref,
                            13 => 0x0001_0001,
                            _ => (i as u32) + 1,
                        };
                        let ev = Event::new(EventKind::StackWord, 1)
                            .with_a(abil_ref)
                            .with_b(word)
                            .with_c(stack_word::c(stack_word::CHOICES, i as u8, run_len as u8));
                        em(&mut g, &mut d, ev);
                    }
                    (g, x, y, abil)
                };

                for run_len in [13usize, 14] {
                    let (g, x, y, abil) = build(FIRST, run_len);
                    let (blob, cix) = export(&g);

                    let mut p = Pick(0x9E37_79B9_7F4A_7C15 ^ run_len as u64);
                    let q = permuted(&g, &mut p);
                    assert_ne!(
                        q.slots[FIRST as usize].card, g.slots[FIRST as usize].card,
                        "permutation moved the host slot"
                    );
                    assert!(
                        export(&q).0 == blob,
                        "run_len {run_len}: permuted store exports the same canonical bytes"
                    );

                    // Decode and perform a `held_lki_host`-style read of word 12.
                    let mut f = Box::new(St::EMPTY);
                    f.decode(&blob).unwrap();
                    let top = f.slots[cix[abil as usize]];
                    let (first, count) = stack_word::run(top.choice_at).unwrap();
                    assert_eq!(count, run_len);
                    let host_word = f.choices[first + 12];
                    assert_eq!(
                        gx_state::store::resolve(&f.slots, ObjRef::from_u32(host_word)),
                        Some(cix[x as usize] as u16),
                        "run_len {run_len}: decoded word 12 resolves to host's canonical slot"
                    );

                    // Refinement splits identical twins by the snapshot host edge.
                    let mut w = Box::new(Work::ZERO);
                    let mut out = Box::new(St::EMPTY);
                    canon(&g, &mut w, &mut out).unwrap();
                    assert_ne!(
                        w.key(x as usize),
                        w.key(y as usize),
                        "run_len {run_len}: refinement separates identical twins by snap host"
                    );
                    let (g2, _, _, _) = build(FIRST + 1, run_len);
                    assert!(
                        export(&g2).0 == blob,
                        "run_len {run_len}: which twin is snap host is noise"
                    );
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
        }
    };
}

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
