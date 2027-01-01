//! Modal spells that choose more than one mode, at four seats
//! (docs/hld/05-cast-resolve.md "Modes and their targets"; CR 700.2,
//! 700.2a, 700.2c, 700.2d, 601.2b, 601.2c, 601.2f, 608.2b, 702.120a).
//! The routines are compiled from IR by `gx-compile` (`routine::modal`).
//! Invented cards:
//!
//! - "Stub Pair Charm", cost nothing, choose two: deal 2 damage to target
//!   creature; target player draws a card; destroy target artifact; you
//!   gain 3 life.
//! - "Stub Rising Charm", cost nothing, choose one or more, {1} more for
//!   each mode past the first (escalate): you gain 1 life; you draw a card;
//!   deal 2 damage to target creature.
//! - "Stub Bear" (a 2/5 creature) and "Stub Relic" (an artifact).
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_compile::routine;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::exec::zone_code;
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, class_of, code};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target as IrTarget, TargetKind};
use gx_ir::filter::{Filter, ObjRef as IrObj, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::modal::Modal;
use gx_ir::value::Value;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{GENERIC, ModePick, Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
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
const PAIR: u16 = 2;
const RISING: u16 = 3;
const BEAR: u16 = 5;
const RELIC: u16 = 6;
const X_CHARM: u16 = 7;
const TRI_DIV: u16 = 8;
const PAIR_DIV: u16 = 9;
const BUDGET: u16 = 10;
const SPREE: u16 = 11;
const COPIES: u16 = 12;

/// CR 107.18, 700.2i: a budget of 5; the modes weigh 1, 2 and 3; none needed.
const PAWS: ModePick = ModePick {
    min: 0,
    max: 3,
    by: gx_prog::spell::PickBy::Choice,
    surcharge: [0; 8],
    budget: 5,
};
const WEIGHTS: [u8; 3] = [1, 2, 3];
/// CR 700.2h: modes 0 and 1 cost {1} and {2}; mode 2 costs nothing.
const COSTS: [[u8; 8]; 3] = {
    let (mut one, mut two) = ([0; 8], [0; 8]);
    one[GENERIC] = 1;
    two[GENERIC] = 2;
    [one, two, [0; 8]]
};

const CREATURE_T: Target = Target::plain(1 << zone_code::BATTLEFIELD, CREATURE, false);
const PLAYER_T: Target = Target::plain(0, 0, true);
const ARTIFACT_T: Target = Target::plain(1 << zone_code::BATTLEFIELD, ARTIFACT, false);
const PAIR_TARGETS: [Target; 3] = [CREATURE_T, PLAYER_T, ARTIFACT_T];
/// The first target of each mode, then one past the last (CR 700.2a).
const PAIR_OFFSETS: [u8; 5] = [0, 1, 2, 3, 3];
const RISING_TARGETS: [Target; 1] = [CREATURE_T];
const RISING_OFFSETS: [u8; 4] = [0, 0, 0, 1];
const TRI_DIV_TARGETS: [Target; 3] = [CREATURE_T, PLAYER_T, ARTIFACT_T];
const TRI_DIV_OFFSETS: [u8; 4] = [0, 1, 2, 3];
/// Mode 0 takes 2 targets; modes 1 and 2 take 1 target each.
const PAIR_DIV_TARGETS: [Target; 4] = [CREATURE_T, PLAYER_T, PLAYER_T, ARTIFACT_T];
const PAIR_DIV_OFFSETS: [u8; 4] = [0, 2, 3, 4];

/// "Choose two" (CR 700.2).
const TWO: ModePick = ModePick {
    min: 2,
    max: 2,
    by: gx_prog::spell::PickBy::Choice,
    surcharge: [0; 8],
    budget: 0,
};
/// "Choose one or more", {1} per mode past the first (CR 702.120a).
const ESCALATE: ModePick = ModePick {
    min: 1,
    max: 3,
    by: gx_prog::spell::PickBy::Choice,
    surcharge: {
        let mut p = [0; 8];
        p[GENERIC] = 1;
        p
    },
    budget: 0,
};
/// "Choose one or more", no surcharge.
const ONE_OR_MORE: ModePick = ModePick {
    min: 1,
    max: 3,
    by: gx_prog::spell::PickBy::Choice,
    surcharge: [0; 8],
    budget: 0,
};

/// The routine id of a card's spell.
const fn routine_of(card: u16) -> u16 {
    100 + card
}

fn ir_target(kind: TargetKind) -> IrTarget {
    IrTarget {
        kind,
        filter: Filter::Any,
        players: Players::All,
    }
}

fn damage(i: u8) -> Effect {
    Effect::Damage {
        to: Recipient::Target(i),
        amount: Value::Fixed(2),
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

/// `modes` compiled as one modal body over `targets` (`gx-compile`).
fn compile(targets: Vec<IrTarget>, modes: Vec<(u8, Vec<Effect>)>) -> (Vec<Op>, u8) {
    let body = Body {
        targets,
        effects: vec![Effect::Modal(Box::new(Modal { modes }))],
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default()).expect("the modal body compiles");
    (c.ops, c.regs)
}

struct Book {
    pair: (Vec<Op>, u8),
    rising: (Vec<Op>, u8),
    /// Reads the share of every target: a target of a modal spell whose share no line reads has none.
    shares: (Vec<Op>, u8),
}

impl Book {
    fn new() -> Self {
        let battlefield = TargetKind::Object(Zone::Battlefield);
        let pair = compile(
            vec![
                ir_target(battlefield),
                ir_target(TargetKind::Player),
                ir_target(battlefield),
            ],
            vec![
                (0, vec![damage(0)]),
                (
                    1,
                    vec![Effect::Draw(
                        PlayerSet::One(PlayerRef::Target(1)),
                        Value::Fixed(1),
                    )],
                ),
                (2, vec![Effect::Destroy(ObjSet::One(IrObj::Target(2)))]),
                (3, vec![Effect::GainLife(you(), Value::Fixed(3))]),
            ],
        );
        let rising = compile(
            vec![ir_target(battlefield)],
            vec![
                (0, vec![Effect::GainLife(you(), Value::Fixed(1))]),
                (0, vec![Effect::Draw(you(), Value::Fixed(1))]),
                (0, vec![damage(0)]),
            ],
        );
        let mut shares = vec![Op::ZERO; 5];
        let lines: Vec<String> = (0..4).map(|i| format!("TARGET_SHARE r{i}, #{i}")).collect();
        assemble(&format!("{}\nRET", lines.join("\n")), &mut shares).unwrap();
        Self {
            pair,
            rising,
            shares: (shares, 4),
        }
    }
    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let (targets, (ops, regs), modes, x, divide): (&[Target], _, u8, bool, u16) = match card {
            PAIR => (&PAIR_TARGETS, &self.pair, 4, false, 0),
            RISING => (&RISING_TARGETS, &self.rising, 3, false, 0),
            X_CHARM => (&RISING_TARGETS, &self.rising, 3, true, 0),
            BUDGET | SPREE | COPIES => (&RISING_TARGETS, &self.rising, 3, false, 0),
            TRI_DIV => (&TRI_DIV_TARGETS, &self.shares, 3, false, 2),
            PAIR_DIV => (&PAIR_DIV_TARGETS, &self.shares, 3, false, 2),
            _ => return None,
        };
        Some(Spell {
            targets,
            timing: Timing::Instant,
            ops,
            regs: *regs,
            routine: routine_of(card),
            modes,
            x: u8::from(x),
            divide,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, toughness) = match card {
            BEAR => (CREATURE, 5),
            RELIC => (ARTIFACT, 1),
            _ => (0, 1),
        };
        Face {
            types,
            power: 2,
            toughness,
            name: u32::from(card) + 1,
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
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn mode_targets(&self, r: u16) -> &[u8] {
        match r {
            x if x == routine_of(PAIR) => &PAIR_OFFSETS,
            x if [RISING, X_CHARM, BUDGET, SPREE, COPIES].map(routine_of).contains(&x) => {
                &RISING_OFFSETS
            }
            x if x == routine_of(TRI_DIV) => &TRI_DIV_OFFSETS,
            x if x == routine_of(PAIR_DIV) => &PAIR_DIV_OFFSETS,
            _ => &[],
        }
    }
    fn mode_weights(&self, r: u16) -> &[u8] {
        if r == routine_of(BUDGET) { &WEIGHTS } else { &[] }
    }
    fn mode_costs(&self, r: u16) -> &[[u8; 8]] {
        if r == routine_of(SPREE) { &COSTS } else { &[] }
    }
    fn mode_same(&self, r: u16) -> u32 {
        if r == routine_of(COPIES) { 0b110 } else { 0 }
    }
    fn mode_pick(&self, r: u16) -> ModePick {
        match r {
            x if x == routine_of(BUDGET) || x == routine_of(COPIES) => PAWS,
            x if x == routine_of(SPREE) => ONE_OR_MORE,
            x if x == routine_of(PAIR) || x == routine_of(PAIR_DIV) => TWO,
            x if x == routine_of(RISING) => ESCALATE,
            x if x == routine_of(X_CHARM) || x == routine_of(TRI_DIV) => ONE_OR_MORE,
            _ => ModePick::ONE,
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    placed: u32,
}

/// The `CHOOSE` code of mode or target `v`.
fn pick(v: u32) -> u32 {
    code(class::CHOOSE, v)
}

/// The `CHOOSE` code of the object in `o`'s slot.
fn object(o: ObjRef) -> u32 {
    pick(OBJECT_BASE + u32::from(o.slot))
}

const DONE: u32 = code(class::DONE, 0);

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            placed: 0,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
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
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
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
    fn board(&mut self, seat: u8, card: u16) -> ObjRef {
        self.placed += 1;
        self.put(300 + self.placed, card, seat, zone::battlefield(4))
    }
    fn hand(&mut self, seat: u8, card: u16) -> u32 {
        let slot = 480 + 10 * u32::from(seat) + u32::from(card);
        u32::from(
            self.put(slot, card, seat, zone::hand(usize::from(seat)))
                .slot,
        )
    }
    /// `n` colourless mana in `seat`'s pool.
    fn mana(&mut self, seat: u8, n: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let key = mana::key(0, 5, mana::GENERIC);
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    fn pool(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
                .unwrap(),
        )
    }
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }
    /// Answers `d` with the entry whose code is `want`, armed.
    fn answer(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("{want:#x} not in {codes:x?}"));
        let armed = gx_alloc::check::arm();
        let next = self.apply(d, i as u16);
        assert_eq!(armed.disarm(), 0, "armed");
        next
    }
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && self.codes(&d).iter().any(|&c| class_of(c) == class::CAST)
            {
                return d;
            }
            o = Outcome::Decision(self.apply(&d, 0));
        }
        panic!("no cast offered");
    }
    /// Casts `card` from seat 0's hand; the first mode decision.
    fn cast(&mut self, card: u16) -> Decision {
        self.cast_with(card, 0)
    }
    /// [`cast`](Self::cast) with `n` colourless mana in seat 0's pool
    /// (added at the priority it is cast at: a pool empties between steps).
    fn cast_with(&mut self, card: u16, n: u8) -> Decision {
        let slot = self.hand(0, card);
        let d = self.until_cast();
        assert_eq!(d.seat, 0);
        if n > 0 {
            self.mana(0, n);
        }
        self.answer(&d, code(class::CAST, cast::operand(slot as u16, 0, 0)))
    }
    /// Answers each of `answers` in turn; the decision after the last.
    fn answers(&mut self, mut d: Decision, answers: &[u32]) -> Decision {
        for &a in answers {
            d = self.answer(&d, a);
        }
        d
    }
    fn resolve_all(&mut self, mut d: Decision) {
        for _ in 0..64 {
            if self.g.zones[zone::stack(4) as usize].len == 0 {
                return;
            }
            d = self.apply(&d, 0);
        }
        panic!("the stack never emptied");
    }
    fn leave(&mut self, o: ObjRef, seat: usize) {
        let gy = pack_dest(zone::graveyard(seat), Pos::Top);
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&Event::zone_move(b, o.to_u32(), gy, Cause::Effect), &[])
                .unwrap();
        });
    }
    fn hand_len(&self, seat: usize) -> u16 {
        self.g.zones[zone::hand(seat) as usize].len
    }
    fn grave_len(&self, seat: usize) -> u16 {
        self.g.zones[zone::graveyard(seat) as usize].len
    }
    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }
    fn damage(&self, o: ObjRef) -> u16 {
        self.g.slots[usize::from(o.slot)].damage
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// A world with a bear for seat 1 and a relic for seat 3.
fn table() -> (World, ObjRef, ObjRef) {
    let mut w = World::new();
    let bear = w.board(1, BEAR);
    let relic = w.board(3, RELIC);
    (w, bear, relic)
}

/// CR 700.2, 700.2d, 601.2b, 601.2c: "choose two" offers its four modes,
/// then the three not chosen (no `DONE` before two), then the chosen modes'
/// targets in mode order; both modes happen.
#[test]
fn choose_two_offers_the_rest_then_both_modes_targets_and_does_both() {
    let (mut w, bear, relic) = table();
    let first = w.cast(PAIR);
    assert_eq!(first.kind, DecisionKind::Choose);
    assert_eq!(w.codes(&first), [pick(0), pick(1), pick(2), pick(3)]);
    let second = w.answer(&first, pick(2));
    assert_eq!(
        w.codes(&second),
        [pick(0), pick(1), pick(3)],
        "700.2d: mode 2 is not offered again, and no DONE before two"
    );
    let t = w.answer(&second, pick(0));
    assert_eq!(w.codes(&t), [object(bear)], "mode 0's creature first");
    let t = w.answer(&t, object(bear));
    assert_eq!(w.codes(&t), [object(relic)], "then mode 2's artifact");
    let p = w.answer(&t, object(relic));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0), "601.2i");
    let hands: Vec<u16> = (0..4).map(|s| w.hand_len(s)).collect();
    w.resolve_all(p);
    assert_eq!(w.damage(bear), 2, "mode 0 happened");
    assert_eq!(w.grave_len(3), 1, "mode 2 happened: the relic is destroyed");
    assert_eq!(w.life(0), 40, "mode 3 was not chosen");
    assert_eq!(
        (0..4).map(|s| w.hand_len(s)).collect::<Vec<_>>(),
        hands,
        "mode 1 was not chosen: no one drew"
    );
}

/// CR 608.2b, 700.2c: a chosen mode whose only target became illegal does
/// nothing, while the other chosen mode, whose target is still legal, still
/// happens; with every target illegal the spell does nothing.
#[test]
fn a_chosen_mode_whose_target_is_illegal_does_nothing_while_the_other_happens() {
    let (mut w, bear, _) = table();
    let first = w.cast(PAIR);
    let t = w.answers(first, &[pick(1), pick(0)]);
    let p = w.answers(t, &[object(bear), pick(2)]);
    let hand2 = w.hand_len(2);
    w.leave(bear, 1);
    let armed = gx_alloc::check::arm();
    w.resolve_all(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.hand_len(2), hand2 + 1, "mode 1's player still drew");
    assert_eq!(w.grave_len(0), 1, "the charm went to its owner's graveyard");

    // Both targets illegal: the spell does not resolve (608.2b).
    let (mut w, bear, relic) = table();
    let first = w.cast(PAIR);
    let t = w.answers(first, &[pick(0), pick(2)]);
    let p = w.answers(t, &[object(bear), object(relic)]);
    w.leave(bear, 1);
    w.leave(relic, 3);
    w.resolve_all(p);
    assert_eq!(w.grave_len(3), 1, "only the relic that left");
    assert_eq!(w.grave_len(0), 1, "the charm is in the graveyard");
}

/// CR 702.120a, 601.2f: escalate's {1} joins the total once for each mode
/// past the first; one mode and `DONE` pays the mana cost alone. Every
/// chosen mode happens, the target only for the mode that has it (700.2c).
#[test]
fn escalate_adds_its_surcharge_for_each_mode_past_the_first() {
    let (mut w, bear, _) = table();
    let first = w.cast_with(RISING, 3);
    assert_eq!(w.codes(&first), [pick(0), pick(1), pick(2)], "no DONE yet");
    let second = w.answer(&first, pick(1));
    assert_eq!(
        w.codes(&second),
        [pick(0), pick(2), DONE],
        "DONE once one is chosen"
    );
    let third = w.answer(&second, pick(2));
    let t = w.answer(&third, pick(0));
    assert_eq!(w.codes(&t), [object(bear)], "at three, mode 2's target");
    let p = w.answer(&t, object(bear));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool(0), 1, "{{1}}{{1}} for the two modes past the first");
    let hand = w.hand_len(0);
    w.resolve_all(p);
    assert_eq!(
        (w.life(0), w.hand_len(0), w.damage(bear)),
        (41, hand + 1, 2)
    );

    let (mut w, bear, _) = table();
    let first = w.cast_with(RISING, 3);
    let p = w.answers(first, &[pick(0), DONE]);
    assert_eq!(p.kind, DecisionKind::Priority, "mode 0 has no target");
    assert_eq!(w.pool(0), 3, "one mode: no surcharge");
    w.resolve_all(p);
    assert_eq!((w.life(0), w.damage(bear)), (41, 0));
}

/// CR 601.2b, 601.2f, 702.120a: with mana for one surcharge only, the third
/// mode is not offered (only `DONE` is), so a seat that takes the first listed
/// option never casts a charm it cannot pay for and re-casts it for ever.
#[test]
fn escalate_does_not_offer_a_mode_the_surcharge_mana_cannot_pay() {
    let (mut w, _, _) = table();
    let first = w.cast_with(RISING, 1);
    assert_eq!(w.codes(&first), [pick(0), pick(1), pick(2)]);
    let second = w.answer(&first, pick(0));
    assert_eq!(
        w.codes(&second),
        [pick(1), pick(2), DONE],
        "the second mode costs one surcharge: affordable"
    );
    let third = w.answer(&second, pick(1));
    assert_eq!(
        w.codes(&third),
        [DONE],
        "the third would cost two surcharges, with one mana"
    );
    let p = w.answer(&third, DONE);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0));
    assert_eq!(w.pool(0), 0, "the surcharge was paid");
}

/// CR 107.18, 700.2i: a budget of 5 over weights 1, 2 and 3; no mode is
/// needed, and after the weights 3 and 2 nothing but `DONE` is offered.
#[test]
fn a_budget_refuses_the_mode_that_takes_the_weights_past_it() {
    let (mut w, _, _) = table();
    let first = w.cast(BUDGET);
    assert_eq!(w.codes(&first), [pick(0), pick(1), pick(2), DONE], "none is enough");
    let second = w.answer(&first, pick(2));
    assert_eq!(w.codes(&second), [pick(0), pick(1), DONE], "3 + 2 = 5 fits");
    let third = w.answer(&second, pick(1));
    assert_eq!(w.codes(&third), [DONE], "5 is the budget");
    let t = w.answer(&third, DONE);
    assert_eq!(t.kind, DecisionKind::Choose, "mode 2's target");

    let (mut w, _, _) = table();
    let first = w.cast(BUDGET);
    let p = w.answer(&first, DONE);
    assert_eq!(p.kind, DecisionKind::Priority, "no mode: the spell is cast");
    w.resolve_all(p);
    assert_eq!(w.life(0), 40, "and does nothing");
}

/// CR 700.2h: each chosen mode adds its own cost; with 2 mana, {1} then {2}
/// is not a pair, and the paid total is the sum of the modes chosen.
#[test]
fn a_mode_with_its_own_cost_is_offered_only_while_it_can_be_paid() {
    let (mut w, _, _) = table();
    let first = w.cast_with(SPREE, 2);
    assert_eq!(w.codes(&first), [pick(0), pick(1), pick(2)]);
    let second = w.answer(&first, pick(0));
    assert_eq!(w.codes(&second), [pick(2), DONE], "{{1}} + {{2}} is 3 mana");
    let p = w.answer(&second, DONE);
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool(0), 1, "the first mode's {{1}} was paid");
}

/// CR 700.2d: a copy of a mode is offered only after the copy before it.
#[test]
fn a_copy_of_a_mode_is_offered_once_the_one_before_it_is_chosen() {
    let (mut w, _, _) = table();
    let first = w.cast(COPIES);
    assert_eq!(w.codes(&first), [pick(0), DONE]);
    let second = w.answer(&first, pick(0));
    assert_eq!(w.codes(&second), [pick(1), DONE]);
    let third = w.answer(&second, pick(1));
    assert_eq!(w.codes(&third), [pick(2), DONE]);
}

/// #1397 item 8 (CR 601.2b): once mode selection has finished (`PART == 2`,
/// now choosing X inside `stage::ANNOUNCE`), sending `Action::Done` must return
/// `Err(StepError::OutOfRange)`.
#[test]
fn several_done_rejected_once_announce_advances_to_x() {
    let (mut w, _, _) = table();
    let first = w.cast_with(X_CHARM, 2);
    // Choose mode 0, then DONE -> PART advances to 2 (asking X).
    let x_dec = w.answers(first, &[pick(0), DONE]);
    assert_eq!(
        w.codes(&x_dec),
        [pick(0), pick(1), pick(2)],
        "X decision offers 0..=2"
    );
    let err = w.with(|cx| {
        let f = cx.frame(x_dec.frame).unwrap();
        assert_eq!(f.pc, cast::stage::ANNOUNCE);
        cast::resume(cx, f, x_dec, DONE)
    });
    assert_eq!(
        err,
        Err(StepError::OutOfRange),
        "DONE must be rejected when PART >= 2 (X announcement)"
    );
}

/// #1397 item 9 (CR 601.2d, 700.2a): for a `several`-modes spell with
/// `divide = 2`:
/// - when 3 modes each have 1 target, after choosing 2 modes the 3rd mode is
///   neither listed nor accepted (would exceed `divide = 2`), and `DIVIDE`
///   walks only the 2 chosen targets;
/// - for "choose two" with mode 0 = 2 targets and modes 1, 2 = 1 target each,
///   mode 0 is not offered (no 2nd mode could keep total targets `<= 2`).
#[test]
fn several_modes_with_divide_enforces_cumulative_target_limit() {
    let (mut w, bear, relic) = table();
    let first = w.cast(TRI_DIV);
    assert_eq!(w.codes(&first), [pick(0), pick(1), pick(2)]);
    let second = w.answer(&first, pick(0));
    assert_eq!(w.codes(&second), [pick(1), pick(2), DONE]);
    let third = w.answer(&second, pick(2));
    assert_eq!(
        w.codes(&third),
        [DONE],
        "mode 1 would push total targets to 3 > divide=2, so only DONE is legal"
    );
    // Directly sending mode 1 must also be rejected.
    let err = w.with(|cx| {
        let f = cx.frame(third.frame).unwrap();
        cast::resume(cx, f, third, pick(1))
    });
    assert_eq!(err, Err(StepError::OutOfRange));
    // Finish with DONE -> choose targets 0 (bear) and 2 (relic) -> divide 2 across them.
    let t0 = w.answer(&third, DONE);
    assert_eq!(w.codes(&t0), [object(bear)]);
    let t2 = w.answer(&t0, object(bear));
    assert_eq!(w.codes(&t2), [object(relic)]);
    let s0 = w.answer(&t2, object(relic));
    assert_eq!(
        w.codes(&s0),
        [pick(1)],
        "target 0 must take 1 (1 left for target 2)"
    );
    let s2 = w.answer(&s0, pick(1));
    assert_eq!(w.codes(&s2), [pick(1)], "target 2 takes remaining 1");
    let p = w.answer(&s2, pick(1));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0));

    // Choose-two with mode 0 = 2 targets, modes 1 and 2 = 1 target each, divide = 2:
    // mode 0 must not be offered because no completion to 2 modes fits divide = 2.
    let (mut w, _, _) = table();
    let first = w.cast(PAIR_DIV);
    assert_eq!(
        w.codes(&first),
        [pick(1), pick(2)],
        "mode 0 (2 targets) has no 2-mode completion within divide=2"
    );
}
