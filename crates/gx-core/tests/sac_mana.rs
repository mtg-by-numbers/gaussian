//! A cast or an activation payable only through a mana ability whose extra
//! cost is sacrificing its own source is offered, and the payment window
//! activates it (CR 601.2g, 605.3a, 602.2b; issue #717). Invented cards only:
//! "Stub Gem" ({T}, sacrifice this: add one mana of any colour, as five
//! abilities, or one white ability when the program has no flexible mana),
//! "Stub Pair" ({T}, sacrifice another permanent: add {G}), "Stub Seer"
//! ({1}: draw) and a library of spells costing {1}.
//! Every seat controls no land. Every run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana, open_mark, rollback};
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
const GEM: u16 = 2;
const PAIR: u16 = 3;
const SEER: u16 = 4;
const MOUNTAIN: u16 = 5;
const FOREST: u16 = 6;
const RELAY: u16 = 8;
const MULTI: u16 = 9;
const SELFSAC: u16 = 10;
const ROUTINES: u16 = 100;

const fn word(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const WORDS: [[u32; 1]; 5] = [[word(0)], [word(1)], [word(2)], [word(3)], [word(4)]];

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const LIFE: [Leg; 1] = [Leg {
    kind: leg::LIFE,
    n: 1,
    filter: Filter::ANY,
}];
const OTHER: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_OTHER,
    n: 1,
    filter: Filter::ANY,
}];

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    draw: [Op; 2],
    flex: bool,
    /// The gem has five abilities though the flag may say otherwise.
    five: bool,
    cost: Pips,
}

impl Book {
    fn new(flex: bool) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut draw = [Op::ZERO; 2];
        assemble("DRAW ctx.controller, #1\nRET", &mut draw).unwrap();
        Self {
            spell,
            add,
            draw,
            flex,
            five: flex,
            cost: generic(1),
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
    fn mana(&self, routine: u16, k: usize, costs: &'static [Leg]) -> Option<Ability<'_>> {
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: WORDS.get(k)?,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let n = if self.five { 5 } else { 1 };
        match card {
            GEM if usize::from(i) < n => {
                self.mana(ROUTINES + 8 * GEM + u16::from(i), usize::from(i), &SELF)
            }
            MOUNTAIN if i == 0 => self.mana(ROUTINES + 8 * MOUNTAIN, 3, &[]),
            PAIR if i == 0 => self.mana(ROUTINES + 8 * PAIR, 4, &OTHER),
            // "{T}: add {G}" and "{T}, pay half your life: add {R}".
            MULTI if i == 0 => self.mana(ROUTINES + 8 * MULTI, 4, &[]),
            MULTI if i == 1 => self.mana(
                ROUTINES + 8 * MULTI + 1,
                3,
                &[Leg {
                    kind: gx_prog::spell_legs::LIFE_HALF,
                    n: 0,
                    filter: Filter::ANY,
                }],
            ),
            // "{T}, pay 1 life: add {W}" or "{R}" (Card 11).
            11 if i == 0 => self.mana(ROUTINES + 8 * 11, 0, &LIFE),
            11 if i == 1 => self.mana(ROUTINES + 8 * 11 + 1, 3, &LIFE),
            // "Sacrifice this: add {W}" and "{1}, sacrifice this: draw".
            SELFSAC if i == 0 => self.mana(ROUTINES + 8 * SELFSAC, 0, &SELF).map(|mut a| {
                a.tap = false;
                a
            }),
            SELFSAC if i == 1 => Some(Ability {
                any_player: false,
                cost: generic(1),
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.draw,
                    routine: ROUTINES + 8 * SELFSAC + 1,
                    timing: Timing::Instant,
                    regs: 1,
                    ..Spell::EMPTY
                },
                costs: &SELF,
                identity: 0,
                zone: 0,
            }),
            FOREST if i == 0 => self.mana(ROUTINES + 8 * FOREST, 4, &[]),
            // "{T}: add {G}" and "{G}{G}, {T}: draw".
            RELAY if i == 0 => self.mana(ROUTINES + 8 * RELAY, 4, &[]),
            RELAY if i == 1 => {
                let mut p = [0u8; 8];
                p[4] = 2;
                Some(Ability {
                    any_player: false,
                    cost: p,
                    tap: true,
                    mana: false,
                    effect: Spell {
                        ops: &self.draw,
                        routine: ROUTINES + 8 * RELAY + 1,
                        timing: Timing::Instant,
                        regs: 1,
                        ..Spell::EMPTY
                    },
                    costs: &[],
                    identity: 0,
                    zone: 0,
                })
            }
            SEER if i == 0 => Some(Ability {
                any_player: false,
                cost: generic(1),
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.draw,
                    routine: ROUTINES + 8 * SEER,
                    timing: Timing::Instant,
                    regs: 1,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            _ => None,
        }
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
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.flex,
            ..Features::NONE
        }
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn at(seat: u8, k: u32) -> u32 {
    300 + 4 * u32::from(seat) + k
}

impl World {
    /// A started game whose seats each control `cards`, in that order.
    fn new(cards: &[u16], flex: bool) -> Self {
        Self::costing(cards, flex, generic(1))
    }
    /// [`World::new`] where the library's spell costs `cost`.
    fn costing(cards: &[u16], flex: bool, cost: Pips) -> Self {
        Self::with_autopay(cards, flex, cost, false)
    }
    /// [`World::costing`] with the automatic-payment option `autopay`.
    fn with_autopay(cards: &[u16], flex: bool, cost: Pips, autopay: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book {
                cost,
                ..Book::new(flex)
            },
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
                    let ev = Event::zone_move(b, at(s as u8, k as u32), to, Cause::Create)
                        .with_b(u32::from(card));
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
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }
    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }
    /// The first priority decision (entry 0 is answered until one is posed).
    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }
    fn pool_units(&self, seat: u8) -> u32 {
        (0..mana::CELLS)
            .map(|i| {
                u32::from(mana::count(mana::cell(
                    &self.g.seats[usize::from(seat)].mana_pool,
                    i,
                )))
            })
            .sum()
    }
    /// Whether the card in `slot` is in its owner's graveyard.
    fn in_graveyard(&self, slot: u32) -> bool {
        let s = &self.g.slots[slot as usize];
        s.zone == zone::graveyard(usize::from(s.owner()))
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0, "a decision with no option: {d:?}");
            d
        }
        other => panic!("{other:?}"),
    }
}

fn mana_code(slot: u32, i: u8) -> u32 {
    code(class::MANA, operand(slot as u16, i))
}

/// Casts through the window by activating `gem`'s ability 0 then `DONE`;
/// returns the decision after.
fn cast_through_the_window(w: &mut World, d: &Decision, gem: u32) -> Decision {
    let cast = w.find(d, class::CAST).expect("the cast is listed");
    let win = decision(w.apply(d, cast));
    assert_eq!(win.kind, DecisionKind::Choose, "the window");
    let i = w.index_of(&win, mana_code(gem, 0)).expect("the gem's mana");
    let mut o = w.apply(&win, i);
    for _ in 0..8 {
        let x = decision(o);
        if x.kind == DecisionKind::Priority {
            return x;
        }
        let done = w
            .index_of(&x, code(class::DONE, 0))
            .expect("the pool pays: DONE");
        o = w.apply(&x, done);
    }
    panic!("no priority after the payment");
}

/// CR 601.2g, 605.3a, 602.2b: no land, one untapped gem and a one-mana
/// spell: the cast is listed, its window lists the gem's mana ability, and
/// activating it sacrifices the gem (to its owner's graveyard) and pays.
fn the_cast_is_listed_and_pays_through_the_window(flex: bool) {
    let mut w = World::new(&[GEM], flex);
    let armed = gx_alloc::check::arm();
    let mut o = w.step();
    let d = loop {
        let d = decision(o);
        if d.kind == DecisionKind::Priority {
            break d;
        }
        o = w.apply(&d, 0);
    };
    let seat = d.seat;
    let gem = at(seat, 0);
    assert!(w.find(&d, class::CAST).is_some(), "listed (601.2g)");
    let p = cast_through_the_window(&mut w, &d, gem);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.in_graveyard(gem), "602.2b");
    assert_eq!(w.pool_units(seat), 0, "the mana paid the spell");
    assert_eq!(w.stack_len(), 1, "the spell is on the stack");
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_gem_that_adds_any_colour_pays_a_cast() {
    the_cast_is_listed_and_pays_through_the_window(true);
}

#[test]
fn a_gem_that_adds_one_colour_pays_a_cast() {
    the_cast_is_listed_and_pays_through_the_window(false);
}

/// With the gem's mana already in the pool (the gem activated at priority,
/// CR 605.3a) the cast is listed and pays with no window, as before.
#[test]
fn the_gems_mana_in_the_pool_pays_the_same() {
    let mut w = World::new(&[GEM], true);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let gem = at(seat, 0);
    let i = w.index_of(&d, mana_code(gem, 0)).expect("listed");
    let after = decision(w.apply(&d, i));
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat), 1);
    assert!(w.in_graveyard(gem), "602.2b");
    let cast = w.find(&after, class::CAST).expect("listed from the pool");
    let p = decision(w.apply(&after, cast));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(w.pool_units(seat), 0);
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 602.2b: an activation payable only by the gem is listed too, and its
/// window activates the gem.
#[test]
fn an_activation_payable_only_by_the_gem_is_listed() {
    let mut w = World::new(&[SEER, GEM], true);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (seer, gem) = (at(seat, 0), at(seat, 1));
    let act = code(class::ACTIVATE, operand(seer as u16, 0));
    let pick = w.index_of(&d, act).expect("listed through the gem");
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.kind, DecisionKind::Choose);
    let i = w.index_of(&win, mana_code(gem, 0)).expect("the gem");
    let p = decision(w.apply(&win, i));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.in_graveyard(gem), "602.2b");
    assert_eq!(w.stack_len(), 1, "the ability stands on the stack");
    assert_eq!(armed.disarm(), 0);
}

/// CR 605.1a, 601.2g: a mana ability whose cost sacrifices another permanent
/// counts when a qualifying other permanent exists, and does not count alone.
#[test]
fn a_mana_ability_that_sacrifices_another_object_is_counted_with_a_candidate() {
    let mut w = World::new(&[PAIR, SEER], true);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert!(w.find(&d, class::CAST).is_some(), "listed with candidate");
    assert!(!w.tapped(at(d.seat, 0)));
    assert_eq!(armed.disarm(), 0);

    let mut alone = World::new(&[PAIR], true);
    let armed = gx_alloc::check::arm();
    let d = alone.priority();
    assert!(alone.find(&d, class::CAST).is_none(), "unlisted alone");
    assert_eq!(armed.disarm(), 0);
}

/// CR 734.1: a rollback of the whole cast restores the store byte for byte.
#[test]
fn rolling_the_cast_back_restores_the_store() {
    let mut w = World::new(&[GEM], true);
    let d = w.priority();
    let gem = at(d.seat, 0);
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    let p = cast_through_the_window(&mut w, &d, gem);
    assert_eq!(p.kind, DecisionKind::Priority);
    assert!(w.in_graveyard(gem), "602.2b");
    let mut keeps = [];
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == *snap, "store differs after rollback");
}

fn red(n: u8, generic_n: u8) -> Pips {
    let mut p = generic(generic_n);
    p[3] = n;
    p
}

/// CR 601.2g, 106.1: no land, one untapped gem and a `{R}` spell: listed,
/// and the window's gem activation pays red (the gem's mana is the colour
/// its ability adds, here the fourth of five abilities).
fn a_coloured_cost_is_listed_and_pays(flex: bool) {
    let mut w = World::costing(&[GEM], flex, red(1, 0));
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let gem = at(seat, 0);
    if flex {
        assert!(w.find(&d, class::CAST).is_some(), "listed ({{R}}, 601.2g)");
        let cast = w.find(&d, class::CAST).unwrap();
        let win = decision(w.apply(&d, cast));
        assert_eq!(win.kind, DecisionKind::Choose, "the window");
        let i = w.index_of(&win, mana_code(gem, 3)).expect("the red mana");
        let p = decision(w.apply(&win, i));
        assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
        assert!(w.in_graveyard(gem), "602.2b");
        assert_eq!(w.stack_len(), 1, "the spell is on the stack");
    } else {
        // One ability adding white: red is not payable by it.
        assert!(w.find(&d, class::CAST).is_none(), "white pays no {{R}}");
    }
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_gem_as_five_abilities_pays_a_red_cost() {
    a_coloured_cost_is_listed_and_pays(true);
}

#[test]
fn a_gem_as_one_white_ability_does_not_pay_a_red_cost() {
    a_coloured_cost_is_listed_and_pays(false);
}

/// `{1}{R}` with one untapped Mountain and the gem: listed (red from the
/// Mountain, the generic pip from the gem).
#[test]
fn a_mountain_and_a_gem_pay_one_and_red() {
    let mut w = World::costing(&[MOUNTAIN, GEM], true, red(1, 1));
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert!(w.find(&d, class::CAST).is_some(), "listed");
    assert_eq!(armed.disarm(), 0);
}

/// `{R}{R}` with a Mountain and the gem: the gem is the second red.
#[test]
fn a_mountain_and_a_gem_pay_two_red() {
    let mut w = World::costing(&[MOUNTAIN, GEM], true, red(2, 0));
    let d = w.priority();
    assert!(w.find(&d, class::CAST).is_some(), "listed");
}

/// The shape the real pool compiles to: five sacrificing abilities, yet the
/// program's flexible-mana flag is false (it counts cost-free abilities).
/// The source is still read as one unit of any colour.
#[test]
fn five_sacrificing_abilities_with_the_flag_off_pay_red() {
    let mut w = World::costing(&[GEM], false, red(1, 0));
    w.book.five = true;
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let gem = at(d.seat, 0);
    let cast = w.find(&d, class::CAST).expect("listed ({R})");
    let win = decision(w.apply(&d, cast));
    let i = w.index_of(&win, mana_code(gem, 3)).expect("the red mana");
    let p = decision(w.apply(&win, i));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert!(w.in_graveyard(gem), "602.2b");
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_mountain_and_a_gem_with_the_flag_off_pay_one_and_red() {
    let mut w = World::costing(&[MOUNTAIN, GEM], false, red(1, 1));
    w.book.five = true;
    let d = w.priority();
    assert!(w.find(&d, class::CAST).is_some(), "listed");
}

/// The window lists a sacrificing ability only when the total stays payable
/// (601.2g): a `{R}` spell and a gem of five colours lists the red ability
/// and not the white one, so no answer can strand the cast.
#[test]
fn the_window_lists_only_the_gem_abilities_that_pay() {
    let mut w = World::costing(&[GEM], true, red(1, 0));
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let gem = at(d.seat, 0);
    let cast = w.find(&d, class::CAST).expect("listed");
    let win = decision(w.apply(&d, cast));
    assert_eq!(win.kind, DecisionKind::Choose, "the window");
    assert!(
        w.index_of(&win, mana_code(gem, 0)).is_none(),
        "white pays no {{R}}"
    );
    assert!(w.index_of(&win, mana_code(gem, 3)).is_some(), "red pays");
    assert_eq!(armed.disarm(), 0);
}

/// Automatic payment, no land and only the gem: the `{R}` spell is listed
/// and paid by the gem (red), with no window left open (601.2g, 602.2b).
#[test]
fn autopay_pays_a_red_cast_with_the_gem_alone() {
    let mut w = World::with_autopay(&[GEM], true, red(1, 0), true);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let gem = at(d.seat, 0);
    let cast = w.find(&d, class::CAST).expect("listed");
    let p = decision(w.apply(&d, cast));
    assert_eq!(
        (p.kind, p.seat),
        (DecisionKind::Priority, d.seat),
        "no window"
    );
    assert!(w.in_graveyard(gem), "602.2b");
    assert_eq!(w.stack_len(), 1, "the spell is on the stack");
    assert_eq!(w.pool_units(d.seat), 0);
    assert_eq!(armed.disarm(), 0);
}

/// The same with the flag off (five abilities, the real pool's shape).
#[test]
fn autopay_pays_with_the_gem_when_the_flag_is_off() {
    let mut w = World::with_autopay(&[GEM], false, red(1, 0), true);
    w.book.five = true;
    let d = w.priority();
    let gem = at(d.seat, 0);
    let cast = w.find(&d, class::CAST).expect("listed");
    let p = decision(w.apply(&d, cast));
    assert_eq!(p.kind, DecisionKind::Priority, "no window");
    assert!(w.in_graveyard(gem), "602.2b");
    assert_eq!(w.stack_len(), 1);
}

/// With an untapped Mountain the Mountain pays `{R}` and the gem stays.
#[test]
fn autopay_taps_the_mountain_and_keeps_the_gem() {
    let mut w = World::with_autopay(&[MOUNTAIN, GEM], true, red(1, 0), true);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let (mountain, gem) = (at(d.seat, 0), at(d.seat, 1));
    let cast = w.find(&d, class::CAST).expect("listed");
    let p = decision(w.apply(&d, cast));
    assert_eq!(p.kind, DecisionKind::Priority, "no window");
    assert!(w.tapped(mountain), "the Mountain paid");
    assert!(!w.in_graveyard(gem), "the gem stays");
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// `{1}{R}` with a Mountain and the gem under automatic payment: both pay.
#[test]
fn autopay_uses_the_gem_after_the_mountain_falls_short() {
    let mut w = World::with_autopay(&[MOUNTAIN, GEM], true, red(1, 1), true);
    let d = w.priority();
    let (mountain, gem) = (at(d.seat, 0), at(d.seat, 1));
    let cast = w.find(&d, class::CAST).expect("listed");
    let p = decision(w.apply(&d, cast));
    assert_eq!(p.kind, DecisionKind::Priority, "no window");
    assert!(w.tapped(mountain));
    assert!(w.in_graveyard(gem), "602.2b");
    assert_eq!(w.stack_len(), 1);
}

/// CR 118.3, 119.4, 601.2g: autopay uses free lands first, then fixed-life
/// mana abilities before sacrificing a permanent.
#[test]
fn autopay_uses_life_land_after_free_lands_and_before_sacrifice() {
    for (pips, want_life_tap, want_life) in [(red(1, 0), false, 20), (red(1, 1), true, 19)] {
        let mut w = World::with_autopay(&[MOUNTAIN, 11, GEM], true, pips, true);
        let d = w.priority();
        let (mtn, life_land, gem) = (at(d.seat, 0), at(d.seat, 1), at(d.seat, 2));
        let cast = w.find(&d, class::CAST).expect("listed");
        assert_eq!(decision(w.apply(&d, cast)).kind, DecisionKind::Priority);
        assert!(w.tapped(mtn) && w.tapped(life_land) == want_life_tap && !w.in_graveyard(gem));
        assert_eq!(
            (w.g.seats[usize::from(d.seat)].life, w.stack_len()),
            (want_life, 1)
        );
    }
}

#[path = "sac_mana/sacrificing_source.rs"]
mod sacrificing_source;
