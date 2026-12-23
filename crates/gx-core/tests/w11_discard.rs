//! A player discards cards (w11-discard; docs/hld/04-control-stack.md
//! "Decisions"; CR 701.9a, 701.9b, 101.3, 800.4a): `DISCARD seat, n, #0` poses
//! the discarding player (not the spell's controller) a hand choice of
//! exactly `min(n, hand)` cards, and discards every card with no choice when
//! `n` reaches the whole hand. The routines are the ops `gx-compile`'s
//! discard shape emits. Four seats; every engine call runs armed, allocating
//! nothing. Invented card names only.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::emit::rollback;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, open_mark};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

/// "Stub Memory Leak": target player discards two cards.
const LEAK: u16 = 401;
/// "Stub Hand Sweep": each opponent discards a card.
const SWEEP: u16 = 402;
/// "Stub Clean Slate": discard your hand.
const SLATE: u16 = 403;
/// "Stub Mass Discard": each player discards a card.
const MASS: u16 = 404;
/// Filler: a creature card.
const FILLER: u16 = 411;

const LEAK_R: u16 = 9;
const SWEEP_R: u16 = 10;
const SLATE_R: u16 = 11;
const MASS_R: u16 = 12;

const ANY_PLAYER: [Target; 1] = [Target::plain(0, 0, true)];

struct Book {
    leak: Vec<Instr>,
    sweep: Vec<Instr>,
    slate: Vec<Instr>,
    mass: Vec<Instr>,
}

fn ops(text: &str) -> Vec<Instr> {
    let mut ops = vec![Instr::ZERO; 32];
    let n = assemble(text, &mut ops).expect("the routine assembles");
    ops.truncate(n + 1);
    ops
}

impl Book {
    fn new() -> Book {
        Book {
            leak: ops("DISCARD r0, #2, #0\nRET"),
            // As `routine::discard` compiles "each opponent discards a card".
            sweep: ops("DISCARD ctx.controller, #1, #2\nRET"),
            // ... and "each player discards a card" (CR 101.4).
            mass: ops("DISCARD ctx.controller, #1, #1\nRET"),
            // "Discard your hand": the count reaches every card.
            slate: ops("DISCARD ctx.controller, #255, #0\nRET"),
        }
    }
    fn spell(&self, card: u16) -> Option<Spell<'_>> {
        let (ops, routine, targets): (&Vec<Instr>, u16, &'static [Target]) = match card {
            LEAK => (&self.leak, LEAK_R, &ANY_PLAYER),
            SWEEP => (&self.sweep, SWEEP_R, &[]),
            SLATE => (&self.slate, SLATE_R, &[]),
            MASS => (&self.mass, MASS_R, &[]),
            _ => return None,
        };
        Some(Spell {
            timing: Timing::Instant,
            ops,
            targets,
            regs: 2,
            routine,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        // The spells are typeless (they resolve to the graveyard); the filler is a creature.
        let (types, pt) = if card == FILLER { (1 << 3, 1) } else { (0, 0) };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        Book::spell(self, card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            LEAK_R => Book::spell(self, LEAK),
            SWEEP_R => Book::spell(self, SWEEP),
            SLATE_R => Book::spell(self, SLATE),
            MASS_R => Book::spell(self, MASS),
            _ => None,
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(Book::new);

/// The full log: every emitted row, in order.
struct Log(Box<[Event; 16384]>, usize);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
    }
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

impl Log {
    fn since(&self, at: usize) -> &[Event] {
        &self.0[at.min(self.1)..self.1.min(self.0.len())]
    }
}

const DECK: [u16; 24] = [FILLER; 24];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 16384]), 0),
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
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o.unwrap()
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

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// The legal list of `d`, in order.
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            (0..u32::from(count))
                .map(|i| legal::nth(cx, f, kind, i).unwrap())
                .collect()
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    /// A card `card` owned and controlled by `owner`, created in `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// The slots of `seat`'s hand, in order.
    fn hand(&mut self, seat: u8) -> Vec<u16> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))).to_vec()
    }

    fn graveyard(&mut self, seat: u8) -> usize {
        let r = self.g.regions();
        zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::graveyard(usize::from(seat)),
        )
        .len()
    }

    /// Moves `seat`'s hand cards, from the top, to its library until `keep` remain.
    fn shrink_hand(&mut self, seat: u8, keep: usize) {
        while self.hand(seat).len() > keep {
            let slot = *self.hand(seat).last().unwrap();
            let inc = self.g.slots[usize::from(slot)].incarnation;
            let o = ObjRef {
                slot,
                incarnation: inc,
            };
            let to = pack_dest(zone::library(usize::from(seat)), Pos::Top);
            self.em(Event::zone_move(0, o.to_u32(), to, Cause::Effect));
        }
    }

    fn discards(&self, at: usize) -> usize {
        self.log
            .since(at)
            .iter()
            .filter(|e| e.event_kind() == Some(K::ZoneMove) && e.cause == Cause::Discard as u8)
            .count()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }
}

/// Puts `card` in every hand and passes `d0` once: the next priority
/// holder's copy and its decision (every spell here is instant speed and
/// costs nothing).
fn held_by_next(w: &mut W, d0: Decision, card: u16) -> (ObjRef, Decision) {
    let mut held = [ObjRef::from_u32(0); 4];
    for s in 0..4u8 {
        held[usize::from(s)] = w.put(card, s, zone::hand(usize::from(s)));
    }
    let d = decision(w.apply(&d0, 0));
    (held[usize::from(d.seat)], d)
}

/// Casts the spell in `slot` from `d`'s list.
fn cast(w: &mut W, d: &Decision, slot: u16) -> Outcome {
    let want =
        |c: u32| class_of(c) == class::CAST && gx_core::control::cast::split(arg_of(c)).0 == slot;
    let (posing, kind, count) = (d.frame, d.kind, d.count);
    let i = w
        .with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count)).find(|&i| legal::nth(cx, f, kind, i).is_some_and(want))
        })
        .expect("the spell is castable");
    w.apply(d, i as u16)
}

/// Passes from `o` to the hand choice.
fn to_hand_choice(w: &mut W, o: Outcome) -> Decision {
    decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Choose && w.posing(d) == Some(FrameKind::Choose)
    }))
}

/// Passes until the stack is empty at a priority decision.
fn resolve_fully(w: &mut W, o: Outcome) -> Decision {
    decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    }))
}

/// The slots a hand decision lists as picks, and whether it lists `DONE`.
fn picks(w: &mut W, d: &Decision) -> (Vec<u16>, bool) {
    let list = w.list(d);
    let slots = list
        .iter()
        .filter(|&&c| class_of(c) == class::CHOOSE)
        .map(|&c| {
            arg_of(c)
                .checked_sub(OBJECT_BASE)
                .expect("hand choice carries OBJECT_BASE") as u16
        })
        .collect();
    let done = list.iter().any(|&c| class_of(c) == class::DONE);
    (slots, done)
}

/// Casts "Stub Memory Leak" from the next priority holder, targeting the
/// seat after it; returns the caster, the target and the outcome after the
/// target is chosen.
fn cast_leak(w: &mut W, d0: Decision) -> (u8, u8, Outcome) {
    let (spell, d) = held_by_next(w, d0, LEAK);
    let me = d.seat;
    let o = cast(w, &d, spell.slot);
    let t = w.until(o, |_, d| d.kind != DecisionKind::Priority);
    let td = decision(t);
    let list = w.list(&td);
    // The first target entry that names another seat.
    let mut found = None;
    for (i, &c) in list.iter().enumerate() {
        let s = arg_of(c) as u8;
        if s != me && s < 4 && found.is_none() {
            found = Some((i, s));
        }
    }
    let (i, target) = found.unwrap_or_else(|| panic!("no other seat in {list:?}"));
    (me, target, w.apply(&td, i as u16))
}

/// CR 701.9b, 701.9a: "target player discards two cards": the discarding
/// player (the target, not the spell's controller) is posed a hand choice
/// over its own hand; `DONE` is not listed until two are picked; a card
/// picked is no longer offered. Both picks go to its graveyard as discards.
#[test]
fn the_target_player_chooses_two_cards_to_discard() {
    let (mut w, d0) = W::new(21);
    let (me, t, o) = cast_leak(&mut w, d0);
    let hand = w.hand(t);
    let gy = w.graveyard(t);
    let at = w.log.1;
    let q = to_hand_choice(&mut w, o);
    assert_eq!(q.seat, t, "the discarding player chooses, not the caster");
    assert_ne!(q.seat, me);
    let (offered, done) = picks(&mut w, &q);
    let mut want = hand.clone();
    want.sort_unstable();
    assert_eq!(offered, want, "its own hand, by slot");
    assert!(!done, "two picks are owed");
    let first = offered[0];
    let q2 = decision(w.apply(&q, 0));
    assert_eq!(q2.kind, DecisionKind::Choose);
    let (offered2, done2) = picks(&mut w, &q2);
    assert_eq!(offered2.len(), hand.len() - 1);
    assert!(!offered2.contains(&first));
    assert!(!done2, "one more pick is owed");
    let second = offered2[0];
    let o = w.apply(&q2, 0);
    resolve_fully(&mut w, o);
    for s in [first, second] {
        assert_eq!(
            w.g.slots[usize::from(s)].zone,
            zone::graveyard(usize::from(t)),
            "slot {s} was discarded"
        );
    }
    assert_eq!(w.hand(t).len(), hand.len() - 2);
    assert_eq!(w.graveyard(t), gy + 2);
    assert_eq!(w.discards(at), 2, "each is a Discard move");
}

/// CR 701.9a, 101.3: with exactly one card in hand the target discards it
/// with no choice posed; with none it discards nothing.
#[test]
fn a_short_hand_discards_what_it_has_with_no_choice() {
    for keep in [1usize, 2, 0] {
        let (mut w, d0) = W::new(22 + keep as u64);
        let (spell, d) = held_by_next(&mut w, d0, LEAK);
        let me = d.seat;
        let t = (me + 1) % 4;
        w.shrink_hand(t, keep);
        let gy = w.graveyard(t);
        let o = cast(&mut w, &d, spell.slot);
        let td = decision(w.until(o, |_, d| d.kind != DecisionKind::Priority));
        let list = w.list(&td);
        let i = list.iter().position(|&c| arg_of(c) as u8 == t).unwrap();
        let o = w.apply(&td, i as u16);
        // No `Choose` decision: it resolves straight through.
        let mut asked = 0;
        let end = decision(w.until(o, |w, d| {
            if d.kind == DecisionKind::Choose {
                asked += 1;
            }
            d.kind == DecisionKind::Priority && w.stack_len() == 0
        }));
        assert_eq!(asked, 0, "{keep} cards: nothing to choose");
        assert!(end.count > 0);
        assert_eq!(w.hand(t).len(), 0, "{keep} cards: the hand is empty");
        assert_eq!(w.graveyard(t), gy + keep);
    }
}

/// CR 701.9a: "discard your hand" reaches every card: no choice, the hand
/// is empty and every card is in the graveyard.
#[test]
fn discard_your_hand_discards_every_card_with_no_choice() {
    let (mut w, d0) = W::new(30);
    let (spell, d) = held_by_next(&mut w, d0, SLATE);
    let me = d.seat;
    let in_hand = w.hand(me).len() - 1;
    let gy = w.graveyard(me);
    let at = w.log.1;
    let o = cast(&mut w, &d, spell.slot);
    let mut asked = 0;
    resolve_fully_counting(&mut w, o, &mut asked);
    assert_eq!(asked, 0);
    assert_eq!(w.hand(me).len(), 0);
    // The spell itself went to the graveyard too.
    assert_eq!(w.graveyard(me), gy + in_hand + 1);
    assert_eq!(w.discards(at), in_hand);
}

fn resolve_fully_counting(w: &mut W, o: Outcome, asked: &mut u32) -> Decision {
    decision(w.until(o, |w, d| {
        if d.kind == DecisionKind::Choose {
            *asked += 1;
        }
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    }))
}

/// CR 701.9b, 101.4: "each opponent discards a card": each opponent in
/// turn chooses its own card; the caster is never asked and keeps its hand.
#[test]
fn each_opponent_chooses_its_own_card() {
    let (mut w, d0) = W::new(31);
    let (spell, d) = held_by_next(&mut w, d0, SWEEP);
    let me = d.seat;
    let before: Vec<usize> = (0..4).map(|s| w.hand(s).len()).collect();
    let mut o = cast(&mut w, &d, spell.slot);
    let mut askers = Vec::new();
    for _ in 0..200 {
        let Outcome::Decision(q) = o else { break };
        if q.kind == DecisionKind::Priority && w.stack_len() == 0 {
            break;
        }
        if q.kind == DecisionKind::Choose {
            askers.push(q.seat);
        }
        o = w.apply(&q, 0);
    }
    assert_eq!(askers.len(), 3, "each opponent chose once: {askers:?}");
    assert!(!askers.contains(&me), "the caster is not asked");
    for s in 0..4u8 {
        // The caster cast its spell card; each opponent discarded one.
        assert_eq!(w.hand(s).len(), before[usize::from(s)] - 1, "seat {s}");
    }
}

/// CR 800.4a: the discarding player concedes while it chooses. The spell
/// goes on, the frames unwind, and the game goes on with no decision asked
/// of the departed seat and none empty.
#[test]
fn a_concession_while_the_discarder_chooses_leaves_the_game_sound() {
    let (mut w, d0) = W::new(32);
    let (_, t, o) = cast_leak(&mut w, d0);
    let q = to_hand_choice(&mut w, o);
    assert_eq!(q.seat, t);
    let armed = gx_alloc::check::arm();
    let left = w.with(|cx| game::leave(cx, 1 << t));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(left, Ok(true));
    let mut o = w.step();
    for _ in 0..300 {
        let Outcome::Decision(x) = o else { break };
        assert_ne!(x.answerer, t);
        assert!(x.count > 0, "a decision with no action: {x:?}");
        o = w.apply(&x, 0);
    }
}

/// D6: the whole resolution rolled back to the mark taken as the choice is
/// posed restores the hands, the graveyards and the frames byte for byte.
#[test]
fn rollback_across_the_resolution_restores_the_hands() {
    let (mut w, d0) = W::new(33);
    let (_, t, o) = cast_leak(&mut w, d0);
    let q = to_hand_choice(&mut w, o);
    let hand = w.hand(t);
    let slots = w.g.slots.to_vec();
    let h = open_mark::<Full, dyn FullLog, St>(&mut w.g, &w.log).unwrap();
    let q2 = decision(w.apply(&q, 0));
    let o = w.apply(&q2, 0);
    resolve_fully(&mut w, o);
    assert_ne!(w.hand(t), hand, "the hand changed");
    let mut keeps = [Event::ZERO; 8];
    let armed = gx_alloc::check::arm();
    rollback::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.hand(t), hand, "the hand is back");
    assert_eq!(w.g.slots.to_vec(), slots, "every slot is back");
}

/// CR 101.4, 101.4a: "each player discards a card": the seats choose in
/// APNAP order from the active player, no card moves until the last seat has
/// chosen (so a later seat cannot see an earlier pick), and all four cards go
/// in one batch.
#[test]
fn each_player_chooses_in_turn_then_all_discard_at_once() {
    let (mut w, d0) = W::new(34);
    let (spell, d) = held_by_next(&mut w, d0, MASS);
    let o = cast(&mut w, &d, spell.slot);
    let active = gx_core::control::step::active(&mut *w.g);
    let at = w.log.1;
    let before: Vec<usize> = (0..4).map(|s| w.hand(s).len()).collect();
    let (mut askers, mut early) = (Vec::new(), 0);
    let mut o = o;
    for _ in 0..200 {
        let Outcome::Decision(q) = o else { break };
        if q.kind == DecisionKind::Priority && w.stack_len() == 0 {
            break;
        }
        if q.kind == DecisionKind::Choose {
            askers.push(q.seat);
            early += w.discards(at);
        }
        o = w.apply(&q, 0);
    }
    let want: Vec<u8> = (0..4).map(|i| (active + i) % 4).collect();
    assert_eq!(askers, want, "APNAP from the active player");
    assert_eq!(early, 0, "no discard happens while a seat still chooses");
    assert_eq!(w.discards(at), 4);
    let batches: Vec<u16> = w
        .log
        .since(at)
        .iter()
        .filter(|e| e.event_kind() == Some(K::ZoneMove) && e.cause == Cause::Discard as u8)
        .map(|e| e.batch)
        .collect();
    assert!(batches.iter().all(|&b| b == batches[0]), "one batch");
    for s in 0..4u8 {
        assert_eq!(w.hand(s).len(), before[usize::from(s)] - 1, "seat {s}");
    }
}

/// CR 101.3: a seat holding no more cards than it owes discards them with no
/// choice, in the same one batch as the others.
#[test]
fn a_short_hand_in_an_each_player_discard_is_not_asked() {
    let (mut w, d0) = W::new(35);
    let (spell, d) = held_by_next(&mut w, d0, MASS);
    let short = (d.seat + 2) % 4;
    w.shrink_hand(short, 1);
    let o = cast(&mut w, &d, spell.slot);
    let at = w.log.1;
    let (mut askers, mut o) = (Vec::new(), o);
    for _ in 0..200 {
        let Outcome::Decision(q) = o else { break };
        if q.kind == DecisionKind::Priority && w.stack_len() == 0 {
            break;
        }
        if q.kind == DecisionKind::Choose {
            askers.push(q.seat);
        }
        o = w.apply(&q, 0);
    }
    assert_eq!(askers.len(), 3);
    assert!(!askers.contains(&short));
    assert_eq!(w.hand(short).len(), 0);
    assert_eq!(w.discards(at), 4);
}
