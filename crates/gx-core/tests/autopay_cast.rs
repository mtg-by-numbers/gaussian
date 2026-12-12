//! Automatic payment, the game option (05 "Automatic payment"; CR 601.2g,
//! 601.2h, 605.3a, 605.3b, 734; D6). Every library card is one spell
//! costing `{R}{1}`; each seat controls three invented mana sources, a
//! two-ability "Ember Moss" ({T}: add {R}; {T}: add {G}) at its lowest slot,
//! an "Ember Stone" ({T}: add {R}) and a "Moss Stone" ({T}: add {G}). Every
//! run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana, open_mark, rollback, verify};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
/// "Ember Moss": `{T}`: add `{R}`; `{T}`: add `{G}`.
const DUAL: u16 = 4;
/// "Ember Stone": `{T}`: add `{R}`.
const STONE: u16 = 2;
/// "Moss Stone": `{T}`: add `{G}`.
const MOSS: u16 = 5;
/// "Ember Charm": `{T}`: add `{R}` and gain 1 life (a side effect).
const CHARM: u16 = 6;
/// "Blood Stone": `{T}`, pay 15 life, pay 15 life: add `{R}` (two cost
/// parts past `{T}`; at 20 life they are not payable together, CR 118.3,
/// 602.2b, so the window never offers it).
const BLOOD: u16 = 8;
#[rustfmt::skip]
const LIFE_15: Leg = Leg { kind: leg::LIFE, n: 15, filter: Filter::ANY };
const BLOOD_LEGS: [Leg; 2] = [LIFE_15, LIFE_15];
/// "Slate Basin": `{T}`: add `{C}`.
const BASIN: u16 = 10;
/// "Once Prism": `{1}`: add one mana of any colour, once each turn (one
/// ability per colour, then the same with `{T}` in "Tap Prism", with `{T}` and
/// 1 life in "Blood Prism"; "Twin Lens" is `{1}`, `{T}`: add `{U}{R}`).
const ONCE_PRISM: u16 = 11;
const TAP_PRISM: u16 = 12;
const BLOOD_PRISM: u16 = 13;
const TWIN_LENS: u16 = 14;
/// "Red Altar" and "Elder Altar": "Sacrifice a (another) permanent: add `{R}`".
const ALTAR: u16 = 15;
const ELDER: u16 = 16;
const fn sac(kind: u8) -> [Leg; 1] {
    [Leg { kind, n: 1, filter: Filter::ANY }]
}
const SAC_ANY: [Leg; 1] = sac(leg::SACRIFICE);
const SAC_OTHER: [Leg; 1] = sac(leg::SACRIFICE_OTHER);const WHITE: u32 = mana::word(mana::key(0, 0, mana::GENERIC), 1);
const COLOURLESS: u32 = mana::word(mana::key(0, 5, mana::GENERIC), 1);
const COLOUR_WORDS: [[u32; 1]; 5] = [
    [WHITE],
    [mana::word(mana::key(0, 1, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 2, mana::GENERIC), 1)],
    [RED],
    [GREEN],
];
const UR: [u32; 2] = [COLOUR_WORDS[1][0], RED];
const KC: [u32; 1] = [COLOURLESS];
#[rustfmt::skip]
const ONCE_LEG: [Leg; 1] = [Leg { kind: leg::ONCE_PER_TURN, n: 0x8001, filter: Filter::ANY }];
#[rustfmt::skip]
const LIFE_LEG: [Leg; 1] = [Leg { kind: leg::LIFE, n: 1, filter: Filter::ANY }];
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const KR: [u32; 1] = [RED];
const KG: [u32; 1] = [GREEN];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    charm: [Op; 4],
    two: [Op; 4],
    /// The spell's cost (the tests change it).
    cost: [u8; 8],
    /// Whether the program has flexible sources (any-colour prisms).
    flex: bool,
}

impl Book {
    fn new(cost: [u8; 8]) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut charm = [Op::ZERO; 4];
        assemble(
            "ADD_MANA ctx.controller, k0\nGAIN_LIFE ctx.controller, #1\nRET",
            &mut charm,
        )
        .unwrap();
        let mut two = [Op::ZERO; 4];
        assemble("ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET", &mut two)
            .unwrap();
        Self {
            spell,
            add,
            charm,
            two,
            cost,
            flex: false,
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        }
    }
    /// The prisms: `{1}` (and `{T}`, a limit or life) for one mana of any
    /// colour or `{U}{R}`; the altars, for `{R}`.
    fn prism(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (tap, costs): (bool, &[Leg]) = match card {
            ONCE_PRISM => (false, &ONCE_LEG),
            BLOOD_PRISM => (true, &LIFE_LEG),
            ALTAR => (false, &SAC_ANY),
            ELDER => (false, &SAC_OTHER),
            _ => (true, &[]),
        };
        let (ops, consts): (&[Op], &[u32]) = match (card, i) {
            (TWIN_LENS, 0) => (&self.two, &UR),
            (TWIN_LENS, _) => return None,
            (ALTAR | ELDER, 0) => (&self.add, &KR),
            (ALTAR | ELDER, _) => return None,
            (_, 0..=4) => (&self.add, &COLOUR_WORDS[usize::from(i)]),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: if card >= ALTAR { [0; 8] } else { ONE },
            tap,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts,
                routine: 100 + 8 * card + u16::from(i),
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        if (ONCE_PRISM..=ELDER).contains(&card) {
            return self.prism(card, i);
        }
        let (ops, consts, routine): (&[Op], &[u32], u16) = match (card, i) {
            (STONE, 0) | (DUAL, 0) => (&self.add, &KR, 20 + 2 * card),
            (MOSS, 0) | (DUAL, 1) => (&self.add, &KG, 21 + 2 * card),
            (CHARM, 0) => (&self.charm, &KR, 40),
            (BLOOD, 0) => (&self.add, &KR, 42),
            (BASIN, 0) => (&self.add, &KC, 44),
            _ => return None,
        };
        let costs: &[Leg] = if card == BLOOD { &BLOOD_LEGS } else { &[] };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 1).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.flex,
            ..Features::NONE
        }
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [DUAL, STONE, MOSS, CHARM, BLOOD, BASIN]
            .into_iter()
            .chain(ONCE_PRISM..=ELDER)
            .flat_map(|c| (0..5).map(move |i| (c, i)))
            .filter_map(|(c, i)| self.ability_of(c, i))
            .find(|a| a.effect.routine == r)
    }
}

const DECK: [u16; 20] = [1; 20];
/// {1}.
const ONE: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];
/// {R}{1}.
const RED_ONE: [u8; 8] = [0, 0, 0, 1, 0, 0, 0, 1];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game whose seats each control `cards`, in that order from
    /// slot 300 + 4 x seat.
    fn new(cost: [u8; 8], autopay: bool, cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let at = 300 + 4 * s + k as u32;
                    let ev = Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s as u8);
            }
        }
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
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    /// The index of `want` in decision `d`'s list.
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }
    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }
    /// A game with flexible sources (the prisms), autopay on.
    fn prisms(cost: [u8; 8], cards: &[u16]) -> Self {
        let mut w = Self::new(cost, true, cards);
        w.book.flex = true;
        w
    }
    /// The first priority decision with a cast in it, if one comes in the
    /// first few hundred answers of entry 0.
    fn offered(&mut self) -> Option<Decision> {
        let mut o = self.step();
        for _ in 0..400 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.find(&d, class::CAST).is_some() {
                return Some(d);
            }
            o = self.apply(&d, 0);
        }
        None
    }
    /// Casts what is offered: the decision after it and the caster.
    fn cast(&mut self) -> Option<(Decision, u8)> {
        let d = self.offered()?;
        let at = self.find(&d, class::CAST).unwrap();
        Some((decision(self.apply(&d, at)), d.seat))
    }
    /// Whether the cast of `seat` committed: it holds priority again with the
    /// spell on the stack (601.2h).
    fn committed(&self, next: &Decision, seat: u8) -> bool {
        next.kind == DecisionKind::Priority
            && next.seat == seat
            && self.g.history[usize::from(seat)][3] == 1
    }
    /// Answers entry 0 until a priority decision with a cast in it.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.find(&d, class::CAST).is_some() {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// The slot of card `k` of `seat`'s sources.
fn src(seat: u8, k: u32) -> u32 {
    300 + 4 * u32::from(seat) + k
}

fn mana_code(slot: u32, i: u8) -> u32 {
    code(
        class::MANA,
        gx_core::control::activate::operand(slot as u16, i),
    )
}

/// The canonical rule (05 "Automatic payment"; D-XPAR1): all three sources
/// are non-creatures, so key 3 (lowest ascending slots) chooses `{Ember Moss,
/// Ember Stone}` (slots 0 and 1, keeping the higher-slot Moss Stone) in slot
/// order; the cast needs no payment decision (601.2g, 601.2h), the caster gets
/// priority (117.3c) and the pool is empty.
#[test]
fn autopay_casts_with_no_payment_decision() {
    let mut w = World::new(RED_ONE, true, &[DUAL, STONE, MOSS]);
    assert!(w.with(|cx| autopay::autopay_on(cx.g)));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let cast = w.find(&d, class::CAST).unwrap();
    let first = w.with(|cx| autopay::next(cx, seat, &RED_ONE));
    let p = decision(w.apply(&d, cast));
    let allocs = armed.disarm();
    assert_eq!(
        first,
        Auto::Activate(src(seat, 0) as u16, 0),
        "lowest-slot source of the canonical pair first"
    );
    assert_eq!(
        (p.kind, p.seat),
        (DecisionKind::Priority, seat),
        "no mana window"
    );
    assert!(w.tapped(src(seat, 0)) && w.tapped(src(seat, 1)));
    assert!(
        !w.tapped(src(seat, 2)),
        "the higher-slot moss stone is kept"
    );
    assert_eq!(w.pool_units(seat as usize), 0);
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    assert_eq!(allocs, 0);
}

/// The same cast answered by hand through the window in the rule's order
/// (the dual, the stone, then `DONE`) reaches the same store bytes,
/// but for the option bit and the decision record the window wrote.
#[test]
fn autopay_matches_the_explicit_path_answered_by_its_rule() {
    let mut auto = World::new(RED_ONE, true, &[DUAL, STONE, MOSS]);
    let mut hand = World::new(RED_ONE, false, &[DUAL, STONE, MOSS]);
    let armed = gx_alloc::check::arm();
    let da = auto.until_cast();
    let dh = hand.until_cast();
    assert_eq!(
        (da.seat, da.count),
        (dh.seat, dh.count),
        "same game up to the cast"
    );
    let seat = dh.seat;
    let at = auto.find(&da, class::CAST).unwrap();
    let pa = decision(auto.apply(&da, at));
    let at = hand.find(&dh, class::CAST).unwrap();
    let mut o = hand.apply(&dh, at);
    let mut windows = 0;
    for want in [
        mana_code(src(seat, 0), 0),
        mana_code(src(seat, 1), 0),
        code(class::DONE, 0),
    ] {
        let win = decision(o);
        assert_eq!(win.kind, DecisionKind::Choose, "the mana window");
        let i = hand.index_of(&win, want).expect("offered");
        o = hand.apply(&win, i);
        windows += 1;
    }
    let ph = decision(o);
    let allocs = armed.disarm();
    assert_eq!(windows, 3);
    assert_eq!((pa.kind, pa.seat), (ph.kind, ph.seat));
    let mut ha = auto.g.header;
    ha.seat_fields[7] &= !verify::AUTOPAY;
    assert!(ha == hand.g.header, "header");
    assert!(auto.g.seats == hand.g.seats, "seats");
    assert!(auto.g.slots == hand.g.slots, "slots");
    assert!(
        auto.g.order == hand.g.order && auto.g.zones == hand.g.zones,
        "zones"
    );
    assert!(auto.g.history == hand.g.history, "tallies");
    assert_eq!(allocs, 0);
}

/// A cost the sources cannot pay is refused the same way with the option
/// on or off: the cast is not listed (601.2g; 05 "no dead end").
#[test]
fn autopay_refuses_an_unpayable_cost_the_same_way() {
    // {R}{R}{G}{1}: three sources make three units.
    let cost = [0, 0, 0, 2, 1, 0, 0, 1];
    let mut auto = World::new(cost, true, &[DUAL, STONE, MOSS]);
    let mut hand = World::new(cost, false, &[DUAL, STONE, MOSS]);
    let armed = gx_alloc::check::arm();
    let (mut oa, mut oh) = (auto.step(), hand.step());
    for _ in 0..200 {
        let (a, h) = (decision(oa), decision(oh));
        assert_eq!((a.kind, a.seat, a.count), (h.kind, h.seat, h.count));
        assert!(auto.find(&a, class::CAST).is_none());
        oa = auto.apply(&a, 0);
        oh = hand.apply(&h, 0);
    }
    assert_eq!(armed.disarm(), 0);
}

/// A mana ability with a side effect is never the rule's choice (05
/// "Automatic payment", rule 1): with only such a source the window is
/// posed as without the option.
#[test]
fn autopay_asks_when_only_a_side_effect_source_pays() {
    let mut w = World::new([0, 0, 0, 1, 0, 0, 0, 0], true, &[CHARM]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let at = w.find(&d, class::CAST).unwrap();
    let win = decision(w.apply(&d, at));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(win.kind, DecisionKind::Choose, "the window is posed");
    assert_eq!(class_of(w.code(&win, 0)), class::MANA);
}

/// Under a caller's `Undo` mark the automatic cast rolls back to a
/// byte-equal store (D6, CR 734): the taps, the mana and the spell's move.
#[test]
fn autopay_rollback_is_byte_equal() {
    let mut w = World::new(RED_ONE, true, &[DUAL, STONE, MOSS]);
    let d = w.until_cast();
    let at = w.find(&d, class::CAST).unwrap();
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    let p = decision(w.apply(&d, at));
    assert_eq!(p.kind, DecisionKind::Priority);
    let mut keeps = [];
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == *snap, "store differs after rollback");
}

/// The window's `DONE` is an answer only once the
/// pool pays the locked total, as the window lists it (CR 601.2g, 601.2h);
/// before that `cast::resume` refuses it and the frame stays at stage 6.
#[test]
fn cast_window_refuses_done_before_the_pool_pays() {
    let mut w = World::new([0, 0, 0, 1, 0, 0, 0, 0], false, &[STONE]);
    let d = w.until_cast();
    let at = w.find(&d, class::CAST).unwrap();
    let win = decision(w.apply(&d, at));
    assert_eq!(
        (win.kind, win.count),
        (DecisionKind::Choose, 1),
        "the stone only"
    );
    let armed = gx_alloc::check::arm();
    let (r, pc) = w.with(|cx| {
        let f = cx.frame(win.frame).unwrap();
        let r = gx_core::control::cast::resume(cx, f, win, code(class::DONE, 0));
        (r, cx.frame(win.frame).unwrap().pc)
    });
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r, Err(gx_core::control::StepError::OutOfRange));
    assert_eq!(pc, gx_core::control::cast::stage::MANA);
}

/// 04 "apply", D6: a priority cast answer with no
/// mark open skips the guard, so `begin`'s checks must run before
/// `ChoiceMade`. A listed entry whose cached code names no slot (a stale
/// legal cache) is refused with the decision still pending and the store
/// byte-equal; the same decision then answers normally.
#[test]
fn a_refused_cast_code_leaves_the_decision_pending() {
    let mut w = World::new(RED_ONE, true, &[DUAL, STONE, MOSS]);
    let d = w.until_cast();
    let at = w.find(&d, class::CAST).unwrap();
    // `step` filled the cache for this decision; poison the cast's entry.
    w.x.legal[at as usize] = code(class::CAST, gx_core::control::cast::operand(0xFFFF, 0, 0));
    let before = Box::new(*w.g);
    let armed = gx_alloc::check::arm();
    let r = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        apply::<J, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env, d.tag, at)
    };
    assert_eq!(armed.disarm(), 0);
    assert!(r.is_err(), "{r:?}");
    assert!(*w.g == *before, "a refused answer writes nothing");
    let again = decision(w.step());
    assert_eq!((again.tag, again.kind), (d.tag, d.kind), "still pending");
    let p = decision(w.apply(&again, at));
    assert_eq!(p.kind, DecisionKind::Priority, "then the cast goes through");
}

/// A mana ability with a cost part past `{T}` (pay
/// life) is not mechanical (05 "Automatic payment", rule 1): automatic
/// payment takes the higher-slot plain source, never the lower-slot one
/// with the cost part (which the old rule chose on the slot tie).
#[test]
fn autopay_skips_a_source_with_a_cost_part() {
    let mut w = World::new(ONE, true, &[BLOOD, MOSS]);
    let d = w.until_cast();
    let at = w.find(&d, class::CAST).unwrap();
    let me = d.seat;
    let armed = gx_alloc::check::arm();
    let p = decision(w.apply(&d, at));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(p.kind, DecisionKind::Priority, "paid with no window");
    assert!(
        !w.tapped(src(me, 0)),
        "the source with a cost part stays untapped"
    );
    assert!(w.tapped(src(me, 1)));
    assert_eq!(w.g.seats[usize::from(me)].life, 20);
}

/// CR 602.2b, 118.3: a mana ability whose cost
/// parts cannot be paid together (two life legs of 15 at 20 life) is not
/// offered, so the window never pays one and fails on the second. The
/// rollback of a part that fails after the first is paid is
/// `an_activation_whose_second_life_leg_fails_rolls_back` (fx8_costs.rs).
#[test]
fn a_mana_ability_whose_cost_parts_exceed_life_is_not_offered() {
    let mut w = World::new(ONE, false, &[BLOOD, MOSS]);
    let d = w.until_cast();
    let at = w.find(&d, class::CAST).unwrap();
    let me = d.seat;
    let win = decision(w.apply(&d, at));
    assert_eq!(win.kind, DecisionKind::Choose);
    assert!(w.index_of(&win, mana_code(src(me, 0), 0)).is_none());
    assert!(w.index_of(&win, mana_code(src(me, 1), 0)).is_some());
    assert_eq!(w.g.seats[usize::from(me)].life, 20);
}

const fn cost_of(w: u8, u: u8, r: u8, g: u8, any: u8) -> [u8; 8] {
    [w, u, 0, r, g, 0, 0, any]
}

/// CR 601.2g, 605.3a: `{R}{R}` from `{R}`, two `{C}` and a "`{1}`: any colour,
/// once each turn" source. A colourless source pays the filter, the filter
/// makes the second `{R}`; the third stays untapped, nothing floats.
#[test]
fn autopay_pays_the_filter_with_a_source_not_the_colour() {
    let mut w = World::prisms(cost_of(0, 0, 2, 0, 0), &[STONE, BASIN, BASIN, ONCE_PRISM]);
    let armed = gx_alloc::check::arm();
    let (next, seat) = w.cast().expect("offered");
    assert_eq!(armed.disarm(), 0);
    assert!(w.committed(&next, seat), "paid by the rule, not asked");
    assert_eq!(w.pool_units(usize::from(seat)), 0);
    assert!(w.tapped(src(seat, 1)) ^ w.tapped(src(seat, 2)), "one basin pays");
}

/// A `{1}, {T}, pay 1 life` source beside two basins pays `{R}{1}`, and the
/// life is paid (CR 118.3, 119.4).
#[test]
fn autopay_pays_a_filter_that_costs_life() {
    let mut w = World::prisms(cost_of(0, 0, 1, 0, 1), &[BASIN, BASIN, BLOOD_PRISM]);
    let (next, seat) = w.cast().expect("offered");
    assert!(w.committed(&next, seat));
    assert_eq!(w.g.seats[usize::from(seat)].life, 19);
}

/// `{1}, {T}: add {U}{R}` beside a basin pays `{U}{R}`; the once-each-turn
/// filter makes one mana, so two `{G}` from a basin and it are not offered.
#[test]
fn autopay_pays_two_colours_and_the_listing_stops_at_a_use() {
    let mut w = World::prisms(cost_of(0, 1, 1, 0, 0), &[BASIN, TWIN_LENS]);
    let (next, seat) = w.cast().expect("offered");
    assert!(w.committed(&next, seat));
    let mut w = World::prisms(cost_of(0, 0, 0, 2, 0), &[BASIN, BASIN, ONCE_PRISM]);
    assert!(w.offered().is_none());
}

/// Whether the units (`fixed` per colour W U B R G C, `any` of a colour not
/// yet chosen) pay `cost`, or do after activating some of `filters` (each
/// once, its `{1}` paid by any unit held then, a yield included).
fn payable(fixed: [u32; 6], any: u32, filters: &[u16], cost: &[u8; 8]) -> bool {
    let short: u32 = (0..5).map(|t| u32::from(cost[t]).saturating_sub(fixed[t])).sum();
    let need: u32 = cost.iter().map(|&p| u32::from(p)).sum();
    if short <= any && fixed.iter().sum::<u32>() + any >= need {
        return true;
    }
    (0..filters.len()).any(|j| {
        let mut rest = filters.to_vec();
        let f = rest.remove(j);
        let grow = |mut fx: [u32; 6], an: u32| {
            match f {
                TWIN_LENS => (fx[1], fx[3]) = (fx[1] + 1, fx[3] + 1),
                _ => return payable(fx, an + 1, &rest, cost),
            }
            payable(fx, an, &rest, cost)
        };
        (any > 0 && grow(fixed, any - 1))
            || (0..6).any(|t| {
                let mut fx = fixed;
                fixed[t] > 0 && {
                    fx[t] -= 1;
                    grow(fx, any)
                }
            })
    })
}

fn boards_of(ids: &[u16]) -> Vec<Vec<u16>> {
    let mut boards = Vec::new();
    for (a, &x) in ids.iter().enumerate() {
        boards.push(vec![x]);
        for (b, &y) in ids.iter().enumerate().skip(a) {
            boards.push(vec![x, y]);
            boards.extend(ids.iter().skip(b).map(|&z| vec![x, y, z]));
        }
    }
    boards
}

/// The listing and the payment agree (CR 601.2g, 601.2h): over every small
/// board and cost, a cast is offered exactly when the brute force says it is
/// payable, and an offered one is paid by the rule at once, but for a filter
/// paid by another's surplus yield (the unit the pool spends is its own pick:
/// the window is posed). An altar makes `{R}` for each permanent given up,
/// itself last; one that gives up another leaves the last of its kind (CR
/// 118.10); the rule picks the object (`activate::chosen`), never asks.
#[test]
fn what_is_offered_is_paid() {
    offered_is_paid(&boards_of(&[BASIN, STONE, MOSS, ONCE_PRISM, TAP_PRISM, TWIN_LENS]));
}

#[test]
fn what_is_offered_through_a_sacrifice_is_paid() {
    let mut boards = boards_of(&[BASIN, STONE, MOSS, ALTAR, ELDER]);
    boards.retain(|b| b.contains(&ALTAR) || b.contains(&ELDER));
    offered_is_paid(&boards);
}

fn offered_is_paid(boards: &[Vec<u16>]) {
    let mut costs: Vec<[u8; 8]> = (1..32u8)
        .filter(|m| m.count_ones() <= 2)
        .map(|m| cost_of(m & 1, m >> 1 & 1, m >> 2 & 1, m >> 3 & 1, m >> 4 & 1))
        .collect();
    costs.extend([cost_of(2, 0, 0, 0, 0), cost_of(0, 0, 0, 2, 0)]);
    let (mut paid, mut none, mut asked) = (0, 0, 0);
    for board in boards {
        let (mut fixed, mut filters) = ([0u32; 6], Vec::new());
        let n = board.len() as u32;
        let (a, e) = (board.contains(&ALTAR), board.contains(&ELDER));
        fixed[3] += if a { n } else if e { n - 1 } else { 0 };
        for &c in board {
            match c {
                ALTAR | ELDER => {}
                STONE => fixed[3] += 1,
                MOSS => fixed[4] += 1,
                BASIN => fixed[5] += 1,
                f => filters.push(f),
            }
        }
        for cost in &costs {
            let mut w = World::prisms(*cost, board);
            let listed = w.cast();
            assert_eq!(listed.is_some(), payable(fixed, 0, &filters, cost), "{board:?} {cost:?}");
            match listed {
                Some((next, seat)) if w.committed(&next, seat) => paid += 1,
                Some((next, _)) => {
                    assert!(
                        filters.len() >= 2 && next.kind == DecisionKind::Choose,
                        "{board:?} {cost:?}"
                    );
                    asked += 1;
                }
                None => none += 1,
            }
        }
    }
    assert!(paid > 50 && none > 50 && asked * 20 < paid, "{paid} {none} {asked}");
}
