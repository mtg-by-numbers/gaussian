//! w11-tail-end (#682): a game-ending departure lands its `SeatLeaves`,
//! then `GameOver` alone (#468), never before an owed rest's choice is
//! posed (CR 800.4a, 104.2a, 104.3a, 616.1, 800.4h). The
//! game-over check (`Ctx::game_over`) holds only while no departure's rest
//! is owed (the seat header's tail-owed bit, #584): once the leaver's
//! `SeatLeaves` folded one seat is live, and a rest batch waiting in a
//! `Replace` frame must not be cut off before its choice is posed.
//! Design: docs/hld/13-multiplayer.md "Algorithms" (Split departure). The
//! harness follows `fx13_tail.rs`; four seats, the log is a `gx-log`
//! record. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, Spell, Timing, mana_bit};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;
type Rec = Record<St>;

const ROUTINE: u16 = 9;
const CARD: u16 = 301;
/// An Aura: "you control enchanted creature" (a static layer-2 effect, CR
/// 303.4e, 613.1b), no `ce` record.
const CLASP: u16 = 102;
const CLASP_R: u16 = 8;
use gx_compile::layout::types::CREATURE;
const CLASP_STATIC: [Static; 1] = [Static {
    routine: CLASP_R,
    parts: 1,
    zones: 0,
}];
/// A creature with a cost-free mana ability, the issue's sequence: one
/// batch, "you lose the game and the active seat gains 1 life" (CR 104.3,
/// 605.3b, 800.4a).
const SINK: u16 = 315;
const SINK_R: u16 = 25;
/// The seat header's `flags` byte and its "departure tail owed" bit.
const FLAGS: usize = 7;
const TAIL_OWED: u8 = 1 << 3;
const BF: u8 = zone::battlefield(n4::N);

struct Book {
    sink: [Instr; 6],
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
        let aura = card == CLASP;
        Face {
            types: if aura { 1 << 5 } else { CREATURE },
            power: 2,
            toughness: 2,
            attach: if aura { attach::AURA } else { 0 },
            enchant: if aura { CREATURE } else { 0 },
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == CLASP { &CLASP_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == CLASP_R && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::ATTACHED,
        })
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(spell)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == SINK && i == 0).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.sink,
                regs: 1,
                routine: SINK_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == SINK_R).then(|| self.ability(SINK, 0, 0)).flatten()
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut sink = [Instr::ZERO; 6];
    let text = "BATCH_OPEN\nLOSE_GAME ctx.controller\nGAIN_LIFE ctx.active, #1\nBATCH_CLOSE\nRET";
    assemble(text, &mut sink).unwrap();
    Book { sink }
});

/// Runs `f` on a thread with room for a few four-seat stores by value.
fn big(f: fn()) {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    rec: Box<Rec>,
    next: u16,
    /// Replay buffers: the replayed store and its `derived`.
    rg: Box<St>,
    rd: Box<Dv>,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game at its first priority decision, recorded from the
    /// empty seeded store.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let rec = Box::new(Record::new(*g));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            rec,
            next: 500,
            rg: Box::new(St::EMPTY),
            rd: Box::new(Dv::ZERO),
        };
        let deck = [CARD; 12];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let d = w.to(|_, d| d.kind == DecisionKind::Priority);
        (w, d)
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Rec, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Rec, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.rec,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, Rec, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.rec, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, Rec, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.rec,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Steps, then answers entry 0 until `stop` holds at a decision.
    fn to(&mut self, mut stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if stop(self, &d) {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Rec, St>(&mut self.g, &mut self.d, &mut *self.rec, &ev, &[]).unwrap()
    }

    /// A card `card` owned (and so controlled, CR 110.2) by `owner` in zone `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Top), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        assert_eq!(self.g.slots[r.slot as usize].controller(), owner);
        r
    }

    /// The layer-2 controller of `o` (D12).
    fn controller(&mut self, o: ObjRef) -> u8 {
        let (g, d) = (&*self.g, &mut *self.d);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        env.derive.pull(g, d, ViewId::Chars).unwrap();
        gx_view::chars::get(&d.view(), o.slot as usize)
            .unwrap()
            .controller()
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn left(&self) -> u8 {
        self.g.header.seat_fields[4]
    }

    fn owed(&self) -> bool {
        self.g.header.seat_fields[FLAGS] & TAIL_OWED != 0
    }

    /// Seat `owner`'s `card` under seat `thief`'s control Aura, settled at a
    /// priority decision with the store controller following layer 2.
    fn clasped(&mut self, card: u16, owner: u8, thief: u8) -> (ObjRef, ObjRef) {
        let bear = self.put(card, owner, BF);
        let clasp = self.put(CLASP, thief, BF);
        self.em(Event::new(K::Attach, 0)
            .with_a(clasp.to_u32())
            .with_b(bear.to_u32()));
        self.to(|w, d| {
            d.kind == DecisionKind::Priority && w.g.slots[bear.slot as usize].controller() == thief
        });
        assert_eq!(self.controller(bear), thief, "613.1b");
        (bear, clasp)
    }

    /// Whether anything of seat `s` is left in the store: an object it
    /// owns, a permanent or spell whose layer-2 controller it is, a pending
    /// trigger or delayed record it controls (800.4a).
    fn holds_anything_of(&mut self, s: u8) -> bool {
        let r = self.g.regions();
        let used =
            |free: &[u32], i: usize| free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0);
        let pending = (0..r.pending.len())
            .any(|i| used(r.pending_free, i) && r.pending[i].controller & 15 == s);
        let delayed =
            (0..r.delayed.len()).any(|i| used(r.delayed_free, i) && r.delayed[i].controller == s);
        let (g, d) = (&*self.g, &mut *self.d);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        env.derive.pull(g, d, ViewId::Chars).unwrap();
        let v = d.view();
        let stack = zone::stack(n4::N);
        let objects = g.slots.iter().enumerate().any(|(i, x)| {
            let ctl = gx_view::chars::get(&v, i).map_or(x.controller(), |e| e.controller());
            let owned = x.owner() == s && x.stack_source == 0;
            let held = (x.zone == BF || x.zone == stack) && ctl == s;
            x.zone != zone::NONE && (owned || held)
        });
        objects || pending || delayed
    }

    /// Rows logged so far.
    fn rows(&self) -> usize {
        self.rec.log.len() as usize
    }

    /// The log rows from `from`.
    fn since(&self, from: usize) -> Vec<Event> {
        (from..self.rows())
            .filter_map(|i| self.rec.log.event(i as u64))
            .collect()
    }

    /// The record replays to the live store (`gx-log` `verify`).
    fn replays(&mut self) {
        verify_into(&*self.rec, &*self.g, &mut *self.rg, &mut *self.rd).expect("replay verifies");
    }

    /// The index of `slot`'s mana ability in `d`'s list.
    fn mana_ability(&mut self, d: &Decision, slot: u16) -> u16 {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| {
                    legal::nth(cx, f, kind, i).is_some_and(|c| {
                        class_of(c) == class::MANA
                            && gx_core::control::activate::split(arg_of(c)).0 == slot
                    })
                })
                .map(|i| i as u16)
        })
        .expect("the mana ability is listed")
    }

    /// From outcome `o`, answers entry 0, armed, for up to `n` answers with
    /// no left seat asked and the tail bit clear at every decision; with
    /// `replay`, the record verifies after every step (unarmed: a replay
    /// copies stores).
    fn play(&mut self, mut o: Outcome, n: usize, replay: bool) -> Outcome {
        for _ in 0..n {
            if replay {
                self.replays();
            }
            let Outcome::Decision(x) = o else { break };
            assert!(!self.owed(), "a decision is posed while the tail is owed");
            assert_eq!(self.left() & (1 << x.answerer), 0, "a left seat is asked");
            let armed = gx_alloc::check::arm();
            o = self.apply(&x, 0);
            assert_eq!(armed.disarm(), 0);
        }
        if replay {
            self.replays();
        }
        o
    }

    /// Seats `mask` concede (CR 104.3a), then play goes on for `n` answers.
    fn concede(&mut self, mask: u8, n: usize) -> Outcome {
        let armed = gx_alloc::check::arm();
        assert_eq!(self.with(|cx| game::leave(cx, mask)), Ok(true));
        let o = self.step();
        assert_eq!(armed.disarm(), 0);
        self.play(o, n, false)
    }
}

/// A game-ending departure (#468): after the last `SeatLeaves` since
/// `from` no 800.4a step row, and `GameOver` alone in its batch.
fn game_over_alone(w: &W, from: usize) {
    let rows = w.since(from);
    let leaves = rows
        .iter()
        .rposition(|e| e.event_kind() == Some(K::SeatLeaves))
        .expect("SeatLeaves");
    let steps = [
        K::ZoneMove,
        K::CeEnd,
        K::PopStack,
        K::TriggerPut,
        K::DelayedEnd,
    ];
    assert!(
        !rows[leaves..]
            .iter()
            .any(|e| e.event_kind().is_some_and(|k| steps.contains(&k))),
        "#468: no 800.4a step after the game-ending SeatLeaves"
    );
    let over = rows
        .iter()
        .find(|e| e.event_kind() == Some(K::GameOver))
        .expect("GameOver");
    // Beside it only `TailOwed` 0: the bit the `SeatLeaves` batch set.
    let alone = rows.iter().filter(|e| e.batch == over.batch).all(|e| {
        e.event_kind() == Some(K::GameOver) || (e.event_kind() == Some(K::TailOwed) && e.b == 0)
    });
    assert!(alone, "#468: GameOver alone in its batch");
    assert!(!w.owed(), "the bit is clear");
}

/// What a game-ending departure leaves: whether anything of seat `u`'s,
/// the creature's zone and layer-2 controller, the winners, and whether a
/// departure row follows `GameOver`.
#[derive(Debug, PartialEq, Eq)]
struct End {
    leaver_left_anything: bool,
    zone: u8,
    controller: u8,
    winners: u8,
    late: bool,
}

fn end_of(w: &mut W, bear: ObjRef, u: u8, from: usize) -> End {
    let rows = w.since(from);
    let over = rows
        .iter()
        .position(|e| e.event_kind() == Some(K::GameOver))
        .expect("104.2a: GameOver is logged");
    let departure = [
        K::ZoneMove,
        K::CeEnd,
        K::PopStack,
        K::TriggerPut,
        K::DelayedEnd,
        K::TailOwed,
    ];
    let late = rows[over..]
        .iter()
        .any(|e| e.event_kind().is_some_and(|k| departure.contains(&k)));
    End {
        leaver_left_anything: w.holds_anything_of(u),
        zone: w.zone(bear),
        controller: w.controller(bear),
        winners: w.g.header.seat_fields[5],
        late,
    }
}

// ------------------------------------------------------------- the scenario

/// "Stub Survivor", seat `s`, is the last opponent of seat `u`: the two
/// other seats concede first (three seats left at the end of the game, CR
/// 800.4a), seat `s` holds two "gain one more" effects, and `u` controls
/// `s`'s creature through its control Aura and owns a permanent too.
fn last_pair(seed: u64) -> (W, u8, u8, ObjRef) {
    let (mut w, d0) = W::new(seed);
    let s = d0.seat;
    let u = (s + 1) % 4;
    let (bear, _) = w.clasped(SINK, s, u);
    w.put(CARD, u, BF);
    w.put(stub::GAIN_PLUS_ONE, s, BF);
    w.put(stub::GAIN_PLUS_ONE_TOO, s, BF);
    let others = 0b1111 & !(1 << s) & !(1 << u);
    w.concede(others, 10);
    (w, s, u, bear)
}

/// The outcome of `u`'s activation and the choice it poses.
fn activate(w: &mut W, s: u8, u: u8, bear: ObjRef) -> Decision {
    let d = w.to(|_, d| d.kind == DecisionKind::Priority && d.seat == u);
    assert_eq!(w.g.header.seat_fields[2], s, "seat s is active");
    let i = w.mana_ability(&d, bear.slot);
    let armed = gx_alloc::check::arm();
    let o = w.apply(&d, i);
    assert_eq!(armed.disarm(), 0);
    decision(o)
}

/// CR 104.3, 104.2a, 616.1, 800.4a: the last opponent's loss batch waits on
/// the survivor's order choice; the choice goes to the survivor, never to
/// the seat that lost, and once it is answered the game ends: `GameOver`
/// alone after the `SeatLeaves` (#468).
#[test]
fn the_last_opponents_departure_poses_its_choice_and_finishes() {
    big(|| {
        let (mut w, s, u, bear) = last_pair(171);
        let from = w.rows();
        let x = activate(&mut w, s, u, bear);
        assert_eq!(x.kind, DecisionKind::Choose);
        assert_eq!(x.answerer, s, "616.1: the affected seat chooses");
        let armed = gx_alloc::check::arm();
        let o = w.apply(&x, 0);
        assert_eq!(armed.disarm(), 0);
        let o = w.play(o, 10, true);
        assert_eq!(o, Outcome::Over, "104.2a");
        let end = end_of(&mut w, bear, u, from);
        // #468: the departure ends the game, so it is `GameOver` alone and
        // the leaver's objects (its Aura on `s`'s creature) are kept.
        assert!(end.leaver_left_anything && !end.late, "{end:?}");
        assert_eq!((end.zone, end.controller, end.winners), (BF, s, 1 << s));
        game_over_alone(&w, from);
    });
}

/// The state a rest batch waiting on its choice leaves, built by hand: the
/// survivor's order choice is open (a `Replace` frame on top), the last
/// opponent has left (`SeatLeaves`) and its departure's rest is owed
/// (`TailOwed` 1). No stub changes a departure row yet, so no engine path
/// reaches it; the loop under test is the same one.
fn owed_with_choice(seed: u64) -> (W, u8, u8, Decision) {
    let (mut w, s, u, bear) = last_pair(seed);
    let x = activate(&mut w, s, u, bear);
    assert_eq!(x.answerer, s);
    w.em(Event::new(K::SeatLeaves, 0).with_b(1 << u));
    w.em(Event::new(K::TailOwed, 0).with_b(1));
    assert!(w.owed());
    assert_eq!(w.left() & (1 << u), 1 << u);
    (w, s, u, x)
}

/// CR 800.4a, 104.2a, 616.1 (#682): one live seat but a rest owed and a
/// `Replace` frame waiting: the step poses the choice (to the survivor,
/// CR 800.4h: never the seat that left) instead of ending the game, and the
/// store is untouched by it.
#[test]
fn an_owed_rest_waiting_on_a_choice_does_not_end_the_game_before_it() {
    big(|| {
        let (mut w, s, u, x) = owed_with_choice(181);
        let snap = *w.g;
        let armed = gx_alloc::check::arm();
        let o = w.step();
        assert_eq!(armed.disarm(), 0);
        let Outcome::Decision(y) = o else {
            panic!("the game ended with the rest owed and the choice never posed: {o:?}");
        };
        assert_eq!((y.kind, y.answerer), (DecisionKind::Choose, s));
        assert_ne!(y.answerer, u, "800.4h: a seat that left is asked nothing");
        assert_eq!(y.tag, x.tag, "the same choice");
        assert!(*w.g == snap, "posing writes nothing");
    });
}

/// With no rest owed the same state is over (104.2a): the live-seat clause
/// still holds, and the owed bit alone does not end a game.
#[test]
fn a_game_with_one_live_seat_and_nothing_owed_is_over() {
    big(|| {
        let (mut w, _s, _u, _x) = owed_with_choice(182);
        w.em(Event::new(K::TailOwed, 0).with_b(0));
        assert!(!w.owed());
        assert_eq!(w.step(), Outcome::Over, "104.2a");
        assert!(w.with(|cx| cx.game_over()));
    });
}

/// The check itself: `GameOver` set ends the game whatever is owed; the
/// live-seat clause waits for an owed rest (CR 800.4a, 104.2a).
#[test]
fn game_over_waits_for_an_owed_rest_only_through_the_live_seat_clause() {
    big(|| {
        let (mut w, s, _u, _x) = owed_with_choice(183);
        assert!(!w.with(|cx| cx.game_over()), "owed: not over");
        w.em(Event::new(K::GameOver, 0).with_b(1 << s));
        assert!(w.with(|cx| cx.game_over()), "104.2b: the flag ends it");
    });
}

/// CR 104.3a, 800.4a: the same end by a concession while the survivor's
/// choice is open: the concession's `SeatLeaves`, then `GameOver` alone,
/// the game over with the leaver's objects kept (#468).
#[test]
fn a_concession_with_a_choice_open_finishes_its_departure() {
    big(|| {
        let (mut w, s, u, bear) = last_pair(191);
        let x = activate(&mut w, s, u, bear);
        let from = w.rows();
        let armed = gx_alloc::check::arm();
        assert_eq!(w.with(|cx| game::leave(cx, 1 << u)), Ok(true));
        let o = w.step();
        assert_eq!(armed.disarm(), 0);
        assert_eq!(o, Outcome::Over, "104.2a, {x:?}");
        let end = end_of(&mut w, bear, u, from);
        assert!(end.leaver_left_anything && !end.late, "#468: {end:?}");
        game_over_alone(&w, from);
    });
}

/// CR 734.1: a mark opened before the activation, then the choice, the
/// departure and the end of the game, rolls back to the store byte for byte.
#[test]
fn rollback_across_the_departure_restores_the_store() {
    big(|| {
        let (mut w, s, u, bear) = last_pair(172);
        let d = w.to(|_, d| d.kind == DecisionKind::Priority && d.seat == u);
        let i = w.mana_ability(&d, bear.slot);
        let snap = *w.g;
        let h = open_mark::<Full, Rec, St>(&mut w.g, &w.rec).unwrap();
        let armed = gx_alloc::check::arm();
        let x = decision(w.apply(&d, i));
        assert_eq!(x.answerer, s);
        let o = w.apply(&x, 0);
        assert_eq!(armed.disarm(), 0);
        let o = w.play(o, 10, false);
        assert_eq!(o, Outcome::Over);
        assert!(*w.g != snap);
        let mut keeps = [Event::ZERO; 4];
        rollback::<Full, Rec, St>(&mut w.g, &mut w.d, &mut *w.rec, h, &mut keeps, &[]).unwrap();
        assert!(*w.g == snap, "store differs after rollback");
    });
}
