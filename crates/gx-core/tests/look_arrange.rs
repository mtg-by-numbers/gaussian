//! Look at the top cards and arrange them (CR 701.20a, 701.20e, 401.4,
//! 701.23a): the ops `gx-compile`'s `Library::LookArrange` and
//! `PutFoundOnTop` emit (`routine::m1p_look`), run on four-seat libraries. The
//! card not taken stays on top; any number taken, the rest to the graveyard;
//! a found card moved to the top of the library; and an empty library looks
//! at nothing and asks nothing. Every engine call runs armed, allocating
//! nothing. Invented card names only.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

/// "Stub Top Peek": look at the top card, you may put it into your hand if it
/// is an artifact; it stays on top otherwise.
const PEEK: u16 = 431;
/// "Stub Dig Four": look at the top four, put any number of artifacts into
/// your hand, the rest into your graveyard.
const DIG: u16 = 432;
/// "Stub Land Hunt": search for an artifact, put it on top of your library.
const HUNT: u16 = 433;
/// "Stub Brass Idol": an artifact.
const IDOL: u16 = 434;
/// "Stub Shuffle Hunt": search for an artifact, shuffle, then put it on top.
const SHUF: u16 = 436;
/// Filler: a creature.
const FILLER: u16 = 435;

const PILE: u16 = 437;
const PILE_R: u16 = 35;
/// The same after a coin flip whose row is still staged as the first card is drawn.
const FLIPPED: u16 = 438;
const FLIPPED_R: u16 = 36;
/// The top four cards, taken in a random order, each to the graveyard.
const PILE_OPS: &str = "TAKE_TOP s1, ctx.controller, #4\nBATCH_OPEN\nFOR_EACH_IN r0, #32769, #5\nMOVE r0, #3, #0\nJUMP #2\nBATCH_CLOSE\nRET";
const FLIPPED_OPS: &str = "TAKE_TOP s1, ctx.controller, #4\nBATCH_OPEN\nFLIP r1, ctx.controller\n\
    FOR_EACH_IN r0, #32769, #6\nMOVE r0, #3, #0\nJUMP #3\nBATCH_CLOSE\nRET";
const PEEK_R: u16 = 31;
const DIG_R: u16 = 32;
const HUNT_R: u16 = 33;
const SHUF_R: u16 = 34;

/// The ops `gx-compile` emits for the top-card look (`tests/look_arrange.rs`
/// there), the rest on top.
const PEEK_OPS: &str = "TAKE_TOP s1, ctx.controller, #1\nBATCH_OPEN\nFOR_EACH_IN r0, s1, #5\n\
    LOOK_AT r0, ctx.controller\nNEXT #2\nBATCH_CLOSE\nLOAD r1, #32769\n\
    SEARCH r1, #0, ctx.controller\nSET_OP s1, s0, #3\nBATCH_OPEN\nFOR_EACH_IN r0, s0, #13\n\
    REVEAL r0, #255\nNEXT #10\nBATCH_CLOSE\nMOVE_SET s0, #1, #0\nRET";
/// Any number of the top four to the hand, the rest to the graveyard.
const DIG_OPS: &str = "TAKE_TOP s1, ctx.controller, #4\nBATCH_OPEN\nFOR_EACH_IN r0, s1, #5\n\
    LOOK_AT r0, ctx.controller\nNEXT #2\nBATCH_CLOSE\nLOAD r1, #33023\n\
    SEARCH r1, #0, ctx.controller\nSET_OP s1, s0, #3\nBATCH_OPEN\nFOR_EACH_IN r0, s0, #13\n\
    REVEAL r0, #255\nNEXT #10\nBATCH_CLOSE\nMOVE_SET s0, #1, #0\nMOVE_SET s1, #3, #0\nRET";
/// A search for one artifact, then the found card moved to the library's top.
const HUNT_OPS: &str = "LOAD r0, #1\nSEARCH r0, #0, ctx.controller\nMOVE_SET s0, #0, #0\nRET";
/// The compiled form of a search, a shuffle, then the found card on top
/// (`Library::Shuffle` + `Library::PutFoundOnTop(0)`).
const SHUF_OPS: &str = "LOAD r0, #1\nSEARCH r0, #0, ctx.controller\nSHUFFLE ctx.controller\n\
    MOVE_SET s0, #0, #0\nRET";

struct Book {
    shuf: Vec<Instr>,
    pile: Vec<Instr>,
    flipped: Vec<Instr>,
    peek: Vec<Instr>,
    dig: Vec<Instr>,
    hunt: Vec<Instr>,
    consts: Vec<u32>,
}

/// An artifact card in a library.
fn artifact_in_library() -> Filter {
    let lit = 1u128 << sig::ZONE | u128::from(ARTIFACT) << sig::TYPES;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

fn ops(text: &str) -> Vec<Instr> {
    let mut v = vec![Instr::ZERO; 32];
    let n = assemble(text, &mut v).expect("the routine assembles");
    v.truncate(n + 1);
    v
}

impl Book {
    fn new() -> Book {
        let f = artifact_in_library();
        let mut consts = vec![0u32; f.words()];
        f.encode(&mut consts);
        Book {
            peek: ops(PEEK_OPS),
            dig: ops(DIG_OPS),
            hunt: ops(HUNT_OPS),
            shuf: ops(SHUF_OPS),
            pile: ops(PILE_OPS),
            flipped: ops(FLIPPED_OPS),
            consts,
        }
    }
    fn spell<'a>(&'a self, ops: &'a [Instr], routine: u16) -> Spell<'a> {
        Spell {
            timing: Timing::Instant,
            ops,
            consts: &self.consts,
            regs: 2 | 2 << 4,
            routine,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if card == IDOL { ARTIFACT } else { CREATURE },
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
        match card {
            PEEK => Some(self.spell(&self.peek, PEEK_R)),
            DIG => Some(self.spell(&self.dig, DIG_R)),
            HUNT => Some(self.spell(&self.hunt, HUNT_R)),
            SHUF => Some(self.spell(&self.shuf, SHUF_R)),
            PILE => Some(self.spell(&self.pile, PILE_R)),
            FLIPPED => Some(self.spell(&self.flipped, FLIPPED_R)),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            PEEK_R => Some(self.spell(&self.peek, PEEK_R)),
            DIG_R => Some(self.spell(&self.dig, DIG_R)),
            HUNT_R => Some(self.spell(&self.hunt, HUNT_R)),
            SHUF_R => Some(self.spell(&self.shuf, SHUF_R)),
            PILE_R => Some(self.spell(&self.pile, PILE_R)),
            FLIPPED_R => Some(self.spell(&self.flipped, FLIPPED_R)),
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

    /// A card `card` owned and controlled by `owner`, created at the bottom of `z`.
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

    /// Exiles every card of `seat`'s library, then puts `cards` into it,
    /// top first.
    fn set_library(&mut self, seat: u8, cards: &[u16]) -> Vec<u16> {
        for s in self.library(seat) {
            let inc = self.g.slots[usize::from(s)].incarnation;
            let o = ObjRef {
                slot: s,
                incarnation: inc,
            };
            let to = pack_dest(zone::exile(n4::N), Pos::Top);
            self.em(Event::zone_move(0, o.to_u32(), to, Cause::Effect));
        }
        let lib = zone::library(usize::from(seat));
        cards.iter().map(|&c| self.put(c, seat, lib).slot).collect()
    }

    fn logged(&self, at: usize, k: K) -> usize {
        self.log.0[at.min(self.log.1)..self.log.1.min(self.log.0.len())]
            .iter()
            .filter(|e| e.event_kind() == Some(k))
            .count()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }
}

/// Puts `spell` in every hand and `library` as every library, passes `d0`
/// once and casts the next priority holder's `spell`: its seat, its library's
/// slots and the outcome.
fn cast(w: &mut W, d0: Decision, spell: u16, library: &[u16]) -> (u8, Vec<u16>, Outcome) {
    let mut held = Vec::new();
    let mut libs = Vec::new();
    for s in 0..4u8 {
        held.push(w.put(spell, s, zone::hand(usize::from(s))));
        libs.push(w.set_library(s, library));
    }
    let d = &decision(w.apply(&d0, 0));
    let me = d.seat;
    let (card, slots) = (held[usize::from(me)], libs[usize::from(me)].clone());
    let want = |c: u32| {
        class_of(c) == class::CAST && gx_core::control::cast::split(arg_of(c)).0 == card.slot
    };
    let (posing, kind, count) = (d.frame, d.kind, d.count);
    let i = w
        .with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count)).find(|&i| legal::nth(cx, f, kind, i).is_some_and(want))
        })
        .expect("the spell is castable");
    let o = w.apply(d, i as u16);
    (me, slots, o)
}

/// Passes until the spell's `Choose`, or the empty stack at priority.
fn to_choice_or_end(w: &mut W, o: Outcome) -> Decision {
    decision(w.until(o, |w, d| {
        (d.kind == DecisionKind::Choose && w.posing(d) == Some(FrameKind::Choose))
            || (d.kind == DecisionKind::Priority && w.stack_len() == 0)
    }))
}

/// Answers each choice with its first card, or `DONE` when none is offered,
/// until the spell has resolved: the cards picked, in order.
fn take_all(w: &mut W, o: Outcome, take: bool) -> Vec<u16> {
    let mut picked = Vec::new();
    let mut q = to_choice_or_end(w, o);
    while q.kind == DecisionKind::Choose {
        let list = w.list(&q);
        let first = list.iter().position(|&c| class_of(c) == class::CHOOSE);
        let done = list.iter().position(|&c| class_of(c) == class::DONE);
        let i = match (take, first, done) {
            (true, Some(i), _) => {
                picked.push(arg_of(list[i]) as u16);
                i
            }
            (_, _, Some(i)) => i,
            _ => panic!("no way to answer {list:?}"),
        };
        let o = w.apply(&q, i as u16);
        q = to_choice_or_end(w, o);
    }
    assert_eq!(q.kind, DecisionKind::Priority);
    picked
}

fn zone_of(w: &W, s: u16) -> u8 {
    w.g.slots[usize::from(s)].zone
}

/// CR 701.20e, 401.4: look at the top card; an artifact is put into the hand
/// and the library is left as it was; a card that does not pass the filter
/// stays on top, as does one the player declines.
#[test]
fn the_card_not_taken_stays_on_top() {
    let (mut w, d0) = W::new(21);
    let (me, slots, o) = cast(&mut w, d0, PEEK, &[IDOL, FILLER, FILLER]);
    let at = w.log.1;
    let picked = take_all(&mut w, o, true);
    assert_eq!(picked, vec![slots[0]], "the artifact on top is offered");
    assert_eq!(zone_of(&w, slots[0]), zone::hand(usize::from(me)));
    assert_eq!(w.library(me), vec![slots[1], slots[2]], "the rest stay");
    assert_eq!(w.logged(at, K::LookAt), 1);
    assert_eq!(w.logged(at, K::Reveal), 1, "the taken card is revealed");
    for k in [
        K::Chance,
        K::LibraryRandomBottom,
        K::LibraryOrder,
        K::Shuffle,
    ] {
        assert_eq!(w.logged(at, k), 0, "{k:?}: nothing is reordered");
    }

    // A card that fails the filter: nothing to take, nothing moves.
    let (mut w, d0) = W::new(22);
    let (me, slots, o) = cast(&mut w, d0, PEEK, &[FILLER, IDOL, FILLER]);
    let picked = take_all(&mut w, o, true);
    assert!(picked.is_empty(), "the top creature is not offered");
    assert_eq!(w.library(me), slots, "the library is as it was");

    // A player who declines the artifact on top leaves it there.
    let (mut w, d0) = W::new(23);
    let (me, slots, o) = cast(&mut w, d0, PEEK, &[IDOL, FILLER]);
    let picked = take_all(&mut w, o, false);
    assert!(picked.is_empty());
    assert_eq!(w.library(me), slots, "declined: it is still on top");
}

/// CR 701.20a, 701.20e: look at the top four, any number of artifacts into the
/// hand, every other one of the four into the graveyard; the fifth is not
/// looked at.
#[test]
fn any_number_taken_the_rest_to_the_graveyard() {
    let (mut w, d0) = W::new(24);
    let (me, slots, o) = cast(&mut w, d0, DIG, &[IDOL, FILLER, IDOL, FILLER, FILLER]);
    let picked = take_all(&mut w, o, true);
    let mut picked_sorted = picked.clone();
    picked_sorted.sort_unstable();
    assert_eq!(picked_sorted, vec![slots[0], slots[2]], "both artifacts");
    for s in [slots[0], slots[2]] {
        assert_eq!(zone_of(&w, s), zone::hand(usize::from(me)), "taken: hand");
    }
    for s in [slots[1], slots[3]] {
        assert_eq!(
            zone_of(&w, s),
            zone::graveyard(usize::from(me)),
            "not taken: graveyard"
        );
    }
    assert_eq!(
        w.library(me),
        vec![slots[4]],
        "the fifth card was not looked at"
    );
}

/// CR 701.23a, 401.4: the card a search found is moved to the top of the library.
#[test]
fn the_found_card_goes_on_top() {
    let (mut w, d0) = W::new(25);
    let (me, slots, o) = cast(&mut w, d0, HUNT, &[FILLER, FILLER, IDOL, FILLER]);
    let picked = take_all(&mut w, o, true);
    assert_eq!(picked, vec![slots[2]]);
    let lib = w.library(me);
    assert_eq!(lib.len(), 4, "no card left the library");
    assert_eq!(lib[0], slots[2], "the found card is on top");
    assert_eq!(zone_of(&w, slots[2]), zone::library(usize::from(me)));
}

/// CR 701.23a, 701.24a, 401.4: a search, a shuffle, then the found card on
/// top. The shuffle keeps every card in the library, so the found card is the
/// same card afterwards wherever it landed, and it is the one on top: the
/// card id is compared, not its slot, which the shuffle moves.
#[test]
fn the_found_card_follows_the_shuffle_to_the_top() {
    for seed in 30..38 {
        let (mut w, d0) = W::new(seed);
        let lib = [FILLER, FILLER, FILLER, IDOL, FILLER, FILLER];
        let (me, _, o) = cast(&mut w, d0, SHUF, &lib);
        let picked = take_all(&mut w, o, true);
        assert_eq!(picked.len(), 1, "one card found");
        let l = w.library(me);
        assert_eq!(l.len(), 6, "no card left the library");
        assert_eq!(w.g.slots[usize::from(l[0])].card, IDOL, "seed {seed}");
        let idols = l
            .iter()
            .filter(|&&s| w.g.slots[usize::from(s)].card == IDOL);
        assert_eq!(idols.count(), 1, "still one idol");
    }
}

/// An empty library looks at nothing and asks nothing.
#[test]
fn a_look_at_an_empty_library_does_nothing() {
    let (mut w, d0) = W::new(26);
    let (_, _, o) = cast(&mut w, d0, PEEK, &[]);
    let at = w.log.1;
    let end = to_choice_or_end(&mut w, o);
    assert_eq!(end.kind, DecisionKind::Priority, "no choice is posed");
    for k in [K::LookAt, K::Chance, K::LibraryOrder, K::Reveal] {
        assert_eq!(w.logged(at, k), 0, "{k:?}");
    }
}

/// The places (0 to 3 from the top) of the four cards of the pile in the order they reached the
/// graveyard, the generator after it, and the chance rows written.
fn pile_order(w: &mut W, me: u8, slots: &[u16], o: Outcome) -> (Vec<usize>, [u8; 32], usize) {
    let at = w.log.1;
    let q = to_choice_or_end(w, o);
    assert_eq!(q.kind, DecisionKind::Priority);
    let yard: Vec<u16> = {
        let r = w.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::graveyard(usize::from(me))).to_vec()
    };
    let order: Vec<usize> = yard
        .iter()
        .filter_map(|s| slots.iter().position(|x| x == s))
        .collect();
    (order, w.g.header.rng, w.logged(at, K::Chance))
}

/// CR 701.24a: in a game that draws from the store's own generator (`StoreRng`), one seed gives one
/// order, the seeds give every order, and a copy of the game made before the draw draws the same.
#[test]
fn a_random_take_draws_from_the_games_own_generator() {
    let mut seen = std::collections::BTreeMap::new();
    for seed in 0..150u64 {
        let play = |fork: bool| {
            let (mut w, d0) = W::new(seed);
            let (me, slots, o) = cast(&mut w, d0, PILE, &[FILLER; 6]);
            let before = w.g.header.rng;
            let d = decision(o);
            if fork {
                // The copy has the store and what is derived from it, a log and a scratch of its own.
                let mut c = W {
                    g: w.g.clone(),
                    d: w.d.clone(),
                    x: Box::new(Scratch::ZERO),
                    log: Log(Box::new([Event::ZERO; 16384]), 0),
                    next: w.next,
                };
                let a = pile_order(&mut c, me, &slots, Outcome::Decision(d));
                let b = pile_order(&mut w, me, &slots, Outcome::Decision(d));
                assert_eq!(a, b, "seed {seed}: the copy draws as the game does");
                return a;
            }
            let r = pile_order(&mut w, me, &slots, Outcome::Decision(d));
            assert_ne!(r.1, before, "seed {seed}: the draws moved the store's generator");
            r
        };
        let a = play(false);
        assert_eq!(a.0.len(), 4, "seed {seed}: {a:?}");
        assert_eq!(a.2, 3, "seed {seed}: one row a card but the last");
        assert_eq!(a, play(false), "seed {seed}: one seed, one order");
        if seed < 20 {
            play(true);
        }
        *seen.entry(a.0).or_insert(0u32) += 1;
    }
    assert_eq!(seen.len(), 24, "every order of the four comes up");
}

/// A draw staged ahead of the pile's draws folds before them: the draws of the pile then wait with it, or the fold
/// would take them first and refuse their values.
#[test]
fn a_random_take_behind_a_staged_draw_keeps_the_generators_order() {
    for seed in 0..20u64 {
        let (mut w, d0) = W::new(seed);
        let (me, slots, o) = cast(&mut w, d0, FLIPPED, &[FILLER; 6]);
        let (order, _, rows) = pile_order(&mut w, me, &slots, o);
        assert_eq!((order.len(), rows), (4, 4), "seed {seed}: the flip and three draws");
    }
}
