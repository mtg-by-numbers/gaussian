//! A pile decision over a set of objects in any zone (CR 700.3): `CHOOSE_HAND` in the
//! `PILE` mode asks one seat which objects of a set register make up one pile (any
//! number, none to all: 700.3d), in a `Choose` frame of kind `PILE`, the first kind past
//! the `ckind` nibble (owner decision 12-15). The pick replaces the register and is a
//! set, never an object (700.3b); the objects stay where they are (700.3c), and the rest
//! is the set difference, so each is in exactly one pile (700.3a).
//!
//! Invented cards: "Stand-in Piles", a `{0}` instant whose routine gathers four
//! permanents (`k0..k3`), copies them to `s1`, has the seat `k4` names pick pile `s0`,
//! and puts the pile it did not pick (`s1` less `s0`) into its owner's graveyard;
//! "Stand-in Body", a card that sits on a battlefield.

gx_alloc::install!();

use gx_compile::layout::types::INSTANT;
use gx_core::control::choose::{self, kind};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, cast, step,
};
use gx_core::legal::{Sink, class, code};
use gx_prog::op::assemble;
use gx_prog::op::choose_hand;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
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

const BODY: u16 = 1;
const PILES: u16 = 2;
/// Gather `k0..k3`, copy, choose pile `s0`, move `s1` less `s0` to the graveyard.
const TEXT: &str = "LOAD r1, k0\nSET_ADD s0, r1, #0\nLOAD r1, k1\nSET_ADD s0, r1, #0\n\
    LOAD r1, k2\nSET_ADD s0, r1, #0\nLOAD r1, k3\nSET_ADD s0, r1, #0\n\
    SET_OP s1, s0, #1\nLOAD r2, k4\nCHOOSE_HAND r0, #0, r2\nSET_OP s1, s0, #3\n\
    MOVE_SET s1, #3, #0\nRET";

struct Book {
    ops: [Op; 24],
    len: usize,
    consts: [u32; 5],
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            name: u32::from(card) + 1,
            types: if card == PILES { INSTANT } else { 0 },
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
        (card == PILES && face == 0).then_some(Spell {
            cost: [0; 8],
            timing: Timing::Instant,
            ops: &self.ops[..self.len],
            consts: &self.consts,
            regs: 0x28,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r.checked_sub(100)?, 0)
    }
}

const DECK: [u16; 20] = [BODY; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    seat: u8,
    upkeep: Decision,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    /// A four-seat game, played to the active seat's upkeep.
    fn new() -> Self {
        Self::with_text(TEXT)
    }

    /// [`Self::new`] with the spell's routine `text`.
    fn with_text(text: &str) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(1605));
        let mut ops = [Op::ZERO; 24];
        let len = assemble(text, &mut ops).unwrap() + 1;
        let book = Book { ops, len, consts: [0; 5] };
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            seat: 0,
            upkeep: Decision { seat: 0, answerer: 0, kind: DecisionKind::Priority, topic: Topic::Plain, frame: 0, count: 0, tag: 0 },
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup { decks: &decks, life: 40, format: 0 };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
        });
        let upkeep = w.until_step(None, gx_core::control::step::id::UPKEEP);
        w.seat = upkeep.seat;
        w.upkeep = upkeep;
        w
    }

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
    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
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

    /// Passes once for every seat, so a stack of one object resolves.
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


/// Puts a body on each seat's battlefield and the spell in the caster's hand; `k4`
/// names `separator` choosing any number (`0..=255`) in the `PILE` mode.
fn armed(w: &mut World, separator: u8) -> (Vec<ObjRef>, ObjRef) {
    let bodies: Vec<ObjRef> = (0..4u8)
        .map(|s| w.put(400 + u32::from(s), BODY, s, zone::battlefield(4)))
        .collect();
    let c = w.put(410, PILES, w.seat, zone::hand(usize::from(w.seat)));
    let word = u32::from(separator) + choose_hand::pack(0, 255, choose_hand::PILE);
    w.book.consts = [bodies[0].to_u32(), bodies[1].to_u32(), bodies[2].to_u32(), bodies[3].to_u32(), word];
    (bodies, c)
}

fn pick_code(o: ObjRef) -> u32 {
    code(class::CHOOSE, u32::from(o.slot))
}

/// Casts the spell and passes round to the pile choice.
fn pile_choice(w: &mut World, separator: u8) -> (Vec<ObjRef>, Decision) {
    let (b, caster) = armed(w, separator);
    let d = w.main1();
    let p = w.cast_card(&d, caster);
    let ch = w.pass_round(p);
    (b, ch)
}

/// CR 700.3, 700.3a, 700.3c: the opponent separates four permanents of four seats; its
/// pick is pile one, the rest the other, and neither pile left the battlefield until
/// the spell moves one.
#[test]
fn an_opponent_separates_four_permanents_into_two_piles() {
    let mut w = World::new();
    let sep = (w.seat + 2) % 4;
    let (b, ch) = pile_choice(&mut w, sep);
    assert_eq!((ch.kind, ch.topic, ch.answerer), (DecisionKind::Choose, Topic::Library, sep));
    let f = w.with(|cx| cx.frame(ch.frame).unwrap());
    assert_eq!(w.with(|cx| choose::kind_of(cx, f)), kind::PILE, "the frame is a pile kind");
    let offered: Vec<u32> = b.iter().map(|&o| pick_code(o)).collect();
    assert_eq!(w.codes(&ch), [offered.clone(), vec![code(class::DONE, 0)]].concat(),
        "every object, in any zone or control, is offered once, and DONE: a pile may be empty");
    for o in &b {
        assert_eq!(w.zone(*o), zone::battlefield(4), "CR 700.3c: separating moves nothing");
    }
    let c1 = w.pick(&ch, pick_code(b[1]));
    let c2 = w.pick(&c1, pick_code(b[3]));
    assert_eq!(w.codes(&c2), vec![pick_code(b[0]), pick_code(b[2]), code(class::DONE, 0)],
        "a picked object is not offered again");
    let q = w.pick(&c2, code(class::DONE, 0));
    assert_eq!(q.kind, DecisionKind::Priority);
    let _ = w.pass_round(q);
    // CR 700.3a: the other pile is exactly the objects the separator left out.
    assert_eq!((w.zone(b[1]), w.zone(b[3])), (zone::battlefield(4), zone::battlefield(4)));
    assert_eq!((w.zone(b[0]), w.zone(b[2])), (zone::graveyard(0), zone::graveyard(2)),
        "the pile not picked left, each to its owner's graveyard");
}

/// CR 700.3d: a pile may be empty: no pick leaves the other pile whole.
#[test]
fn an_empty_pile_leaves_every_object_in_the_other() {
    let mut w = World::new();
    let sep = (w.seat + 1) % 4;
    let (b, ch) = pile_choice(&mut w, sep);
    let q = w.pick(&ch, code(class::DONE, 0));
    let _ = w.pass_round(q);
    for (s, o) in b.iter().enumerate() {
        assert_eq!(w.zone(*o), zone::graveyard(s), "every object is in the pile left over");
    }
}

/// CR 700.3d: every object in one pile leaves the other pile empty.
#[test]
fn every_object_in_one_pile_leaves_the_other_empty() {
    let mut w = World::new();
    let sep = (w.seat + 3) % 4;
    let (b, mut ch) = pile_choice(&mut w, sep);
    for o in &b {
        ch = w.pick(&ch, pick_code(*o));
    }
    // The pick count is clamped to the candidates, so the last pick ends the choice.
    assert_eq!(ch.kind, DecisionKind::Priority);
    let q = ch;
    let _ = w.pass_round(q);
    for o in &b {
        assert_eq!(w.zone(*o), zone::battlefield(4));
    }
}

/// CR 800.4a: a separator that left delivers nothing; the register empties, so no
/// object is in the picked pile and the other holds them all.
#[test]
fn a_separator_that_left_picks_nothing() {
    let mut w = World::new();
    let sep = (w.seat + 1) % 4;
    let (b, ch) = pile_choice(&mut w, sep);
    assert_eq!(ch.answerer, sep);
    assert_eq!(w.with(|cx| game::leave(cx, 1 << sep)), Ok(true));
    let first = w.step();
    let after = w.priority_from(first);
    assert_eq!(after.kind, DecisionKind::Priority);
    // The leaver's own body went with it; the others are in the pile left over.
    assert_eq!(w.zone(b[usize::from(sep)]), zone::NONE);
}

/// Gather the four bodies, exile them (`cause` `#259` keeps their last-known images, `#3`
/// keeps none), then wait on a pile choice, so a test reads the live `Resolve` frame.
fn sweep_text(cause: u16) -> String {
    format!(
        "LOAD r1, k0\nSET_ADD s0, r1, #0\nLOAD r1, k1\nSET_ADD s0, r1, #0\n\
         LOAD r1, k2\nSET_ADD s0, r1, #0\nLOAD r1, k3\nSET_ADD s0, r1, #0\n\
         MOVE_SET s0, #5, #{cause}\nLOAD r2, k4\nCHOOSE_HAND r0, #0, r2\nRET"
    )
}

fn free_words(w: &mut World) -> (Vec<u32>, Vec<u32>) {
    let r = gx_state::event::EmitStore::regions(&mut *w.g);
    (r.targets_free.to_vec(), r.lki_free.to_vec())
}

/// D-20261216-1; CR 608.2h, 400.7j: a `MOVE_SET` whose cause operand has bit 8 holds each
/// exiled member's image (with the controller it had), read by slot after the move, until
/// the frame pops, which frees every row and the run.
#[test]
fn a_captured_move_set_holds_each_members_image_until_the_frame_pops() {
    let mut w = World::with_text(&sweep_text(259));
    let before = free_words(&mut w);
    let sep = (w.seat + 1) % 4;
    let (b, ch) = pile_choice(&mut w, sep);
    for (s, o) in b.iter().enumerate() {
        assert_eq!(w.zone(*o), zone::exile(4));
        let l = gx_core::act::moved_lki(&mut *w.g, (0, false), o.slot).expect("an image of each member");
        assert_eq!((l.old, l.controller(), l.from, l.to), (o.to_u32(), s as u8, zone::battlefield(4), zone::exile(4)));
    }
    assert_ne!(free_words(&mut w), before, "rows and pool entries are held");
    let done = w.pick(&ch, code(class::DONE, 0));
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(free_words(&mut w), before, "the pop freed every row and the run");
}

/// D-20261216-1; CR 608.2h: full LKI pool stalls a capturing `MOVE_SET` cleanly.
#[test]
fn a_full_lki_pool_refuses_a_capturing_move_set_cleanly() {
    let mut w = World::with_text(&sweep_text(259));
    let sep = (w.seat + 1) % 4;
    let (b, caster) = armed(&mut w, sep);
    let d = w.main1();
    let mut cur = w.cast_card(&d, caster);
    for _ in 0..3 {
        cur = decision(w.apply(&cur, 0));
    }
    w.g.lki_free.fill(0);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let res = apply::<J, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env, cur.tag, 0);
    assert!(matches!(res, Err(gx_core::control::StepError::Stall(c)) if c.what == gx_state::journal::Capacity::Lki), "{res:?}");
    assert!(b.iter().all(|o| w.zone(*o) == zone::battlefield(4)));
}
