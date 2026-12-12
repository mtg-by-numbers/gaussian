//! Automatic payment follows the canonical payment planner (D-XPAR1;
//! CR 601.2g, 601.2h, 605.3a).
//!
//! Exercises `gx_core::control::cast::autopay::next` and automatic cast
//! payment over invented cards:
//! - "Spore Mage" (creature, `{T}: add {G}`)
//! - "Moss Flat" (land, `{T}: add {G}`)
//!
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::filter::Filter;
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL_RT: u16 = 7;
/// Invented creature "Spore Mage": `{T}: add {G}`.
const SPORE_MAGE: u16 = 2;
/// Invented land "Moss Flat": `{T}: add {G}`.
const MOSS_FLAT: u16 = 3;

/// Invented creature "Grove Chorus": `{T}: add {G}` for each creature of its
/// type you control (two, at the count the test fixes).
const GROVE_CHORUS: u16 = 4;
/// Invented land "Sour Flat": `{T}: add {C}`; `{T}, pay 1 life: add {G}`.
const SOUR_FLAT: u16 = 5;
/// Invented land "Tart Flat": Sour Flat's two abilities, the painful one first.
const TART_FLAT: u16 = 6;
/// Invented lands "Pale Flat" (`{T}: add {C}`; `{T}, pay 1 life: add {W}`), "Dusk Flat" (the same
/// with `{U}`) and "Tide Flat" (`{T}: add {U}`).
const PALE_FLAT: u16 = 8;
const DUSK_FLAT: u16 = 9;
const TIDE_FLAT: u16 = 10;
const WHITE: [u32; 1] = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
const BLUE: [u32; 1] = [mana::word(mana::key(0, 1, mana::GENERIC), 1)];

/// The green word with no units, and one unit in the amount byte.
const GREEN_BASE: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 0);
const KC: [u32; 2] = [GREEN_BASE, 1 << 16];

const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const KG: [u32; 1] = [GREEN];
const COLOURLESS: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const ONE_LIFE: &[Leg] = &[Leg {
    kind: leg::LIFE,
    n: 1,
    filter: Filter::ANY,
}];

const DECK: [u16; 20] = [1; 20];
/// `{G}`.
const COST_G: Pips = [0, 0, 0, 0, 1, 0, 0, 0];
/// `{1}`.
const COST_1: Pips = [0, 0, 0, 0, 0, 0, 0, 1];
/// `{2}`.
const COST_2: Pips = [0, 0, 0, 0, 0, 0, 0, 2];
/// `{1}{G}`.
const COST_1G: Pips = [0, 0, 0, 0, 1, 0, 0, 1];
/// `{4}{G}{G}{G}`.
const COST_4GGG: Pips = [0, 0, 0, 0, 3, 0, 0, 4];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    counted: [Op; 5],
    cost: Pips,
}

impl Book {
    fn new(cost: Pips) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut counted = [Op::ZERO; 5];
        // The amount is a register: the count (two, standing for "each
        // creature of its type") times one unit, plus the unit-less word.
        assemble(
            "LOAD r0, #2\nMUL r1, r0, k1\nADD r1, r1, k0\nADD_MANA ctx.controller, r1\nRET",
            &mut counted,
        )
        .unwrap();
        Self {
            spell,
            add,
            counted,
            cost,
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL_RT,
            ..Spell::EMPTY
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let routine = match (card, i) {
            (SPORE_MAGE, 0) => 20,
            (MOSS_FLAT, 0) => 22,
            (GROVE_CHORUS, 0) => 24,
            (SOUR_FLAT | TART_FLAT | PALE_FLAT | DUSK_FLAT, 0 | 1) => 16 + card * 2 + u16::from(i),
            (TIDE_FLAT, 0) => 16 + card * 2,
            _ => return None,
        };
        let painful = matches!(
            (card, i),
            (SOUR_FLAT | PALE_FLAT | DUSK_FLAT, 1) | (TART_FLAT, 0)
        );
        let (ops, consts): (&[Op], &[u32]) = if card == GROVE_CHORUS {
            (&self.counted, &KC)
        } else if card >= SOUR_FLAT && !painful && card != TIDE_FLAT {
            (&self.add, &COLOURLESS)
        } else if card == PALE_FLAT {
            (&self.add, &WHITE)
        } else if card == DUSK_FLAT || card == TIDE_FLAT {
            (&self.add, &BLUE)
        } else {
            (&self.add, &KG)
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts,
                regs: 2,
                routine,
                ..Spell::EMPTY
            },
            costs: if painful { ONE_LIFE } else { &[] },
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let card_types = match card {
            SPORE_MAGE | GROVE_CHORUS => types::CREATURE,
            MOSS_FLAT | SOUR_FLAT | TART_FLAT | PALE_FLAT | DUSK_FLAT | TIDE_FLAT => types::LAND,
            1 => types::INSTANT,
            _ => 0,
        };
        let (power, toughness) = if card_types & types::CREATURE != 0 {
            (1, 1)
        } else {
            (0, 0)
        };
        Face {
            types: card_types,
            power,
            toughness,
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
        (card == 1).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL_RT).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [
            SPORE_MAGE,
            MOSS_FLAT,
            GROVE_CHORUS,
            SOUR_FLAT,
            TART_FLAT,
            PALE_FLAT,
            DUSK_FLAT,
            TIDE_FLAT,
        ]
            .iter()
            .flat_map(|&c| [self.ability_of(c, 0), self.ability_of(c, 1)])
            .flatten()
            .find(|a| a.effect.routine == r)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game whose seats each control `cards`, in that order from
    /// slot `300 + 4 * seat`.
    fn new(cost: Pips, autopay: bool, cards: &[u16]) -> Self {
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
                    let at = 300 + 16 * s + k as u32;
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

    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }

    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }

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

fn src(seat: u8, k: u32) -> u32 {
    300 + 16 * u32::from(seat) + k
}

fn mana_code(slot: u32, i: u8) -> u32 {
    code(
        class::MANA,
        gx_core::control::activate::operand(slot as u16, i),
    )
}

/// Case (a) (CR 601.2g, 601.2h, 605.3a; D-XPAR1): Spore Mage (creature,
/// `{T}: add {G}`) at the lowest slot and Moss Flat (land, `{T}: add {G}`) at
/// a higher slot, cost `{G}`. The canonical rule chooses Moss Flat (0
/// creatures beats 1 creature regardless of slot order).
#[test]
fn land_beats_lower_slot_creature() {
    let mut w = World::new(COST_G, true, &[SPORE_MAGE, MOSS_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let pick = w.with(|cx| autopay::next(cx, seat, &COST_G));
    let cast = w.find(&d, class::CAST).unwrap();
    let p = decision(w.apply(&d, cast));
    let allocs = armed.disarm();
    assert_eq!(
        pick,
        Auto::Activate(src(seat, 1) as u16, 0),
        "Moss Flat (land) beats lower-slot Spore Mage (creature)"
    );
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(!w.tapped(src(seat, 0)), "Spore Mage stays untapped");
    assert!(w.tapped(src(seat, 1)), "Moss Flat is tapped");
    assert_eq!(w.pool_units(seat as usize), 0);
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    assert_eq!(allocs, 0);
}

/// Case (b) (CR 601.2g, 601.2h, 605.3a; D-XPAR1): cost `{1}{G}` with Spore
/// Mage at the lowest slot and two Moss Flats at higher slots. Both lands are
/// tapped one after the other; Spore Mage is never tapped.
#[test]
fn two_lands_pay_one_generic_and_green_without_tapping_creature() {
    let mut w = World::new(COST_1G, true, &[SPORE_MAGE, MOSS_FLAT, MOSS_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let first = w.with(|cx| autopay::next(cx, seat, &COST_1G));
    let cast = w.find(&d, class::CAST).unwrap();
    let p = decision(w.apply(&d, cast));
    let allocs = armed.disarm();
    assert_eq!(
        first,
        Auto::Activate(src(seat, 1) as u16, 0),
        "first Moss Flat chosen before second"
    );
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(!w.tapped(src(seat, 0)), "Spore Mage stays untapped");
    assert!(w.tapped(src(seat, 1)), "first Moss Flat is tapped");
    assert!(w.tapped(src(seat, 2)), "second Moss Flat is tapped");
    assert_eq!(w.pool_units(seat as usize), 0);
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    assert_eq!(allocs, 0);
}

/// Case (c) (CR 601.2g, 601.2h, 605.3a; D-XPAR1): Spore Mage is the only
/// source that can pay `{G}`. Key 1 prefers non-creatures, never forbids
/// creatures: Spore Mage is tapped and the spell is cast.
#[test]
fn creature_is_tapped_when_only_source_that_pays() {
    let mut w = World::new(COST_G, true, &[SPORE_MAGE]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let pick = w.with(|cx| autopay::next(cx, seat, &COST_G));
    let cast = w.find(&d, class::CAST).unwrap();
    let p = decision(w.apply(&d, cast));
    let allocs = armed.disarm();
    assert_eq!(
        pick,
        Auto::Activate(src(seat, 0) as u16, 0),
        "Spore Mage is tapped when it is the only paying source"
    );
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.tapped(src(seat, 0)), "Spore Mage is tapped");
    assert_eq!(w.pool_units(seat as usize), 0);
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    assert_eq!(allocs, 0);
}

/// Case (d) (CR 601.2g, 601.2h, 605.3a; D-XPAR1): stability across openings.
/// Cost `{1}{G}` with Spore Mage and two Moss Flats: the first `autopay::next`
/// names the first Moss Flat; after activating it so `{G}` is in the pool and
/// the first Moss Flat is tapped, the second `autopay::next` names the second
/// Moss Flat; after activating that, the third `autopay::next` returns `Pay`.
#[test]
fn repeated_next_is_stable_across_openings() {
    let mut w = World::new(COST_1G, false, &[SPORE_MAGE, MOSS_FLAT, MOSS_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let cast = w.find(&d, class::CAST).unwrap();

    // Open the mana window explicitly so each opening can be inspected in turn.
    let win1 = decision(w.apply(&d, cast));
    assert_eq!(win1.kind, DecisionKind::Choose);
    let step1 = w.with(|cx| autopay::next(cx, seat, &COST_1G));

    let act1 = w
        .index_of(&win1, mana_code(src(seat, 1), 0))
        .expect("first Moss Flat offered");
    let win2 = decision(w.apply(&win1, act1));
    assert_eq!(win2.kind, DecisionKind::Choose);
    let step2 = w.with(|cx| autopay::next(cx, seat, &COST_1G));

    let act2 = w
        .index_of(&win2, mana_code(src(seat, 2), 0))
        .expect("second Moss Flat offered");
    let win3 = decision(w.apply(&win2, act2));
    assert_eq!(win3.kind, DecisionKind::Choose);
    let step3 = w.with(|cx| autopay::next(cx, seat, &COST_1G));

    let allocs = armed.disarm();
    assert_eq!(
        step1,
        Auto::Activate(src(seat, 1) as u16, 0),
        "first opening chooses first Moss Flat"
    );
    assert_eq!(
        step2,
        Auto::Activate(src(seat, 2) as u16, 0),
        "second opening chooses second Moss Flat (stable subset minus first)"
    );
    assert_eq!(step3, Auto::Pay, "third opening pays from pool");
    assert!(!w.tapped(src(seat, 0)), "Spore Mage stays untapped");
    assert!(w.tapped(src(seat, 1)) && w.tapped(src(seat, 2)));
    assert_eq!(allocs, 0);
}

/// Case (e) (CR 106.4, 605.3b, 601.2g; D-XPAR1, #3008): a source whose amount
/// is counted from the board adds what it counts now. Six Moss Flats, Spore
/// Mage (one mana) and Grove Chorus (two mana) pay `{4}{G}{G}{G}`: the fewest
/// creature sources are one, and the fewest sources with one creature are the
/// Chorus and five lands (six sources) rather than Spore Mage and six lands
/// (seven), which is what sizing the Chorus as adding nothing chose.
#[test]
fn counted_source_is_sized_by_its_count() {
    let mut cards = [MOSS_FLAT; 8];
    cards[6] = SPORE_MAGE;
    cards[7] = GROVE_CHORUS;
    let mut w = World::new(COST_4GGG, true, &cards);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let cast = w.find(&d, class::CAST).unwrap();
    let p = decision(w.apply(&d, cast));
    let allocs = armed.disarm();
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.tapped(src(seat, 7)), "the counted creature is tapped");
    assert!(!w.tapped(src(seat, 6)), "Spore Mage stays untapped");
    let lands = (0..6).filter(|&k| w.tapped(src(seat, k))).count();
    assert_eq!(lands, 5, "five lands pay beside the Chorus");
    assert_eq!(w.pool_units(seat as usize), 0);
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    assert_eq!(allocs, 0);
}

/// A purely generic cost is never paid with life while the same lands pay it for nothing, whichever of a
/// land's abilities is printed first (CR 118.3, 601.2g, 605.3a).
#[test]
fn generic_cost_loses_no_life_to_a_painful_land() {
    let cases: [(Pips, &[u16]); 6] = [
        (COST_1, &[SOUR_FLAT]),
        (COST_1, &[TART_FLAT]),
        (COST_1, &[TART_FLAT, MOSS_FLAT]),
        (COST_2, &[SOUR_FLAT, TART_FLAT]),
        (COST_2, &[TART_FLAT, TART_FLAT]),
        (COST_2, &[TART_FLAT, MOSS_FLAT, SOUR_FLAT]),
    ];
    for (cost, lands) in cases {
        let mut w = World::new(cost, true, lands);
        let armed = gx_alloc::check::arm();
        let d = w.until_cast();
        let cast = w.find(&d, class::CAST).unwrap();
        let p = decision(w.apply(&d, cast));
        let allocs = armed.disarm();
        let seat = usize::from(d.seat);
        assert_eq!((p.kind, p.seat), (DecisionKind::Priority, d.seat));
        assert_eq!(w.g.history[seat][3], 1, "cast committed: {lands:?}");
        assert_eq!(w.g.seats[seat].life, 20, "no life paid: {lands:?}");
        assert_eq!(allocs, 0);
    }
}

/// What a land of the test makes: (free colour, painful colour); colours are W 0, U 1, G 4, and
/// `None` is `{C}`. Pale, Dusk and Sour Flat (and Tart, whose abilities are the other way round)
/// make `{C}` free and a colour for 1 life; Moss and Tide Flat make a colour free.
fn land_makes(land: u16) -> (Option<usize>, Option<usize>) {
    match land {
        MOSS_FLAT => (Some(4), None),
        TIDE_FLAT => (Some(1), None),
        PALE_FLAT => (None, Some(0)),
        DUSK_FLAT => (None, Some(1)),
        _ => (None, Some(4)),
    }
}

/// The least life a payment of `cost` loses from `lands`, by trying every choice of ability per
/// land; `None` when no choice pays.
fn least_life(lands: &[u16], cost: &Pips) -> Option<u32> {
    let mut best = None;
    for pick in 0..3u32.pow(lands.len() as u32) {
        let (mut have, mut life, mut p) = ([0u32; 8], 0, pick);
        for &land in lands {
            let (free, painful) = land_makes(land);
            match p % 3 {
                0 => {}
                1 => have[free.unwrap_or(7)] += 1,
                _ if painful.is_some() => {
                    have[painful.unwrap_or(7)] += 1;
                    life += 1;
                }
                _ => {}
            }
            p /= 3;
        }
        // Colourless mana is counted in slot 7, which only pays generic.
        let short: u32 = (0..7).map(|t| u32::from(cost[t]).saturating_sub(have[t])).sum();
        let spare: u32 = (0..7)
            .map(|t| have[t].saturating_sub(u32::from(cost[t])))
            .sum::<u32>()
            + have[7];
        if short == 0 && spare >= u32::from(cost[7]) && best.is_none_or(|b| life < b) {
            best = Some(life);
        }
    }
    best
}

/// Automatic payment loses no more life than the least, over every row of one to four lands of
/// five kinds and every cost of up to three pips that the row can pay: a painful source is not
/// taken for a colour a free source makes (CR 118.3, 119.4, 601.2g, 605.3a).
#[test]
fn autopay_loses_the_least_life() {
    let kinds = [SOUR_FLAT, MOSS_FLAT, PALE_FLAT, DUSK_FLAT, TIDE_FLAT];
    let costs: [Pips; 6] = [
        [1, 0, 0, 0, 0, 0, 0, 0],
        [2, 1, 0, 0, 0, 0, 0, 0],
        [2, 1, 0, 0, 0, 0, 0, 1],
        [1, 1, 0, 0, 1, 0, 0, 0],
        [0, 0, 0, 0, 2, 0, 0, 1],
        [0, 1, 0, 0, 1, 0, 0, 1],
    ];
    let mut bad = std::vec::Vec::new();
    for len in 1..=4u32 {
        for row in 0..kinds.len().pow(len) {
            let lands: std::vec::Vec<u16> = (0..len)
                .map(|k| kinds[row / kinds.len().pow(k) % kinds.len()])
                .collect();
            for cost in costs {
                let Some(least) = least_life(&lands, &cost) else {
                    continue;
                };
                let mut w = World::new(cost, true, &lands);
                let d = w.until_cast();
                let cast = w.find(&d, class::CAST).unwrap();
                let p = decision(w.apply(&d, cast));
                let seat = usize::from(d.seat);
                assert_eq!((p.kind, p.seat), (DecisionKind::Priority, d.seat));
                let lost = 20 - w.g.seats[seat].life;
                if lost as u32 != least {
                    bad.push(std::format!("{lands:?} {cost:?}: lost {lost}, least {least}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} payments lose too much: {bad:#?}", bad.len());
}
