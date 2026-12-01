//! The priority listing of activated abilities reads each permanent's
//! ability masks from `act_sets` (B52): the `ACTIVATE` walk visits only the
//! permanents with a non-mana ability, a tapped permanent's `{T}` abilities
//! are dropped before any is decoded (CR 602.5a, 107.5), and a permanent with
//! nothing left costs no `Program::ability` call. The list itself does not
//! change: for both classes and every seat it is, code for code, the list
//! of the definition (every slot in ascending order, every ability in
//! printed order, kept when [`activate::activatable`] says so and its
//! mana-ability bit matches the class; CR 602.2, 605.1a, 605.3a). Four and
//! eight seats; every listing runs armed: zero allocations.

gx_alloc::install!();

use core::sync::atomic::{AtomicU32, Ordering};

use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::legal::{Sink, class, code};
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::{Event, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type J = NoJournal;

use gx_compile::layout::types::{ARTIFACT, CREATURE};

/// "Crag Field": a land, `{T}`: add `{R}` (a mana ability, 605.1a).
const FIELD: u16 = 2;
/// "Spark Adept": a creature, `{T}`: an effect (not a mana ability).
const ADEPT: u16 = 3;
/// "Brace Golem": a creature, `{0}`: an effect, no `{T}`.
const GOLEM: u16 = 4;
/// "Root Caller": a creature, `{T}`: add `{R}`.
const CALLER: u16 = 5;
/// "Twin Engine": an artifact, `{T}`: an effect; `{T}`: add `{R}`; `{R}`:
/// an effect.
const TWIN: u16 = 6;
/// "Watch Idol": an artifact, `{T}`: an effect.
const IDOL: u16 = 7;

const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const CONSTS: [u32; 1] = [RED];

fn ab(mana: bool, tap: bool, red: u8) -> Ability<'static> {
    Ability {
        cost: [0, 0, 0, red, 0, 0, 0, 0],
        tap,
        mana,
        effect: Spell {
            timing: Timing::Instant,
            consts: if mana { &CONSTS } else { &[] },
            routine: 40 + u16::from(mana),
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

/// The program, counting its `ability` reads.
struct Book {
    calls: AtomicU32,
}

impl Book {
    fn new() -> Self {
        Self {
            calls: AtomicU32::new(0),
        }
    }
    fn calls(&self) -> u32 {
        self.calls.swap(0, Ordering::Relaxed)
    }
    fn read(card: u16, i: u8) -> Option<Ability<'static>> {
        Some(match (card, i) {
            (FIELD | CALLER, 0) | (TWIN, 1) => ab(true, true, 0),
            (ADEPT | IDOL | TWIN, 0) => ab(false, true, 0),
            (GOLEM, 0) => ab(false, false, 0),
            (TWIN, 2) => ab(false, false, 1),
            _ => return None,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            ADEPT | GOLEM | CALLER => CREATURE,
            TWIN | IDOL => ARTIFACT,
            _ => 0,
        };
        Face {
            types,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Self::read(card, i)
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

const DECK: [u16; 20] = [1; 20];

/// Each seat's board: (card, tapped, summoning sick).
const BOARD: [(u16, bool, bool); 12] = [
    (FIELD, false, false),
    (FIELD, true, false),
    (ADEPT, false, false),
    (ADEPT, true, false),
    (GOLEM, false, false),
    (GOLEM, true, false),
    (CALLER, false, false),
    (CALLER, false, true),
    (TWIN, false, false),
    (TWIN, true, false),
    (IDOL, true, false),
    (IDOL, false, false),
];

macro_rules! suite {
    ($m:ident) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m as lay;

            type St = lay::Store;
            type Dv = lay::Derived;
            const N: usize = lay::N;
            const S: usize = lay::S;
            const BASE: u32 = 400;

            struct World {
                g: Box<St>,
                d: Box<Dv>,
                x: Box<Scratch>,
                book: Book,
            }

            impl World {
                fn new() -> Self {
                    let mut w = Self {
                        g: Box::new(St::EMPTY),
                        d: Box::new(Dv::ZERO),
                        x: Box::new(Scratch::ZERO),
                        book: Book::new(),
                    };
                    w.g.set_rng(&Xoshiro256::from_seed(5));
                    let decks: [&[u16]; N] = [&DECK; N];
                    w.with(|cx| {
                        let setup = Setup {
                            decks: &decks,
                            life: 20,
                            format: 0,
                        };
                        game::start(cx, &setup).unwrap();
                    });
                    w
                }

                fn with<R>(
                    &mut self,
                    f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R,
                ) -> R {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &self.book, &mut *self.x);
                    let mut log = NoLog;
                    let mut cx = Ctx::<J, NoLog, St, StoreRng>::new(
                        &mut *self.g,
                        &mut *self.d,
                        &mut log,
                        &mut env,
                    );
                    f(&mut cx)
                }

                /// Puts `card` onto the battlefield in `slot` under `seat`.
                fn put(&mut self, slot: u32, card: u16, seat: u8, tapped: bool, sick: bool) {
                    let o: ObjRef = self.with(|cx| {
                        let b = cx.batch().unwrap();
                        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
                        let ev = Event::zone_move(b, slot, to, Cause::Create)
                            .with_b(u32::from(card) | u32::from(seat) << 24);
                        cx.emit_with(&ev, &[]).unwrap()
                    });
                    let s = &mut self.g.slots[o.slot as usize];
                    s.set_controller(seat);
                    s.status &= !status::SICK;
                    s.status |= if sick { status::SICK } else { 0 };
                    if tapped {
                        self.tap(o, true);
                    }
                }

                fn tap(&mut self, o: ObjRef, on: bool) {
                    self.with(|cx| {
                        let b = cx.batch().unwrap();
                        let ev = if on {
                            Event::tap(b, o.to_u32())
                        } else {
                            Event::untap(b, o.to_u32())
                        };
                        cx.emit_with(&ev, &[]).unwrap();
                    });
                }

                /// Every seat's [`BOARD`], in slots from [`BASE`].
                fn board(&mut self) {
                    for seat in 0..N {
                        for (j, &(card, tapped, sick)) in BOARD.iter().enumerate() {
                            let slot = BASE + (BOARD.len() * seat + j) as u32;
                            self.put(slot, card, seat as u8, tapped, sick);
                        }
                    }
                }

                /// `activate::list` for (`seat`, `cls`), armed.
                fn listed(&mut self, seat: u8, cls: u8) -> Vec<u32> {
                    let mut out = [0u32; 256];
                    let armed = gx_alloc::check::arm();
                    let n = self.with(|cx| {
                        let mut sink = Sink::all(&mut out);
                        activate::list(cx, seat, cls, &mut sink);
                        sink.count() as usize
                    });
                    assert_eq!(armed.disarm(), 0, "the listing allocated");
                    out[..n].to_vec()
                }

                /// The list by definition: every slot, every ability.
                fn defined(&mut self, seat: u8, cls: u8) -> Vec<u32> {
                    let faces: Vec<(u16, u8)> =
                        self.g.slots[..S].iter().map(|s| (s.card, s.face)).collect();
                    let mana_class = cls == class::MANA;
                    let mut want = Vec::new();
                    self.with(|cx| {
                        for (slot, &(card, _)) in faces.iter().enumerate() {
                            for i in 0..activate::MAX_ABILITIES {
                                let Some(a) = Book::read(card, i) else {
                                    break;
                                };
                                let slot = slot as u16;
                                if a.mana == mana_class
                                    && activate::activatable(cx, seat, slot, i, false)
                                {
                                    want.push(code(cls, activate::operand(slot, i)));
                                }
                            }
                        }
                    });
                    want
                }
            }

            /// The legal list is the definition's, code for code, for both
            /// classes and every seat, and holds what the board says: the
            /// untapped land, the ready caller and both untapped `{T}`
            /// non-mana permanents, the golem tapped or not, never a
            /// sick creature's `{T}` (302.6) or an unpayable `{R}`.
            #[test]
            fn the_listing_is_the_definition() {
                let mut w = World::new();
                w.board();
                for seat in 0..N as u8 {
                    for cls in [class::ACTIVATE, class::MANA] {
                        let got = w.listed(seat, cls);
                        let want = w.defined(seat, cls);
                        assert_eq!(got, want, "seat {seat} class {cls}");
                    }
                    let at = |j: u32, i: u8| {
                        let slot = BASE + BOARD.len() as u32 * u32::from(seat) + j;
                        activate::operand(slot as u16, i)
                    };
                    let act = [at(2, 0), at(4, 0), at(5, 0), at(8, 0), at(11, 0)];
                    let want: Vec<u32> = act.iter().map(|&o| code(class::ACTIVATE, o)).collect();
                    assert_eq!(w.listed(seat, class::ACTIVATE), want, "seat {seat}");
                    let mana = [at(0, 0), at(6, 0), at(8, 1)];
                    let want: Vec<u32> = mana.iter().map(|&o| code(class::MANA, o)).collect();
                    assert_eq!(w.listed(seat, class::MANA), want, "seat {seat}");
                }
                // Untap everything: the lists follow the store's tap bit at
                // once (a tap re-tests no slot) and still equal the definition.
                for k in 0..(N * BOARD.len()) as u32 {
                    let o = w.g.obj((BASE + k) as u16).unwrap();
                    w.tap(o, false);
                }
                for seat in 0..N as u8 {
                    for cls in [class::ACTIVATE, class::MANA] {
                        assert_eq!(w.listed(seat, cls), w.defined(seat, cls));
                    }
                }
            }

            /// Lands and tapped `{T}`-only permanents cost no
            /// `Program::ability` call in the `ACTIVATE` listing, and a
            /// tapped land none in the `MANA` listing; an untapped `{T}`
            /// permanent costs its one listed ability.
            #[test]
            fn idle_permanents_decode_nothing() {
                let mut w = World::new();
                let mut adept = ObjRef::NONE;
                for (j, &(card, tapped)) in
                    [(FIELD, false), (FIELD, true), (ADEPT, true), (IDOL, true)]
                        .iter()
                        .enumerate()
                {
                    w.put(BASE + j as u32, card, 0, tapped, false);
                    if card == ADEPT {
                        adept = w.g.obj((BASE + j as u32) as u16).unwrap();
                    }
                }
                // The first listing refreshes the sets (`classify` reads
                // every ability once); count from the next.
                w.listed(0, class::MANA);
                w.book.calls();
                assert!(w.listed(0, class::ACTIVATE).is_empty());
                assert_eq!(
                    w.book.calls(),
                    0,
                    "ACTIVATE: lands and tapped {{T}} permanents"
                );
                assert_eq!(w.listed(0, class::MANA).len(), 1);
                assert_eq!(w.book.calls(), 1, "MANA: the untapped land only");
                w.tap(adept, false);
                w.listed(0, class::MANA);
                w.book.calls();
                let want = code(class::ACTIVATE, activate::operand(adept.slot, 0));
                assert_eq!(w.listed(0, class::ACTIVATE), [want]);
                assert_eq!(w.book.calls(), 1, "the untapped adept's one ability");
            }
        }
    };
}

suite!(n4);
suite!(n8);
