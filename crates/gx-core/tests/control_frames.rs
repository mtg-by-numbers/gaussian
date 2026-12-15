//! The control stack's byte frames: every kind in 04's frame table (and 15's
//! reserved kinds) round-trips push and pop through `emit`, and a full stack
//! is a counted capacity stall (docs/hld/04-control-stack.md "Data", "Failure
//! modes"; D6, D7, D23).

gx_alloc::install!();

use gx_core::control::{Ctx, Env, FrameKind, StepError, StoreRng, frame_size, resolve_size};
use gx_state::journal::{Capacity, NoJournal};
use gx_state::store::{n4, n8};
use gx_view::derive::NoProgram;

type St = n4::Store;
type Dv = n4::Derived;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 04's frame table, four and eight seats (D7: sizes include the header; a
/// `TriggerOrder` frame holds the round's bound, CR 603.3b).
#[test]
fn frame_sizes_match_the_table() {
    gx_alloc::alone!();
    let want4 = [
        80, 16, 16, 16, 64, 64, 56, 24, 16, 1944, 64, 32, 32, 24, 24, 8,
    ];
    let want8 = [
        80, 16, 16, 16, 64, 64, 56, 24, 16, 3864, 104, 32, 32, 24, 24, 8,
    ];
    for (i, k) in FrameKind::ALL.iter().enumerate() {
        assert_eq!(frame_size(*k, 640, 0), want4[i], "{k:?} at four seats");
        assert_eq!(frame_size(*k, 1280, 0), want8[i], "{k:?} at eight seats");
        assert_eq!(frame_size(*k, 640, 0) % 8, 0);
        assert_eq!(FrameKind::from_u8(*k as u8), Some(*k));
    }
    assert_eq!(frame_size(FrameKind::Replace, 640, 80), 64 + 16 * 80);
    assert_eq!(FrameKind::from_u8(16), None);
}

/// A `Resolve` frame's set tail and target LKI tail (04-frame-resolve-sets.toml,
/// 04-frame-resolve-lki.toml; CR 400.7, 608.2h): the header alone with neither,
/// else the 8-byte head, k sets of S/8 bytes and m 72-byte entries.
#[test]
fn resolve_frame_sizes_cover_both_tails() {
    gx_alloc::alone!();
    for (s, set) in [(640, 80), (1280, 160)] {
        assert_eq!(resolve_size(s, 0, 0), 56);
        assert_eq!(resolve_size(s, 1, 0), 64 + set);
        assert_eq!(resolve_size(s, 0, 1), 136);
        assert_eq!(resolve_size(s, 1, 2), 64 + set + 144);
        assert_eq!(resolve_size(s, 6, 8), 64 + 6 * set + 576);
        assert_eq!(resolve_size(s, 6, 8) % 8, 0);
        // An LKI tail alone still carries the set-tail head (k = 0).
        assert_eq!(resolve_size(s, 0, 8), 64 + 576);
    }
}

/// Push every kind with a patterned body, read it back, pop to empty: the
/// store is byte-equal to the start and nothing allocated.
#[test]
fn every_frame_kind_round_trips_push_and_pop() {
    gx_alloc::alone!();
    let _s = serial();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let start = *g;
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let mut log = ();
    let armed = gx_alloc::check::arm();
    {
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let mut ats = [0u16; 16];
        for (i, k) in FrameKind::ALL.iter().enumerate() {
            let size = frame_size(*k, 640, 0);
            let mut body = [0u8; 2048];
            for (j, b) in body.iter_mut().enumerate().take(size - 8) {
                *b = (i * 31 + j) as u8;
            }
            let at = cx.push(*k, 3 + i as u16, &body[..size - 8]).unwrap();
            ats[i] = at;
            let f = cx.top().unwrap();
            assert_eq!(
                (f.at, f.kind, f.size as usize, f.pc),
                (at, *k, size, 3 + i as u16)
            );
            for (j, &b) in body.iter().enumerate().take(size - 8) {
                assert_eq!(cx.read(at as usize + 8 + j, 1) as u8, b);
            }
        }
        for i in (0..16).rev() {
            let f = cx.top().unwrap();
            assert_eq!((f.at, f.kind), (ats[i], FrameKind::ALL[i]));
            cx.set_pc(f.at, 99).unwrap();
            assert_eq!(cx.frame(f.at).unwrap().pc, 99);
            cx.pop().unwrap();
        }
        assert!(cx.top().is_none());
    }
    assert_eq!(armed.disarm(), 0);
    assert!(g.frames.iter().all(|&b| b == 0));
    assert_eq!(g.control, start.control);
}

/// The eight-seat layout carries the larger frames too.
#[test]
fn eight_seat_frames_round_trip() {
    gx_alloc::alone!();
    let _s = serial();
    let mut g = Box::new(n8::Store::EMPTY);
    let mut d = Box::new(n8::Derived::ZERO);
    let mut x = Box::new(gx_state::scratch::n8::Scratch::ZERO);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let mut log = ();
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<NoJournal, (), n8::Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    for k in [
        FrameKind::Game,
        FrameKind::Sba,
        FrameKind::TriggerOrder,
        FrameKind::Replace,
    ] {
        let at = cx.push(k, 0, &[]).unwrap();
        assert_eq!(cx.top().unwrap().size as usize, frame_size(k, 1280, 0));
        assert_eq!(cx.top().unwrap().at, at);
    }
    for _ in 0..4 {
        cx.pop().unwrap();
    }
    assert!(cx.top().is_none());
    assert_eq!(armed.disarm(), 0);
}

/// A push past `6 x S` bytes is a capacity stall: counted, returned, and the
/// store unchanged (04 "Failure modes", glossary "capacity stall").
#[test]
fn a_full_stack_is_a_counted_capacity_stall() {
    gx_alloc::alone!();
    let _s = serial();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let mut log = ();
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    cx.push(FrameKind::Game, 0, &[]).unwrap();
    cx.push(FrameKind::Sba, 0, &[]).unwrap();
    // 80 + 1,944 = 2,024 of 3,840 (6 x 640); a second `Sba` (1,944) is past it.
    let used = cx.g.control.used;
    let snap = cx.g.frames;
    let e = cx.push(FrameKind::Sba, 0, &[]).unwrap_err();
    assert!(
        matches!(e, StepError::Stall(c) if c.what == Capacity::Frames),
        "{e:?}"
    );
    assert_eq!(cx.g.control.used, used);
    assert_eq!(cx.g.frames, snap);
    assert_eq!(armed.disarm(), 0);
    assert!(gx_core::control::is_stall(&e));
}
