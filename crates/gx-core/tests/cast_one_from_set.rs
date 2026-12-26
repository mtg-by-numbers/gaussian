//! `CAST` during a resolution with [`cast_flag::ONE`] casts at most one of a
//! set's candidates, and with two or more asks its controller which one
//! (CR 608.2g, 608.2d, 601.2a-i): "cast a [sorcery] from among them" is one
//! spell, chosen by its caster; the others stay where they are.
//!
//! The `CAST` op leaves the register holding exactly the castable candidates:
//! none ends the op, one is cast with no decision, and two or more pose a
//! `Choose` of kind `SET` (`Topic::Library`, one `CHOOSE | slot` per member)
//! whose pick replaces the register, so the op's re-run casts that one card.
//!
//! Invented cards:
//! - "Stub Plain": `{0}` instant with no effect; "Stub Other": the same.
//! - "Stub Pricey": `{2}` instant with no effect (over a `#1` cap).
//! - "Stub Field": a card with no spell (a land, CR 305.9).
//! - "Stub Call": `{0}` instant whose routine gathers `k0` and `k1` into `s0`
//!   and runs `CAST` with `ONE` (`FREE | ONE`); "Stub Single" gathers `k0`
//!   only; "Stub Capped" runs `CAST` with the cap `#1`; "Stub Urge" runs
//!   `CAST` with `FREE | MAY | ONE`, one pick list with none on it; "Stub
//!   Flood" runs `CAST` with `FREE | MAY | ANY` on `s0` (its pick list `s1`):
//!   any number, one pick list per cast.
//!
//! The passes that resolve a cast, and the step after a concession, run armed:
//! zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::INSTANT;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, cast, step,
};
use gx_core::legal::{Sink, class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{GENERIC, Spell, Timing};
use gx_state::event::Event;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const PLAIN: u16 = 2;
const OTHER: u16 = 3;
const PRICEY: u16 = 4;
const FIELD: u16 = 5;
const CALL: u16 = 6;
const SINGLE: u16 = 7;
const CAPPED: u16 = 8;
const URGE: u16 = 9;
const FLOOD: u16 = 10;

/// `{n}` colourless, no coloured pip.
fn cost(n: u8) -> [u8; 8] {
    let mut c = [0u8; 8];
    c[GENERIC] = n;
    c
}

struct Book {
    ret: [Op; 2],
    call: [Op; 8],
    call_len: usize,
    single: [Op; 8],
    single_len: usize,
    capped: [Op; 8],
    capped_len: usize,
    urge: [Op; 8],
    urge_len: usize,
    flood: [Op; 8],
    flood_len: usize,
    consts: [u32; 4],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut call = [Op::ZERO; 8];
        let call_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nLOAD r2, k1\nSET_ADD s0, r2, #0\n\
             CAST s0, #65, #65535\nRET",
            &mut call,
        )
        .unwrap()
            + 1;
        let mut single = [Op::ZERO; 8];
        let single_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nCAST s0, #65, #65535\nRET",
            &mut single,
        )
        .unwrap()
            + 1;
        let mut capped = [Op::ZERO; 8];
        let capped_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nLOAD r2, k1\nSET_ADD s0, r2, #0\n\
             CAST s0, #65, #1\nRET",
            &mut capped,
        )
        .unwrap()
            + 1;
        let mut urge = [Op::ZERO; 8];
        let urge_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nLOAD r2, k1\nSET_ADD s0, r2, #0\n\
             CAST s0, #67, #65535\nRET",
            &mut urge,
        )
        .unwrap()
            + 1;
        let mut flood = [Op::ZERO; 8];
        let flood_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nLOAD r2, k1\nSET_ADD s0, r2, #0\n\
             CAST s0, #11, #65535\nRET",
            &mut flood,
        )
        .unwrap()
            + 1;
        Self {
            ret,
            call,
            call_len,
            single,
            single_len,
            capped,
            capped_len,
            urge,
            urge_len,
            flood,
            flood_len,
            consts: [0; 4],
        }
    }

    fn spell_of(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if face != 0 {
            return None;
        }
        let (ops, cost) = match card {
            PLAIN | OTHER => (&self.ret[..], cost(0)),
            PRICEY => (&self.ret[..], cost(2)),
            CALL => (&self.call[..self.call_len], cost(0)),
            SINGLE => (&self.single[..self.single_len], cost(0)),
            CAPPED => (&self.capped[..self.capped_len], cost(0)),
            URGE => (&self.urge[..self.urge_len], cost(0)),
            FLOOD => (&self.flood[..self.flood_len], cost(0)),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops,
            consts: &self.consts,
            // `ANY` names `s0` and its pick list `s1`.
            regs: if card == FLOOD { 0x28 } else { 0x18 },
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            name: u32::from(card) + 1,
            types: if card == FIELD { 0 } else { INSTANT },
            mana_value: (self.spell_of(card, 0)).map_or(0, |s| s.cost.iter().sum()),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.spell_of(card, face)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        let card = r.checked_sub(100)?;
        self.spell_of(card, 0)
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    /// The seat that casts, from the upkeep decision.
    seat: u8,
    /// Priority at the upkeep step, before any test card is placed.
    upkeep: Decision,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    /// A four-seat game, played to the active seat's priority in main 1.
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(1605));
        let book = Book::new();
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            seat: 0,
            upkeep: Decision {
                seat: 0,
                answerer: 0,
                kind: DecisionKind::Priority,
                topic: Topic::Plain,
                frame: 0,
                count: 0,
                tag: 0,
            },
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
        });
        let upkeep = w.until_step(None, gx_core::control::step::id::UPKEEP);
        w.seat = upkeep.seat;
        w.upkeep = upkeep;
        w
    }

    /// Priority at the active seat's first main step, posed after the test
    /// cards are placed.
    fn main1(&mut self) -> Decision {
        let u = self.upkeep;
        self.until_step(Some(u), gx_core::control::step::id::MAIN1)
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    /// Puts `card` in `z` (a zone code of the four-seat game) in `slot`,
    /// owned and controlled by `seat`.
    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn until_step(&mut self, start: Option<Decision>, want: u8) -> Decision {
        let mut o = match start {
            Some(d) => self.apply(&d, 0),
            None => self.step(),
        };
        for _ in 0..4000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == want {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("step {want} priority not reached");
    }

    fn stack_len(&self) -> usize {
        zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(4),
        )
        .len()
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    /// The casting seat's graveyard (a four-seat game's exile is not a
    /// graveyard: `zone::exile(4)` and `zone::graveyard(4)` share a number).
    fn grave(&self) -> u8 {
        zone::graveyard(usize::from(self.seat))
    }

    /// The decision's legal list, as the action codes it offers.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut buf = [0u32; 64];
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut buf);
            let f = cx.frame(d.frame).expect("posing frame");
            gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
            (sink.count() as usize).min(buf.len())
        });
        buf[..n].to_vec()
    }

    /// Answers `d` with the action code `want`.
    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {codes:?}"));
        decision(self.apply(d, i as u16))
    }

    /// Casts the card in `o` from its controller's hand.
    fn cast_card(&mut self, d: &Decision, o: ObjRef) -> Decision {
        let c = code(class::CAST, cast::operand(o.slot, 0, 0));
        self.pick(d, c)
    }

    /// Passes once for every seat, so a stack of one object resolves: entry 0
    /// of a priority decision is its pass.
    fn pass_round(&mut self, d: Decision) -> Decision {
        let mut cur = d;
        for _ in 0..4 {
            cur = decision(self.apply(&cur, 0));
        }
        cur
    }

    /// Steps until a priority decision, answering nothing else.
    fn priority_from(&mut self, mut o: Outcome) -> Decision {
        for _ in 0..64 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority decision");
    }
}

/// The harness's own cards: the caster goes to the caster's hand, the two
/// candidates to exile, and `consts` names them.
fn armed(w: &mut World, caster: u16, a: u16, b: u16) -> (ObjRef, ObjRef, ObjRef) {
    let s = w.seat;
    let hand = zone::hand(usize::from(s));
    let exile = zone::exile(4);
    let x = w.put(400, a, s, exile);
    let y = w.put(401, b, s, exile);
    let c = w.put(402, caster, s, hand);
    w.book.consts = [x.to_u32(), y.to_u32(), 0, 0];
    (x, y, c)
}

/// CR 608.2g, 608.2d, 601.2a: two castable members pose one choice for the
/// caster, whose pick is the one spell cast; the other stays in exile and the
/// op does not run a second time.
#[test]
fn one_casts_only_the_chosen_card_of_two() {
    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, CALL, PLAIN, OTHER);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let armed_alloc = gx_alloc::check::arm();
    let ch = w.pass_round(p);
    assert_eq!(armed_alloc.disarm(), 0);
    assert_eq!(
        (ch.kind, ch.topic),
        (DecisionKind::Choose, Topic::Library),
        "CR 608.2g: two castable candidates ask the caster which one"
    );
    assert_eq!(
        w.codes(&ch),
        vec![
            code(class::CHOOSE, u32::from(a.slot)),
            code(class::CHOOSE, u32::from(b.slot)),
        ],
        "one `CHOOSE | slot` per candidate, no DONE before the first pick"
    );

    let q = w.pick(&ch, code(class::CHOOSE, u32::from(b.slot)));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(b), zone::stack(4), "the chosen card is cast");
    assert_eq!(w.zone(a), zone::exile(4), "the other stays where it was");
    assert_eq!(w.stack_len(), 1);

    // Resolving the cast does not resume the `CAST` op for the other card.
    let q = w.pass_round(q);
    assert_eq!(w.zone(b), w.grave());
    assert_eq!(w.zone(a), zone::exile(4), "the other is not cast after");
    assert_eq!(w.zone(caster), w.grave());
    assert_eq!(w.stack_len(), 0);
    assert_eq!(q.kind, DecisionKind::Priority);
}

/// CR 608.2g, 101.3: one castable candidate asks nothing and is cast.
#[test]
fn one_candidate_is_cast_without_a_decision() {
    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, SINGLE, PLAIN, FIELD);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let armed_alloc = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed_alloc.disarm(), 0);
    assert_eq!(
        q.kind,
        DecisionKind::Priority,
        "one candidate poses no choice"
    );
    assert_eq!(w.zone(a), zone::stack(4));
    assert_eq!(w.zone(b), zone::exile(4), "no spell: never a candidate");
    assert_eq!(w.stack_len(), 1);
}

/// CR 608.2g, 601.2h: one candidate over the cap and one under it: no
/// decision, and the one under is cast.
#[test]
fn a_candidate_over_the_cap_leaves_one_candidate() {
    let mut w = World::new();
    let (pricey, cheap, caster) = armed(&mut w, CAPPED, PRICEY, PLAIN);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let armed_alloc = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed_alloc.disarm(), 0);
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(cheap), zone::stack(4), "the one under the cap");
    assert_eq!(w.zone(pricey), zone::exile(4), "the one over it stays");
    assert_eq!(w.stack_len(), 1);
}

/// CR 608.2g, 305.9: no candidate at all: no decision, no cast, and the
/// resolving spell finishes.
#[test]
fn no_candidate_casts_nothing() {
    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, CALL, FIELD, FIELD);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let armed_alloc = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed_alloc.disarm(), 0);
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(caster), w.grave());
    assert_eq!(w.zone(a), zone::exile(4));
    assert_eq!(w.zone(b), zone::exile(4));
    assert_eq!(w.stack_len(), 0, "nothing was cast");
}

/// CR 800.4a, 608.2g: the caster concedes at its own choice: it picks
/// nothing, the register empties, and no card is cast.
#[test]
fn a_departed_caster_casts_nothing() {
    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, CALL, PLAIN, OTHER);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let ch = w.pass_round(p);
    assert_eq!(ch.kind, DecisionKind::Choose);
    let seat = w.seat;
    let left = w.with(|cx| game::leave(cx, 1 << seat));
    assert_eq!(left, Ok(true), "the choice's answerer may leave");
    let armed_alloc = gx_alloc::check::arm();
    let first = w.step();
    let after = w.priority_from(first);
    assert_eq!(armed_alloc.disarm(), 0);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_ne!(after.answerer, seat, "a departed seat is not asked");
    // CR 800.4a: the departing seat's cards leave the game with it.
    assert_eq!(w.zone(a), zone::NONE);
    assert_eq!(w.zone(b), zone::NONE);
    assert_eq!(w.stack_len(), 0, "CR 800.4a: it cast nothing");
}

/// CR 608.2d, 608.2g: `MAY | ONE` ("you may cast a spell") is one pick list
/// with none on it: a pick per candidate and a done, no yes or no first, and
/// one candidate is asked too. A pick casts that card only.
#[test]
fn may_with_one_is_one_pick_list_with_none_on_it() {
    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, URGE, PLAIN, OTHER);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let ch = w.pass_round(p);
    assert_eq!((ch.kind, ch.topic), (DecisionKind::Choose, Topic::Library));
    assert_eq!(
        w.codes(&ch),
        vec![
            code(class::CHOOSE, u32::from(a.slot)),
            code(class::CHOOSE, u32::from(b.slot)),
            code(class::DONE, 0),
        ],
        "a pick per candidate and a done, the first question asked"
    );
    let q = w.pick(&ch, code(class::CHOOSE, u32::from(a.slot)));
    assert_eq!(q.kind, DecisionKind::Priority, "no second question");
    assert_eq!(w.zone(a), zone::stack(4));
    assert_eq!(w.zone(b), zone::exile(4));
    assert_eq!(w.stack_len(), 1);
}

/// CR 608.2d: with one candidate the list is still asked, and a done casts
/// nothing.
#[test]
fn may_with_one_candidate_asks_and_done_casts_nothing() {
    let mut w = World::new();
    let (a, _b, caster) = armed(&mut w, URGE, PLAIN, FIELD);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let ch = w.pass_round(p);
    assert_eq!(
        w.codes(&ch),
        vec![
            code(class::CHOOSE, u32::from(a.slot)),
            code(class::DONE, 0)
        ]
    );
    let q = w.pick(&ch, code(class::DONE, 0));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(a), zone::exile(4), "declined: still where it was");
    assert_eq!(w.stack_len(), 0);
}

/// CR 608.2g, 608.2d, 107.1c: `ANY` ("you may cast any number of them") is
/// one pick list with `DONE`, posed again after each cast: the caster casts
/// one card, is asked again about the rest, and casts that one too.
#[test]
fn any_asks_again_after_each_cast() {
    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, FLOOD, PLAIN, OTHER);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let armed_alloc = gx_alloc::check::arm();
    let ch = w.pass_round(p);
    assert_eq!(armed_alloc.disarm(), 0);
    assert_eq!((ch.kind, ch.topic), (DecisionKind::Choose, Topic::Library));
    assert_eq!(
        w.codes(&ch),
        vec![
            code(class::CHOOSE, u32::from(a.slot)),
            code(class::CHOOSE, u32::from(b.slot)),
            code(class::DONE, 0),
        ],
        "a pick per candidate and a done"
    );
    let again = w.pick(&ch, code(class::CHOOSE, u32::from(b.slot)));
    assert_eq!(w.zone(b), zone::stack(4), "the pick is cast first");
    assert_eq!(
        (again.kind, w.codes(&again)),
        (
            DecisionKind::Choose,
            vec![
                code(class::CHOOSE, u32::from(a.slot)),
                code(class::DONE, 0)
            ]
        ),
        "the rest are offered again, with a done"
    );
    let q = w.pick(&again, code(class::CHOOSE, u32::from(a.slot)));
    assert_eq!(q.kind, DecisionKind::Priority, "no candidate left: no list");
    assert_eq!(w.zone(a), zone::stack(4));
    assert_eq!(w.stack_len(), 2, "both cast while the spell resolved");
}

/// CR 608.2d, 107.1c: any number may be none: `DONE` at the first list casts
/// nothing, and `DONE` after one cast leaves the rest where they are.
#[test]
fn any_done_stops_casting() {
    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, FLOOD, PLAIN, OTHER);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let ch = w.pass_round(p);
    let q = w.pick(&ch, code(class::DONE, 0));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!((w.zone(a), w.zone(b)), (zone::exile(4), zone::exile(4)));
    assert_eq!(w.stack_len(), 0, "none cast");

    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, FLOOD, PLAIN, OTHER);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let ch = w.pass_round(p);
    let again = w.pick(&ch, code(class::CHOOSE, u32::from(a.slot)));
    let q = w.pick(&again, code(class::DONE, 0));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(a), zone::stack(4));
    assert_eq!(w.zone(b), zone::exile(4), "declined: still where it was");
    assert_eq!(w.stack_len(), 1);
}

/// CR 608.2g, 305.9, 601.2h: only castable cards are offered; with none,
/// `ANY` asks nothing.
#[test]
fn any_offers_only_castable_cards() {
    let mut w = World::new();
    let (a, b, caster) = armed(&mut w, FLOOD, PLAIN, FIELD);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let ch = w.pass_round(p);
    assert_eq!(
        w.codes(&ch),
        vec![
            code(class::CHOOSE, u32::from(a.slot)),
            code(class::DONE, 0)
        ],
        "one candidate is still asked: any number may be none"
    );
    let q = w.pick(&ch, code(class::CHOOSE, u32::from(a.slot)));
    assert_eq!(q.kind, DecisionKind::Priority, "the land is never offered");
    assert_eq!(w.zone(b), zone::exile(4));

    let mut w = World::new();
    let (_, _, caster) = armed(&mut w, FLOOD, FIELD, FIELD);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let q = w.pass_round(p);
    assert_eq!(q.kind, DecisionKind::Priority, "no candidate: no list");
    assert_eq!(w.stack_len(), 0);
}

/// The `ONE` bit is `CAST`'s flag 64 and does not disturb the older flags.
#[test]
fn the_one_flag_is_its_own_bit() {
    use gx_core::exec::cast_flag;
    assert_eq!(cast_flag::ONE, 64);
    assert_eq!(cast_flag::FREE | cast_flag::MAY | cast_flag::ONE, 67);
    assert_eq!(cast_flag::FREE | cast_flag::MAY | cast_flag::ANY, 11);
}
