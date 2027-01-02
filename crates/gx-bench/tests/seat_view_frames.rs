//! Seat view of the control stack (docs/hld/12-state-blob.md "Redact"; CR
//! 400.2, 701.9): a seat blob carries no hidden slot's bit in a `Choose`
//! frame's object picks and candidates, nor in a `Resolve` frame's set
//! registers, nor what counts hidden cards; every other frame byte is public. Both halves of the
//! agreement check (`gx-blob::redact` and `gx-view::seat_view::redact_frames`)
//! are held to the same rule. Runs armed: no allocation.

gx_alloc::install!();

use core::mem::offset_of;
use gx_blob::redact::{N4, cover};
use gx_blob::{CodecError, Invalid, StoreCodec};
use gx_state::event::emit::{
    CHOOSE_KIND, NO_BODY, REDACTED_RESOLVE, RESOLVE_KIND, TURN_KIND, frame, frame_bytes,
    set_tail as tail,
};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve, FrameTurn};
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::seat_view;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = 4;
/// Bytes of one slot bitset.
const SET: usize = n4::S / 8;
const FILL: u8 = 0xA5;

fn em(g: &mut St, d: &mut Dv, ev: Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
}

/// Each seat: 5 library cards, 3 in hand and two permanents.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    let mut d = Box::new(Dv::ZERO);
    let mut slot = 0u32;
    let mut put = |g: &mut St, d: &mut Dv, z: u8, s: usize| {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((100 + slot) | (s as u32) << 24);
        slot += 1;
        em(g, d, ev);
    };
    for s in 0..N {
        for _ in 0..5 {
            put(&mut g, &mut d, zone::library(s), s);
        }
        for _ in 0..3 {
            put(&mut g, &mut d, zone::hand(s), s);
        }
        for _ in 0..2 {
            put(&mut g, &mut d, zone::battlefield(N), s);
        }
    }
    (g, d)
}

/// The slots in zone `z`, in slot order.
fn in_zone(g: &St, z: u8) -> Vec<usize> {
    (0..n4::S).filter(|&i| g.slots[i].zone == z).collect()
}

/// Pushes a frame of `kind` and `size`; returns its byte offset.
fn push(g: &mut St, d: &mut Dv, kind: u8, size: usize) -> usize {
    let ev = Event::new(K::FramePush, 0)
        .with_a(NO_BODY)
        .with_c(frame_bytes(kind, size, 0));
    em(g, d, ev);
    g.control.top as usize
}

fn set_bit(g: &mut St, at: usize, i: usize) {
    g.frames[at + i / 8] |= 1 << (i % 8);
}

fn bit(f: &[u8], at: usize, i: usize) -> bool {
    f[at + i / 8] & (1 << (i % 8)) != 0
}

/// Fills a frame's body (past its header) with a nonzero pattern.
fn fill(g: &mut St, at: usize, size: usize) {
    g.frames[at + frame::HEADER..at + size].fill(FILL);
}

/// A `Choose` frame of kind `k`, seat 2, its pick set at `FrameChoose::SIZE`.
fn choose(g: &mut St, d: &mut Dv, k: u8, framed: bool) -> (usize, usize) {
    let size = FrameChoose::SIZE + SET + if framed { SET } else { 0 };
    let at = push(g, d, CHOOSE_KIND, size);
    g.frames[at + core::mem::offset_of!(FrameChoose, ckind)] = k;
    g.frames[at + core::mem::offset_of!(FrameChoose, seat)] = 2;
    (at, at + FrameChoose::SIZE)
}

/// CR 400.2, 701.9: a hand discard's picks name hidden cards; the seat that
/// does not hold the hand must not see which.
#[test]
fn redact_clears_a_hidden_hand_pick_in_a_choose_frame() {
    let (mut g, mut d) = game();
    let hand = in_zone(&g, zone::hand(2));
    let (_, picks) = choose(&mut g, &mut d, 0, false);
    set_bit(&mut g, picks, hand[0]);
    set_bit(&mut g, picks, hand[1]);
    let mut blob = vec![0u8; St::BYTES];
    let mut seat_blob = vec![0u8; St::BYTES];
    let mut back = Box::new(St::EMPTY);
    let armed = gx_alloc::check::arm();
    let end = g.encode(&mut blob).unwrap();
    for seat in 0..N as u8 {
        let k = cover(&N4, &blob[..end], seat, &mut seat_blob).unwrap();
        assert_eq!(k, end);
        back.decode(&seat_blob[..end]).unwrap();
        for &h in &hand[..2] {
            assert_eq!(bit(&back.frames, picks, h), seat == 2, "seat {seat}");
        }
    }
    assert_eq!(armed.disarm(), 0);
}

/// The frames of the audit table: one of every kind in `FrameKind` order,
/// then a `Choose` frame of kind HAND, LIBRARY (with candidates) and YES_NO.
struct Fixture {
    g: Box<St>,
    hand2: usize,
    hand1: usize,
    lib: usize,
    perm: usize,
    /// Offsets of the extra `Choose` frames: HAND, LIBRARY, YES_NO.
    ch: [usize; 3],
    /// The `Resolve` and the `Turn` frame's offsets.
    res: usize,
    turn: usize,
}

fn fixture() -> Fixture {
    let (mut g, mut d) = game();
    let hand2 = in_zone(&g, zone::hand(2))[0];
    let hand1 = in_zone(&g, zone::hand(1))[0];
    let lib = in_zone(&g, zone::library(0))[0];
    let perm = in_zone(&g, zone::battlefield(N))[0];
    let (mut res, mut turn) = (0, 0);
    for kind in 0..16u8 {
        let size = match kind {
            CHOOSE_KIND => FrameChoose::SIZE + SET,
            RESOLVE_KIND => FrameResolve::SIZE + tail::SETS + 2 * SET,
            _ => 24,
        };
        let at = push(&mut g, &mut d, kind, size);
        fill(&mut g, at, size);
        if kind == CHOOSE_KIND {
            g.frames[at + core::mem::offset_of!(FrameChoose, ckind)] = 2;
        }
        if kind == TURN_KIND {
            turn = at;
        }
        if kind == RESOLVE_KIND {
            res = at;
            let t = at + FrameResolve::SIZE;
            g.frames[t + tail::K] = 2;
            g.frames[t + tail::LKI_N] = 0;
            g.frames[t + tail::SETS..t + tail::SETS + 2 * SET].fill(0);
            for r in 0..2 {
                let reg = t + tail::SETS + r * SET;
                set_bit(&mut g, reg, lib);
                set_bit(&mut g, reg, perm);
            }
        }
    }
    let mut ch = [0usize; 3];
    for (j, (k, framed)) in [(0u8, false), (4, true), (2, false)]
        .into_iter()
        .enumerate()
    {
        let (at, picks) = choose(&mut g, &mut d, k, framed);
        ch[j] = at;
        match k {
            0 => {
                set_bit(&mut g, picks, hand2);
                set_bit(&mut g, picks, hand1);
                set_bit(&mut g, picks, perm);
            }
            4 => {
                set_bit(&mut g, picks, lib);
                set_bit(&mut g, picks, perm);
                set_bit(&mut g, picks + SET, lib);
                set_bit(&mut g, picks + SET, hand2);
                set_bit(&mut g, picks + SET, perm);
            }
            _ => g.frames[picks..picks + SET].fill(0xFF),
        }
    }
    Fixture {
        g,
        hand2,
        hand1,
        lib,
        perm,
        ch,
        res,
        turn,
    }
}

#[test]
fn every_frame_kind_redacts_as_the_audit_says() {
    let f = fixture();
    let g = &f.g;
    let mut blob = vec![0u8; St::BYTES];
    let mut seat_blob = vec![0u8; St::BYTES];
    let mut back = Box::new(St::EMPTY);
    let armed = gx_alloc::check::arm();
    let end = g.encode(&mut blob).unwrap();
    for seat in 0..N as u8 {
        cover(&N4, &blob[..end], seat, &mut seat_blob).unwrap();
        assert_eq!(
            back.decode(&seat_blob[..end]),
            Err(CodecError::Invalid(Invalid::RedactedResolve)),
            "seat {seat}: decode refuses mid-resolution redacted copy"
        );
        back.decode_view(&seat_blob[..end]).unwrap();
        // The source with exactly the audit's bits and counts cleared.
        let mut want = g.frames;
        want[f.turn + offset_of!(FrameTurn, choices)..][..2].fill(0);
        want[f.res + offset_of!(FrameResolve, regs)..f.res + offset_of!(FrameResolve, iter)].fill(0);
        want[f.res + offset_of!(FrameResolve, aux)..][..4].fill(0);
        if seat != g.control.seat && seat != g.control.answerer {
            for at in &f.ch[..2] {
                want[at + offset_of!(FrameChoose, min)..][..2].fill(0);
            }
        }
        let clear = |w: &mut [u8], at: usize, i: usize| w[at + i / 8] &= !(1 << (i % 8));
        let t = f.res + FrameResolve::SIZE + tail::SETS;
        for r in 0..2 {
            clear(&mut want, t + r * SET, f.lib);
        }
        let [hand, lib, _] = f.ch.map(|a| a + FrameChoose::SIZE);
        if seat != 2 {
            clear(&mut want, hand, f.hand2);
            clear(&mut want, lib + SET, f.hand2);
        }
        if seat != 1 {
            clear(&mut want, hand, f.hand1);
        }
        clear(&mut want, lib, f.lib);
        clear(&mut want, lib + SET, f.lib);
        assert!(back.frames == want, "seat {seat}: frames differ");
        assert!(bit(&back.frames, hand, f.perm), "public bit stays");
        let mut control = g.control;
        control.flags |= REDACTED_RESOLVE;
        if seat != control.seat && seat != control.answerer {
            control.count = 0;
        }
        assert!(back.control == control, "the rest of the control header is public");
    }
    assert_eq!(armed.disarm(), 0);
}

/// The store half (`seat_view::redact_frames`) and the blob half agree on
/// every seat, and clear the bits the audit counts.
#[test]
fn redact_frames_equals_the_blob_redaction() {
    let f = fixture();
    let g = &f.g;
    let mut blob = vec![0u8; St::BYTES];
    let mut seat_blob = vec![0u8; St::BYTES];
    let mut view_blob = vec![0u8; St::BYTES];
    let mut copy = Box::new(**g);
    let armed = gx_alloc::check::arm();
    let end = g.encode(&mut blob).unwrap();
    for seat in 0..N as u8 {
        assert_eq!(
            cover(&N4, &blob[..end], seat, &mut seat_blob).unwrap(),
            end
        );
        *copy = **g;
        seat_view::redact_slots(&mut copy.slots, seat, N);
        seat_view::redact_links(&mut copy.links, (&copy.slots, &copy.seat_facts), seat, N);
        let cleared =
            seat_view::redact_frames(&mut copy.frames, &copy.control, &copy.slots, seat, N);
        seat_view::redact_counts(&mut copy.frames, &mut copy.control, seat);
        seat_view::redact_rows(&mut copy.frames, &mut copy.control, &copy.slots, seat, N);
        seat_view::redact_hidden(
            &mut copy.slots,
            &mut copy.facts,
            &mut copy.order,
            &copy.zones,
            &mut copy.lki,
            seat,
            N,
        );
        // Resolve: the library slot in two registers; Choose LIBRARY: the
        // library slot in two sets and the hand card in the candidates; the
        // HAND frame: the hand cards a seat does not own.
        let (not2, not1) = (usize::from(seat != 2), usize::from(seat != 1));
        assert_eq!(cleared, 2 + (not2 + not1) + 2 + not2, "seat {seat}");
        // The generator is no part of a view: only the blob's copy blanks it (CR 401.2).
        copy.header.rng = gx_state::store::d01_store_identity_zones::Header::ZERO.rng;
        assert_eq!(copy.encode(&mut view_blob).unwrap(), end);
        assert!(
            seat_blob[..end] == view_blob[..end],
            "seat {seat}: redact and seat_view disagree"
        );
    }
    assert_eq!(armed.disarm(), 0);
}
