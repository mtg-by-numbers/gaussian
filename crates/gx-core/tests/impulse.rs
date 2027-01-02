//! `IMPULSE_EXILE` and the permission it leaves (CR 406.1, 601.2, 305.1,
//! 305.2, 611.2a, 513.1, 400.7) at four seats. The op exiles the top cards of
//! a library and marks each for its player; a marked nonland card is offered
//! as a cast at its own mana cost, a marked land as the turn's land play, and
//! the window ends on time in a four-seat turn order. Invented cards:
//!
//! - "Stub Land": a land. "Stub Bear": a creature costing `{1}` at sorcery timing.
//! - "Stub Flash": a creature with flash costing `{1}`, so its listing depends on the
//!   permission and the pool alone, never on the step. "Stub Green": the same costing `{G}`.
//!
//! A permission held while the card stays in exile (window 3, bit 5 the
//! controller's, bit 3 cast only, bit 4 mana of any type) is at the end.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, LAND};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Flow, FrameKind, Outcome, StoreRng, apply, land, step,
};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::legal::{self, Sink, class, code};
use gx_core::marks::link;
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_prog::op::assemble;
use gx_prog::spell::impulse_bits::window as win_bits;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const STUB_LAND: u16 = 2;
const BEAR: u16 = 3;
const FLASH: u16 = 4;
const GREEN: u16 = 5;

/// The cast-as mode of a cast from exile by a card's permission
/// (`cast::origin::EXILE_PERMIT`).
const EXILE_PERMIT: u8 = 12;

const ONE: Pips = [0, 0, 0, 0, 0, 0, 0, 1];
const G: Pips = [0, 0, 0, 0, 1, 0, 0, 0];

/// The window operands of `IMPULSE_EXILE` for the owner of the library, each naming a permission of
/// [`permit::ROWS`]: this turn, the end of the seat's next turn, its next end step.
const THIS_TURN: u16 = win_bits::PERMIT.put(0);
const NEXT_TURN: u16 = win_bits::PERMIT.put(1);
const NEXT_END: u16 = win_bits::PERMIT.put(3);

struct Guide {
    ret: [Op; 2],
}

impl Guide {
    fn spell(&self, card: u16) -> Spell<'_> {
        Spell {
            cost: if card == GREEN { G } else { ONE },
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine: 100 + card,
            ..Spell::EMPTY
        }
    }
}

impl Program for Guide {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, keywords) = match card {
            STUB_LAND => (LAND, 0),
            BEAR => (CREATURE, 0),
            FLASH | GREEN => (CREATURE, kw::FLASH),
            _ => (0, 0),
        };
        Face {
            types,
            keywords,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn subtypes(&self, _: u16, _: u8) -> Subtypes {
        [0; SUBTYPE_CELLS]
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        matches!(card, BEAR | FLASH | GREEN).then(|| self.spell(card))
    }
    fn permit(&self, at: u16) -> Option<&gx_prog::side::Permit> {
        permit::ROWS.get(usize::from(at))
    }
    fn permit_made(&self, _: u16, index: u8) -> Option<u16> {
        Some(index.into())
    }
    fn side_flags(&self) -> u32 {
        gx_prog::side::flag(gx_prog::side::PERMIT)
    }
    fn foretell_cost(&self, card: u16) -> Option<Pips> {
        (card == FLASH).then_some(ONE)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        matches!(r, 103..=105).then(|| self.spell(r - 100))
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    guide: Guide,
    dec: Option<Decision>,
    next: u32,
}

impl World {
    /// A four-seat game before its first decision.
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            guide: Guide { ret },
            dec: None,
            next: 500,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&[FILL; 20]; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn emit(&mut self, ev: Event) -> ObjRef {
        self.with(|cx| cx.emit_with(&ev, &[]).unwrap())
    }

    /// A new `card` of `seat` in zone `z` at `pos`, in a fresh slot.
    fn put(&mut self, card: u16, seat: u8, z: u8, pos: Pos) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(z, pos);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    /// `card` on top of `seat`'s library.
    fn on_top(&mut self, seat: u8, card: u16) -> ObjRef {
        self.put(card, seat, zone::library(usize::from(seat)), Pos::Top)
    }

    /// The object now in `o`'s slot.
    fn now(&self, o: ObjRef) -> ObjRef {
        ObjRef {
            slot: o.slot,
            incarnation: self.g.slots[usize::from(o.slot)].incarnation,
        }
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    /// Runs `IMPULSE_EXILE ctx.controller, #n, #window` for `seat`.
    fn impulse(&mut self, seat: u8, n: u16, window: u16) {
        self.try_impulse(seat, n, window)
            .expect("IMPULSE_EXILE runs");
    }

    /// [`World::impulse`], giving the run's result.
    fn try_impulse(&mut self, seat: u8, n: u16, window: u16) -> Result<(), ExecError> {
        self.run_op(seat, &format!("IMPULSE_EXILE ctx.controller, #{n}, #{window}"))
    }

    /// `seat` (the controller) runs `IMPULSE_EXILE` on `owner`'s library.
    fn held(&mut self, seat: u8, owner: u8, n: u16, window: u16) {
        let op = format!("LOAD r0, #{owner}\nIMPULSE_EXILE r0, #{n}, #{window}");
        self.run_op(seat, &op).expect("IMPULSE_EXILE runs");
    }

    fn run_op(&mut self, seat: u8, op: &str) -> Result<(), ExecError> {
        self.run_on(seat, 0, op)
    }

    /// [`World::run_op`] with the source `on`.
    fn run_on(&mut self, seat: u8, on: u32, op: &str) -> Result<(), ExecError> {
        let mut ops = [Op::ZERO; 8];
        let len = assemble(&format!("{op}\nRET"), &mut ops).unwrap();
        let routine = Routine {
            ops: &ops[..len + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 16];
        let mut ctx = Context::seats(seat, self.g.turn_plan.active);
        ctx.slots[0] = on;
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&self.guide, &mut *self.x),
            },
        );
        ex.run::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut StoreRng,
            &routine,
            1000,
        )
        .map(|_| ())
    }

    fn rows(&self) -> usize {
        self.rows_of(link::PLAY_PERMIT)
    }

    /// The live rows of link `id`.
    fn rows_of(&self, id: u16) -> usize {
        (0..self.g.links.len())
            .filter(|&i| self.g.links_free[i / 32] & (1 << (i % 32)) == 0 && self.g.links[i].link == id)
            .count()
    }

    fn pool(&mut self, seat: u8) {
        self.mana(seat, 5);
    }

    /// One unit of mana of type `ty` (0 to 5: W U B R G C) for `seat`.
    fn mana(&mut self, seat: u8, ty: u8) {
        let key = mana::key(0, ty, mana::GENERIC);
        let b = self.with(|cx| cx.batch().unwrap());
        self.emit(
            Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, 1)),
        );
    }

    fn find_code(&mut self, dec: &Decision, want: u32) -> Option<u16> {
        let (posing, kind) = (dec.frame, dec.kind);
        (0..dec.count).find(|&i| {
            self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                legal::nth(cx, f, kind, u32::from(i)).unwrap()
            }) == want
        })
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
        match apply::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    /// The decision now posed.
    fn current(&mut self) -> Decision {
        if self.dec.is_none() {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
            let o =
                step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
            let Outcome::Decision(d) = o else {
                panic!("expected a decision");
            };
            self.dec = Some(d);
        }
        self.dec.unwrap()
    }

    /// Answers the current decision without playing: a pass at priority,
    /// none declared in combat, the first option otherwise.
    fn pass(&mut self) {
        let d = self.current();
        let idx = match d.kind {
            DecisionKind::Priority => self.find_code(&d, code(class::PASS, 0)),
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                self.find_code(&d, code(class::DONE, 0))
            }
            _ => Some(0),
        }
        .expect("a way to go on");
        self.dec = Some(self.apply_idx(&d, idx));
    }

    /// The `(turn, active seat, step)` of the game now.
    fn at(&self) -> (u32, u8, u8) {
        let p = &self.g.turn_plan;
        (p.turn_no, p.active, p.cursor)
    }

    /// Passes until a priority decision where `pred` holds.
    fn go(&mut self, pred: impl Fn((u32, u8, u8)) -> bool) {
        for _ in 0..4000 {
            let d = self.current();
            if d.kind == DecisionKind::Priority && pred(self.at()) {
                return;
            }
            self.pass();
        }
        panic!("never reached the moment");
    }

    /// The next priority decision after the current one, as `at` names it.
    fn next(&mut self) -> (u32, u8, u8) {
        let from = self.at();
        self.pass();
        self.go(|s| s != from);
        self.at()
    }

    fn main1(&mut self) -> (u32, u8, u8) {
        self.go(|(_, _, s)| s == gx_core::control::step::id::MAIN1);
        self.at()
    }

    /// `seat`'s cast codes now, armed: no allocation.
    fn casts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n.min(16)].to_vec()
    }

    /// Whether `seat` can cast a permitted `{1}` flash card now, with a unit
    /// of mana in the pool.
    fn live(&mut self, seat: u8) -> bool {
        self.pool(seat);
        !self.casts(seat).is_empty()
    }

    /// `seat`'s land plays now.
    fn lands(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            land::list(cx, seat, &mut sink).unwrap();
            sink.count() as usize
        });
        out[..n.min(16)].to_vec()
    }
}

fn exile_cast(o: ObjRef) -> u32 {
    code(class::CAST, cast::operand(o.slot, 0, EXILE_PERMIT))
}

fn play_land(o: ObjRef) -> u32 {
    code(class::SPECIAL, land::operand(o.slot, 0))
}

const END: u8 = gx_core::control::step::id::END;

/// CR 406.1, 401.2: the top `n` cards of the player's library move to exile
/// and each is marked for the player; a short library gives what it has, and
/// none gives nothing.
#[test]
fn the_top_cards_are_exiled_and_marked() {
    let mut w = World::new();
    let first = w.on_top(1, BEAR);
    let top = w.on_top(1, STUB_LAND);
    let lib = |w: &World| w.g.zones[usize::from(zone::library(1))].len;
    let before = lib(&w);
    w.impulse(1, 0, THIS_TURN);
    assert_eq!((lib(&w), w.rows()), (before, 0), "none exiled");
    w.impulse(1, 2, THIS_TURN);
    assert_eq!(lib(&w), before - 2);
    for o in [top, first] {
        assert_eq!(w.zone_of(w.now(o)), zone::exile(4), "exiled");
    }
    assert_eq!(w.rows(), 2, "one mark each");
    assert_eq!(w.zone_of(w.now(first)), zone::exile(4));
}

/// CR 305.1, 305.2: a land exiled for the player is played as the turn's land
/// play: it is offered while a land play is left, counts as one, and is not
/// offered once it is used.
#[test]
fn a_land_from_exile_uses_the_land_drop() {
    let mut w = World::new();
    w.main1();
    let seat = w.current().seat;
    let one = w.on_top(seat, STUB_LAND);
    w.impulse(seat, 1, THIS_TURN);
    let one = w.now(one);
    assert_eq!(w.lands(seat), [play_land(one)], "offered");
    let arg = land::operand(one.slot, 0);
    w.with(|cx| {
        let f = cx.top().expect("the priority frame");
        land::play(cx, f, seat, arg).unwrap();
    });
    assert_eq!(w.zone_of(one), zone::battlefield(4), "played");
    assert_eq!(land::played(&mut *w.g, seat), 1, "it was the land drop");
    let two = w.on_top(seat, STUB_LAND);
    w.impulse(seat, 1, THIS_TURN);
    assert!(w.lands(seat).is_empty(), "no land play left for {two:?}");
    // CR 305.1: another seat is offered none of them.
    let other = (seat + 1) % 4;
    assert!(w.lands(other).is_empty());
}

/// CR 601.2f, 601.2g, 601.3: a card cast from exile is priced at its own mana
/// cost: it is not offered without the mana, and casting it spends it.
#[test]
fn a_spell_from_exile_pays_its_costs() {
    let mut w = World::new();
    w.main1();
    let seat = w.current().seat;
    let bear = w.on_top(seat, BEAR);
    w.impulse(seat, 1, THIS_TURN);
    let bear = w.now(bear);
    assert!(w.casts(seat).is_empty(), "no mana, no cast");
    w.pool(seat);
    assert_eq!(w.casts(seat), [exile_cast(bear)], "offered with {{1}}");
    let arg = cast::operand(bear.slot, 0, EXILE_PERMIT);
    w.with(|cx| {
        cast::begin(cx, seat, arg).unwrap();
        while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
            assert!(matches!(cast::run(cx, top).unwrap(), Flow::Continue));
        }
    });
    assert_eq!(w.g.zones[zone::stack(4) as usize].len, 1, "on the stack");
    w.on_top(seat, BEAR);
    w.impulse(seat, 1, THIS_TURN);
    assert!(w.casts(seat).is_empty(), "the mana was spent");
}

/// CR 611.2a: "this turn" ends with the turn, in a four-seat game: the
/// permission is live for the whole turn and gone, row and all, when the next
/// turn begins.
#[test]
fn this_turn_ends_with_the_turn() {
    let mut w = World::new();
    let (turn, active, _) = w.main1();
    w.on_top(active, FLASH);
    w.impulse(active, 1, THIS_TURN);
    assert_eq!(w.rows(), 1);
    assert!(w.live(active), "live in the main phase");
    w.go(|(t, _, s)| t == turn && s == END);
    assert!(w.live(active), "live in the end step");
    w.go(|(t, _, _)| t != turn);
    assert!(!w.live(active), "gone with the turn");
    assert_eq!(w.rows(), 0, "the row is freed");
}

/// CR 611.2a: "until the end of your next turn", made on another seat's turn:
/// live through the others' turns and the whole of the seat's next turn, gone
/// the turn after it.
#[test]
fn the_end_of_your_next_turn_in_four_seat_order() {
    let mut w = World::new();
    w.go(|(_, a, s)| a != 0 && s == gx_core::control::step::id::MAIN1);
    let (made, _, _) = w.at();
    w.on_top(0, FLASH);
    w.impulse(0, 1, NEXT_TURN);
    let mut own = None;
    for _ in 0..400 {
        let (turn, active, _) = w.at();
        match own {
            None if active == 0 && turn > made => own = Some(turn),
            Some(t) if turn > t => {
                assert!(!w.live(0), "gone the turn after its own");
                assert_eq!(w.rows(), 0);
                return;
            }
            _ => {}
        }
        assert!(
            w.live(0),
            "live in turn {turn} (own {own:?}), seat {active}"
        );
        w.next();
    }
    panic!("seat 0 never had a next turn");
}

/// CR 513.1: "until your next end step", made on another seat's turn: live
/// through the seat's next turn up to its end step.
#[test]
fn your_next_end_step_made_on_another_turn() {
    let mut w = World::new();
    w.go(|(_, a, s)| a != 0 && s == gx_core::control::step::id::MAIN1);
    let (made, _, _) = w.at();
    w.on_top(0, FLASH);
    w.impulse(0, 1, NEXT_END);
    let mut seen_main = false;
    for _ in 0..400 {
        let (turn, active, step) = w.at();
        if active == 0 && turn > made {
            if step >= END {
                assert!(!w.live(0), "gone as its end step begins");
                return;
            }
            seen_main |= step == gx_core::control::step::id::MAIN2;
        }
        assert!(w.live(0), "live in turn {turn}, seat {active}, step {step}");
        w.next();
    }
    assert!(seen_main, "the seat's own turn came");
}

/// CR 513.1: "until your next end step", made in the seat's own main phase, is
/// this turn's end step; made in its end step, it is the next turn's.
#[test]
fn your_next_end_step_on_its_own_turn() {
    let mut w = World::new();
    let (turn, active, _) = w.main1();
    w.on_top(active, FLASH);
    w.impulse(active, 1, NEXT_END);
    assert!(w.live(active), "live in its main phase");
    w.go(|(t, _, s)| t == turn && s == END);
    assert!(!w.live(active), "this turn's end step has begun");
    // Made in the end step: the next end step is the seat's next turn's.
    w.on_top(active, FLASH);
    w.impulse(active, 1, NEXT_END);
    assert!(w.live(active), "live in the end step it was made in");
    let mut next_turn = None;
    for _ in 0..400 {
        let (t, a, s) = w.at();
        if a == active && t > turn {
            next_turn = Some(t);
            if s >= END {
                assert!(!w.live(active), "gone at the next end step");
                return;
            }
        }
        assert!(w.live(active), "live in turn {t}, step {s}, {next_turn:?}");
        w.next();
    }
    panic!("the seat never reached its next end step");
}

/// CR 400.7: a card that left exile and came back is a new object: it has no
/// permission.
#[test]
fn a_card_that_left_and_came_back_has_no_permission() {
    let mut w = World::new();
    w.main1();
    let seat = w.current().seat;
    let card = w.on_top(seat, FLASH);
    w.impulse(seat, 1, THIS_TURN);
    let card = w.now(card);
    assert!(w.live(seat));
    for z in [zone::graveyard(usize::from(seat)), zone::exile(4)] {
        let at = w.now(card);
        w.emit(Event::zone_move(
            0,
            at.to_u32(),
            pack_dest(z, Pos::Top),
            Cause::Effect,
        ));
    }
    assert_eq!(w.zone_of(w.now(card)), zone::exile(4), "back in exile");
    assert!(!w.live(seat), "a new object has no permission");
}

/// CR 601.2, 305.1: the permission is its controller's alone.
#[test]
fn only_the_player_is_offered_the_card() {
    let mut w = World::new();
    w.main1();
    let seat = w.current().seat;
    w.on_top(seat, FLASH);
    w.impulse(seat, 1, THIS_TURN);
    for other in (0..4).filter(|&s| s != seat) {
        assert!(!w.live(other), "seat {other} has no permission");
    }
    assert!(w.live(seat));
}

/// CR 406.1, 107.1b: a count past any fixed bound exiles that many cards.
#[test]
fn a_count_of_twenty_exiles_twenty() {
    let mut w = World::new();
    let cards: Vec<ObjRef> = (0..20).map(|_| w.on_top(1, BEAR)).collect();
    let lib = |w: &World| w.g.zones[usize::from(zone::library(1))].len;
    let before = lib(&w);
    w.impulse(1, 20, THIS_TURN);
    assert_eq!(lib(&w), before - 20);
    assert_eq!(w.rows(), 20, "one mark each");
    for o in cards {
        assert_eq!(w.zone_of(w.now(o)), zone::exile(4), "exiled");
    }
}

/// A count the batch cannot stage (two rows a card, 64 rows here) fails by
/// name, and exiles nothing: never fewer cards than counted.
#[test]
fn a_count_past_the_batch_fails_by_name() {
    let mut w = World::new();
    for _ in 0..40 {
        w.on_top(1, BEAR);
    }
    let before = w.g.zones[usize::from(zone::library(1))].len;
    let r = w.try_impulse(1, 40, THIS_TURN);
    assert!(matches!(r, Err(ExecError::Staging(_))), "{r:?}");
    assert_eq!(w.g.zones[usize::from(zone::library(1))].len, before);
}

/// Held window operands: the controller plays for as long as the card stays, at its own cost, with
/// mana of any type, or while the program's watch 0 has counted this turn.
const HELD: u16 = win_bits::CONTROLLER.put(1) | win_bits::PERMIT.put(4);
const HELD_ANY: u16 = win_bits::CONTROLLER.put(1) | win_bits::PERMIT.put(5);
const HELD_WATCH: u16 = win_bits::CONTROLLER.put(1) | win_bits::PERMIT.put(6);

/// CR 406.3, 108.3, 611.2a, 400.7: the controller plays a card exiled from
/// another seat's library for as long as it stays, with no window: it is still
/// theirs three turns on, no other seat has it, and the card stays its owner's
/// until it leaves exile, which frees the row.
#[test]
fn a_held_card_of_another_seat_lasts_across_turns() {
    let mut w = World::new();
    let (turn, _, _) = w.main1();
    let o = w.on_top(3, FLASH);
    w.held(1, 3, 1, HELD);
    let o = w.now(o);
    assert_eq!(w.g.slots[usize::from(o.slot)].owner(), 3, "still seat 3's");
    for t in 1..=3 {
        w.go(|(n, _, s)| n >= turn + 4 * t && s == gx_core::control::step::id::MAIN1);
        w.pool(1);
        assert_eq!(w.casts(1), [exile_cast(o)], "seat 1 still may, round {t}");
        assert!(w.casts(2).is_empty() && w.casts(3).is_empty());
    }
    let b = w.with(|cx| cx.batch().unwrap());
    w.emit(Event::zone_move(b, o.to_u32(), pack_dest(zone::graveyard(3), Pos::Top), Cause::Effect));
    let at = w.at().0;
    w.go(|(n, _, s)| n > at && s == gx_core::control::step::id::MAIN1);
    assert_eq!(w.rows_of(link::PLAY_PERMIT), 0, "freed with the next turn's sweep");
}

/// CR 609.4b: red mana pays `{G}` for the card whose permission says so and
/// for no other, the spell is the caster's and the card its owner's; a card
/// with both marks is listed once.
#[test]
fn any_type_pays_for_this_cast_alone() {
    let mut w = World::new();
    let plain = w.on_top(3, GREEN);
    w.held(1, 3, 1, HELD);
    w.mana(1, 3);
    assert!(w.casts(1).is_empty(), "red does not pay {{G}} without the bit");
    let o = w.on_top(3, GREEN);
    w.held(1, 3, 1, HELD_ANY);
    let o = w.now(o);
    let face = gx_core::control::cast::operand(o.slot, 3, EXILE_PERMIT);
    assert_eq!(w.casts(1), [code(class::CAST, face)], "only the card with the bit");
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(K::LinkSet, b).with_a(o.to_u32());
        let v = link::play_permit(1, 0, true);
        let ev = ev.with_b(u32::from(link::PLAY_PERMIT) | u32::from(v) << 16);
        cx.emit_with(&ev.with_cause(gx_state::event::emit::LINK_BY_VALUE), &[]).unwrap();
    });
    assert_eq!(w.casts(1).len(), 1, "two marks, one listing");
    w.with(|cx| {
        cast::begin(cx, 1, face).unwrap();
        while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
            assert!(matches!(cast::run(cx, top).unwrap(), Flow::Continue));
        }
    });
    let s = &w.g.slots[usize::from(o.slot)];
    assert_eq!((s.zone, s.controller(), s.owner()), (zone::stack(4), 1, 3));
    assert_eq!(w.zone_of(w.now(plain)), zone::exile(4));
}

/// A foretold card cast by another permission was foretold all the same, and a card with that permission
/// alone was not (CR 702.143c).
#[test]
fn a_foretold_card_cast_by_another_permission_was_foretold() {
    for foretold in [true, false] {
        let mut w = World::new();
        w.mana(1, 3);
        let o = w.on_top(3, GREEN);
        w.held(1, 3, 1, HELD_ANY);
        let o = w.now(o);
        if foretold {
            w.with(|cx| {
                let b = cx.batch().unwrap();
                let ev = Event::new(K::LinkSet, b)
                    .with_a(o.to_u32())
                    .with_b(u32::from(link::FORETOLD) | 3 << 16);
                cx.emit_with(&ev, &[]).unwrap();
            });
        }
        let face = gx_core::control::cast::operand(o.slot, 3, EXILE_PERMIT);
        w.with(|cx| {
            cast::begin(cx, 1, face).unwrap();
            while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
                assert!(matches!(cast::run(cx, top).unwrap(), Flow::Continue));
            }
        });
        let word = w.g.facts[usize::from(o.slot)];
        assert_eq!(w.zone_of(o), zone::stack(4));
        let asked = u64::from(gx_prog::casting::alt::FORETELL);
        assert_eq!(gx_state::facts::cast_for(word, asked), foretold);
    }
}

/// 32 held cards at four seats leave the links pool (320 rows) far from full.
#[test]
fn thirty_two_held_cards_fit_the_pool() {
    let mut w = World::new();
    for seat in 0..4 {
        w.held(seat, seat, 8, HELD_ANY);
    }
    assert_eq!(w.rows_of(link::PLAY_PERMIT), 32);
}

/// #4402, CR 611.2a, 508.1a: a held permission that names a watch is offered
/// only while the seat's own tally of it is at least 1, not once a later turn
/// has cleared it; a card with no condition is offered throughout.
#[test]
fn a_held_condition_asks_the_seats_tally() {
    let mut w = World::new();
    let (turn, _, _) = w.main1();
    let (bound, free) = (w.on_top(3, FLASH), w.on_top(3, FLASH));
    for x in [HELD, HELD_WATCH] { w.held(1, 3, 1, x); }
    let (bound, free) = (w.now(bound), w.now(free));
    let from = usize::from(gx_prog::spell::tally::WATCH_FROM);
    w.pool(1);
    assert_eq!(w.casts(1), [exile_cast(free)], "no attack yet: the unconditioned card only");
    w.g.history[2][from] = 3;
    w.g.history[1][from + 1] = 1;
    assert_eq!(w.casts(1), [exile_cast(free)], "not its seat's or its watch's");
    w.g.history[1][from] = 1;
    assert!(w.casts(1).contains(&exile_cast(bound)), "its seat's tally of its watch");
    w.go(|(n, _, s)| n > turn && s == gx_core::control::step::id::MAIN1);
    w.pool(1);
    assert_eq!(w.casts(1).len(), 1, "a later turn with no attack");
    assert_eq!(w.rows_of(link::PLAY_PERMIT), 2, "the mark itself lasts");
}

#[path = "impulse/face_down.rs"]
mod face_down;
#[path = "impulse/number.rs"]
mod number;
#[path = "impulse/permit.rs"]
mod permit;
