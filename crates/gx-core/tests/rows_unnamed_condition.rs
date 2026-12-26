//! The packed rows of a payment beside a condition that reads a power (CR 611.3a, 613.4c, 602.5b):
//! what a step does to it is not named by the walk over the board, so such a step stays open.
//!
//! Invented cards: "As long as you control a creature with power 3 or greater, activated abilities of
//! artifacts you control can't be activated"; a creature 2/2 with "{T}: Put a +1/+1 counter on this
//! creature. Add {R}."; an artifact with "{T}: Add {G}."

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_compile::rule::{CANT_ACTIVATE, CANT_ATTACK};
use gx_core::control::activate::rows::{Built, build};
use gx_core::control::monitor::LIVE;
use gx_core::control::real::{Step, Went, trial};
use gx_core::control::{Ctx, Env, StoreRng, step};
use gx_core::payment::table::flag;
use gx_prog::filter::{Atom, Filter as Gate, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::mutant::trial::{Forgets, forget};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as CeOp, Part, Program, Rel, Static, layer, static_cond};

const BANNER: u16 = 1;
const EMBER: u16 = 2;
const RELIC: u16 = 3;
const LOCKED: u16 = 20;
static STATICS: [Static; 1] = [Static {
    routine: LOCKED,
    parts: 1,
    zones: 0,
}];

struct Book {
    grow: [Op; 3],
    add: [Op; 2],
    red: [u32; 1],
    green: [u32; 1],
    strong: Gate,
    /// What the banner's effect says of artifacts.
    rule: u16,
}

impl Book {
    fn new(rule: u16) -> Self {
        let (mut grow, mut add) = ([Op::ZERO; 3], [Op::ZERO; 2]);
        let last = "ADD_MANA ctx.controller, k0\nRET";
        let first = "ADD_COUNTERS ctx.self, #1, #1";
        assemble(&format!("{first}\n{last}"), &mut grow).unwrap();
        assemble(last, &mut add).unwrap();
        let one = |ty| [mana::word(mana::key(0, ty, mana::GENERIC), 1)];
        let mut strong = Gate::ANY;
        strong.atoms[0] = Atom {
            kind: atom::POWER,
            cmp: cmp::GE,
            value: 3,
            clauses: 0,
        };
        strong.atoms_n = 1;
        Self {
            grow,
            add,
            red: one(3),
            green: one(4),
            strong: strong.with_reads(),
            rule,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, power) = match card {
            BANNER => (ENCHANTMENT, 0),
            EMBER => (CREATURE, 2),
            _ => (ARTIFACT, 0),
        };
        Face {
            types,
            power,
            toughness: power,
            name: card.into(),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == BANNER { &STATICS } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == LOCKED && i == 0).then_some(Part {
            ext: 0,
            layer: layer::RULES,
            op: CeOp::Rule,
            arg: self.rule.into(),
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                types_any: ARTIFACT,
                ctl: Rel::You,
                ..Filter::default()
            },
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _: u8, _: u8) -> u8 {
        if card == BANNER {
            static_cond::CONTROLS_AT_LEAST
        } else {
            static_cond::NONE
        }
    }
    fn static_cond_arg(&self, card: u16, _: u8, _: u8) -> (u16, u8) {
        if card == BANNER {
            (CREATURE, 1)
        } else {
            (0, 0)
        }
    }
    fn static_cond_filter(&self, card: u16, _: u8, _: u8) -> Option<&Gate> {
        (card == BANNER).then_some(&self.strong)
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        None
    }
    fn spell_by_routine(&self, _: u16) -> Option<Spell<'_>> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let (ops, consts): (&[Op], &[u32]) = match (card, i) {
            (EMBER, 0) => (&self.grow, &self.red),
            (RELIC, 0) => (&self.add, &self.green),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                ops,
                consts,
                regs: 1,
                routine: 30 + card,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        routine.checked_sub(30).and_then(|c| self.ability(c, 0, 0))
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

type Cx<'a, 'e> = Ctx<'a, 'e, Undo, (), St, StoreRng>;

impl World {
    /// Seat 0 in its main phase with the three permanents, and the slots of the two sources.
    fn new(rule: u16) -> (Self, u16, u16) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(rule),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        w.g.turn_plan.cursor = step::id::MAIN1;
        w.g.turn_plan.turn_no = 1;
        w.g.header.seat_fields[0] = 4;
        w.g.seats.iter_mut().for_each(|s| s.life = 20);
        let [_, ember, relic] = [BANNER, EMBER, RELIC].map(|card| {
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let ev = Event::zone_move(b, 100 + u32::from(card), to, Cause::Create);
                cx.emit_with(&ev.with_b(card.into()), &[]).unwrap()
            });
            let s = &mut w.g.slots[usize::from(o.slot)];
            s.set_controller(0);
            s.status &= !status::SICK;
            o.slot
        });
        (w, ember, relic)
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Cx<'_, '_>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Cx::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        ))
    }
}

/// The flags of the row of the object in `slot`; `None` without a row.
fn row(cx: &mut Cx<'_, '_>, slot: u16) -> Option<u8> {
    let mut b = Built::NONE;
    build(cx, 0, true, &mut b).unwrap();
    let of = |o: u8| b.t.slots[usize::from(o)];
    let mut rows = b.t.rows().iter();
    rows.find(|r| of(r.obj) == slot).map(|r| r.flags)
}

fn open(flags: Option<u8>) -> Option<bool> {
    flags.map(|f| f & flag::OPEN != 0)
}

/// The creature's counter gives it power 3, so the artifact's ability can't be activated after that
/// step alone: no packed row holds that, and the step is open.
#[test]
fn a_step_that_a_power_condition_feels_is_open() {
    let (mut w, ember, relic) = World::new(CANT_ACTIVATE);
    // What the rules code does.
    let path = [Step {
        slot: ember,
        ability: 0,
        says: &[],
    }];
    let (before, after) = w.with(|cx| {
        let before = row(cx, relic);
        let after = trial(cx, 0, &path, |cx, went| {
            assert_eq!(went, Went::Done);
            row(cx, relic)
        });
        (before, after.unwrap())
    });
    assert_eq!((open(before), after), (Some(false), None));
    assert_eq!(open(w.with(|cx| row(cx, ember))), Some(true));
    // A builder that takes the condition for one that nothing changes says the wrong thing.
    if LIVE {
        forget(Some(Forgets::Unnamed));
        let wrong = open(w.with(|cx| row(cx, ember)));
        forget(None);
        assert_eq!(wrong, Some(false));
    }
}

/// Whether something can attack is nothing that a payment reads, so such a condition opens no step.
#[test]
fn a_power_condition_on_attacking_leaves_the_step_closed() {
    let (mut w, ember, relic) = World::new(CANT_ATTACK);
    let rows = w.with(|cx| [row(cx, ember), row(cx, relic)]);
    assert_eq!(rows.map(open), [Some(false); 2]);
}
