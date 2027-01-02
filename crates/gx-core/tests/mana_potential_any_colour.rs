//! A source with several cost-free any-colour mana abilities counts the arm
//! its predicate proves (CR 605.3a, 601.2g, 106.1): "{T}: add one mana of any
//! color. If you control a creature with power 4 or greater, add two mana of
//! any one color instead" is five abilities (one per colour), each an `If`.
//!
//! - `a_true_condition_values_an_any_colour_source_at_two`: an any-colour
//!   source, a 5/5 and that conditional source are 1 + 2 = 3 mana. The
//!   per-key minimum of both arms said 1 + 1.
//! - `a_false_condition_keeps_one_unit`: with a 1/1 instead it is 1 + 1 = 2.
//!
//! - `proved_yield_reads_the_proved_arm_at_its_amount`: the read the engine
//!   takes of one ability, as `proved_yield` offers it: two with the creature,
//!   one without it, and one for the plain any-colour ability.
//!
//! Every engine run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_core::control::activate::{potential, proved_yield};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::mana::Supply;
use gx_ir::ability::{Ability as IrAbility, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::Event;
use gx_state::event::mana as unit;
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

/// Invented stand-in cards.
const FILLER: u16 = 1;
const SOURCE_G: u16 = 2;
const HUGE: u16 = 3;
const TINY: u16 = 4;
const COND_G: u16 = 5;

/// The activated ability routines' base, past the spells' own.
const ROUTINES: u16 = 1000;
const DECK: [u16; 20] = [FILLER; 20];

/// "If you control a creature with power 4 or greater" (CR 208.1).
fn power_four_cond() -> Cond {
    let big = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4)),
        ]),
    };
    Cond::Compare(Value::Count(Box::new(big)), Cmp::Ge, Value::Fixed(1))
}

const COLOURS: [Mana; 5] = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];

/// "{T}: add one mana of any color", or with `cond` "If `cond`, add two mana
/// of any one color instead": one ability per colour.
fn mana_card(cond: Option<Cond>) -> Row {
    let add = |c: Mana, n: u8| vec![Effect::AddMana(vec![(c, n)])];
    let abilities = COLOURS
        .iter()
        .map(|&c| {
            let effects = if let Some(cond) = cond.clone() {
                vec![Effect::If {
                    cond,
                    then: add(c, 2),
                    otherwise: add(c, 1),
                }]
            } else {
                add(c, 1)
            };
            IrAbility::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: Body {
                    targets: Vec::new(),
                    effects,
                    ..Default::default()
                },
            }
        })
        .collect();
    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: None,
        pt: Some((1, 1)),
        abilities,
        paragraphs: Vec::new(),
    };
    layout::compile(&card, &Subtypes::default()).expect("mana source compiles")
}

fn creature(power: i16) -> Row {
    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Druid".into()],
        cost: None,
        pt: Some((power, power)),
        abilities: Vec::new(),
        paragraphs: Vec::new(),
    };
    layout::compile(&card, &Subtypes::default()).expect("creature compiles")
}

fn face_of(r: &Row) -> Face {
    Face {
        types: r.types,
        supertypes: r.supertypes,
        colours: r.colours,
        keywords: r.keywords,
        power: r.power,
        toughness: r.toughness,
        mana_value: r.mana_value,
        no_cost: r.no_cost,
        ..Face::default()
    }
}

/// The constant pool of an ability row: its `ADD_MANA` words, then the
/// encoded filters its ops name.
fn pools(r: &Row) -> Vec<Vec<u32>> {
    (0..r.abilities.len()).map(|i| pool_of(r, i)).collect()
}

fn pool_of(r: &Row, i: usize) -> Vec<u32> {
    let a = &r.abilities[i];
    a.adds
        .iter()
        .map(|&(t, n)| unit::word(unit::key(0, t, unit::GENERIC), n))
        .chain(a.words.iter().copied())
        .collect()
}

struct Book {
    spell_ops: [Op; 2],
    source_g: Row,
    source_g_consts: Vec<Vec<u32>>,
    cond_g: Row,
    cond_g_consts: Vec<Vec<u32>>,
    huge: Row,
    tiny: Row,
}

impl Book {
    fn new() -> Self {
        let mut spell_ops = [Op::ZERO; 2];
        assemble("RET", &mut spell_ops).unwrap();
        let source_g = mana_card(None);
        let cond_g = mana_card(Some(power_four_cond()));
        Self {
            spell_ops,
            source_g_consts: pools(&source_g),
            source_g,
            cond_g_consts: pools(&cond_g),
            cond_g,
            huge: creature(5),
            tiny: creature(1),
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (row, consts) = match card {
            SOURCE_G => (&self.source_g, &self.source_g_consts),
            COND_G => (&self.cond_g, &self.cond_g_consts),
            _ => return None,
        };
        let a = row.abilities.get(usize::from(i))?;
        let consts = consts.get(usize::from(i))?;
        Some(Ability {
            any_player: false,
            cost: a.cost,
            tap: a.tap,
            mana: a.mana,
            effect: Spell {
                ops: &a.ops,
                consts,
                targets: &a.targets,
                regs: a.regs,
                timing: if a.sorcery {
                    Timing::Sorcery
                } else {
                    Timing::Instant
                },
                routine: ROUTINES + card * 8 + u16::from(i),
                ..Spell::EMPTY
            },
            costs: &a.legs,
            identity: a.identity,
            zone: a.zone,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            SOURCE_G => face_of(&self.source_g),
            COND_G => face_of(&self.cond_g),
            HUGE => face_of(&self.huge),
            TINY => face_of(&self.tiny),
            _ => Face::default(),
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
            SOURCE_G | HUGE | TINY | COND_G => Some(Spell {
                timing: Timing::Instant,
                ops: &self.spell_ops,
                regs: 1,
                routine: card,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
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
            flex_mana: true,
            ..Features::NONE
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
    seat: u8,
}

impl World {
    /// A game whose battlefield holds `cards` for `seat`, all untapped and off
    /// summoning sickness so their `{T}` abilities are ready (CR 601.2g).
    fn new(seat: u8, cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next_slot: 300,
            seat,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for &card in cards {
            let id = w.next_slot;
            w.next_slot += 1;
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(seat);
            w.g.slots[o.slot as usize].status &= !status::SICK;
        }
        w
    }

    fn with<T>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> T) -> T {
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

    /// Runs to `seat`'s priority so every object is live and the views are
    /// current, then reads its potential supply.
    fn potential(&mut self) -> Supply {
        let mut o = self.step();
        for _ in 0..64 {
            let d = match o {
                Outcome::Decision(d) => d,
                other => panic!("unexpected outcome: {other:?}"),
            };
            if d.kind == DecisionKind::Priority && d.seat == self.seat {
                break;
            }
            o = self.apply(&d, 0);
        }
        let seat = self.seat;
        self.with(|cx| potential(cx, seat))
    }
}

/// Units the supply holds in all (CR 106.1).
fn units(s: &Supply) -> u32 {
    s.units()
}

/// CR 605.3a, 601.2g, 106.1: with a creature of power 4 or greater the
/// conditional any-colour source is worth two mana, so the seat's potential
/// is 1 + 2.
#[test]
fn a_true_condition_values_an_any_colour_source_at_two() {
    let mut w = World::new(1, &[SOURCE_G, HUGE, COND_G]);
    let sup = {
        let _guard = gx_alloc::check::arm();
        w.potential()
    };
    assert_eq!(
        units(&sup),
        3,
        "any-colour source 1 + the conditional source's proved 2 (CR 601.2g)"
    );
}

/// CR 605.3a: without such a creature the else arm of one unit holds.
#[test]
fn a_false_condition_keeps_one_unit() {
    let mut w = World::new(1, &[SOURCE_G, TINY, COND_G]);
    let sup = {
        let _guard = gx_alloc::check::arm();
        w.potential()
    };
    assert_eq!(units(&sup), 2, "1 + the else arm of 1");
}

/// The green ability's `(key, amount)` at `slot` after the game is live.
fn green_yield(w: &mut World, slot: u16) -> Option<(u16, u8)> {
    w.potential();
    let seat = w.seat;
    w.with(|cx| {
        let book = Book::new();
        let ab = book.ability_of(w_card(slot), 4)?;
        proved_yield(cx, seat, slot, &ab)
    })
}

/// The card the test board put in `slot` (300, 301, 302 in order).
fn w_card(slot: u16) -> u16 {
    [SOURCE_G, HUGE, COND_G][usize::from(slot - 300)]
}

/// CR 605.3a, 601.2g: the proved arm is read at its amount, two units with a
/// power-4 creature, one without; a constant one-unit ability is one.
#[test]
fn proved_yield_reads_the_proved_arm_at_its_amount() {
    let green = unit::key(0, 4, unit::GENERIC);
    let mut w = World::new(1, &[SOURCE_G, HUGE, COND_G]);
    assert_eq!(green_yield(&mut w, 302), Some((green, 2)), "proved arm");
    assert_eq!(green_yield(&mut w, 300), Some((green, 1)), "constant");
    let mut w = World::new(1, &[SOURCE_G, TINY, COND_G]);
    assert_eq!(green_yield(&mut w, 302), Some((green, 1)), "else arm");
}
