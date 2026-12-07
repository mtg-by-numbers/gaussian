//! Scry and surveil (w10-library2; docs/hld/04-control-stack.md "Decisions";
//! CR 701.22, 701.25, 701.22b, 401.2, 800.4a): `SCRY n` and `SURVEIL n` look at
//! the top `n` cards of the controller's library (`LookAt`, shown to that seat
//! only), pose a `LIBRARY` choice of any number of them (for scry the cards to
//! put on the bottom, for surveil the cards to put into the graveyard), then,
//! only where two or more cards go to the same end, one pick per position;
//! one `LibraryOrder` row per end writes the order: no shuffle and no zone
//! change is heard. Four seats; every engine call runs armed, allocating
//! nothing. Invented card names only.

gx_alloc::install!();

use gx_view::ce::part::features::Features;
use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, apply, frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Timing, Trigger, seat, this};
use gx_state::event::emit::rollback;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, open_mark};
use gx_state::journal::Full;
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::seat_view;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};

/// "Stub Seer Glass": scry 2.
const SEER: u16 = 421;
/// "Stub Far Glass": scry 3.
const FAR: u16 = 422;
/// "Stub Grave Lens": surveil 1.
const LENS: u16 = 423;
/// "Stub Twin Lens": surveil 2.
const TWIN: u16 = 424;
/// "Stub Blank Glass": scry 0.
const BLANK: u16 = 425;
/// "Stub Grave Watcher": "whenever a card is put into a graveyard, ...".
const WATCH: u16 = 426;
/// "Stub Token Seer": creates a token, then scry 3.
const TSEER: u16 = 427;
/// "Stub Token Lens": creates a token, then surveil 2.
const TLENS: u16 = 428;
/// Filler: a creature.
const FILLER: u16 = 411;

const SEER_R: u16 = 21;
const FAR_R: u16 = 22;
const LENS_R: u16 = 23;
const TWIN_R: u16 = 24;
const BLANK_R: u16 = 25;
const WATCH_R: u16 = 26;
const TSEER_R: u16 = 27;
const TLENS_R: u16 = 28;

/// The routines: the op, then a clear of the set register it answers in.
struct Book {
    seer: Vec<Instr>,
    far: Vec<Instr>,
    lens: Vec<Instr>,
    twin: Vec<Instr>,
    blank: Vec<Instr>,
    tseer: Vec<Instr>,
    tlens: Vec<Instr>,
    ret: Vec<Instr>,
}

fn ops(text: &str) -> Vec<Instr> {
    let mut ops = vec![Instr::ZERO; 32];
    let n = assemble(text, &mut ops).expect("the routine assembles");
    ops.truncate(n + 1);
    ops
}

impl Book {
    fn new() -> Book {
        let scry = |n: u8| {
            ops(&format!(
                "SCRY ctx.controller, #{n}, ctx.controller\nSET_OP s0, s0, #0\nRET"
            ))
        };
        let surveil = |n: u8| {
            ops(&format!(
                "SURVEIL ctx.controller, #{n}\nSET_OP s0, s0, #0\nRET"
            ))
        };
        Book {
            seer: scry(2),
            far: scry(3),
            lens: surveil(1),
            twin: surveil(2),
            blank: scry(0),
            tseer: ops(
                "CREATE_TOKEN r2, #8, ctx.controller\nSCRY ctx.controller, #3, ctx.controller\nSET_OP s0, s0, #0\nRET",
            ),
            tlens: ops(
                "CREATE_TOKEN r2, #8, ctx.controller\nSURVEIL ctx.controller, #2\nSET_OP s0, s0, #0\nRET",
            ),
            ret: ops("RET"),
        }
    }
    fn spell(&self, card: u16) -> Option<Spell<'_>> {
        let (ops, routine) = match card {
            SEER => (&self.seer, SEER_R),
            FAR => (&self.far, FAR_R),
            LENS => (&self.lens, LENS_R),
            TWIN => (&self.twin, TWIN_R),
            BLANK => (&self.blank, BLANK_R),
            TSEER => (&self.tseer, TSEER_R),
            TLENS => (&self.tlens, TLENS_R),
            _ => return None,
        };
        Some(Spell {
            timing: Timing::Instant,
            ops,
            consts: &[],
            regs: 1 | 1 << 2 | 1 << 4,
            routine,
            ..Spell::EMPTY
        })
    }
    fn watcher(&self) -> Trigger<'_> {
        Trigger {
            on: On::ToGraveyard,
            seat: seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.ret,
                regs: 1,
                routine: WATCH_R,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = if card == WATCH { ENCHANTMENT } else { CREATURE };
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
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        Book::spell(self, card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            SEER_R => Book::spell(self, SEER),
            FAR_R => Book::spell(self, FAR),
            LENS_R => Book::spell(self, LENS),
            TWIN_R => Book::spell(self, TWIN),
            BLANK_R => Book::spell(self, BLANK),
            TSEER_R => Book::spell(self, TSEER),
            TLENS_R => Book::spell(self, TLENS),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == WATCH && i == 0).then(|| self.watcher())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == WATCH_R).then(|| self.watcher())
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(Book::new);

#[path = "w10_library2/log.rs"]
mod log;
use log::Log;

/// Twelve creature cards per seat (every card is distinct by slot).
const DECK: [u16; 24] = [FILLER; 24];

type St = n4::Store;
type Dv = n4::Derived;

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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, Rng>) -> R) -> R {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx =
            Ctx::<Full, Log, St, Rng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, Log, St, Rng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = Rng::new(Xoshiro256::from_seed(1));
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, Log, St, Rng>(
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
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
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

    /// The slots of `seat`'s library, top first.
    fn library(&mut self, seat: u8) -> Vec<u16> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat))).to_vec()
    }

    fn logged(&self, at: usize, k: K) -> usize {
        self.log
            .since(at)
            .iter()
            .filter(|e| e.event_kind() == Some(k))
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

/// Passes from `o` to the search's `Choose` decision.
fn to_search(w: &mut W, o: Outcome) -> Decision {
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

/// The slots a `LIBRARY` decision lists as picks, and whether it lists `DONE`.
fn picks(w: &mut W, d: &Decision) -> (Vec<u16>, bool) {
    let list = w.list(d);
    let slots = list
        .iter()
        .filter(|&&c| class_of(c) == class::CHOOSE)
        .map(|&c| arg_of(c) as u16)
        .collect();
    let done = list.iter().any(|&c| class_of(c) == class::DONE);
    (slots, done)
}

/// Picks `slot` from the `LIBRARY` decision `d`.
fn pick(w: &mut W, d: &Decision, slot: u16) -> Outcome {
    let list = w.list(d);
    let i = list
        .iter()
        .position(|&c| class_of(c) == class::CHOOSE && arg_of(c) == u32::from(slot))
        .expect("the card is offered");
    w.apply(d, i as u16)
}

/// Ends the pick with `DONE`.
fn done(w: &mut W, d: &Decision) -> Outcome {
    let list = w.list(d);
    let i = list
        .iter()
        .position(|&c| class_of(c) == class::DONE)
        .expect("DONE is listed");
    w.apply(d, i as u16)
}

/// The next `Choose` decision.
fn next_choice(w: &mut W, o: Outcome) -> Decision {
    to_search(w, o)
}

/// A game at the first `Choose` of `card` cast by the next priority holder:
/// the world, the seat, its library as it was, the log mark before the cast
/// and the decision.
fn at_first_choice(seed: u64, card: u16) -> (W, u8, Vec<u16>, usize, Decision) {
    let (mut w, d0) = W::new(seed);
    w.put(WATCH, 2, zone::battlefield(n4::N));
    let (spell, d) = held_by_next(&mut w, d0, card);
    let me = d.seat;
    let lib = w.library(me);
    let at = w.log.1;
    let o = cast(&mut w, &d, spell.slot);
    let q = to_search(&mut w, o);
    assert_eq!(q.seat, me, "the scrying seat chooses");
    (w, me, lib, at, q)
}

/// Draws the top card of `me`'s library: its slot.
fn draw(w: &mut W, me: u8) -> u16 {
    let top = w.library(me)[0];
    let o = w.g.obj(top).unwrap();
    w.em(Event::draw(0, me, o.to_u32()));
    assert_eq!(
        w.g.slots[usize::from(top)].zone,
        zone::hand(usize::from(me))
    );
    top
}

/// Rows of kind `k` since `at` that name a card of `slots`.
fn rows_naming(w: &W, at: usize, k: K, slots: &[u16]) -> usize {
    w.log
        .since(at)
        .iter()
        .filter(|e| e.event_kind() == Some(k))
        .filter(|e| slots.contains(&ObjRef::from_u32(e.a).slot))
        .count()
}

/// CR 701.22a, 701.22b, 401.2: "Stub Seer Glass" scry 2, both cards to the
/// bottom. The looked-at cards are the top two; the seat picks both, then
/// orders them (one pick: the last is no choice); the bottom of the library
/// is that order, the rest keep theirs. No card is moved and nothing is
/// shuffled: no zone-change or shuffle row names them.
#[test]
fn scry_both_to_the_bottom_in_a_chosen_order() {
    let (mut w, me, lib, at, q) = at_first_choice(21, SEER);
    let (offered, can_stop) = picks(&mut w, &q);
    assert_eq!(offered, {
        let mut t = vec![lib[0], lib[1]];
        t.sort_unstable();
        t
    });
    assert!(can_stop, "any number, none too (min 0)");
    let o = pick(&mut w, &q, lib[0]);
    let q = next_choice(&mut w, o);
    let o = pick(&mut w, &q, lib[1]);
    // Both picked: the order of the bottom, one pick: lib[1] first.
    let q = next_choice(&mut w, o);
    let (offered, can_stop) = picks(&mut w, &q);
    assert_eq!(offered.len(), 2, "both cards still to place");
    assert!(!can_stop, "an order is a pick, not optional");
    let o = pick(&mut w, &q, lib[1]);
    resolve_fully(&mut w, o);
    let now = w.library(me);
    let n = now.len();
    assert_eq!(&now[n - 2..], &[lib[1], lib[0]], "the chosen order");
    assert_eq!(&now[..n - 2], &lib[2..], "the rest keep their order");
    assert_eq!(w.logged(at, K::Shuffle), 0, "no shuffle");
    assert_eq!(w.logged(at, K::LibraryOrder), 1, "one row, one end");
    assert_eq!(
        rows_naming(&w, at, K::ZoneMove, &[lib[0], lib[1]]),
        0,
        "no zone change: nothing hears one"
    );
}

/// CR 701.22a: one card to the bottom, one kept: "one each". There is
/// nothing to order (each end holds one card), so no further pick is asked.
#[test]
fn scry_one_to_the_bottom_and_one_kept() {
    let (mut w, me, lib, at, q) = at_first_choice(22, SEER);
    let o = pick(&mut w, &q, lib[0]);
    let q = next_choice(&mut w, o);
    let o = done(&mut w, &q);
    // The next decision is no choice: priority, the stack empty.
    resolve_fully(&mut w, o);
    let now = w.library(me);
    assert_eq!(now[0], lib[1], "the kept card is on top");
    assert_eq!(*now.last().unwrap(), lib[0], "the other is on the bottom");
    assert_eq!(now.len(), lib.len());
    assert_eq!(w.logged(at, K::Shuffle), 0);
    assert_eq!(rows_naming(&w, at, K::ZoneMove, &[lib[0], lib[1]]), 0);
}

/// CR 701.22a: both kept on top, in a chosen order: the next two draws show
/// that order.
#[test]
fn scry_both_on_top_in_a_chosen_order_and_the_draws_show_it() {
    let (mut w, me, lib, at, q) = at_first_choice(23, SEER);
    let o = done(&mut w, &q);
    let q = next_choice(&mut w, o);
    // The order of the top: the second card first.
    let o = pick(&mut w, &q, lib[1]);
    resolve_fully(&mut w, o);
    assert_eq!(&w.library(me)[..2], &[lib[1], lib[0]]);
    assert_eq!(draw(&mut w, me), lib[1], "the first draw");
    assert_eq!(draw(&mut w, me), lib[0], "the second draw");
    assert_eq!(w.logged(at, K::Shuffle), 0, "no shuffle");
    assert_eq!(w.logged(at, K::LibraryOrder), 1);
    // And the first answer in the other order leaves them as they are:
    // no row is owed for a top end already in place.
    let (mut w, me, lib, at, q) = at_first_choice(23, SEER);
    let o = done(&mut w, &q);
    let q = next_choice(&mut w, o);
    let o = pick(&mut w, &q, lib[0]);
    resolve_fully(&mut w, o);
    assert_eq!(&w.library(me)[..2], &[lib[0], lib[1]]);
    assert_eq!(w.logged(at, K::LibraryOrder), 0, "already in place");
}

/// CR 701.22a: scry 3, one to the bottom, the two kept ordered: both ends
/// are written, the top one (ordered) and the bottom one (a single card).
#[test]
fn scry_three_splits_and_orders_both_ends() {
    let (mut w, me, lib, at, q) = at_first_choice(24, FAR);
    let o = pick(&mut w, &q, lib[0]);
    let q = next_choice(&mut w, o);
    let o = done(&mut w, &q);
    let q = next_choice(&mut w, o);
    let (offered, _) = picks(&mut w, &q);
    let mut kept = vec![lib[1], lib[2]];
    kept.sort_unstable();
    assert_eq!(offered, kept, "the two kept are ordered");
    let o = pick(&mut w, &q, lib[2]);
    resolve_fully(&mut w, o);
    let now = w.library(me);
    assert_eq!(&now[..2], &[lib[2], lib[1]]);
    assert_eq!(*now.last().unwrap(), lib[0]);
    assert_eq!(&now[2..now.len() - 1], &lib[3..]);
    assert_eq!(w.logged(at, K::LibraryOrder), 2);
}

/// CR 701.22b: scry 0 poses nothing and looks at nothing.
#[test]
fn scry_zero_poses_nothing() {
    let (mut w, d0) = W::new(25);
    let (spell, d) = held_by_next(&mut w, d0, BLANK);
    let me = d.seat;
    let lib = w.library(me);
    let at = w.log.1;
    let o = cast(&mut w, &d, spell.slot);
    let mut chooses = 0;
    let o = w.until(o, |w, x| {
        chooses += usize::from(x.kind == DecisionKind::Choose);
        x.kind == DecisionKind::Priority && w.stack_len() == 0
    });
    assert!(matches!(o, Outcome::Decision(_)));
    assert_eq!(chooses, 0, "no choice");
    assert_eq!(w.logged(at, K::LookAt), 0);
    assert_eq!(w.logged(at, K::LibraryOrder), 0);
    assert_eq!(w.library(me), lib);
}

/// CR 701.22a, 12: the `LookAt` shows the scrying seat the top cards and no
/// other seat; the cards below stay hidden from it.
#[test]
fn look_at_shows_the_cards_to_the_scrying_seat_only() {
    let (w, me, lib, at, _q) = at_first_choice(26, SEER);
    assert_eq!(w.logged(at, K::LookAt), 2, "one row per card looked at");
    for &s in &lib[..2] {
        let sl = w.g.slots[usize::from(s)];
        assert_eq!(sl.known, 1 << me, "known to the scrying seat only");
        for seat in 0..4u8 {
            assert_eq!(seat_view::sees(&sl, seat, n4::N), seat == me, "seat {seat}");
        }
    }
    let below = w.g.slots[usize::from(lib[2])];
    assert!(
        seat_view::hidden(&below, me, n4::N),
        "the third card is not seen"
    );
}

/// CR 701.25a: "Stub Grave Lens" surveil 1, the card to the graveyard: it
/// is put there (so "put into a graveyard" is heard) and the next draw is
/// the card below. Kept on top, it is the next draw and no row is written.
#[test]
fn surveil_to_the_graveyard_fires_the_trigger_and_kept_is_the_next_draw() {
    let pends = |w: &W, at| w.logged(at, K::TriggerPend);
    // Kept on top.
    let (mut w, me, lib, at, q) = at_first_choice(27, LENS);
    let o = done(&mut w, &q);
    resolve_fully(&mut w, o);
    let kept_pends = pends(&w, at);
    assert_eq!(w.library(me), lib, "nothing moved");
    assert_eq!(w.logged(at, K::LibraryOrder), 0, "nothing to write");
    assert_eq!(draw(&mut w, me), lib[0], "the kept card is the next draw");
    // To the graveyard.
    let (mut w, me, lib, at, q) = at_first_choice(27, LENS);
    let o = pick(&mut w, &q, lib[0]);
    resolve_fully(&mut w, o);
    assert_eq!(
        w.g.slots[usize::from(lib[0])].zone,
        zone::graveyard(usize::from(me)),
        "put into the graveyard"
    );
    assert_eq!(
        pends(&w, at),
        kept_pends + 1,
        "a card put into a graveyard from anywhere is heard"
    );
    assert_eq!(w.library(me)[0], lib[1], "the next draw is the card below");
    assert_eq!(draw(&mut w, me), lib[1]);
}

/// CR 701.25a: surveil 2 with none to the graveyard orders both on top (one
/// pick); with one picked it orders nothing and the other stays on top.
#[test]
fn surveil_two_orders_the_rest() {
    let (mut w, me, lib, _, q) = at_first_choice(28, TWIN);
    let o = done(&mut w, &q);
    let q = next_choice(&mut w, o);
    let o = pick(&mut w, &q, lib[1]);
    resolve_fully(&mut w, o);
    assert_eq!(&w.library(me)[..2], &[lib[1], lib[0]]);
    let (mut w, me, lib, at, q) = at_first_choice(28, TWIN);
    let o = pick(&mut w, &q, lib[0]);
    let q = next_choice(&mut w, o);
    let o = done(&mut w, &q);
    resolve_fully(&mut w, o);
    assert_eq!(w.library(me)[0], lib[1]);
    assert_eq!(
        w.g.slots[usize::from(lib[0])].zone,
        zone::graveyard(usize::from(me))
    );
    assert_eq!(
        w.logged(at, K::LibraryOrder),
        0,
        "the kept card is in place"
    );
}

/// D6: the whole resolution rolled back to the mark taken as the scry is
/// posed restores the library order, the `known` masks and every slot, byte
/// for byte (the picks, the order rows and the moves undone).
#[test]
fn rollback_across_the_resolution_restores_the_store() {
    for (card, steps) in [(SEER, 3), (LENS, 1)] {
        let (mut w, me, lib, _, q) = at_first_choice(29, card);
        let slots = w.g.slots.to_vec();
        let h = open_mark::<Full, Log, St>(&mut w.g, &w.log).unwrap();
        let mut o = pick(&mut w, &q, lib[0]);
        if steps == 3 {
            let q = next_choice(&mut w, o);
            o = pick(&mut w, &q, lib[1]);
            let q = next_choice(&mut w, o);
            o = pick(&mut w, &q, lib[1]);
        }
        resolve_fully(&mut w, o);
        assert_ne!(w.library(me), lib, "the library changed");
        let mut keeps = [Event::ZERO; 8];
        let armed = gx_alloc::check::arm();
        rollback::<Full, Log, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
        assert_eq!(armed.disarm(), 0);
        assert_eq!(w.library(me), lib, "the order is back");
        assert_eq!(w.g.slots.to_vec(), slots, "every slot is back");
    }
}

/// CR 800.4a: the scrying seat concedes while it chooses. Its spell leaves
/// with it, the frames unwind and the game goes on with no decision asked of
/// the departed seat and none empty.
#[test]
fn a_concession_while_the_scrying_seat_chooses_leaves_the_game_sound() {
    for second in [false, true] {
        let (mut w, me, lib, _, q) = at_first_choice(30, SEER);
        if second {
            // Mid-way: the first answer is in and an order is asked.
            let o = done(&mut w, &q);
            let q = next_choice(&mut w, o);
            assert_eq!(q.seat, me);
        }
        let armed = gx_alloc::check::arm();
        let left = w.with(|cx| game::leave(cx, 1 << me));
        assert_eq!(armed.disarm(), 0);
        assert_eq!(left, Ok(true));
        let mut o = w.step();
        assert_eq!(w.stack_len(), 0, "the spell left with its controller");
        for _ in 0..300 {
            let Outcome::Decision(x) = o else { break };
            assert_ne!(x.answerer, me);
            assert!(x.count > 0, "a decision with no action: {x:?}");
            o = w.apply(&x, 0);
        }
        let _ = lib;
    }
}

/// A create-token op leaves its slot in `aux`; a later `SCRY` or `SURVEIL`
/// reads `aux == 0` as its first run, so the creation must not leave it set:
/// the look is posed over the top N cards and the answer resolves as a plain
/// scry or surveil, with the token on the battlefield.
#[test]
fn a_token_made_before_a_scry_or_surveil_leaves_it_a_first_run() {
    for (card, n) in [(TSEER, 3usize), (TLENS, 2)] {
        let (mut w, me, lib, at, q) = at_first_choice(31, card);
        let (offered, _) = picks(&mut w, &q);
        let mut top = lib[..n].to_vec();
        top.sort_unstable();
        assert_eq!(offered, top, "posed with the top {n} cards");
        assert_eq!(
            rows_naming(&w, at, K::LookAt, &lib[..n]),
            n,
            "each looked at"
        );
        let o = done(&mut w, &q);
        resolve_fully(&mut w, o);
        assert_eq!(w.library(me), lib, "nothing moved: a plain look");
    }
}
