//! A concession rolls back only the leaving seat's own open cast or
//! activation (CR 104.3a, 601.2, 608.2b, 800.4a, 734.1; #433;
//! docs/hld/13-multiplayer.md "Leave"): another seat's open cast goes on,
//! the departure waits until its mark closes (`control::game::leave`
//! returns `Ok(false)` and `blocked` is true meanwhile), and a target that
//! ceased with the leaver makes the spell do nothing on resolution. The
//! harness is `fx9_replace_leave.rs`'s; the tests of a concession during
//! an open cast moved here from it. Every engine call around a departure
//! runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, cast,
    frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, Spell, Target, Timing, mana_bit};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;

/// Every card not named below: a 2/2 creature and an instant costing `{2}`.
const CARD: u16 = 301;
/// A 2/0 creature: alive only while something gives it toughness.
const FRAIL: u16 = 304;
/// A creature with "creatures get +0/+1" (layer 7c).
const ANTHEM: u16 = 305;
/// An instant costing `{1}` with one target creature (CR 601.2c).
const BOLT: u16 = 306;
/// `{T}`: add `{C}`, a mana ability (CR 605.1a).
const STONE: u16 = 308;

const ROUTINE: u16 = 9;
const BOLT_R: u16 = 10;
const STEAL: u16 = 7;
const STONE_R: u16 = 20;
const ANTHEM_R: u16 = 30;
use gx_compile::layout::types::CREATURE;
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];
const COLOURLESS: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const ANTHEM_STATIC: [Static; 1] = [Static {
    routine: ANTHEM_R,
    parts: 1,
    zones: 0,
}];

struct Book {
    stone: [Instr; 3],
    ret: [Instr; 2],
}

fn cost(n: u8) -> [u8; 8] {
    let mut c = [0u8; 8];
    c[GENERIC] = n;
    c
}

impl Book {
    fn spell(&self, card: u16) -> Spell<'_> {
        let bolt = card == BOLT;
        Spell {
            cost: cost(if bolt { 1 } else { 2 }),
            targets: if bolt { &ONE_CREATURE } else { &[] },
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: if bolt { BOLT_R } else { ROUTINE },
            ..Spell::EMPTY
        }
    }
    fn ability_of(&self, card: u16) -> Option<Ability<'_>> {
        match card {
            STONE => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: true,
                mana: mana_bit(false, true, false, false),
                effect: Spell {
                    ops: &self.stone,
                    consts: &COLOURLESS,
                    routine: STONE_R,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        // A stone is an artifact, so it taps the turn it arrives (302.6).
        let types = if card == STONE { 1 } else { CREATURE };
        Face {
            types,
            power: 2,
            toughness: if card == FRAIL { 0 } else { 2 },
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == ANTHEM { &ANTHEM_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let base = Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        };
        match (routine, i) {
            (STEAL, 0) => Some(base),
            (ANTHEM_R, 0) => Some(Part {
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                t: 1,
                filter: Filter {
                    self_only: false,
                    types_any: CREATURE,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                },
                ..base
            }),
            _ => None,
        }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        Some(Book::spell(self, card))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            ROUTINE => Some(Book::spell(self, CARD)),
            BOLT_R => Some(Book::spell(self, BOLT)),
            _ => None,
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card).filter(|_| i == 0)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            STONE_R => self.ability_of(STONE),
            _ => None,
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut stone = [Instr::ZERO; 3];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut stone).unwrap();
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { stone, ret }
});

struct Log {
    ev: [Event; 16384],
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
    next: u16,
}

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat Commander game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 16384],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn try_step(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
    }

    fn step(&mut self) -> Outcome {
        self.try_step().unwrap()
    }

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        self.try_apply(d, i).unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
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

    fn to(&mut self, stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let o = self.step();
        decision(self.until(o, stop))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// The index of the first action of `d`'s legal list that `want` accepts.
    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// A permanent of card `card` owned and controlled by `owner` in `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put(card, owner, zone::battlefield(n4::N))
    }

    fn add_mana(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n)));
    }

    /// A resolved "gain control of `o`" effect controlled by `ctl` (613.1b).
    fn steal(&mut self, o: ObjRef, ctl: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: STEAL,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let ev = Event::new(K::CeAdd, 0).with_c(0);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    fn left(&mut self) -> u8 {
        self.g.regions().header.seat_fields[4]
    }

    /// Seats `mask` concede through `control::game::leave`, armed.
    fn concede(&mut self, mask: u8) -> Result<bool, StepError> {
        let armed = gx_alloc::check::arm();
        let r = self.with(|cx| game::leave(cx, mask));
        assert_eq!(armed.disarm(), 0);
        r
    }

    fn log_from(&self, from: usize) -> &[Event] {
        &self.log.ev[from..self.log.n.min(self.log.ev.len())]
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Plays on, armed, from `o` while no seat in `gone` is asked, `n` answers.
    fn play_on(&mut self, mut o: Outcome, gone: u8, n: usize) {
        let armed = gx_alloc::check::arm();
        for _ in 0..n {
            let Outcome::Decision(x) = o else { break };
            assert_eq!(gone & (1 << x.answerer), 0, "a left seat is asked {x:?}");
            o = self.try_apply(&x, 0).expect("the game goes on");
        }
        assert_eq!(armed.disarm(), 0);
    }
}

/// From the first priority, seat `c` gets priority with `n` colourless mana
/// and its stone untapped; returns that decision.
fn priority_with_mana(w: &mut W, c: u8, n: u8) -> Decision {
    let pool = |w: &W| -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&w.g.seats[c as usize].mana_pool, i))))
            .sum()
    };
    // The pool is filled at one decision and the list read at the next
    // one in the same step, so the cast is listed (500.4 empties it).
    let mut filled = false;
    w.to(|w, d| {
        let have = pool(w);
        if d.kind == DecisionKind::Priority && d.seat == c && filled && have == u32::from(n) {
            return true;
        }
        w.add_mana(c, n.saturating_sub(have as u8));
        filled = true;
        false
    })
}

/// Seat `c` casts the card in `card` at `d`, targets `target` if it is
/// asked to, and stops at its payment window (601.2g, 601.2h).
fn to_payment(w: &mut W, d: &Decision, card: ObjRef, target: Option<ObjRef>) -> Decision {
    let cast = code(class::CAST, cast::operand(card.slot, 0, 0));
    let i = w.index_where(d, |c| c == cast).expect("the cast is listed");
    let mut x = decision(w.apply(d, i));
    if let Some(t) = target {
        let want = u32::from(t.slot) + 16;
        let i = w
            .index_where(&x, |c| arg_of(c) == want)
            .expect("the target is listed");
        x = decision(w.apply(&x, i));
    }
    assert_eq!(w.posing(&x), Some(FrameKind::Cast), "the payment window");
    x
}

/// Whether a departure of seats `mask` waits now (`control::game::blocked`).
fn blocked(w: &mut W, mask: u8) -> bool {
    w.with(|cx| game::blocked(cx, mask)).unwrap()
}

/// Seat `c` answers "done" at its payment window: the cast is paid from
/// its pool and committed (601.2h, 601.2i); returns the next decision.
fn pay(w: &mut W, x: &Decision) -> Decision {
    let done = code(class::DONE, 0);
    let i = w.index_where(x, |c| c == done).expect("done is listed");
    decision(w.apply(x, i))
}

/// CR 104.3a, 601.2, 800.4a (#433): seat 0 casts a spell that needs
/// nothing of seat 2's and stops at its payment window; seat 2 concedes.
/// The departure waits (nothing written, the card still on its way to the
/// stack, seat 2 still in), seat 0 finishes the cast, and the concession
/// asked again then lands.
#[test]
fn a_concession_waits_for_another_seats_open_cast() {
    let (mut w, _) = W::new(43);
    let card = w.put(CARD, 0, zone::hand(0));
    w.bf(STONE, 0);
    let t = w.bf(CARD, 2);
    let d = priority_with_mana(&mut w, 0, 2);
    let x = to_payment(&mut w, &d, card, None);
    let from = w.log.n;
    assert_eq!(w.concede(1 << 2), Ok(false), "the departure waits");
    assert!(blocked(&mut w, 1 << 2));
    assert_eq!(w.log.n, from, "nothing is written");
    assert_eq!(w.left() & 1 << 2, 0, "seat 2 is still in the game");
    assert_eq!(w.zone(card), zone::stack(n4::N), "the cast goes on");
    let p = pay(&mut w, &x);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0));
    assert!(!blocked(&mut w, 1 << 2), "the mark closed");
    assert_eq!(w.concede(1 << 2), Ok(true));
    assert_ne!(w.left() & 1 << 2, 0, "seat 2 left");
    assert!(gx_state::store::resolve(w.g.regions().slots, t).is_none());
    assert_eq!(w.zone(card), zone::stack(n4::N), "the spell stays cast");
    let o = w.step();
    w.play_on(o, 1 << 2, 200);
}

/// CR 104.3a, 601.2, 734.1: the leaver's own open cast is rolled back
/// before its departure: seat 2 casts, stops at its payment window and
/// concedes; the cast frame is gone and its card ceased with it.
#[test]
fn a_leavers_own_open_cast_is_rolled_back() {
    let (mut w, _) = W::new(46);
    let card = w.put(CARD, 2, zone::hand(2));
    w.bf(STONE, 2);
    let d = priority_with_mana(&mut w, 2, 2);
    let x = to_payment(&mut w, &d, card, None);
    assert!(!blocked(&mut w, 1 << 2), "the open cast is the leaver's");
    assert_eq!(w.concede(1 << 2), Ok(true));
    assert_ne!(w.left() & 1 << 2, 0, "seat 2 left");
    assert!(gx_state::store::resolve(w.g.regions().slots, card).is_none());
    let next = decision(w.step());
    assert_ne!(next.tag, x.tag, "the payment window is gone");
    assert_ne!(w.posing(&next), Some(FrameKind::Cast));
    w.play_on(Outcome::Decision(next), 1 << 2, 200);
}

/// CR 104.3a, 800.4a (#433): a decision only the leaver answers inside
/// another seat's open cast makes that cast the leaver's to roll back: the
/// departure cannot wait on it. No card of the test set poses one, so the
/// posed decision's seat is set by hand (read-only check).
#[test]
fn a_decision_the_leaver_answers_does_not_block_its_departure() {
    let (mut w, _) = W::new(47);
    let card = w.put(CARD, 0, zone::hand(0));
    w.bf(STONE, 0);
    let d = priority_with_mana(&mut w, 0, 2);
    to_payment(&mut w, &d, card, None);
    assert!(blocked(&mut w, 1 << 2), "seat 0's cast, seat 0's choice");
    w.g.regions().control.seat = 2;
    assert!(!blocked(&mut w, 1 << 2), "seat 2's own decision: no wait");
    assert!(blocked(&mut w, 1 << 1), "a third seat still waits");
}

/// CR 800.4a, 724.1 (#5601): a decision of seat 0's that seat 2 answers
/// (seat 2 controls seat 0's turn) is not seat 2's own: seat 2 leaving
/// still waits for seat 0's open cast, and seat 0 leaving does not.
#[test]
fn a_decision_another_seat_answers_is_kept_when_the_answerer_leaves() {
    let (mut w, _) = W::new(47);
    let card = w.put(CARD, 0, zone::hand(0));
    w.bf(STONE, 0);
    let d = priority_with_mana(&mut w, 0, 2);
    to_payment(&mut w, &d, card, None);
    w.g.regions().control.answerer = 2;
    assert!(blocked(&mut w, 1 << 2), "the answerer leaves: seat 0's cast waits");
    assert!(!blocked(&mut w, 1 << 0), "the decision's own seat leaves: no wait");
}

/// CR 104.3a, 800.4a, 601.2h, 734.1 (F1): seat 0 pays for a spell with
/// seat 2's mana stone, which it controls; seat 2 concedes in the payment
/// window. The departure waits for the cast (#433): seat 0 pays with the
/// stone and commits, then the concession lands and the stone ceases; no
/// later rollback undoes it.
#[test]
fn another_seats_open_cast_never_undoes_a_concession() {
    let (mut w, _) = W::new(41);
    let bolt = w.put(BOLT, 0, zone::hand(0));
    let stone = w.bf(STONE, 2);
    w.steal(stone, 0);
    let t = w.bf(CARD, 1);
    let d = priority_with_mana(&mut w, 0, 0);
    let x = to_payment(&mut w, &d, bolt, Some(t));
    assert_eq!(w.concede(1 << 2), Ok(false), "the departure waits");
    let tap = w
        .index_where(&x, |c| class_of(c) == class::MANA)
        .expect("the stone's mana ability is listed");
    let mut o = w.apply(&x, tap);
    for _ in 0..4 {
        let Outcome::Decision(y) = o else { break };
        if w.posing(&y) != Some(FrameKind::Cast) {
            o = Outcome::Decision(y);
            break;
        }
        let done = code(class::DONE, 0);
        let i = w.index_where(&y, |c| c == done).expect("done is listed");
        o = w.apply(&y, i);
    }
    let p = decision(o);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0), "committed");
    assert_eq!(w.zone(bolt), zone::stack(n4::N), "the bolt is cast");
    let from = w.log.n;
    assert_eq!(w.concede(1 << 2), Ok(true));
    assert!(
        w.log_from(from)
            .iter()
            .any(|e| e.event_kind() == Some(K::SeatLeaves)),
        "the departure is logged"
    );
    assert_ne!(w.left() & 1 << 2, 0, "seat 2 stays out (104.3a)");
    assert!(gx_state::store::resolve(w.g.regions().slots, stone).is_none());
    let o = w.step();
    w.play_on(o, 1 << 2, 200);
    assert_ne!(w.left() & 1 << 2, 0, "no rollback undid the departure");
}

/// CR 601.2c, 608.2b, 800.4a (#433): seat 0 is choosing a target among
/// which is seat 2's creature when seat 2 concedes; the departure waits,
/// seat 0 targets that creature and casts, seat 2 then leaves and its
/// creature ceases, and on resolution the spell's only target is illegal:
/// it does nothing and goes to the graveyard.
#[test]
fn a_spell_targeting_a_leavers_creature_does_nothing_on_resolution() {
    let (mut w, _) = W::new(45);
    let bolt = w.put(BOLT, 0, zone::hand(0));
    w.bf(STONE, 0);
    let t = w.bf(CARD, 2);
    let d = priority_with_mana(&mut w, 0, 1);
    let cast_bolt = code(class::CAST, cast::operand(bolt.slot, 0, 0));
    let i = w.index_where(&d, |c| c == cast_bolt).unwrap();
    let x = decision(w.apply(&d, i));
    let want = u32::from(t.slot) + 16;
    let k = w
        .index_where(&x, |c| arg_of(c) == want)
        .expect("seat 2's creature is listed");
    assert_eq!(w.concede(1 << 2), Ok(false), "the departure waits");
    let y = decision(w.apply(&x, k));
    assert_eq!(w.posing(&y), Some(FrameKind::Cast), "the payment window");
    let p = pay(&mut w, &y);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0));
    assert_eq!(w.concede(1 << 2), Ok(true));
    assert!(gx_state::store::resolve(w.g.regions().slots, t).is_none());
    let o = w.step();
    w.play_on(o, 1 << 2, 12);
    assert_eq!(w.zone(bolt), zone::graveyard(0), "608.2b: it did nothing");
}
