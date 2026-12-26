//! Reveal until a card passes a filter, the found card cast free or put into a
//! hand, the revealed rest to the bottom or the graveyard (CR 701.20a, 701.57a,
//! 118.9, 601.2): the ops `gx-compile`'s `Library::RevealUntilRest` emits
//! (`routine::m1p_reveal`), run in a four-seat game.
//!
//! Invented cards: "Stub Filler" (no spell, never found), "Stub Hit" (an
//! instant with no mana cost, the card searched for), "Stub Pricey" (an
//! instant that costs 6, over the cap of 5), "Stub Discover" (reveals until an
//! instant, casts it free if you say yes, else hand; the rest to the bottom)
//! and "Stub Sweep" (each opponent reveals until an instant, every card
//! revealed to that opponent's graveyard). The passes that resolve a spell run
//! armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, cast, step,
};
use gx_core::legal::{Sink, class, code};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{GENERIC, Spell, Target, Timing};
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

const FILLER: u16 = 1;
const HIT: u16 = 2;
const PRICEY: u16 = 3;
const DISCOVER: u16 = 4;
const SWEEP: u16 = 5;
const STAY: u16 = 6;
const TARGETED: u16 = 7;

/// One battlefield creature target, unsatisfiable on an empty board.
const CREATURE_TARGET: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];

/// "Discover 5", as `routine::m1p_reveal` compiles it.
const DISCOVER_OPS: &str = "SET_OP s1, s1, #0\nLOAD r2, #0\nLOAD r0, #256\nMUL r0, r0, #256\n\
    ADD r0, r0, #1\nTAKE_TOP s0, ctx.controller, r0\nFOR_EACH_IN r1, s0, #16\n\
    TEST r2, #0, r1\nMOVE r1, #5, #0\nSET_ADD s1, r1, #0\nJUMP_IF_NOT r2, #5\n\
    SET_ADD s1, r1, #1\nGET r2, r1, #3\nSET_ADD s0, r1, #0\nCAST s0, #3, #5\n\
    MOVE r1, #1, #0\nMOVE_SET s1, #1024, #0\nRET";

/// Exile until an instant, cast it free or to hand; the rest stay in exile
/// (`Rest::Exile`: the discover's ops with no last move).
const STAY_OPS: &str = "SET_OP s1, s1, #0\nLOAD r2, #0\nLOAD r0, #256\nMUL r0, r0, #256\n\
    ADD r0, r0, #1\nTAKE_TOP s0, ctx.controller, r0\nFOR_EACH_IN r1, s0, #16\n\
    TEST r2, #0, r1\nMOVE r1, #5, #0\nSET_ADD s1, r1, #0\nJUMP_IF_NOT r2, #5\n\
    SET_ADD s1, r1, #1\nGET r2, r1, #3\nSET_ADD s0, r1, #0\nCAST s0, #3, #5\n\
    MOVE r1, #1, #0\nRET";

/// "Each opponent reveals cards until an instant, then puts them into their graveyard."
const SWEEP_OPS: &str = "FOR_EACH_SEAT r0, #1, #13\nSET_OP s1, s1, #0\nLOAD r1, #256\n\
    MUL r1, r1, #256\nADD r1, r1, #1\nTAKE_TOP s0, r0, r1\nFOR_EACH_IN r2, s0, #11\n\
    REVEAL r2, #255\nSET_ADD s1, r2, #0\nTEST r3, #0, r2\nJUMP_IF_NOT r3, #4\n\
    MOVE_SET s1, #3, #0\nNEXT #0\nRET";

/// An instant card in a library.
fn instant_in_library() -> Filter {
    let lit = 1u128 << sig::ZONE | u128::from(INSTANT) << sig::TYPES;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

/// `{n}` colourless, no coloured pip.
fn cost(n: u8) -> [u8; 8] {
    let mut c = [0u8; 8];
    c[GENERIC] = n;
    c
}

struct Book {
    ret: [Op; 2],
    discover: [Op; 24],
    discover_len: usize,
    sweep: [Op; 24],
    sweep_len: usize,
    stay: [Op; 24],
    stay_len: usize,
    consts: Vec<u32>,
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut discover = [Op::ZERO; 24];
        let discover_len = assemble(DISCOVER_OPS, &mut discover).unwrap() + 1;
        let mut sweep = [Op::ZERO; 24];
        let sweep_len = assemble(SWEEP_OPS, &mut sweep).unwrap() + 1;
        let mut stay = [Op::ZERO; 24];
        let stay_len = assemble(STAY_OPS, &mut stay).unwrap() + 1;
        let f = instant_in_library();
        let mut consts = vec![0u32; f.words()];
        f.encode(&mut consts);
        Self {
            ret,
            discover,
            discover_len,
            sweep,
            sweep_len,
            stay,
            stay_len,
            consts,
        }
    }

    fn spell_of(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if face != 0 {
            return None;
        }
        let (ops, cost, targets): (&[Op], [u8; 8], &[Target]) = match card {
            HIT => (&self.ret[..], cost(0), &[]),
            PRICEY => (&self.ret[..], cost(6), &[]),
            DISCOVER => (&self.discover[..self.discover_len], cost(0), &[]),
            SWEEP => (&self.sweep[..self.sweep_len], cost(0), &[]),
            STAY => (&self.stay[..self.stay_len], cost(0), &[]),
            TARGETED => (&self.ret[..], cost(1), &CREATURE_TARGET),
            _ => return None,
        };
        Some(Spell {
            cost,
            targets,
            timing: Timing::Instant,
            ops,
            consts: &self.consts,
            regs: 0x28,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            name: u32::from(card) + 1,
            types: if card == FILLER { 0 } else { INSTANT },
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
        self.spell_of(r.checked_sub(100)?, 0)
    }
}

const DECK: [u16; 20] = [FILLER; 20];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    seat: u8,
    next: u32,
    upkeep: Decision,
}

impl World {
    /// A four-seat game at the active seat's upkeep priority.
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            seat: 0,
            next: 400,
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

    /// Priority at the active seat's first main step, after the cards are placed.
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

    /// A new card `card` of `seat` in `z`, on its top.
    fn put(&mut self, card: u16, seat: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(z, Pos::Top);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    /// `cards` on top of `seat`'s library, the first one the top card. The active
    /// seat draws for the turn first, so one more card goes above them.
    fn stack_library(&mut self, seat: u8, cards: &[u16]) -> Vec<ObjRef> {
        let lib = zone::library(usize::from(seat));
        let mut made: Vec<ObjRef> = cards
            .iter()
            .rev()
            .map(|&c| self.put(c, seat, lib))
            .collect();
        if seat == self.seat {
            self.put(FILLER, seat, lib);
        }
        made.reverse();
        made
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

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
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

    /// The slots of `seat`'s library, top first.
    fn library(&self, seat: u8) -> Vec<u16> {
        zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::library(usize::from(seat)),
        )
        .to_vec()
    }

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

    /// Casts the card in `o` from its controller's hand.
    fn cast_card(&mut self, d: &Decision, o: ObjRef) -> Decision {
        let want = code(class::CAST, cast::operand(o.slot, 0, 0));
        let i = self
            .codes(d)
            .iter()
            .position(|&c| c == want)
            .expect("castable");
        decision(self.apply(d, i as u16))
    }

    /// Passes once for every seat: a stack of one object resolves.
    fn pass_round(&mut self, d: Decision) -> Decision {
        let mut cur = d;
        for _ in 0..4 {
            cur = decision(self.apply(&cur, 0));
        }
        cur
    }
}

/// The caster `card` in the active seat's hand, at its main step.
fn ready(w: &mut World, card: u16) -> (ObjRef, Decision) {
    let s = w.seat;
    let c = w.put(card, s, zone::hand(usize::from(s)));
    (c, w.main1())
}

/// Casts `c` and passes to the first question of its resolution, or its end.
fn cast_and_pass(w: &mut World, c: ObjRef, d: Decision) -> Decision {
    let p = w.cast_card(&d, c);
    let armed = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed.disarm(), 0, "the resolution allocated");
    q
}

/// CR 701.57a, 118.9, 601.2: the found card is exiled and, said yes, cast
/// without paying its mana cost; the cards revealed before it go to the bottom
/// of the library, and the caster's hand gains nothing.
#[test]
fn the_found_card_is_cast_free_and_the_rest_go_to_the_bottom() {
    let mut w = World::new(1701);
    let s = w.seat;
    let cards = w.stack_library(s, &[FILLER, FILLER, HIT, FILLER]);
    let hand = zone::hand(usize::from(s));
    let (c, d) = ready(&mut w, DISCOVER);
    let ask = cast_and_pass(&mut w, c, d);
    assert_eq!(
        (ask.kind, ask.topic, ask.seat),
        (DecisionKind::Choose, Topic::YesNo, s)
    );
    assert_eq!(w.zone(cards[2]), zone::exile(4), "CR 701.57a: exiled first");
    let q = decision(w.apply(&ask, 1));
    assert_eq!(w.zone(cards[2]), zone::stack(4), "cast, not paid for");
    assert_eq!(w.stack_len(), 1);
    let lib = w.library(s);
    let tail = &lib[lib.len() - 2..];
    let mut bottomed = vec![cards[0].slot, cards[1].slot];
    bottomed.sort_unstable();
    let mut got = tail.to_vec();
    got.sort_unstable();
    assert_eq!(got, bottomed, "the two revealed first are on the bottom");
    assert_eq!(
        lib[0], cards[3].slot,
        "the card after the found one stays on top"
    );
    let end = w.pass_round(q);
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(
        w.zone(cards[2]),
        zone::graveyard(usize::from(s)),
        "the cast resolved"
    );
    assert_ne!(w.zone(cards[2]), hand);
}

/// CR 701.57a: said no, the found card goes to the hand and is not cast.
#[test]
fn a_declined_found_card_goes_to_the_hand() {
    let mut w = World::new(1702);
    let s = w.seat;
    let cards = w.stack_library(s, &[FILLER, HIT, FILLER]);
    let (c, d) = ready(&mut w, DISCOVER);
    let ask = cast_and_pass(&mut w, c, d);
    assert_eq!(ask.topic, Topic::YesNo);
    let q = decision(w.apply(&ask, 0));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(cards[1]), zone::hand(usize::from(s)), "to the hand");
    assert_eq!(w.stack_len(), 0, "nothing was cast");
    let lib = w.library(s);
    assert_eq!(
        lib.last(),
        Some(&cards[0].slot),
        "the card revealed first is on the bottom"
    );
}

/// Exile until a card passes, the rest staying in exile (`Rest::Exile`): said
/// no, the found card goes to the hand, the card exiled before it is still in
/// exile, and the card after it stays on top.
#[test]
fn the_rest_stay_in_exile() {
    let mut w = World::new(1705);
    let s = w.seat;
    let cards = w.stack_library(s, &[FILLER, HIT, FILLER]);
    let (c, d) = ready(&mut w, STAY);
    let ask = cast_and_pass(&mut w, c, d);
    assert_eq!(ask.topic, Topic::YesNo);
    let q = decision(w.apply(&ask, 0));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(cards[1]), zone::hand(usize::from(s)), "to the hand");
    assert_eq!(w.zone(cards[0]), zone::exile(4), "the rest stay in exile");
    assert_eq!(w.library(s).first(), Some(&cards[2].slot));
}

/// CR 701.57a, 601.2h, 608.2g: a found card whose mana value is over the cap
/// cannot be cast, so no choice is posed and it goes straight to the hand.
#[test]
fn a_found_card_over_the_cap_goes_to_the_hand() {
    let mut w = World::new(1703);
    let s = w.seat;
    let cards = w.stack_library(s, &[PRICEY, FILLER]);
    let (c, d) = ready(&mut w, DISCOVER);
    let q = cast_and_pass(&mut w, c, d);
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(cards[0]), zone::hand(usize::from(s)));
    assert_eq!(w.stack_len(), 0);
}

/// CR 701.57a, 601.2c, 608.2g: a found card with no legal target cannot be
/// cast, so no yes/no choice is posed and it goes straight to the hand.
#[test]
fn a_found_card_without_legal_target_goes_to_the_hand_without_prompt() {
    let mut w = World::new(1706);
    let s = w.seat;
    let cards = w.stack_library(s, &[FILLER, TARGETED, FILLER]);
    let (c, d) = ready(&mut w, DISCOVER);
    let q = cast_and_pass(&mut w, c, d);
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.zone(cards[1]), zone::hand(usize::from(s)));
    assert_eq!(w.stack_len(), 0);
    let lib = w.library(s);
    assert_eq!(
        lib.last(),
        Some(&cards[0].slot),
        "the card revealed first is on the bottom"
    );
}

/// CR 701.20a: no card passes the filter, so the whole library is revealed,
/// nothing is asked or cast, and every card is on the bottom again.
#[test]
fn no_found_card_reveals_the_library_and_casts_nothing() {
    let mut w = World::new(1704);
    let s = w.seat;
    let (c, d) = ready(&mut w, DISCOVER);
    let mut before = w.library(s);
    let q = cast_and_pass(&mut w, c, d);
    assert_eq!(q.kind, DecisionKind::Priority, "nothing is asked");
    let mut after = w.library(s);
    before.sort_unstable();
    after.sort_unstable();
    assert_eq!(after, before, "every card is back in the library");
    assert_eq!(w.stack_len(), 0);
}

/// CR 701.20a: each opponent reveals from their own library until an instant
/// and puts every revealed card, the instant too, into their graveyard; the
/// caster's library is untouched.
#[test]
fn each_opponent_reveals_to_their_own_graveyard() {
    let mut w = World::new(1705);
    let s = w.seat;
    let mut held = Vec::new();
    for o in (0..4u8).filter(|&o| o != s) {
        held.push((o, w.stack_library(o, &[FILLER, HIT, FILLER])));
    }
    let (c, d) = ready(&mut w, SWEEP);
    let mine = w.library(s);
    let q = cast_and_pass(&mut w, c, d);
    assert_eq!(q.kind, DecisionKind::Priority);
    for (o, c) in &held {
        let g = zone::graveyard(usize::from(*o));
        assert_eq!(w.zone(c[0]), g, "seat {o}: the first revealed card");
        assert_eq!(w.zone(c[1]), g, "seat {o}: the found card");
        assert_eq!(
            w.zone(c[2]),
            zone::library(usize::from(*o)),
            "seat {o}: not revealed"
        );
    }
    assert_eq!(w.library(s), mine, "the caster's library is untouched");
}
