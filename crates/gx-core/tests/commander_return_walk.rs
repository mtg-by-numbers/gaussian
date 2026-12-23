//! Oracle and callgrind proof for `commander::open_return` (issue #467, CR 903.9a, 704.6d).
//!
//! Keeps an exact copy of the original slot-by-slot walk as the behaviour oracle
//! and checks `commander::open_return` against it across four-seat boards with
//! 0, 1, 2, and 6 commanders in the return set (plus the >16-bit overflow
//! fallback), every active seat, and a range of `decided` masks.

gx_alloc::install!();

use core::hint::black_box;
use core::mem::offset_of;

use gx_core::control::commander;
use gx_core::control::game::{self, Setup};
use gx_core::control::priority;
use gx_core::control::{
    Ctx, Env, FrameKind, FrameRef, GameStore, SBA_OBJECT_CHECKS, SBA_SEAT_MASKS, StoreRng,
};
use gx_prog::spell::{GENERIC, Spell, Timing};
use gx_state::event::emit::commander as cmdr;
use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal};
use gx_state::rng::{ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::sba_cand::obj;

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 301;
const ROUTINE: u16 = 9;
const DECK: [u16; 12] = [CARD; 12];
const ACTIVE_AT: usize = offset_of!(SeatHeader, active);
const LEFT_AT: usize = offset_of!(SeatHeader, left);

struct Book;

fn spell() -> Spell<'static> {
    let mut cost = [0u8; 8];
    cost[GENERIC] = 2;
    Spell {
        cost,
        timing: Timing::Instant,
        regs: 1,
        routine: ROUTINE,
        ..Spell::EMPTY
    }
}

impl Program for Book {
    fn face(&self, _card: u16, _face: u8) -> Face {
        Face {
            types: gx_compile::layout::types::CREATURE,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(spell)
    }
}

static BOOK: Book = Book;

struct Log {
    ev: [Event; 2048],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
}

impl W {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 2048],
                n: 0,
            }),
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap()
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Creates a card of `owner` at `slot` in `owner`'s graveyard, optionally
    /// designated as commander `k` (`Some(0)` or `Some(1)`).
    fn place_at(&mut self, slot: u16, owner: u8, cmdr_k: Option<u8>) -> ObjRef {
        let z = zone::graveyard(owner as usize);
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Top), Cause::Create)
            .with_b(u32::from(CARD) | u32::from(owner) << 24);
        let o = self.em(ev);
        assert_eq!(o.slot, slot);
        if let Some(k) = cmdr_k {
            let mark = Event::new(K::Designate, 0)
                .with_a(o.to_u32())
                .with_c(u32::from(designation::COMMANDER) | u32::from(k + 1) << 8);
            self.em(mark);
        }
        o
    }

    /// Pushes an `Sba` frame with `bits` set in `obj::COMMANDER_RETURN` and
    /// returns its `FrameRef`.
    fn push_sba(&mut self, bits: &[u16]) -> FrameRef {
        self.with(|cx| {
            let at = cx.push(FrameKind::Sba, 0, &[]).unwrap();
            let f = cx.frame(at).unwrap();
            let sb = cx.g.regions().slots.len() / 8;
            let base = f.at as usize + SbaFrame::SIZE + obj::COMMANDER_RETURN * sb;
            for &si in bits {
                let si = usize::from(si);
                let word = base + (si / 64) * 8;
                let w = cx.read(word, 8) | (1u64 << (si % 64));
                cx.set(word, 8, w).unwrap();
            }
            f
        })
    }

    fn set_decided(&mut self, f: FrameRef, decided: u16) {
        self.with(|cx| {
            let sb = cx.g.regions().slots.len() / 8;
            let at = oracle_decided_at(f, sb);
            cx.set(at, 2, u64::from(decided)).unwrap();
        });
    }

    fn set_active_and_left(&mut self, active: u8, left: u8) {
        self.g.header.seat_fields[ACTIVE_AT] = active;
        self.g.header.seat_fields[LEFT_AT] = left;
    }
}

fn oracle_set_bit(set: &[u8], i: usize) -> bool {
    set.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0)
}

fn oracle_decided_at(f: FrameRef, sb: usize) -> usize {
    f.at as usize + SbaFrame::SIZE + SBA_OBJECT_CHECKS * sb + SBA_SEAT_MASKS
}

/// Exact copy of the original `commander::open_return` slot-by-slot walk
/// (before issue #467), kept as the behaviour oracle.
fn oracle_open_return<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(u8, u16)> {
    let live = cx.live_mask();
    let n = cx.seats();
    let (active, sb) = {
        let facts = cx.g.facts();
        (facts.active, facts.slots.len() / 8)
    };
    let decided = cx.read(oracle_decided_at(f, sb), 2) as u16;
    let base = f.at as usize + SbaFrame::SIZE + obj::COMMANDER_RETURN * sb;
    let r = cx.g.regions();
    let set = r.frames.get(base..base + sb)?;
    for seat in priority::apnap(active, live, n) {
        for (si, s) in r.slots.iter().enumerate() {
            if !oracle_set_bit(set, si) || s.owner() != seat {
                continue;
            }
            let Some(k) = cmdr::index_of(s.cmdr) else {
                continue;
            };
            if decided & (1 << (2 * seat as usize + k)) == 0 {
                return Some((seat, si as u16));
            }
        }
    }
    None
}

/// Checks `commander::open_return == oracle_open_return` across every active
/// seat, selected `left` masks, and a set of `decided` masks.
fn assert_board_matches_oracle(
    label: &str,
    commanders: &[(u16, u8, Option<u8>)],
    return_bits: &[u16],
) {
    let mut w = W::new(11);
    let armed = gx_alloc::check::arm();
    for &(slot, owner, cmdr_k) in commanders {
        w.place_at(slot, owner, cmdr_k);
    }
    let f = w.push_sba(return_bits);

    let decided_masks: [u16; 10] = [
        0x0000, 0x0001, 0x0002, 0x0003, 0x0015, 0x002A, 0x003F, 0x0055, 0x00AA, 0x00FF,
    ];
    let left_masks: [u8; 3] = [0x00, 1 << 1, (1 << 0) | (1 << 2)];

    for &left in &left_masks {
        for active in 0..4u8 {
            w.set_active_and_left(active, left);
            for &decided in &decided_masks {
                w.set_decided(f, decided);
                let got = w.with(|cx| commander::open_return(cx, f));
                let want = w.with(|cx| oracle_open_return(cx, f));
                assert_eq!(
                    got, want,
                    "{label}: active={active} left={left:#x} decided={decided:#06x}"
                );
            }
        }
    }
    drop(armed);
}

#[test]
fn open_return_matches_oracle_0_1_2_and_6_commanders() {
    // 0 commanders in the return set.
    assert_board_matches_oracle("0-commanders", &[], &[]);

    // 1 commander in the return set (high slot index near the end of the 640-slot table).
    assert_board_matches_oracle("1-commander", &[(639, 2, Some(0))], &[639]);

    // 2 commanders across seats, plus a non-commander bit in the set.
    assert_board_matches_oracle(
        "2-commanders-across-seats",
        &[(120, 1, Some(0)), (612, 3, Some(1)), (200, 0, None)],
        &[120, 200, 612],
    );

    // 2 partner commanders for one seat where k=1 has a lower slot than k=0
    // (slot order must win over k order).
    assert_board_matches_oracle(
        "2-commanders-same-seat-slot-order",
        &[(500, 0, Some(0)), (64, 0, Some(1))],
        &[64, 500],
    );

    // 6 commanders in the return set across all 4 seats (byte and word boundaries).
    assert_board_matches_oracle(
        "6-commanders",
        &[
            (63, 0, Some(1)),
            (412, 0, Some(0)),
            (88, 1, Some(0)),
            (64, 2, Some(1)),
            (631, 2, Some(0)),
            (255, 3, Some(1)),
        ],
        &[63, 64, 88, 255, 412, 631],
    );
}

#[test]
fn open_return_matches_oracle_on_overflow_fallback() {
    // 18 set bits (> 16 local buffer capacity): exercises the overflow fallback.
    let entries: [(u16, u8, Option<u8>); 18] = [
        (50, 0, None),
        (51, 1, None),
        (52, 2, None),
        (53, 3, None),
        (54, 0, None),
        (55, 1, None),
        (56, 2, None),
        (57, 3, None),
        (58, 0, None),
        (59, 1, None),
        (60, 2, None),
        (61, 3, None),
        (62, 0, None),
        (63, 1, None),
        (128, 2, Some(0)),
        (256, 3, Some(1)),
        (400, 0, Some(1)),
        (639, 1, Some(0)),
    ];
    let bits: [u16; 18] = entries.map(|(s, _, _)| s);
    assert_board_matches_oracle("overflow-18-bits", &entries, &bits);
}

#[inline(never)]
fn sample_open_return_calls(w: &mut W, f: FrameRef, iters: usize) -> Option<(u8, u16)> {
    let mut last = None;
    w.with(|cx| {
        for _ in 0..iters {
            last = black_box(commander::open_return(cx, black_box(f)));
        }
    });
    last
}

/// Deterministic 0-commander sample of `open_return` (4 seats, 1,000 calls)
/// for local Callgrind instruction counting (`valgrind --tool=callgrind`).
#[test]
fn open_return_callgrind_empty() {
    let mut w = W::new(19);
    let armed = gx_alloc::check::arm();
    w.set_active_and_left(0, 0);
    let f = w.push_sba(&[]);
    assert_eq!(sample_open_return_calls(&mut w, f, 1_000), None);
    drop(armed);
}

/// Deterministic 2-commander sample of `open_return` (4 seats, one decided and
/// one open at seat 3, 1,000 calls) for local Callgrind instruction counting.
#[test]
fn open_return_callgrind_two() {
    let mut w = W::new(19);
    let armed = gx_alloc::check::arm();
    w.place_at(64, 2, Some(0));
    w.place_at(500, 3, Some(1));
    w.set_active_and_left(0, 0);
    let f = w.push_sba(&[64, 500]);
    // Seat 2's commander is decided; seat 3's commander at slot 500 is open.
    w.set_decided(f, 1 << (2 * 2));
    assert_eq!(sample_open_return_calls(&mut w, f, 1_000), Some((3, 500)));
    drop(armed);
}
