//! A seat that concedes while a decision is posed to it (CR 800.4a, 104.3a,
//! 903.9a, 117.5): the departed seat is asked nothing more and the game goes
//! on (docs/hld/13-multiplayer.md "Leave"). One test per frame kind that poses
//! a decision. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, cast, frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, Leg, Spell, Target, Timing, Trigger, leg, mana_bit, this};
use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const ROUTINE: u16 = 9;
const CARD: u16 = 301;
/// A commander whose spell costs `{X}` and nothing else (CR 107.3).
const XCARD: u16 = 302;
/// A legendary 2/2 (CR 704.5j).
const LEGEND: u16 = 303;

/// A creature with `{0}`: target creature: nothing (CR 602.2b).
const ZAPPER: u16 = 310;
/// A creature with "sacrifice a permanent: nothing" (CR 602.2b, 701.21a).
const SACKER: u16 = 311;
/// A cost-free "draw a card" marked as a mana ability (CR 605.3b): no stack.
const FONT: u16 = 312;
/// "Whenever a creature dies, target creature": nothing (CR 603.3d).
const WATCHER: u16 = 313;
const ZAP_R: u16 = 20;
const SACK_R: u16 = 21;
const FONT_R: u16 = 22;
const WATCH_R: u16 = 23;
/// `TriggerOrder`'s pc at target 0 (control/trigger/targets.rs `BASE`).
const TARGET_PC: u16 = 0x100;
const CREATURE: u16 = 1 << 3;
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];
const SACK_LEGS: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE,
    n: 1,
    filter: Filter::ANY,
}];

/// Every card: a 2/2 creature, and an instant-speed spell costing `{2}`;
/// four of them also carry one ability.
struct Book {
    font: [Instr; 3],
    ret: [Instr; 2],
}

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
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: 1 << 3,
            supertypes: if card == LEGEND { 1 << 1 } else { 0 },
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
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        if card == XCARD {
            return Some(Spell {
                cost: [0; 8],
                x: true,
                ..spell()
            });
        }
        Some(spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(spell)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let (routine, targets, costs, mana): (u16, &[Target], &[Leg], bool) = match card {
            ZAPPER => (ZAP_R, &ONE_CREATURE, &[], false),
            SACKER => (SACK_R, &[], &SACK_LEGS, false),
            FONT => (FONT_R, &[], &[], true),
            _ => return None,
        };
        (i == 0).then_some(Ability {
            cost: [0; 8],
            tap: false,
            mana: mana && mana_bit(false, true, false, false),
            effect: Spell {
                targets,
                ops: if mana { &self.font } else { &self.ret },
                regs: 1,
                routine,
                ..Spell::EMPTY
            },
            costs,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let card = match r {
            ZAP_R => ZAPPER,
            SACK_R => SACKER,
            FONT_R => FONT,
            _ => return None,
        };
        self.ability(card, 0, 0)
    }
    fn has_triggers(&self) -> bool {
        true
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == WATCHER && i == 0).then(|| self.watcher())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == WATCH_R).then(|| self.watcher())
    }
}

impl Book {
    fn watcher(&self) -> Trigger<'_> {
        Trigger {
            on: gx_prog::spell::On::Die,
            seat: gx_prog::spell::seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                targets: &ONE_CREATURE,
                ops: &self.ret,
                regs: 1,
                routine: WATCH_R,
                ..Spell::EMPTY
            },
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut font = [Instr::ZERO; 3];
    assemble("DRAW ctx.controller, #1\nRET", &mut font).unwrap();
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { font, ret }
});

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
    /// A four-seat Commander game (format row 0) at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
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
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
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

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// The index of action `want` in decision `d`'s legal list.
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let posing = d.frame;
        let kind = d.kind;
        let count = d.count;
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i) == Some(want))
                .map(|i| i as u16)
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// A card of `owner` created in zone `z`, marked as commander `k` (0 or
    /// 1): the marker is physical and set at setup (13, D20).
    fn commander(&mut self, owner: u8, z: u8, k: u8) -> ObjRef {
        self.commander_of(CARD, owner, z, k)
    }

    /// [`W::commander`] for card `card`.
    fn commander_of(&mut self, card: u16, owner: u8, z: u8, k: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Top), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        let mark = Event::new(K::Designate, 0)
            .with_a(r.to_u32())
            .with_c(u32::from(designation::COMMANDER) | u32::from(k + 1) << 8);
        self.em(mark);
        r
    }

    /// `n` colourless mana in `seat`'s pool.
    fn add_mana(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n)));
    }

    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }

    fn left(&mut self) -> u8 {
        self.g.regions().seat_fields[4]
    }

    /// Passes (entry 0) to a decision the `Sba` frame poses, or to a priority
    /// decision after `rounds` more `StepBegin` rows.
    fn next_sba_choice(&mut self) -> Option<Decision> {
        let o = self.step();
        let start = self.log.n;
        let o = self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority
                    && w.log.ev[start..w.log.n.min(8192)]
                        .iter()
                        .any(|e| e.event_kind() == Some(K::StepBegin)))
        });
        let d = decision(o);
        (self.posing(&d) == Some(FrameKind::Sba)).then_some(d)
    }
}

/// CR 903.9a, 800.4a: the owner of a commander in the graveyard concedes at
/// its offer to return it to the command zone. The `Sba` frame still holds
/// the commander's `ObjRef`, which ceased to exist with the leaver's
/// objects; the withdrawn offer re-reads the store, so the commander is not
/// moved and the departed seat is asked nothing.
#[test]
fn a_seat_that_concedes_at_its_commander_offer_is_asked_nothing() {
    let (mut w, _) = W::new(8);
    let c = w.commander(1, zone::battlefield(n4::N), 0);
    w.em(Event::new(K::MarkDamage, 0).with_a(c.to_u32()).with_c(2));
    let offer = w.next_sba_choice().expect("the 903.9a offer");
    assert_eq!((offer.kind, offer.seat), (DecisionKind::Choose, 1));
    assert_eq!(w.posing(&offer), Some(FrameKind::Sba));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let alive = w.with(|cx| game::leave(cx, 1 << 1).unwrap());
    assert!(alive, "three seats are left");
    assert_eq!(w.left() & 0b10, 0b10, "seat 1 has left");
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
    let o = step::<Full, Log, St, StoreRng>(&mut w.g, &mut w.d, &mut *w.log, &mut env);
    assert_eq!(armed.disarm(), 0);
    let next = decision(o.expect("the game goes on after the departure"));
    assert_ne!(next.answerer, 1, "the departed seat is asked nothing");
    assert_ne!(next.seat, 1);
    assert_ne!(
        w.posing(&next),
        Some(FrameKind::Sba),
        "the withdrawn offer is not posed again"
    );
    let to_command = w.log.ev[from..w.log.n.min(8192)].iter().any(|e| {
        e.event_kind() == Some(K::ZoneMove) && e.c() & 0xFF == u32::from(zone::command(n4::N))
    });
    assert!(
        !to_command,
        "no move to the command zone after the departure"
    );
    assert_ne!(
        w.g.slots[c.slot as usize].zone,
        zone::command(n4::N),
        "its commander did not return"
    );
    assert!(
        gx_state::store::resolve(w.g.regions().slots, c).is_none(),
        "an object the departed seat owns has ceased to exist"
    );
}

impl W {
    /// From `o`, plays on to `seat`'s priority with `mana` colourless in its
    /// pool and casts the commander in slot `slot`; the first decision after.
    fn cast_commander(&mut self, mut o: Outcome, seat: u8, slot: u16, mana: u8) -> Outcome {
        let mut filled = false;
        let d = loop {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.seat == seat && filled {
                if self.pool_units(seat as usize) == u32::from(mana) {
                    break d;
                }
                filled = false;
            }
            if d.kind == DecisionKind::Priority && d.seat == seat - 1 {
                let have = self.pool_units(seat as usize) as u8;
                self.add_mana(seat, mana.saturating_sub(have));
                filled = true;
            }
            o = self.apply(&d, 0);
        };
        let i = self
            .index_of(&d, code(class::CAST, cast::operand(slot, 0, 0)))
            .expect("listed from the command zone");
        self.apply(&d, i)
    }

    /// A permanent of card `card` owned and controlled by `owner`, on the
    /// battlefield (or in `z`).
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// Plays entry 0 until a decision `stop` accepts, at most 4000 answers.
    fn to(&mut self, mut stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let o = self.step();
        decision(self.until(o, |w, d| stop(w, d)))
    }

    /// Seat `d.answerer` concedes while `d` is pending (CR 104.3a, 800.4a):
    /// the departure runs armed, the next step succeeds, the departed seat is
    /// asked nothing, and the game plays on for 300 more answers. Returns the
    /// next decision.
    fn concede(&mut self, d: &Decision) -> Decision {
        self.concede_seat(d.answerer, |_| {})
    }

    /// Seat `gone` concedes (it need not be the answerer); `check` runs
    /// right after the departure, before anything steps. Returns the next
    /// decision, not yet answered.
    fn depart(&mut self, gone: u8, check: impl FnOnce(&mut W)) -> Decision {
        let armed = gx_alloc::check::arm();
        let alive = self.with(|cx| game::leave(cx, 1 << gone).unwrap());
        assert!(alive, "three seats are left");
        assert_ne!(self.left() & (1 << gone), 0, "the seat has left");
        check(self);
        let next = decision(self.step());
        assert_ne!(next.answerer, gone, "the departed seat is asked nothing");
        assert_eq!(armed.disarm(), 0);
        next
    }

    /// Answers entry 0 from `next` for 300 decisions, none of them `gone`'s.
    fn play_on(&mut self, next: Decision, gone: u8) {
        let armed = gx_alloc::check::arm();
        let mut o = Outcome::Decision(next);
        for _ in 0..300 {
            let Outcome::Decision(x) = o else { break };
            assert_ne!(x.answerer, gone);
            o = self.apply(&x, 0);
        }
        assert_eq!(armed.disarm(), 0);
    }

    /// [`W::depart`], then [`W::play_on`]; returns the decision after the
    /// departure as it was posed.
    fn concede_seat(&mut self, gone: u8, check: impl FnOnce(&mut W)) -> Decision {
        let next = self.depart(gone, check);
        self.play_on(next, gone);
        next
    }

    /// Whether a frame of `kind` is on the control stack.
    fn has_frame(&mut self, kind: FrameKind) -> bool {
        self.with(|cx| {
            let mut at = cx.top();
            while let Some(f) = at {
                if f.kind == kind {
                    return true;
                }
                if f.below == gx_state::event::emit::frame::NONE_BELOW {
                    break;
                }
                at = cx.frame(f.below);
            }
            false
        })
    }

    /// The posing frame's pc.
    fn pc_of(&mut self, d: &Decision) -> Option<u16> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.pc)
    }

    /// The index of `slot`'s ability of class `cls` in `d`'s list.
    fn index_ability(&mut self, d: &Decision, cls: u8, slot: u16) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| {
                    legal::nth(cx, f, kind, i).is_some_and(|c| {
                        class_of(c) == cls && gx_core::control::activate::split(arg_of(c)).0 == slot
                    })
                })
                .map(|i| i as u16)
        })
    }

    /// Plays on to `seat`'s next priority decision, past the one it holds
    /// now (posed before the board was set up).
    fn priority_of(&mut self, seat: u8) -> Decision {
        let mut first = true;
        self.to(|_, d| {
            let mine = d.kind == DecisionKind::Priority && d.seat == seat;
            mine && !std::mem::take(&mut first)
        })
    }
}

/// CR 117.5, 800.4a: the holder of priority concedes.
#[test]
fn a_seat_that_concedes_holding_priority_gives_it_on() {
    let (mut w, d) = W::new(11);
    assert_eq!(w.posing(&d), Some(FrameKind::Priority));
    let next = w.concede(&d);
    assert_eq!(next.kind, DecisionKind::Priority);
}

/// CR 103.5, 800.4a: a seat concedes at its keep-or-mulligan decision.
#[test]
fn a_seat_that_concedes_at_its_mulligan_is_skipped() {
    let mut w = W::new(12).0;
    *w.g = St::EMPTY;
    w.g.set_rng(&Xoshiro256::from_seed(12));
    *w.d = Dv::ZERO;
    w.log.n = 0;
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
    let d = w.to(|_, d| d.kind == DecisionKind::Mulligan);
    assert_eq!(w.posing(&d), Some(FrameKind::Game));
    w.concede(&d);
}

/// CR 704.5j, 800.4a: a seat concedes at its legend-rule choice; the other
/// seats' pass goes on and nothing of the departed seat's is moved.
#[test]
fn a_seat_that_concedes_at_its_legend_choice_is_asked_nothing() {
    let (mut w, _) = W::new(13);
    let bf = zone::battlefield(n4::N);
    w.put(LEGEND, 1, bf);
    w.put(LEGEND, 1, bf);
    w.put(LEGEND, 2, bf);
    w.put(LEGEND, 2, bf);
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Sba));
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 1));
    let next = w.concede(&d);
    assert_eq!(next.seat, 2, "the next legend group is seat 2's");
}

/// CR 616.1, 800.4a: the seat asked which replacement applies concedes; the
/// frame is rebuilt: the row it chose for (its own draw) and its other rows
/// drop, and the batch goes on without it.
#[test]
fn a_seat_that_concedes_at_a_replacement_choice_is_asked_nothing() {
    let (mut w, _) = W::new(14);
    let bf = zone::battlefield(n4::N);
    for s in 0..4u8 {
        w.put(stub::MAY_DRAW_TWO, s, bf);
    }
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    w.concede(&d);
}

/// CR 508.1, 800.4a: the attacking seat concedes while declaring attackers.
#[test]
fn a_seat_that_concedes_declaring_attackers_ends_its_combat() {
    let (mut w, _) = W::new(15);
    let a = gx_core::control::step::active(&mut *w.g);
    w.put(CARD, a, zone::battlefield(n4::N));
    let d = w.to(|_, d| d.kind == DecisionKind::DeclareAttackers);
    assert_eq!(d.seat, a);
    w.concede(&d);
}

/// CR 509.1, 800.4a: a defending seat concedes while declaring blockers.
#[test]
fn a_seat_that_concedes_declaring_blockers_is_asked_nothing() {
    let (mut w, _) = W::new(16);
    let a = gx_core::control::step::active(&mut *w.g);
    let bf = zone::battlefield(n4::N);
    w.put(CARD, a, bf);
    for s in (0..4u8).filter(|&s| s != a) {
        w.put(CARD, s, bf);
    }
    let d = w.to(|_, d| d.kind == DecisionKind::DeclareAttackers);
    let o = w.apply(&d, 0);
    let b = decision(w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers));
    assert_ne!(b.seat, a);
    w.concede(&b);
}

/// CR 601.2b, 800.4a: a seat concedes while announcing X for a cast; the
/// cast is rolled back before the departure.
#[test]
fn a_seat_that_concedes_announcing_x_leaves_no_cast_behind() {
    let (mut w, d) = W::new(17);
    let seat = 2u8;
    let c = w.commander_of(XCARD, seat, zone::command(n4::N), 0);
    let o = w.cast_commander(Outcome::Decision(d), seat, c.slot, 5);
    let x = decision(w.until(o, |_, d| d.topic == gx_core::control::Topic::Announce));
    assert_eq!(w.posing(&x), Some(FrameKind::Cast));
    w.concede(&x);
}

/// CR 514.1, 800.4a: a seat concedes at the cleanup discard (a `Choose`
/// frame): its turn goes on without it.
#[test]
fn a_seat_that_concedes_at_the_cleanup_discard_is_asked_nothing() {
    let (mut w, _) = W::new(18);
    let a = gx_core::control::step::active(&mut *w.g);
    for _ in 0..5 {
        w.put(CARD, a, zone::hand(a as usize));
    }
    let d = w.to(|w, d| d.kind == DecisionKind::Choose && w.posing(d) == Some(FrameKind::Choose));
    assert_eq!(d.seat, a);
    w.concede(&d);
}

/// CR 603.3b, 800.4d: a seat concedes while ordering its triggers; its
/// rows are dropped and the game goes on.
#[test]
fn a_seat_that_concedes_ordering_triggers_is_asked_nothing() {
    let (mut w, _) = W::new(19);
    let bf = zone::battlefield(n4::N);
    w.put(gx_view::trig_index::stub::DEATH_WATCH, 1, bf);
    w.put(gx_view::trig_index::stub::DEATH_WATCH, 1, bf);
    let v = w.put(CARD, 3, bf);
    w.em(Event::new(K::MarkDamage, 0).with_a(v.to_u32()).with_c(2));
    let d = w.to(|_, d| d.kind == DecisionKind::TriggerOrder);
    assert_eq!(d.seat, 1);
    w.concede(&d);
}

/// CR 602.2b, 601.2c, 800.4a: the seat activating an ability concedes while
/// choosing its target. The activation is rolled back before the departure
/// and no `Activate` frame, nor the ability, survives it.
#[test]
fn a_seat_that_concedes_choosing_an_activation_target_leaves_no_frame() {
    let (mut w, d0) = W::new(21);
    let s = d0.seat;
    let bf = zone::battlefield(n4::N);
    let z = w.put(ZAPPER, s, bf);
    w.put(CARD, (s + 1) % 4, bf);
    w.put(CARD, (s + 2) % 4, bf);
    let d = w.priority_of(s);
    let i = w
        .index_ability(&d, class::ACTIVATE, z.slot)
        .expect("the ability is listed");
    let t = decision(w.apply(&d, i));
    assert_eq!((t.kind, t.answerer), (DecisionKind::Choose, s));
    assert_eq!(w.posing(&t), Some(FrameKind::Activate));
    assert!(w.has_frame(FrameKind::Activate));
    w.concede_seat(s, |w| {
        assert!(!w.has_frame(FrameKind::Activate), "the activation is gone")
    });
}

/// CR 602.2b, 701.21a, 800.4a: the seat activating an ability concedes
/// while choosing what to sacrifice for its cost.
#[test]
fn a_seat_that_concedes_choosing_an_activation_cost_leaves_no_frame() {
    let (mut w, d0) = W::new(22);
    let s = d0.seat;
    let bf = zone::battlefield(n4::N);
    let z = w.put(SACKER, s, bf);
    w.put(CARD, s, bf);
    w.put(CARD, s, bf);
    let d = w.priority_of(s);
    let i = w
        .index_ability(&d, class::ACTIVATE, z.slot)
        .expect("the ability is listed");
    let c = decision(w.apply(&d, i));
    assert_eq!((c.kind, c.answerer), (DecisionKind::Choose, s));
    assert_eq!(w.posing(&c), Some(FrameKind::Activate));
    w.concede_seat(s, |w| {
        assert!(!w.has_frame(FrameKind::Activate), "the activation is gone")
    });
}

/// CR 605.3b, 616.1, 800.4a (#375): a mana ability's frame has no undo mark
/// of its own, so the rollback of open casts misses it. The seat running one
/// whose effect needs a replacement choice concedes at that choice; no
/// `Activate` frame may survive its departure.
#[test]
#[ignore = "defect: an unmarked mana-ability Activate frame survives its controller's concession; #375"]
fn a_seat_that_concedes_inside_a_mana_ability_leaves_no_frame() {
    let (mut w, d0) = W::new(23);
    let s = d0.seat;
    let bf = zone::battlefield(n4::N);
    let f = w.put(FONT, s, bf);
    for seat in 0..4 {
        w.put(stub::MAY_DRAW_TWO, seat, bf);
    }
    let d = w.priority_of(s);
    let i = w
        .index_ability(&d, class::MANA, f.slot)
        .expect("the mana ability is listed");
    let r = decision(w.apply(&d, i));
    assert_eq!((r.kind, r.answerer), (DecisionKind::Choose, s));
    assert_eq!(w.posing(&r), Some(FrameKind::Replace));
    assert!(w.has_frame(FrameKind::Activate));
    w.concede_seat(s, |w| {
        assert!(!w.has_frame(FrameKind::Activate), "the frame is gone")
    });
}

/// CR 603.3d, 800.4a: the controller of a trigger concedes while choosing
/// its target (the `TriggerOrder` frame past its ordering stage); the row's
/// stack object ceased with it and the placing goes on.
#[test]
fn a_seat_that_concedes_choosing_a_trigger_target_is_asked_nothing() {
    let (mut w, _) = W::new(24);
    let bf = zone::battlefield(n4::N);
    w.put(WATCHER, 1, bf);
    w.put(CARD, 2, bf);
    let v = w.put(CARD, 3, bf);
    w.em(Event::new(K::MarkDamage, 0).with_a(v.to_u32()).with_c(2));
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::TriggerOrder));
    assert_eq!((d.kind, d.answerer), (DecisionKind::Choose, 1));
    assert!(w.pc_of(&d).is_some_and(|pc| pc >= TARGET_PC));
    w.concede(&d);
}

/// CR 704.5j, 800.4a: a seat that is not choosing concedes while another
/// answers its legend-rule choice. The choice is posed again and answers.
#[test]
fn a_bystanders_concession_keeps_a_legend_choice_answerable() {
    let (mut w, _) = W::new(25);
    let bf = zone::battlefield(n4::N);
    w.put(LEGEND, 1, bf);
    w.put(LEGEND, 1, bf);
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Sba));
    assert_eq!((d.kind, d.answerer), (DecisionKind::Choose, 1));
    let next = w.depart(3, |_| {});
    assert_eq!(w.posing(&next), Some(FrameKind::Sba));
    assert_eq!(next.answerer, 1, "the same seat chooses again");
    assert_ne!(next.tag, d.tag, "the choice is posed again");
    w.play_on(next, 3);
}
