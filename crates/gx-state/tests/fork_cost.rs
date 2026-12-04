//! The facts words a live-bytes fork copies (D-ARCH1): a fork's destination
//! holds the same facts words as a whole copy when the source's words are a
//! mix of zero and non-zero, in both directions, at both seat counts and over
//! a destination that held another game's words. Almost every facts word is
//! zero in a real game, so a change that stores only the words it finds set
//! has to zero the rest; these cases are what it breaks.
//!
//! Design: docs/hld/14-speed-alloc.md, "Store slab fork";
//! docs/hld/01-store-identity-zones.md, "Facts word and seat facts".

gx_alloc::install!();

use gx_state::event::emit::FRESH_WORD;
use gx_state::event::{EmitError, Event, EventKind as K, designation as des, emit};
use gx_state::fork::{CE_BITMAPS_AT, CE_ENTRY_BYTES, CE_VIEW};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// Runs a case on this thread (a four-seat store is small).
fn here(body: impl FnOnce()) {
    body();
}

/// Runs a case on a thread with room: an eight-seat store is about half a
/// megabyte, and a debug build copies the layouts' `EMPTY` and `ZERO` round it.
fn roomy(body: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(body)
        .expect("a thread")
        .join()
        .expect("the case panicked");
}

/// The four-slot game both layouts' cases fork in different directions.
macro_rules! layout {
    ($m:ident, $run:ident) => {
        mod $m {
            use super::*;
            use gx_state::fork::$m::{CE_ORDERS_LIVE, copy_store, fork, live_eq};
            use gx_state::store::$m::{Derived as Dv, N, Store as St};

            fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
                emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
            }

            fn obj(g: &St, slot: u16) -> u32 {
                g.obj(slot).expect("a slot the game created").to_u32()
            }

            /// An empty game with four slots: seat 0's hand, a battlefield
            /// permanent for seats 0 and 1, and a card in seat 2's graveyard.
            fn play() -> (Box<St>, Box<Dv>) {
                let mut g = Box::new(St::EMPTY);
                g.set_rng(&Xoshiro256::from_seed(7));
                let mut d = Box::new(Dv::ZERO);
                for (slot, z) in [
                    (0u32, zone::hand(0)),
                    (1, zone::battlefield(N)),
                    (2, zone::battlefield(N)),
                    (3, zone::graveyard(2)),
                ] {
                    let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                        .with_b(200 + slot);
                    em(&mut g, &mut d, ev).expect("a create");
                }
                (g, d)
            }

            fn designate(on: bool, a: u32, id: u8, value: u32) -> Event {
                let k = if on { K::Designate } else { K::Undesignate };
                Event::new(k, 1)
                    .with_a(a)
                    .with_c(u32::from(id) | value << 8)
            }

            /// The same game with a mix of facts words: a spelled card's stack
            /// bits, a battlefield flag and value on two permanents, the
            /// graveyard card's word left zero, and a seat fact record.
            fn designated() -> (Box<St>, Box<Dv>) {
                let (mut g, mut d) = play();
                let hollow = obj(&g, 0);
                em(&mut g, &mut d, Event::new(K::PushSpell, 1).with_a(hollow)).expect("a cast");
                let hollow = obj(&g, 0);
                em(&mut g, &mut d, designate(true, hollow, des::GIFT, 0)).expect("gift");
                em(&mut g, &mut d, designate(true, hollow, des::ALT_COST, 3)).expect("alt");
                let host = obj(&g, 1);
                em(&mut g, &mut d, designate(true, host, des::MONSTROUS, 0)).expect("monstrous");
                let echo = obj(&g, 2);
                em(&mut g, &mut d, designate(true, echo, des::ECHO_SEAT, 1)).expect("echo");
                let seat = Event::new(K::Designate, 1)
                    .with_seat(2)
                    .with_c(u32::from(des::TURNS_TAKEN) | 7 << 8);
                em(&mut g, &mut d, seat).expect("a seat fact");
                (g, d)
            }

            /// A fork of a store whose facts words mix zero and non-zero
            /// equals a whole copy: into a blank buffer, then back into the
            /// buffer the first fork filled.
            #[test]
            fn a_fork_carries_a_mixed_facts_word_array() {
                $run(|| {
                    let (g, d) = designated();
                    assert!(g.facts[0] != 0 && g.facts[1] != 0 && g.facts[2] != 0);
                    assert_eq!(g.facts[3], 0, "the graveyard card's word stays zero");
                    assert_eq!(g.seat_facts[2].turns_taken, 7);
                    let (mut whole, mut wd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                    *whole = *g;
                    *wd = *d;
                    let (mut f, mut fd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                    let armed = gx_alloc::check::arm();
                    fork(&g, &d, &mut f, &mut fd);
                    assert_eq!(armed.disarm(), 0, "a fork allocates nothing");
                    assert!(live_eq(&whole, &f), "twice");
                    assert!(*wd == *fd, "the fork's derived is the whole copy's");
                    // The other way: every word is already equal here, so a
                    // fork that skipped the words it found zero would also
                    // pass — the case below is the one that catches it.
                    let (mut back, mut bd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                    fork(&f, &fd, &mut back, &mut bd);
                    assert!(live_eq(&f, &back));
                    assert!(*fd == *bd);
                });
            }

            /// Writes `n` live `ce` rows (non-zero bytes) and the count, as a
            /// `ce` build leaves them, plus a bitmap byte, and `hw` entries of
            /// the `chars` spill pool with its high-water mark.
            fn fill(d: &mut Dv, n: usize, hw: usize, tag: u8) {
                d.ce_orders[..2].copy_from_slice(&(n as u16).to_le_bytes());
                d.ce_orders[CE_BITMAPS_AT] = tag;
                d.ce_orders[CE_ORDERS_LIVE - 1] = tag;
                d.ce_entries[..CE_ENTRY_BYTES * n].fill(tag);
                d.chars_spill[16..16 * hw].fill(tag);
                d.chars_spill[..2].copy_from_slice(&(hw as u16).to_le_bytes());
            }

            /// A fork equals a whole copy when the child wrote into every
            /// counted region, and again over a buffer whose counts are larger
            /// than the source's (the stale tail a smaller bound would leave),
            /// and when `ce` owes a rebuild with rows past its count.
            #[test]
            fn a_fork_carries_the_counted_regions() {
                $run(|| {
                    let (g, d) = play();
                    let (mut f, mut fd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                    fork(&g, &d, &mut f, &mut fd);
                    assert!(*d == *fd, "a fresh game");
                    // The child writes into every counted region.
                    fill(&mut fd, 5, 9, 0xA5);
                    let mut whole = Box::new(Dv::ZERO);
                    *whole = *fd;
                    let (mut g2, mut d2) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                    fork(&f, &fd, &mut g2, &mut d2);
                    assert!(*whole == *d2, "into a blank buffer");
                    // The second fork lands in a buffer holding more rows,
                    // entries and bytes than the source.
                    fill(&mut d2, 9, 14, 0x3C);
                    fork(&f, &fd, &mut g2, &mut d2);
                    assert!(*whole == *d2, "over larger counts");
                    // The source holds fewer rows than the destination does
                    // and the destination holds a different image.
                    let mut small = Box::new(Dv::ZERO);
                    fill(&mut small, 1, 1, 0x11);
                    let (mut g3, mut d3) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                    fork(&f, &fd, &mut g3, &mut d3);
                    fork(&g, &small, &mut g3, &mut d3);
                    assert!(*small == *d3, "a smaller source over a larger destination");
                    // A rebuild owed (a failed refresh): rows past the count.
                    let mut half = Box::new(Dv::ZERO);
                    half.ce_entries[CE_ENTRY_BYTES * 3..CE_ENTRY_BYTES * 4].fill(0x77);
                    let at = 4 * (64 + FRESH_WORD);
                    half.generations[at..at + 4]
                        .copy_from_slice(&(0x100u32 << CE_VIEW).to_le_bytes());
                    fork(&g, &half, &mut g3, &mut d3);
                    assert!(*half == *d3, "a rebuild owed");
                    fork(&g, &small, &mut g3, &mut d3);
                    assert!(
                        *small == *d3,
                        "the half-written rows cleared by the next fork"
                    );
                });
            }

            /// A store with no facts forks over a buffer that held another
            /// game's words: every word the destination has set must become
            /// zero, which a fork that skipped zero source words would leave.
            /// `copy_store`, the restore path, does the same.
            #[test]
            fn a_fork_carries_zero_words_over_a_set_destination() {
                $run(|| {
                    let (plain, pd) = play();
                    assert!(plain.facts.iter().all(|&w| w == 0), "no designation ran");
                    let (mut held, mut hd) = designated();
                    assert!(held.facts[0] != 0, "the destination starts set");
                    fork(&plain, &pd, &mut held, &mut hd);
                    assert!(live_eq(&plain, &held));
                    assert!(held.facts.iter().all(|&w| w == 0));
                    assert!(held.seat_facts[2].turns_taken == 0);
                    assert!(*pd == *hd);
                    let (mut again, _) = designated();
                    copy_store(&plain, &mut again);
                    assert!(live_eq(&plain, &again));
                });
            }
        }
    };
}

layout!(n4, here);
layout!(n8, roomy);
