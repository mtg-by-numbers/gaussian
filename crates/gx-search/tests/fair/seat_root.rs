//! The seat root (`gx_search::seat::root`) over the fairness roots and every
//! seat `d`:
//! - `SeatRoot::of(R)` and `SeatRoot::of(P+(R))` are the same store and the
//!   same views, where `P+` is `P` (hidden identities, generator, hidden links)
//!   plus every hidden slot's non-public status bits and every hidden slot's
//!   bit in a `Choose` or `Resolve` frame rewritten;
//! - with the identities blanked, its slots, links, frames and combatants are
//!   `gx-blob::redact`'s;
//! - its views equal a rebuild, and a world dealt from it is today's world
//!   wherever the fence cleared no status or frame bit;
//! - it allocates nothing after `SeatRoot::new`.
//!
//! The counts of roots where the fence clears status or frame bits are
//! printed: there, a world dealt from the seat root differs from today's.
//!
//! `Lists::Exact` is a named property, not a failure: the seat root holds each
//! owner's true hidden multiset, so changing one hidden card changes it.

use super::roots::{self, Dv, Fixture, N, St};
use super::world::{self, Snapshot};
use gx_blob::StoreCodec;
use gx_blob::redact::{N4, redact};
use gx_search::determinise::{Redeal, world_seed};
use gx_search::seat::root::{Fenced, Lists, SeatRoot};
use gx_state::event::emit::{CHOOSE_KIND, MAX_SETS, RESOLVE_KIND, choose_pick, frame, set_tail};
use gx_state::fork::n4 as fk;
use gx_state::rng::Xoshiro256;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::n4::S;
use gx_view::derive::Buffer;
use gx_view::seat_view::{self, PUBLIC_STATUS};

const PERMS: u64 = 2;
/// Every status bit a slot can hold (bits 0 to 12) that a seat that does not
/// know the object never sees.
const PRIVATE: u16 = 0x1FFF & !PUBLIC_STATUS;

fn hidden(s: &gx_state::store::d01_store_identity_zones::Slot, d: u8) -> bool {
    seat_view::hidden(s, d, N)
}

/// The byte ranges of the control stack's slot bitsets: each `Choose` frame's
/// picks (and candidates, for a framed kind) of an object kind, and each
/// `Resolve` frame's set registers; the walk of `seat_view::redact_frames`.
fn slot_sets(g: &St) -> Vec<(usize, usize)> {
    let (f, c) = (&g.frames, &g.control);
    let used = usize::from(c.used).min(f.len());
    let mut at = usize::from(c.top);
    let mut out = Vec::new();
    for _ in 0..c.depth {
        let Some(&[kind, _, s0, s1, _, _, b0, b1]) = f.get(at..at + frame::HEADER) else {
            break;
        };
        let size = usize::from(u16::from_le_bytes([s0, s1]));
        let end = at + size;
        if size < frame::HEADER || end > used {
            break;
        }
        let (from, bytes, count) = if kind == CHOOSE_KIND && size >= FrameChoose::SIZE {
            let k = f[at + core::mem::offset_of!(FrameChoose, ckind)] & 0x0f;
            let n = 1 + usize::from(choose_pick::FRAMED_KINDS >> k & 1);
            let object = choose_pick::OBJECT_KINDS >> k & 1 != 0;
            let bytes = S.div_ceil(8).next_multiple_of(8);
            (at + FrameChoose::SIZE, bytes, if object { n } else { 0 })
        } else if kind == RESOLVE_KIND && size > FrameResolve::SIZE {
            let t = at + FrameResolve::SIZE;
            let k = usize::from(f[t + set_tail::K]).min(MAX_SETS);
            (t + set_tail::SETS, S / 8, k)
        } else {
            (0, 0, 0)
        };
        if from + count * bytes <= end {
            out.extend((0..count).map(|j| (from + j * bytes, bytes)));
        }
        let below = u16::from_le_bytes([b0, b1]);
        if below == frame::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
    out
}

/// `P+(R)` for seat `d` and seed `k`: `P(R)`, then every hidden slot's
/// non-public status bits and its bit in every slot bitset of the control
/// stack drawn at random.
fn perturb_plus(root: &St, d: u8, k: u64) -> Box<St> {
    let mut p = world::perturb(root, d, k);
    let mut rng = Xoshiro256::from_seed(0x5ea7_9001 ^ k);
    for s in p.slots.iter_mut().filter(|s| hidden(s, d)) {
        s.status = (s.status & PUBLIC_STATUS) | (rng.below(1 << 13) as u16 & PRIVATE);
    }
    for (from, bytes) in slot_sets(&p) {
        for i in (0..S.min(bytes * 8)).filter(|&i| hidden(&p.slots[i], d)) {
            let b = &mut p.frames[from + i / 8];
            *b = (*b & !(1 << (i % 8))) | ((rng.below(2) as u8) << (i % 8));
        }
    }
    p
}

/// A root's `derived` pulled from zero: current for any store.
fn pulled(fx: &mut Fixture, g: &St) -> Box<Dv> {
    let mut d = Box::new(Dv::ZERO);
    world::pull_all(g, &mut d, &fx.cmdr.book, &mut fx.x);
    d
}

/// The seat root's views, as the fairness test compares views.
fn views(s: &SeatRoot) -> Snapshot {
    Snapshot::of(&s.derived().view())
}

/// What the run over the roots counted.
#[derive(Default)]
struct Counts {
    cases: u32,
    refused: u32,
    status_roots: u32,
    frame_roots: u32,
    frame_bits: u32,
    status_perturbed: u32,
    frames_perturbed: u32,
    worlds_equal: u32,
}

/// `of(R) == of(P+(R))`, the views against a rebuild, and today's world.
fn fence(fx: &mut Fixture, c: &mut Counts) {
    let (mut a, mut b) = (SeatRoot::new(), SeatRoot::new());
    let mut re = Redeal::new();
    let (mut wa, mut wb) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let (mut wc, mut wd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    for i in 0..fx.roots.len() {
        let (rg, rd) = (fx.roots[i].g.clone(), fx.roots[i].d.clone());
        let label = fx.roots[i].label.clone();
        for d in 0..N as u8 {
            let book = &fx.cmdr.book;
            let got = a.of((&rg, &rd), d, Lists::Exact, book, &mut fx.x);
            let Ok(f) = got else {
                c.refused += 1;
                continue;
            };
            c.status_roots += u32::from(f.status_cleared > 0);
            c.frame_roots += u32::from(f.frame_bits > 0);
            c.frame_bits += f.frame_bits;
            fk::fork(a.store(), a.derived(), &mut wa, &mut wb);
            let stale = world::stale_views(&wa, &mut wb, &fx.cmdr.book, &mut fx.x);
            assert!(stale.is_empty(), "{label} d={d}: stale views {stale:?}");
            if f == (Fenced {
                status_cleared: 0,
                frame_bits: 0,
                ..f
            }) {
                let ws = world_seed(0x5ea7_0000, d.into());
                let x = re.world(a.store(), a.derived(), &mut wa, &mut wb, d, ws);
                let y = re.world(&rg, &rd, &mut wc, &mut wd, d, ws);
                assert!(
                    world::same_store(&x, &wa, &y, &wc),
                    "{label} d={d}: a world of the seat root is not today's world"
                );
                c.worlds_equal += 1;
            }
            for k in 0..PERMS {
                let p = perturb_plus(&rg, d, k);
                let status = p
                    .slots
                    .iter()
                    .zip(rg.slots.iter())
                    .any(|(x, y)| x.status != y.status);
                c.status_perturbed += u32::from(status);
                c.frames_perturbed += u32::from(p.frames != rg.frames);
                let pd = pulled(fx, &p);
                let got = b.of((&p, &pd), d, Lists::Exact, &fx.cmdr.book, &mut fx.x);
                assert!(got.is_ok(), "{label} d={d} k={k}: P+(R) refused: {got:?}");
                c.cases += 1;
                assert!(
                    fk::live_eq(a.store(), b.store()),
                    "{label} d={d} k={k}: the seat roots of R and P+(R) differ"
                );
                let diff = views(&a).differs(&views(&b));
                assert!(
                    diff.is_empty(),
                    "{label} d={d} k={k}: views differ {diff:?}"
                );
                fk::fork(b.store(), b.derived(), &mut wa, &mut wb);
                let stale = world::stale_views(&wa, &mut wb, &fx.cmdr.book, &mut fx.x);
                assert!(
                    stale.is_empty(),
                    "{label} d={d} k={k}: stale views {stale:?}"
                );
            }
        }
    }
}

/// With the identities blanked, the seat root's slots, links, frames and combatants are
/// `gx-blob::redact`'s. Returns the cases compared.
fn against_redact(fx: &mut Fixture) -> u32 {
    let mut s = SeatRoot::new();
    let mut blob = vec![0u8; St::MAX_BYTES];
    let mut seat_blob = vec![0u8; St::MAX_BYTES];
    let mut back = Box::new(St::EMPTY);
    let mut cases = 0;
    for r in &fx.roots {
        let end = r.g.encode(&mut blob).expect("encode");
        for d in 0..N as u8 {
            if s.of((&r.g, &r.d), d, Lists::Exact, &fx.cmdr.book, &mut fx.x)
                .is_err()
            {
                continue;
            }
            redact(&N4, &blob[..end], d, &mut seat_blob).expect("redact");
            back.decode_view(&seat_blob[..end]).expect("decode");
            let mut slots = s.store().slots;
            let mut facts = s.store().facts;
            let mut order = s.store().order;
            let mut lki = s.store().lki;
            seat_view::redact_slots(&mut slots, d, N);
            // The search plays on from its root, so it keeps what a seat blob zeroes.
            let (mut frames, mut control) = (s.store().frames, s.store().control);
            seat_view::redact_counts(&mut frames, &mut control, d);
            seat_view::redact_drawn(&mut frames, &mut control, d);
            seat_view::redact_rows(&mut frames, &mut control, &slots, d, N);
            seat_view::redact_hidden(
                &mut slots,
                &mut facts,
                &mut order,
                &s.store().zones,
                &mut lki,
                d,
                N,
            );
            let l = &r.label;
            assert!(slots == back.slots, "{l} d={d}: slots differ from redact's");
            assert!(s.store().links == back.links, "{l} d={d}: links differ");
            assert!(frames == back.frames, "{l} d={d}: frames differ");
            let rows = s.store().combatants == back.combatants;
            assert!(rows, "{l} d={d}: combatants differ");
            cases += 1;
        }
    }
    cases
}

#[test]
fn a_seat_root_is_a_function_of_what_the_seat_may_know() {
    let Some(mut fx) = roots::build() else {
        return;
    };
    let edited = roots::edited(&fx.roots);
    fx.roots.extend(edited);
    for r in &mut fx.roots {
        world::pull_all(&r.g, &mut r.d, &fx.cmdr.book, &mut fx.x);
    }
    let mut c = Counts::default();
    fence(&mut fx, &mut c);
    eprintln!(
        "seat_root: {} roots x {N} seats, {} refused; P+ {} cases (status rewritten in {}, frames in {}); \
         fence cleared status at {} roots, frame bits at {} ({} bits); {} worlds equal today's",
        fx.roots.len(),
        c.refused,
        c.cases,
        c.status_perturbed,
        c.frames_perturbed,
        c.status_roots,
        c.frame_roots,
        c.frame_bits,
        c.worlds_equal
    );
    assert!(c.cases > 0, "no seat root compared");
    assert!(c.status_perturbed > 0, "P+ rewrote no status bit");
    assert!(c.worlds_equal > 0, "no world compared with today's");
    let cases = against_redact(&mut fx);
    eprintln!("seat_root: {cases} seat roots equal redact's sections");
    assert!(cases > 0, "nothing compared with redact");

    let mut s = SeatRoot::new();
    let armed = gx_alloc::check::arm();
    for r in &fx.roots {
        for d in 0..N as u8 {
            let _ = s.of((&r.g, &r.d), d, Lists::Exact, &fx.cmdr.book, &mut fx.x);
        }
    }
    assert_eq!(armed.disarm(), 0, "a seat root allocated");
}

/// `lists = Exact`, named: the seat root keeps each owner's true hidden
/// multiset, so one hidden card changed for another changes the root. This is
/// the knowledge every search has today (a precon game's known lists), never
/// a failure; an `Inferred` mode would make the two roots equal.
#[test]
fn exact_lists_keep_each_owners_true_hidden_cards() {
    assert_eq!(Lists::default(), Lists::Exact);
    assert_eq!(Lists::Exact.name(), "exact");
    let Some(mut fx) = roots::build() else {
        return;
    };
    let r = fx.roots.last().expect("a root");
    let (rg, mut rd) = (r.g.clone(), r.d.clone());
    world::pull_all(&rg, &mut rd, &fx.cmdr.book, &mut fx.x);
    let d = 0u8;
    // A card of seat 2's hidden library, put in place of one of seat 1's.
    let slots = &rg.slots;
    let at = |t: usize| (0..S).filter(move |&i| usize::from(slots[i].owner()) == t);
    let other = at(2)
        .find(|&i| hidden(&rg.slots[i], d))
        .expect("seat 2 hides a card");
    let card = rg.slots[other].card;
    let mine = at(1)
        .find(|&i| hidden(&rg.slots[i], d) && rg.slots[i].card != card)
        .expect("seat 1 hides another card");
    let mut q = rg.clone();
    q.slots[mine].card = card;
    let qd = pulled(&mut fx, &q);
    let (mut a, mut b) = (SeatRoot::new(), SeatRoot::new());
    a.of((&rg, &rd), d, Lists::Exact, &fx.cmdr.book, &mut fx.x)
        .expect("R");
    b.of((&q, &qd), d, Lists::Exact, &fx.cmdr.book, &mut fx.x)
        .expect("Q");
    assert!(
        !fk::live_eq(a.store(), b.store()),
        "lists = exact: a changed hidden list must show in the seat root"
    );
}
