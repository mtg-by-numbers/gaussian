//! A rollback has room for the kept events a mark holds (CR 734.1): a
//! concession (CR 104.3a) can never be refused because its cast's mark kept
//! an event, and an illegal payment still rolls back. The test plays the
//! first future caller of `keep`: no engine path records a kept event today.
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::legal::{self, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, mana_bit};
use gx_state::event::{
    EmitError, Event, EventKind as K, SourceFlag, emit, emit::EmitStore, keep, mana,
};
use gx_state::journal::{Capacity, Full, FullLog, FullLogError, FullMark, MarkError};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

type St = n4::Store;
type Dv = n4::Derived;

const SPELL: u16 = 101;
const STONE: u16 = 102;

const SPELL_ROUTINE: u16 = 7;
const RED_COST: [u8; 8] = [0, 0, 0, 1, 0, 0, 0, 0];
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const KR: [u32; 1] = [RED];
const KG: [u32; 1] = [GREEN];
/// "Pay half your life" (CR 119.4): the stone's green ability costs it, so a
/// payment window lists that ability whatever the locked total needs.
const LIFE: [Leg; 1] = [Leg {
    kind: gx_prog::spell_legs::LIFE_HALF,
    n: 0,
    filter: gx_prog::filter::Filter::ANY,
}];

/// Invented cards: a `{R}` instant and a dual mana stone (`{T}: add {R}`;
/// `{T}, pay 1 life: add {G}`). The green ability costs more than `{T}`, so
/// the payment window lists it though it cannot pay the instant: the way a
/// payment fails here.
struct Cards {
    add: [Op; 3],
}

impl Cards {
    fn new() -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { add }
    }

    fn spell(&self) -> Spell<'static> {
        Spell {
            cost: RED_COST,
            timing: Timing::Instant,
            routine: SPELL_ROUTINE,
            ..Spell::EMPTY
        }
    }

    fn stone_ability(&self, i: u8) -> Option<Ability<'_>> {
        let (consts, routine, costs): (&[u32], u16, &[Leg]) = match i {
            0 => (&KR, 20, &[]),
            1 => (&KG, 21, &LIFE),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == STONE {
                types::ARTIFACT
            } else {
                types::INSTANT
            },
            name: card as u32,
            ..Face::default()
        }
    }
    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        (routine == SPELL_ROUTINE).then(|| self.spell())
    }
    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        (card == STONE).then(|| self.stone_ability(i)).flatten()
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (0..2)
            .filter_map(|i| self.stone_ability(i))
            .find(|a| a.effect.routine == routine)
    }
}

/// The assembled cards: a `static` cannot run `assemble`.
fn prog() -> &'static Cards {
    use std::sync::OnceLock;
    static CELL: OnceLock<Cards> = OnceLock::new();
    CELL.get_or_init(Cards::new)
}

/// A `Full` log of fixed size.
struct Log {
    ev: [Event; 8192],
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
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, m: FullMark) -> Result<(), FullLogError> {
        if m.ring_tail <= self.n as u64 {
            Ok(())
        } else {
            Err(FullLogError::Ahead {
                mark: m.ring_tail,
                tail: self.n as u64,
            })
        }
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.check(m)?;
        self.n = m.ring_tail as usize;
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at seat 0's first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog(), &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority && d.seat == 0);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog(), &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog(), &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Re-poses the pending decision after a direct store edit.
    fn repose(&mut self) -> Decision {
        self.g.control.flags &= !emit::DECISION_PENDING;
        legal::clear_tag(&mut self.x.legal_tag);
        decision(self.step())
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog(), &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap()
    }

    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }

    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts `card` into `z` under `owner`.
    fn create_in(&mut self, z: u8, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card_bits(card, owner));
        self.em(ev)
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn rows(&self, from: usize, kind: K) -> impl Iterator<Item = &Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(move |e| e.event_kind() == Some(kind))
    }

    fn left(&mut self) -> u8 {
        self.g.regions().header.seat_fields[4]
    }

    /// Seats `mask` concede (CR 104.3a) through `control::game::leave`.
    fn try_leave(&mut self, mask: u8) -> Result<bool, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog(), &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        game::leave(&mut cx, mask)
    }

    fn leave(&mut self, mask: u8) -> bool {
        self.try_leave(mask).unwrap()
    }
}

fn card_bits(card: u16, owner: u8) -> u32 {
    card as u32 | (owner as u32) << 24
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn mana_code(slot: u16, i: u8) -> u32 {
    gx_core::legal::code(class::MANA, gx_core::control::activate::operand(slot, i))
}

/// A `Tape` shuffle of seat `s`'s library, its order staged at offset 0.
fn shuffle_of(w: &W, s: u8) -> (Event, Vec<u16>) {
    let len = w.g.zone_slots(zone::library(s as usize)).len();
    let order: Vec<u16> = (0..len as u16).rev().collect();
    (Event::shuffle(0, s, 0, SourceFlag::Tape), order)
}

/// Opens the cast's undo mark through `apply` and leaves it open at the mana
/// window, then keeps a shuffle of seat 0's library: the first future caller.
fn cast_then_keep(w: &mut W) -> (ObjRef, ObjRef, Decision) {
    let stone = w.create_in(zone::battlefield(n4::N), STONE, 0);
    let spell = w.create_in(zone::hand(0), SPELL, 0);
    let d = w.repose();
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, 0));
    let at = w.find(&d, class::CAST).expect("the instant is listed");
    let win = decision(w.apply(&d, at));
    assert_eq!(win.kind, DecisionKind::Choose, "mana window");
    assert_eq!(w.zone(spell), zone::stack(n4::N));
    let (sh, order) = shuffle_of(w, 0);
    assert!(keep(&mut *w.g, &[sh], &order).unwrap());
    (stone, spell, win)
}

/// CR 734.1, 104.3a: a keeps a final event, then seat 0 concedes while the
/// cast's mark is open. The concession succeeds, seat 0 has left, and the
/// kept `Shuffle` is in the log after the rollback (origin/main: `KeepOut`,
/// the concession fails).
#[test]
fn a_concession_keeps_a_kept_event() {
    let mut w = W::new(16);
    let (_stone, _spell, _win) = cast_then_keep(&mut w);
    let shuffles = w.rows(0, K::Shuffle).count();
    let armed = gx_alloc::check::arm();
    assert!(w.leave(1 << 0), "a concession is never refused");
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.left(), 1 << 0, "seat 0 has left");
    assert_eq!(
        w.rows(0, K::Shuffle).count(),
        shuffles + 1,
        "734.1: the kept shuffle is re-emitted after the rollback"
    );
}

/// CR 734.1: the same kept event, then a payment that cannot be made, as the
/// one source is tapped in the middle of it for something else (the window does
/// not list its `{G}`, which would lose the payment): the cast rolls back (601.2h)
/// and the kept row is re-emitted.
#[test]
fn a_failed_payment_keeps_a_kept_event() {
    let mut w = W::new(17);
    let (stone, spell, win) = cast_then_keep(&mut w);
    let shuffles = w.rows(0, K::Shuffle).count();
    let armed = gx_alloc::check::arm();
    assert_eq!(w.index_of(&win, mana_code(stone.slot, 1)), None, "{{G}}");
    w.em(Event::tap(0, stone.to_u32()));
    let after = w.repose();
    assert_eq!(armed.disarm(), 0);
    assert_eq!((after.kind, after.seat), (DecisionKind::Priority, 0));
    assert_eq!(w.zone(spell), zone::hand(0), "734.1: the cast is undone");
    assert_eq!(
        w.rows(0, K::Shuffle).count(),
        shuffles + 1,
        "734.1: the kept shuffle is re-emitted"
    );
}

/// CR 734.1: more kept events than the rollback has room for is `KeepOut`,
/// counted, and the refused rollback restores nothing.
#[test]
fn seventeen_kept_events_are_keep_out() {
    let mut w = W::new(18);
    let (_stone, spell, _win) = cast_then_keep(&mut w);
    for _ in 0..16 {
        assert!(keep(&mut *w.g, &[Event::gain_life(0, 0, 1, 0)], &[]).unwrap());
    }
    let before = Box::new(*w.g);
    let err = w.try_leave(1 << 0).expect_err("17 kept events do not fit");
    match err {
        StepError::Emit(EmitError::Mark(MarkError::Capacity(c))) => {
            assert_eq!(c.what, Capacity::KeepOut, "{c:?}");
        }
        other => panic!("{other:?}"),
    }
    assert!(*w.g == *before, "a refused rollback restores nothing");
    assert_eq!(w.left(), 0);
    assert_eq!(w.zone(spell), zone::stack(n4::N), "the cast is still open");
}
