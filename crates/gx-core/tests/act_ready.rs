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
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, face_change, record_to_words};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, copy_val, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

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

/// Resolution CE routines: layer-2 control change and layer-1a copy.
const CONTROL: u16 = 100;
const COPY: u16 = 105;

const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const CONSTS: [u32; 1] = [RED];

fn ab(mana: bool, tap: bool, red: u8) -> Ability<'static> {
    Ability {
        any_player: false,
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
    fn read(card: u16, face: u8, i: u8) -> Option<Ability<'static>> {
        Some(match (card, face, i) {
            // Front face (face 0).
            (FIELD | CALLER, 0, 0) | (TWIN, 0, 1) => ab(true, true, 0),
            (ADEPT | IDOL | TWIN, 0, 0) => ab(false, true, 0),
            (GOLEM, 0, 0) => ab(false, false, 0),
            (TWIN, 0, 2) => ab(false, false, 1),
            // Back face (face 1): distinct abilities for `SetFace` coverage.
            (FIELD | IDOL, 1, 0) => ab(false, false, 0),
            (ADEPT, 1, 0) => ab(true, true, 0),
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
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (CONTROL, 0) => Part {
                ext: 0,
                layer: layer::L2,
                op: Op::Control,
                arg: Part::EFFECT_CONTROLLER,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            },
            (COPY, 0) => Part {
                ext: 0,
                layer: layer::L1A,
                op: Op::Copy,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            },
            _ => return None,
        })
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Self::read(card, face, i)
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
                    f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R,
                ) -> R {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &self.book, &mut *self.x);
                    let mut log = NoLog;
                    let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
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

                fn emit(&mut self, ev: impl FnOnce(u16) -> Event, payload: &[u16]) {
                    self.with(|cx| {
                        let b = cx.batch().unwrap();
                        cx.emit_with(&ev(b), payload).unwrap();
                    });
                }

                fn ce_add(&mut self, o: ObjRef, routine: u16, regs: [i16; 3], ctl: u8) -> usize {
                    let k = (0..self.g.ce.len())
                        .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
                        .expect("free ce record");
                    let mut r = CeRecord {
                        src: o.to_u32(),
                        scope: o.to_u32(),
                        routine,
                        regs,
                        dur_kind: dur::END_OF_TURN,
                        ..CeRecord::ZERO
                    };
                    r.set_controller(ctl);
                    r.set_flags(ce_flag::LOCKED);
                    let mut payload = [0u16; RECORD_WORDS];
                    assert!(record_to_words(&r, &mut payload));
                    self.emit(
                        |b| Event::new(K::CeAdd, b).with_a(0).with_c(k as u32),
                        &payload,
                    );
                    k
                }

                fn ce_end(&mut self, k: usize) {
                    self.emit(|b| Event::new(K::CeEnd, b).with_c(k as u32), &[]);
                }

                fn check_all(&mut self, what: &str) {
                    for seat in 0..N as u8 {
                        for cls in [class::ACTIVATE, class::MANA] {
                            assert_eq!(
                                self.listed(seat, cls),
                                self.defined(seat, cls),
                                "{what}: seat {seat} class {cls}"
                            );
                        }
                    }
                }

                /// The list by definition: every slot, every ability.
                fn defined(&mut self, seat: u8, cls: u8) -> Vec<u32> {
                    let mana_class = cls == class::MANA;
                    let mut want = Vec::new();
                    self.with(|cx| {
                        cx.pull(ViewId::Chars).unwrap();
                        for slot in 0..S {
                            let (card, face) = {
                                let v = cx.d.view();
                                let copies = chars::copies(v.ce_orders);
                                let Some(cf) = chars::ability_face(
                                    cx.env.derive.prog,
                                    copies,
                                    &cx.g.slots[slot],
                                    v.chars,
                                    slot,
                                ) else {
                                    continue;
                                };
                                cf
                            };
                            for i in 0..activate::MAX_ABILITIES {
                                let Some(a) = Book::read(card, face, i) else {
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

            /// The listing follows incremental face-down/face-up turns,
            /// `SetFace`, control changes (`CeAdd`/`CeEnd`), and copy effects
            /// (`CeAdd`/`CeEnd`), matching the definition for both classes and
            /// every seat after each emitted event.
            #[test]
            fn the_listing_follows_a_face_change_a_control_change_and_an_ended_copy() {
                let mut w = World::new();
                w.board();
                w.check_all("initial board");

                // (a) Turn an untapped Twin Engine (both classes) face down
                // and back face up (CR 708.2a, 708.8).
                let twin = w.g.obj((BASE + 8) as u16).unwrap();
                let twin_act = code(class::ACTIVATE, activate::operand(twin.slot, 0));
                let twin_mana = code(class::MANA, activate::operand(twin.slot, 1));
                w.emit(
                    |b| Event::new(K::TurnFaceDown, b).with_a(twin.to_u32()),
                    &[],
                );
                w.check_all("after TurnFaceDown");
                assert!(!w.listed(0, class::ACTIVATE).contains(&twin_act));
                assert!(!w.listed(0, class::MANA).contains(&twin_mana));

                w.emit(|b| Event::new(K::TurnFaceUp, b).with_a(twin.to_u32()), &[]);
                w.check_all("after TurnFaceUp");
                assert!(w.listed(0, class::ACTIVATE).contains(&twin_act));
                assert!(w.listed(0, class::MANA).contains(&twin_mana));

                // (b) `SetFace` on an untapped Crag Field: front has `{T}` mana,
                // back has `{0}` non-mana (CR 712.6d).
                let field = w.g.obj(BASE as u16).unwrap();
                let field_act = code(class::ACTIVATE, activate::operand(field.slot, 0));
                let field_mana = code(class::MANA, activate::operand(field.slot, 0));
                w.emit(
                    |b| {
                        Event::new(K::SetFace, b)
                            .with_a(field.to_u32())
                            .with_c(1)
                            .with_cause(face_change::TRANSFORM)
                    },
                    &[],
                );
                w.check_all("after SetFace to back");
                assert!(w.listed(0, class::ACTIVATE).contains(&field_act));
                assert!(!w.listed(0, class::MANA).contains(&field_mana));

                w.emit(
                    |b| {
                        Event::new(K::SetFace, b)
                            .with_a(field.to_u32())
                            .with_c(0)
                            .with_cause(face_change::TRANSFORM)
                    },
                    &[],
                );
                w.check_all("after SetFace to front");
                assert!(!w.listed(0, class::ACTIVATE).contains(&field_act));
                assert!(w.listed(0, class::MANA).contains(&field_mana));

                // (c) Give an untapped Watch Idol from seat 0 to seat 1 via a
                // layer-2 control record and end it with `CeEnd` (CR 613.1b).
                let idol = w.g.obj((BASE + 11) as u16).unwrap();
                let idol_act = code(class::ACTIVATE, activate::operand(idol.slot, 0));
                let ctl_k = w.ce_add(idol, CONTROL, [0; 3], 1);
                w.check_all("after control CeAdd");
                assert!(!w.listed(0, class::ACTIVATE).contains(&idol_act));
                assert!(w.listed(1, class::ACTIVATE).contains(&idol_act));

                w.ce_end(ctl_k);
                w.check_all("after control CeEnd");
                assert!(w.listed(0, class::ACTIVATE).contains(&idol_act));
                assert!(!w.listed(1, class::ACTIVATE).contains(&idol_act));

                // (d) Make Crag Field a copy of Twin Engine (CR 707.2, 613.2a)
                // and end the copy with `CeEnd`.
                let regs = copy_val::to_regs(copy_val::pack(TWIN, 0, 0));
                let copy_k = w.ce_add(field, COPY, regs, 0);
                w.check_all("after copy CeAdd");
                assert!(w.listed(0, class::ACTIVATE).contains(&field_act));
                assert!(
                    w.listed(0, class::MANA)
                        .contains(&code(class::MANA, activate::operand(field.slot, 1)))
                );
                assert!(!w.listed(0, class::MANA).contains(&field_mana));

                w.ce_end(copy_k);
                w.check_all("after copy CeEnd");
                assert!(!w.listed(0, class::ACTIVATE).contains(&field_act));
                assert!(w.listed(0, class::MANA).contains(&field_mana));
            }
        }
    };
}

suite!(n4);
suite!(n8);
