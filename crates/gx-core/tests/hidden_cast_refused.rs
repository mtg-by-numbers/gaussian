//! `HIDDEN` asks for its cast once (CR 702.75a, 608.2g, 601.2c, 118.9): the
//! card a hideaway source exiled is cast when it can be, and a card whose
//! targets cannot be chosen is not played: it stays in exile, the op ends and
//! the ability finishes resolving, however often the ability is activated.
//!
//! The `Resolve` frame runs the op again after its cast request, and at once
//! when the cast cannot begin and no `Cast` frame is pushed. A request made
//! for a card that was already face up (turned up by an earlier refused
//! attempt) emitted no batch, so the op's re-run found the card still in
//! exile and asked again, for ever, inside one `step`. `Book` counts how
//! often the engine reads the hidden card's spell and stops the test at
//! [`ASK_LIMIT`], so that loop fails here instead of hanging.
//!
//! Invented cards:
//! - "Stub Relic": an artifact with two abilities costing nothing: ability 0
//!   hides the library card `k0` under link 0 (`HIDEAWAY`), ability 1 plays
//!   the hidden card (`HIDDEN #0`).
//! - "Stub Aimed": a `{2}` sorcery with one target creature and no effect.
//! - "Stub Beast": a 2/2 creature.
//!
//! - Ability 2 of "Stub Relic" is a deliberately broken routine,
//!   `HIDDEN #0; JUMP #0`: it asks for the same refused cast again and again
//!   with nothing changed, the shape of the loop above. The `Resolve` frame
//!   refuses the repeat (`ExecError::CastRepeat`) and the step fails, where
//!   without that guard it would spin until [`ASK_LIMIT`].
//!
//! The passes that resolve an ability run armed: zero allocations.

gx_alloc::install!();

use core::cell::Cell;

use gx_compile::layout::types::{ARTIFACT, CREATURE, INSTANT, SORCERY};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    CAST_REPEAT_LIMIT, Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, activate,
    apply, step,
};
use gx_core::legal::{Sink, class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Spell, Target, Timing};
use gx_state::event::Event;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const AIMED: u16 = 2;
const RELIC: u16 = 3;
const BEAST: u16 = 4;

const R_AIMED: u16 = 100;
const R_HIDE: u16 = 101;
const R_PLAY: u16 = 102;
const R_SPIN: u16 = 103;

/// Reads of the hidden card's spell one test may make. The longer test here
/// makes 19 (three refused casts and one cast); the loop this file guards
/// against makes one per turn of `control::step`'s loop and never poses a
/// decision.
const ASK_LIMIT: u32 = 4096;

/// One target creature on the battlefield (CR 601.2c).
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];

struct Book {
    ret: [Op; 2],
    hide: [Op; 8],
    hide_len: usize,
    play: [Op; 4],
    play_len: usize,
    spin: [Op; 4],
    spin_len: usize,
    consts: [u32; 1],
    asked: Cell<u32>,
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut hide = [Op::ZERO; 8];
        let hide_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nHIDEAWAY s0, #0\nRET",
            &mut hide,
        )
        .unwrap()
            + 1;
        let mut play = [Op::ZERO; 4];
        let play_len = assemble("HIDDEN #0\nRET", &mut play).unwrap() + 1;
        let mut spin = [Op::ZERO; 4];
        let spin_len = assemble("HIDDEN #0\nJUMP #0\nRET", &mut spin).unwrap() + 1;
        Self {
            ret,
            hide,
            hide_len,
            play,
            play_len,
            spin,
            spin_len,
            consts: [0],
            asked: Cell::new(0),
        }
    }

    fn aimed(&self) -> Spell<'_> {
        let mut cost = [0u8; 8];
        cost[GENERIC] = 2;
        Spell {
            cost,
            targets: &ONE_CREATURE,
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine: R_AIMED,
            ..Spell::EMPTY
        }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let (ops, regs) = match routine {
            R_HIDE => (&self.hide[..self.hide_len], 0x18),
            R_PLAY => (&self.play[..self.play_len], 0x08),
            R_SPIN => (&self.spin[..self.spin_len], 0x08),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops,
                consts: &self.consts,
                timing: Timing::Instant,
                routine,
                regs,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face {
            name: u32::from(card) + 1,
            ..Face::default()
        };
        match card {
            AIMED => f.types = SORCERY,
            RELIC => f.types = ARTIFACT,
            BEAST => {
                f.types = CREATURE;
                (f.power, f.toughness) = (2, 2);
            }
            _ => f.types = INSTANT,
        }
        f
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if card != AIMED || face != 0 {
            return None;
        }
        let n = self.asked.get() + 1;
        self.asked.set(n);
        assert!(
            n < ASK_LIMIT,
            "CR 608.2g, 601.2c: HIDDEN asked for the same cast again and again"
        );
        Some(self.aimed())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == R_AIMED).then(|| self.aimed())
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        match (card, face, i) {
            (RELIC, 0, 0) => self.by_routine(R_HIDE),
            (RELIC, 0, 1) => self.by_routine(R_PLAY),
            (RELIC, 0, 2) => self.by_routine(R_SPIN),
            _ => None,
        }
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.by_routine(routine)
    }
}

const DECK: [u16; 20] = [FILL; 20];

/// A target choice's operand for object `o`: objects follow the seats.
fn target_of(o: ObjRef) -> u32 {
    gx_core::legal::operand::OBJECT_BASE + u32::from(o.slot)
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    /// The seat that owns the test cards: the active one.
    seat: u8,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    /// A four-seat game at the active seat's upkeep priority.
    fn new() -> (Self, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(1605));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            seat: 0,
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
        let first = w.step();
        let upkeep = w.until_step(first, gx_core::control::step::id::UPKEEP);
        w.seat = upkeep.seat;
        (w, upkeep)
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
    /// owned and controlled by the test seat.
    fn put(&mut self, slot: u32, card: u16, z: u8) -> ObjRef {
        let seat = self.seat;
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

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
    }

    /// Passes from `o` to the priority decision of step `want`.
    fn until_step(&mut self, mut o: Outcome, want: u8) -> Decision {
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

    fn zone(&self, slot: u16) -> u8 {
        self.g.slots[usize::from(slot)].zone
    }

    fn face_down(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].status & status::FACE_DOWN != 0
    }

    /// The seats that know what the card in `slot` is (CR 406.3).
    fn known(&self, slot: u16) -> u8 {
        self.g.slots[usize::from(slot)].known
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

    /// Activates ability `i` of the relic in `relic` at priority `d`, then
    /// passes (entry 0 of a priority decision) until the ability resolves:
    /// the next decision the resolution poses, or the priority after it. The
    /// passes and the resolution run armed.
    fn activate(&mut self, d: &Decision, relic: ObjRef, i: u8) -> Decision {
        let want = code(class::ACTIVATE, activate::operand(relic.slot, i));
        let codes = self.codes(d);
        let at = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {codes:?}"));
        let before = self.stack_len();
        let mut cur = decision(self.apply(d, at as u16));
        assert_eq!(cur.kind, DecisionKind::Priority);
        let on = self.stack_len();
        assert_eq!(on, before + 1, "the ability is on the stack");
        let armed = gx_alloc::check::arm();
        for _ in 0..4 {
            cur = decision(self.apply(&cur, 0));
            if cur.kind != DecisionKind::Priority || self.stack_len() != on {
                break;
            }
        }
        assert_eq!(armed.disarm(), 0);
        cur
    }
}

/// The relic on the battlefield and the sorcery hidden under it, face down:
/// the relic's `HIDEAWAY` exiles it from the library. Returns the relic, the
/// sorcery's slot and the priority decision after the ability resolved.
fn hidden_sorcery(w: &mut World, upkeep: Decision) -> (ObjRef, u16, Decision) {
    let relic = w.put(400, RELIC, zone::battlefield(4));
    let card = w.put(401, AIMED, zone::library(usize::from(w.seat)));
    w.book.consts = [card.to_u32()];
    let d = decision(w.apply(&upkeep, 0));
    let d = w.until_step(Outcome::Decision(d), gx_core::control::step::id::MAIN1);
    let d = w.activate(&d, relic, 0);
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.zone(card.slot), zone::exile(4), "CR 702.75a: exiled");
    assert!(w.face_down(card.slot), "CR 702.75a, 406.3a: face down");
    assert_eq!(w.stack_len(), 0);
    (relic, card.slot, d)
}

/// CR 601.2c, 608.2g, 702.75a: with no creature to target the hidden sorcery
/// cannot be cast, so it is not played: each activation resolves, leaves the
/// card in exile and gives priority back. The second activation finds the
/// card already face up, the case that looped. Once a creature is there the
/// same ability casts the card, once.
#[test]
fn a_hidden_card_that_cannot_be_cast_stays_in_exile_and_the_game_goes_on() {
    let (mut w, upkeep) = World::new();
    let (relic, card, mut d) = hidden_sorcery(&mut w, upkeep);

    for attempt in 0..3 {
        d = w.activate(&d, relic, 1);
        assert_eq!(
            d.kind,
            DecisionKind::Priority,
            "attempt {attempt}: a refused cast poses nothing"
        );
        assert_eq!(w.stack_len(), 0, "attempt {attempt}: nothing was cast");
        assert_eq!(
            w.zone(card),
            zone::exile(4),
            "attempt {attempt}: the card that was not played stays in exile"
        );
    }

    // A legal target arrives: the same ability now casts the card.
    let beast = w.put(402, BEAST, zone::battlefield(4));
    let target = w.activate(&d, relic, 1);
    assert_eq!(
        target.kind,
        DecisionKind::Choose,
        "CR 601.2c: the cast asks for its target"
    );
    assert_eq!(
        w.codes(&target),
        vec![code(class::CHOOSE, target_of(beast))],
        "the one creature is the one candidate"
    );
    let armed = gx_alloc::check::arm();
    let after = decision(w.apply(&target, 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.zone(card), zone::stack(4), "CR 118.9: cast for free");
    assert_eq!(w.stack_len(), 1, "the ability has left; only the spell");

    // The spell resolves; the ability's op does not run for it again.
    let mut cur = after;
    for _ in 0..4 {
        cur = decision(w.apply(&cur, 0));
    }
    assert_eq!(cur.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(
        w.zone(card),
        zone::graveyard(usize::from(w.seat)),
        "CR 608.2n: the resolved sorcery is in its owner's graveyard"
    );
}

/// CR 406.3, 406.3a, 601.2c, 734.1: a cast that cannot begin is not made, so
/// nothing it would have done stays done: the hidden card is not turned face
/// up, and no seat learns what it is. Only a cast that begins turns it up,
/// just before it is played, under the cast's own undo mark.
#[test]
fn a_hidden_card_that_cannot_be_cast_stays_face_down() {
    let (mut w, upkeep) = World::new();
    let (relic, card, mut d) = hidden_sorcery(&mut w, upkeep);
    let known = w.known(card);

    for attempt in 0..2 {
        d = w.activate(&d, relic, 1);
        assert_eq!(d.kind, DecisionKind::Priority, "attempt {attempt}");
        assert_eq!(w.zone(card), zone::exile(4), "attempt {attempt}");
        assert!(
            w.face_down(card),
            "attempt {attempt}: CR 406.3a, 734.1: a refused cast leaves the card face down"
        );
        assert_eq!(
            w.known(card),
            known,
            "attempt {attempt}: CR 406.3: no seat learns the refused card"
        );
    }

    // A legal target arrives: the cast begins and the card is turned up.
    w.put(402, BEAST, zone::battlefield(4));
    let target = w.activate(&d, relic, 1);
    assert_eq!(target.kind, DecisionKind::Choose);
    assert_eq!(w.zone(card), zone::stack(4));
    assert!(!w.face_down(card), "CR 406.3a: face up to be played");
}

/// CR 406.3a, 118.9, 608.2g: a hidden card that can be cast is turned face up
/// and cast by the first activation; a second activation finds no card under
/// the link and does nothing.
#[test]
fn a_hidden_card_that_can_be_cast_is_cast_once() {
    let (mut w, upkeep) = World::new();
    let beast = w.put(402, BEAST, zone::battlefield(4));
    let (relic, card, d) = hidden_sorcery(&mut w, upkeep);

    let target = w.activate(&d, relic, 1);
    assert_eq!(target.kind, DecisionKind::Choose);
    assert_eq!(
        w.codes(&target),
        vec![code(class::CHOOSE, target_of(beast))]
    );
    let after = decision(w.apply(&target, 0));
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.zone(card), zone::stack(4));
    assert!(!w.face_down(card), "CR 406.3a: face up to be played");
    assert_eq!(w.stack_len(), 1);

    // With the spell still on the stack the ability finds nothing to play.
    let again = w.activate(&after, relic, 1);
    assert_eq!(again.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 1, "no second cast");
    assert_eq!(w.zone(card), zone::stack(4));
}

/// 05 "Cast during resolution": an op that asks the `Resolve` frame for the
/// same cast again with nothing changed is refused with an error, never
/// asked again for ever. The broken routine `HIDDEN #0; JUMP #0` asks for
/// the hidden sorcery, whose cast cannot begin (CR 601.2c: no creature to
/// target), then jumps back and asks again. The step that resolves it fails
/// at the op after [`CAST_REPEAT_LIMIT`] requests, allocating nothing, where
/// without the guard it would spin inside that step until the program's
/// [`ASK_LIMIT`] stops the test.
#[test]
fn an_op_that_asks_again_for_the_same_cast_is_refused_not_spun() {
    let (mut w, upkeep) = World::new();
    let (relic, card, d) = hidden_sorcery(&mut w, upkeep);
    let want = code(class::ACTIVATE, activate::operand(relic.slot, 2));
    let codes = w.codes(&d);
    let at = codes
        .iter()
        .position(|&c| c == want)
        .unwrap_or_else(|| panic!("code {want:#x} not in {codes:?}"));
    let mut cur = decision(w.apply(&d, at as u16));
    assert_eq!(w.stack_len(), 1, "the broken ability is on the stack");
    let before = w.book.asked.get();
    let armed = gx_alloc::check::arm();
    let mut err = None;
    for _ in 0..8 {
        match w.try_apply(&cur, 0) {
            Ok(Outcome::Decision(next)) => cur = next,
            Ok(other) => panic!("expected a decision or the refusal, got {other:?}"),
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    assert_eq!(armed.disarm(), 0);
    assert!(
        matches!(err, Some(StepError::Exec(0))),
        "the repeated request at op 0 is refused: {err:?}"
    );
    let asked = w.book.asked.get() - before;
    assert!(
        asked <= 4 * u32::from(CAST_REPEAT_LIMIT) + 4,
        "refused after a few requests, not spun: {asked} reads"
    );
    assert_eq!(w.zone(card), zone::exile(4), "the card was not cast");
}
