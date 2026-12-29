//! A conditional mana ability yields the arm its predicate proves, not the
//! minimum of both (CR 605.3a, 601.2g, 106.1):
//!
//! - `a_true_condition_takes_the_double_branch`: an untapped land that adds
//!   `{G}`, an untapped 5/5 creature and an untapped 1/1 with "{T}: add {G}.
//!   If you control a creature with power 4 or greater, add {G}{G} instead"
//!   (lowered by `gx-compile`) is 1 + 2 = 3 green mana, so the 1/1 is worth 2.
//!   The per-key minimum of both arms said 2 (1 + 1) and hid the legal play.
//! - `a_false_condition_keeps_the_else_branch`: the same board with the 5/5
//!   replaced by a 1/1 is 1 + 1 = 2 green mana.
//! - `a_battlefield_condition_asks_the_battlefield_only` counts the objects the
//!   condition looks at: the permanents, not the cards of four libraries.
//! - `a_graveyard_condition_still_reads_the_graveyard`: a condition over another
//!   zone is answered from that zone.
//!
//! Every engine run is armed: zero allocations.

gx_alloc::install!();

use core::cell::Cell;

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_core::control::activate::potential;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::mana::Supply;
use gx_ir::ability::{Ability as IrAbility, Limits};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::SUBTYPE_CELLS;
use gx_prog::filter as pf;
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
const COND_M: u16 = 6;
const COND_D: u16 = 7;
const COND_Y: u16 = 8;
const COND_U: u16 = 9;

/// The one subtype's id: the first a fresh [`Subtypes`] hands out.
const DRUID: u16 = 1;

/// The activated ability routines' base, past the spells' own.
const ROUTINES: u16 = 1000;
const DECK: [u16; 20] = [FILLER; 20];

/// Green, as a mana type nibble (`gx_state::event::mana`).
const GREEN: u8 = 4;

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

/// "If the greatest power among creatures you control is 4 or greater"
/// (CR 208.1): the same board question as [`power_four_cond`], asked as a
/// `MAX` over the set, which `gx-compile` lowers as a loop.
fn greatest_power_cond() -> Cond {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    };
    Cond::Compare(
        Value::Expr(Box::new(Expr::Most(Prop::Power, set))),
        Cmp::Ge,
        Value::Fixed(4),
    )
}

/// "If there is a Druid in `zone`" (CR 205.3, 400.1): the test of a subtype
/// asks the program once for each object it looks at.
fn druid_cond(zone: Zone) -> Cond {
    let set = ObjSet::Zone {
        zone,
        players: None,
        filter: Filter::Subtype("Druid".into()),
    };
    Cond::Compare(Value::Count(Box::new(set)), Cmp::Ge, Value::Fixed(1))
}

/// `{T}: add {G}`, or with `cond` "{T}: add {G}. If `cond`, add {G}{G}
/// instead".
fn mana_card(cond: Option<Cond>) -> Row {
    let add = |n: u8| vec![Effect::AddMana(vec![(Mana::G, n)])];
    let effects = if let Some(cond) = cond {
        vec![Effect::If {
            cond,
            then: add(2),
            otherwise: add(1),
        }]
    } else {
        add(1)
    };
    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Land],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: None,
        pt: None,
        abilities: vec![IrAbility::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        }],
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
fn pool_of(r: &Row, i: usize) -> Vec<u32> {
    let a = &r.abilities[i];
    a.adds
        .iter()
        .map(|&(t, n)| unit::word(unit::key(0, t, unit::GENERIC), n))
        .chain(a.words.iter().copied())
        .collect()
}

/// The pool of `r`'s ability with one more atom on its filter: "not controlled by the defending
/// player" (CR 506.2), which a mana count has no answer for.
fn pool_with_defender(r: &Row) -> Vec<u32> {
    let mut pool = pool_of(r, 0);
    let at = r.abilities[0].adds.len();
    let mut f = pf::Filter::decode(&pool[at..]).expect("the filter ends the pool");
    f.atoms[usize::from(f.atoms_n)] = pf::Atom {
        kind: pf::atom::DEFENDING_PLAYER,
        cmp: pf::cmp::NE,
        value: 1,
        clauses: 0xff,
    };
    f.atoms_n += 1;
    let f = f.with_reads();
    pool.truncate(at);
    pool.resize(at + f.words(), 0);
    assert_eq!(f.encode(&mut pool[at..]), f.words());
    pool
}

struct Book {
    spell_ops: [Op; 2],
    source_g: Row,
    source_g_consts: Vec<u32>,
    cond_g: Row,
    cond_g_consts: Vec<u32>,
    cond_u_consts: Vec<u32>,
    cond_m: Row,
    cond_m_consts: Vec<u32>,
    cond_d: Row,
    cond_d_consts: Vec<u32>,
    cond_y: Row,
    cond_y_consts: Vec<u32>,
    huge: Row,
    tiny: Row,
    /// Objects whose subtypes were asked.
    asked: Cell<u32>,
}

impl Book {
    fn new() -> Self {
        let mut spell_ops = [Op::ZERO; 2];
        assemble("RET", &mut spell_ops).unwrap();
        let source_g = mana_card(None);
        let cond_g = mana_card(Some(power_four_cond()));
        let cond_m = mana_card(Some(greatest_power_cond()));
        let cond_d = mana_card(Some(druid_cond(Zone::Battlefield)));
        let cond_y = mana_card(Some(druid_cond(Zone::Graveyard)));
        Self {
            spell_ops,
            asked: Cell::new(0),
            cond_d_consts: pool_of(&cond_d, 0),
            cond_d,
            cond_y_consts: pool_of(&cond_y, 0),
            cond_y,
            source_g_consts: pool_of(&source_g, 0),
            source_g,
            cond_g_consts: pool_of(&cond_g, 0),
            cond_u_consts: pool_with_defender(&cond_g),
            cond_g,
            cond_m_consts: pool_of(&cond_m, 0),
            cond_m,
            huge: creature(5),
            tiny: creature(1),
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (row, consts) = match card {
            SOURCE_G => (&self.source_g, &self.source_g_consts),
            COND_G => (&self.cond_g, &self.cond_g_consts),
            COND_U => (&self.cond_g, &self.cond_u_consts),
            COND_M => (&self.cond_m, &self.cond_m_consts),
            COND_D => (&self.cond_d, &self.cond_d_consts),
            COND_Y => (&self.cond_y, &self.cond_y_consts),
            _ => return None,
        };
        let a = row.abilities.get(usize::from(i))?;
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
            COND_G | COND_U => face_of(&self.cond_g),
            COND_M => face_of(&self.cond_m),
            COND_D => face_of(&self.cond_d),
            COND_Y => face_of(&self.cond_y),
            HUGE => face_of(&self.huge),
            TINY => face_of(&self.tiny),
            _ => Face::default(),
        }
    }
    fn subtypes(&self, card: u16, _: u8) -> [u16; SUBTYPE_CELLS] {
        self.asked.set(self.asked.get() + 1);
        match card {
            HUGE | TINY => [DRUID, 0, 0, 0, 0, 0],
            _ => [0; SUBTYPE_CELLS],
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
            SOURCE_G | HUGE | TINY | COND_G | COND_M | COND_D | COND_Y | COND_U => Some(Spell {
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
            let slot = w.put(card, zone::battlefield(4));
            w.g.slots[slot].set_controller(seat);
            w.g.slots[slot].status &= !status::SICK;
        }
        w
    }

    /// A new `card` in zone `z`; its slot.
    fn put(&mut self, card: u16, z: u8) -> usize {
        let id = self.next_slot;
        self.next_slot += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, id, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        usize::from(o.slot)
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

/// The green mana `s` holds as fixed cells (CR 106.1).
fn green(s: &Supply) -> u32 {
    s.cells
        .iter()
        .filter(|&&c| unit::count(c) > 0 && unit::ty(unit::key_of(c)) == GREEN)
        .map(|&c| u32::from(unit::count(c)))
        .sum()
}

/// CR 605.3a, 106.1: the conditional source is worth two green mana when the
/// seat controls a creature with power 4 or greater, so the seat's potential is
/// 1 (land) + 2 (the 1/1), not the 2 of the per-key minimum of both arms.
#[test]
fn a_true_condition_takes_the_double_branch() {
    let mut w = World::new(1, &[SOURCE_G, HUGE, COND_G]);
    let sup = {
        let _guard = gx_alloc::check::arm();
        w.potential()
    };
    assert_eq!(sup.flex.len, 0, "no flexible unit: every source is fixed");
    assert_eq!(sup.multi.len, 0, "no multi-unit bucket");
    assert_eq!(
        green(&sup),
        3,
        "land 1 + the conditional source's proved 2 (CR 601.2g)"
    );
}

/// CR 605.3a, 106.1: with no creature of power 4 or greater the source takes
/// its `otherwise` arm, so the seat's potential is 1 + 1.
#[test]
fn a_false_condition_keeps_the_else_branch() {
    let mut w = World::new(1, &[SOURCE_G, TINY, COND_G]);
    let sup = {
        let _guard = gx_alloc::check::arm();
        w.potential()
    };
    assert_eq!(sup.flex.len, 0, "no flexible unit: every source is fixed");
    assert_eq!(sup.multi.len, 0, "no multi-unit bucket");
    assert_eq!(
        green(&sup),
        2,
        "land 1 + the conditional source's else arm of 1"
    );
}

/// CR 605.3a, 106.1: the same board question asked as the greatest power
/// among the seat's creatures (a loop in the lowered ops) is proved too, so a
/// true condition is worth 1 + 2, not the per-key minimum of 1 + 1.
#[test]
fn a_true_greatest_power_condition_takes_the_double_branch() {
    let mut w = World::new(1, &[SOURCE_G, HUGE, COND_M]);
    let sup = {
        let _guard = gx_alloc::check::arm();
        w.potential()
    };
    assert_eq!(sup.flex.len, 0, "no flexible unit: every source is fixed");
    assert_eq!(
        green(&sup),
        3,
        "land 1 + the conditional source's proved 2 (CR 601.2g)"
    );
}

/// CR 605.3a, 106.1: a false greatest-power condition takes the else arm.
#[test]
fn a_false_greatest_power_condition_keeps_the_else_branch() {
    let mut w = World::new(1, &[SOURCE_G, TINY, COND_M]);
    let sup = {
        let _guard = gx_alloc::check::arm();
        w.potential()
    };
    assert_eq!(sup.flex.len, 0, "no flexible unit: every source is fixed");
    assert_eq!(
        green(&sup),
        2,
        "land 1 + the conditional source's else arm of 1"
    );
}

/// CR 605.3a, 400.1: a condition over the battlefield looks at the permanents.
/// The 80 cards of the four libraries cannot pass it, and every listing asks it
/// again, so looking at them is paid at every decision.
#[test]
fn a_battlefield_condition_asks_the_battlefield_only() {
    let board = [SOURCE_G, HUGE, COND_D];
    let mut w = World::new(1, &board);
    assert_eq!(green(&w.potential()), 3, "the Druid is there: 1 + 2");
    // The views are fresh now: bump `POOL` (unread by views) to bypass the
    // cached `SeatSupply` so the condition walk runs again.
    gx_state::event::EmitDerived::regions(&mut *w.d).bump(gx_state::event::facet::POOL);
    w.book.asked.set(0);
    let sup = w.with(|cx| potential(cx, 1));
    assert_eq!(green(&sup), 3);
    assert_eq!(
        w.book.asked.get() as usize,
        board.len(),
        "one look at each permanent"
    );
}

/// CR 400.1: a condition over another zone is answered from that zone, with
/// the same object on the battlefield or not.
#[test]
fn a_graveyard_condition_still_reads_the_graveyard() {
    let mut w = World::new(1, &[SOURCE_G, HUGE, COND_Y]);
    assert_eq!(green(&w.potential()), 2, "no Druid in a graveyard: 1 + 1");
    w.put(HUGE, zone::graveyard(1));
    assert_eq!(green(&w.potential()), 3, "a Druid in a graveyard: 1 + 2");
}

/// CR 506.2, 601.2g: a condition about the defending player has no answer while mana is counted.
/// It is not taken as true: the source counts for the 1 it makes whatever the answer is.
#[test]
fn a_condition_about_the_defending_player_is_not_known() {
    let mut w = World::new(1, &[SOURCE_G, HUGE, COND_U]);
    assert_eq!(green(&w.potential()), 2, "land 1 + the 1 of either arm");
}
