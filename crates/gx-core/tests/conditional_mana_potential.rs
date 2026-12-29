//! Branched conditional mana abilities report their guaranteed minimum yield
//! in `gx-core::control::activate::potential` (CR 605.3a, 601.2g, 106.1):
//!
//! - A 5-colour conditional mana creature compiled via `gx-compile` (`if you
//!   control a creature with power 4 or greater, add two mana of any one
//!   color; otherwise, add one mana of any color`) has 5 branched abilities.
//!   Each guarantees 1 mana of its colour, so `potential` tracks it as one
//!   flexible `{W,U,B,R,G}` unit rather than summing both branches (`3 W`) and
//!   dropping the other colours.
//! - Without a 4-power creature: `{W}{W}{W}` and `{W}{W}` are not castable;
//!   `{W}` and `{G}` are castable.
//! - With a 4/4 creature on the battlefield: activating the green ability at
//!   priority puts `{G}{G}` in the pool, making `{G}{G}` castable and payable.
//! - A single-branch conditional mana ability (`if cond { add W }`, empty
//!   otherwise) guarantees 0 mana so `{W}` is not falsely listed as castable.
//!
//! Every engine run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_core::control::activate::potential;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::{self, Action};
use gx_core::mana::{self, Supply};
use gx_ir::ability::{Ability as IrAbility, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing};
use gx_state::event::{Event, mana as unit};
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

/// Invented stand-in card ids.
const FILLER: u16 = 1;
const SPELL_WWW: u16 = 2;
const SPELL_WW: u16 = 3;
const SPELL_W: u16 = 4;
const SPELL_G: u16 = 5;
const SPELL_GG: u16 = 6;
const COND_FIVE: u16 = 10;
const BIG_BEAST: u16 = 11;
const ONE_BRANCH: u16 = 12;
const DISJOINT: u16 = 13;
const PREFIX_PLUS_IF: u16 = 14;
const NESTED_IF: u16 = 15;
const EARLY_RET: u16 = 16;
const SAC_BRANCH: u16 = 17;

const ROUTINES: u16 = 1000;
const DECK: [u16; 20] = [FILLER; 20];

fn pips(c: [u8; 6]) -> Pips {
    let mut p = [0u8; 8];
    p[..6].copy_from_slice(&c);
    p
}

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

fn compile_cond_five() -> Row {
    let wubrg = vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: power_four_cond(),
            then: vec![Effect::AddManaChoice {
                colours: wubrg.clone(),
                amount: 2,
                identity: false,
            }],
            otherwise: vec![Effect::AddManaChoice {
                colours: wubrg,
                amount: 1,
                identity: false,
            }],
        }],
        ..Default::default()
    };
    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Druid".into()],
        cost: None,
        pt: Some((2, 2)),
        abilities: vec![IrAbility::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body,
        }],
        paragraphs: Vec::new(),
    };
    layout::compile(&card, &Subtypes::default())
        .expect("5-colour conditional mana creature compiles")
}

fn compile_one_branch() -> Row {
    compile_single_ability(
        vec![Effect::If {
            cond: power_four_cond(),
            then: vec![Effect::AddMana(vec![(Mana::W, 1)])],
            otherwise: Vec::new(),
        }],
        false,
    )
}

fn compile_single_ability(effects: Vec<Effect>, sacrifice_self: bool) -> Row {
    let mut parts = vec![CostPart::Tap];
    if sacrifice_self {
        parts.push(CostPart::Sacrifice {
            set: ObjSet::One(ObjRef::Source),
            count: 1,
        });
    }
    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Artifact],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: None,
        pt: None,
        abilities: vec![IrAbility::Activated {
            cost: Cost { parts },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        }],
        paragraphs: Vec::new(),
    };
    layout::compile(&card, &Subtypes::default()).expect("single-ability artifact compiles")
}

fn compile_big_beast() -> Row {
    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Beast".into()],
        cost: None,
        pt: Some((4, 4)),
        abilities: Vec::new(),
        paragraphs: Vec::new(),
    };
    layout::compile(&card, &Subtypes::default()).expect("4/4 beast compiles")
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

fn pool_of(adds: &[(u8, u8)], words: &[u32]) -> Vec<u32> {
    adds.iter()
        .map(|&(t, n)| unit::word(unit::key(0, t, unit::GENERIC), n))
        .chain(words.iter().copied())
        .collect()
}

struct Book {
    spell_ops: [Op; 2],
    cond_five: Row,
    cond_five_consts: Vec<Vec<u32>>,
    one_branch: Row,
    one_branch_consts: Vec<Vec<u32>>,
    disjoint: Row,
    disjoint_consts: Vec<Vec<u32>>,
    prefix_plus_if: Row,
    prefix_plus_if_consts: Vec<Vec<u32>>,
    nested_if: Row,
    nested_if_consts: Vec<Vec<u32>>,
    early_ret_ops: [Op; 5],
    early_ret_consts: [u32; 1],
    sac_branch: Row,
    sac_branch_consts: Vec<Vec<u32>>,
    big_beast: Row,
    flex: bool,
}

impl Book {
    fn new(flex: bool) -> Self {
        let mut spell_ops = [Op::ZERO; 2];
        assemble("RET", &mut spell_ops).unwrap();
        let row_consts = |r: &Row| -> Vec<Vec<u32>> {
            r.abilities
                .iter()
                .map(|a| pool_of(&a.adds, &a.words))
                .collect()
        };
        let cond_five = compile_cond_five();
        assert_eq!(cond_five.abilities.len(), 5);
        let cond_five_consts = row_consts(&cond_five);
        let one_branch = compile_one_branch();
        let one_branch_consts = row_consts(&one_branch);
        let disjoint = compile_single_ability(
            vec![Effect::If {
                cond: power_four_cond(),
                then: vec![Effect::AddMana(vec![(Mana::W, 1)])],
                otherwise: vec![Effect::AddMana(vec![(Mana::G, 1)])],
            }],
            false,
        );
        let disjoint_consts = row_consts(&disjoint);
        let prefix_plus_if = compile_single_ability(
            vec![
                Effect::AddMana(vec![(Mana::W, 1)]),
                Effect::If {
                    cond: power_four_cond(),
                    then: vec![Effect::AddMana(vec![(Mana::W, 1)])],
                    otherwise: Vec::new(),
                },
            ],
            false,
        );
        let prefix_plus_if_consts = row_consts(&prefix_plus_if);
        let nested_if = compile_single_ability(
            vec![Effect::If {
                cond: power_four_cond(),
                then: vec![Effect::If {
                    cond: power_four_cond(),
                    then: vec![Effect::AddMana(vec![(Mana::W, 1)])],
                    otherwise: vec![Effect::AddMana(vec![(Mana::W, 1)])],
                }],
                otherwise: vec![Effect::AddMana(vec![(Mana::W, 1)])],
            }],
            false,
        );
        let nested_if_consts = row_consts(&nested_if);
        let mut early_ret_ops = [Op::ZERO; 5];
        assemble(
            "LOAD r0, #0\nJUMP_IF r0, #3\nRET\nADD_MANA ctx.controller, k0\nRET",
            &mut early_ret_ops,
        )
        .unwrap();
        let early_ret_consts = [unit::word(unit::key(0, 0, unit::GENERIC), 1)];
        let sac_branch = compile_single_ability(
            vec![Effect::If {
                cond: power_four_cond(),
                then: vec![Effect::AddMana(vec![(Mana::W, 2)])],
                otherwise: vec![Effect::AddMana(vec![(Mana::W, 1)])],
            }],
            true,
        );
        let sac_branch_consts = row_consts(&sac_branch);
        let big_beast = compile_big_beast();
        Self {
            spell_ops,
            cond_five,
            cond_five_consts,
            one_branch,
            one_branch_consts,
            disjoint,
            disjoint_consts,
            prefix_plus_if,
            prefix_plus_if_consts,
            nested_if,
            nested_if_consts,
            early_ret_ops,
            early_ret_consts,
            sac_branch,
            sac_branch_consts,
            big_beast,
            flex,
        }
    }

    fn spell_cost(card: u16) -> Option<Pips> {
        Some(match card {
            SPELL_WWW => pips([3, 0, 0, 0, 0, 0]),
            SPELL_WW => pips([2, 0, 0, 0, 0, 0]),
            SPELL_W => pips([1, 0, 0, 0, 0, 0]),
            SPELL_G => pips([0, 0, 0, 0, 1, 0]),
            SPELL_GG => pips([0, 0, 0, 0, 2, 0]),
            _ => return None,
        })
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        if card == EARLY_RET && i == 0 {
            return Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: true,
                mana: gx_prog::spell::mana_bit(false, true, false, false),
                effect: Spell {
                    ops: &self.early_ret_ops,
                    consts: &self.early_ret_consts,
                    regs: 1,
                    routine: ROUTINES + card * 8,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            });
        }
        let (row, consts) = match card {
            COND_FIVE => (&self.cond_five, &self.cond_five_consts),
            ONE_BRANCH => (&self.one_branch, &self.one_branch_consts),
            DISJOINT => (&self.disjoint, &self.disjoint_consts),
            PREFIX_PLUS_IF => (&self.prefix_plus_if, &self.prefix_plus_if_consts),
            NESTED_IF => (&self.nested_if, &self.nested_if_consts),
            SAC_BRANCH => (&self.sac_branch, &self.sac_branch_consts),
            _ => return None,
        };
        let a = row.abilities.get(usize::from(i))?;
        let c = consts.get(usize::from(i))?;
        Some(Ability {
            any_player: false,
            cost: a.cost,
            tap: a.tap,
            mana: a.mana,
            effect: Spell {
                ops: &a.ops,
                consts: c,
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
            COND_FIVE => face_of(&self.cond_five),
            ONE_BRANCH => face_of(&self.one_branch),
            DISJOINT => face_of(&self.disjoint),
            PREFIX_PLUS_IF => face_of(&self.prefix_plus_if),
            NESTED_IF => face_of(&self.nested_if),
            SAC_BRANCH => face_of(&self.sac_branch),
            BIG_BEAST => face_of(&self.big_beast),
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
        let cost = Self::spell_cost(card)?;
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.spell_ops,
            regs: 1,
            routine: card,
            ..Spell::EMPTY
        })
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
            flex_mana: self.flex,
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
}

impl World {
    fn new(flex: bool, bf_cards: &[u16], hand_cards: &[u16]) -> (Self, Vec<u16>, Vec<u16>) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(flex),
            next_slot: 300,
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
        let mut bf_slots = Vec::new();
        for &card in bf_cards {
            let id = w.next_slot;
            w.next_slot += 1;
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(0);
            w.g.slots[o.slot as usize].status &= !status::SICK;
            bf_slots.push(o.slot);
        }
        let mut hand_slots = Vec::new();
        for &card in hand_cards {
            let id = w.next_slot;
            w.next_slot += 1;
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::hand(0), Pos::Bottom);
                let ev = Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            hand_slots.push(o.slot);
        }
        (w, bf_slots, hand_slots)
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

    fn until_priority(&mut self, seat: u8) -> Decision {
        let mut o = self.step();
        for _ in 0..64 {
            let d = match o {
                Outcome::Decision(d) => d,
                other => panic!("unexpected outcome: {other:?}"),
            };
            if d.kind == DecisionKind::Priority && d.seat == seat {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("did not reach priority for seat {seat}");
    }

    fn actions(&mut self, d: &Decision) -> Vec<(u16, Action)> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                let code = self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                });
                (i, operand::decode(code))
            })
            .collect()
    }

    fn potential(&mut self, seat: u8) -> (Supply, u32) {
        self.with(|cx| {
            let s = potential(cx, seat);
            (s, cx.env.mana_approx)
        })
    }
}

#[test]
fn five_colour_conditional_creature_reports_one_flex_unit_and_castability() {
    let (mut w, _bf, hand) =
        World::new(true, &[COND_FIVE], &[SPELL_WWW, SPELL_WW, SPELL_W, SPELL_G]);
    let (s_www, s_ww, s_w, s_g) = (hand[0], hand[1], hand[2], hand[3]);
    let dec = w.until_priority(0);

    let (sup, approx) = {
        let _guard = gx_alloc::check::arm();
        w.potential(0)
    };

    assert_eq!(
        approx, 0,
        "5-colour conditional source should be exact flex"
    );
    assert_eq!(sup.cells, [0; unit::CELLS], "no fixed cells");
    assert_eq!(sup.flex.len, 1, "one flexible unit");
    assert_eq!(
        sup.flex.masks[0], 0b0001_1111,
        "flexible unit covers W, U, B, R, G"
    );

    let castable: Vec<u16> = w
        .actions(&dec)
        .into_iter()
        .filter_map(|(_, a)| match a {
            Action::Cast { slot, .. } => Some(slot),
            _ => None,
        })
        .collect();
    assert!(
        !castable.contains(&s_www),
        "{{W}}{{W}}{{W}} must not be castable"
    );
    assert!(
        !castable.contains(&s_ww),
        "{{W}}{{W}} must not be castable without 4-power"
    );
    assert!(castable.contains(&s_w), "{{W}} must be castable");
    assert!(castable.contains(&s_g), "{{G}} must be castable");
}

#[test]
fn activating_conditional_creature_with_four_power_adds_two_mana_and_casts_gg() {
    let (mut w, bf, hand) = World::new(true, &[COND_FIVE, BIG_BEAST], &[SPELL_GG]);
    let druid = bf[0];
    let s_gg = hand[0];
    let dec = w.until_priority(0);

    let actions = w.actions(&dec);
    let castable_before = actions
        .iter()
        .any(|(_, a)| matches!(a, Action::Cast { slot, .. } if *slot == s_gg));
    // CR 605.3a, 601.2g, 106.1: with the 4/4 out every ability's proved arm is
    // two mana of its colour, so the source pays {G}{G} before it is tapped.
    assert!(
        castable_before,
        "{{G}}{{G}} is listed before activating the conditional mana"
    );

    // Activate ability 4 (green) at priority: with the 4/4 Beast, it puts {G}{G} in the pool.
    let green_idx = actions
        .iter()
        .find_map(|&(i, a)| match a {
            Action::Mana { slot, ability } if slot == druid && ability == 4 => Some(i),
            _ => None,
        })
        .expect("green mana ability offered at priority");

    let dec_after = {
        let _guard = gx_alloc::check::arm();
        match w.apply(&dec, green_idx) {
            Outcome::Decision(d) => d,
            other => panic!("unexpected outcome after mana ability: {other:?}"),
        }
    };

    let pool = mana::pool(&mut *w.g, 0);
    let green_units: u32 = pool
        .iter()
        .filter(|&&c| unit::count(c) > 0 && unit::ty(unit::key_of(c)) == 4)
        .map(|&c| u32::from(unit::count(c)))
        .sum();
    assert_eq!(
        green_units, 2,
        "activating with a 4/4 creature yields {{G}}{{G}}"
    );

    // Now {G}{G} IS castable from the pool, and paying completes cleanly.
    let cast_gg = w
        .actions(&dec_after)
        .into_iter()
        .find_map(|(i, a)| match a {
            Action::Cast { slot, .. } if slot == s_gg => Some(i),
            _ => None,
        })
        .expect("{{G}}{{G}} is castable once {{G}}{{G}} is in the pool");

    let after_cast = {
        let _guard = gx_alloc::check::arm();
        match w.apply(&dec_after, cast_gg) {
            Outcome::Decision(d) => d,
            other => panic!("unexpected outcome casting {{G}}{{G}}: {other:?}"),
        }
    };
    assert_eq!(after_cast.kind, DecisionKind::Priority);
    let pool_after = mana::pool(&mut *w.g, 0);
    assert_eq!(
        pool_after,
        [0; unit::CELLS],
        "casting {{G}}{{G}} spent the {{G}}{{G}} pool"
    );
}

#[test]
fn single_branch_if_without_else_guarantees_zero_mana() {
    let (mut w, _bf, hand) = World::new(false, &[ONE_BRANCH], &[SPELL_W]);
    let s_w = hand[0];
    let dec = w.until_priority(0);

    let (sup, _) = {
        let _guard = gx_alloc::check::arm();
        w.potential(0)
    };

    assert_eq!(sup.units(), 0, "if without else guarantees zero mana");
    let castable = w
        .actions(&dec)
        .into_iter()
        .any(|(_, a)| matches!(a, Action::Cast { slot, .. } if slot == s_w));
    assert!(
        !castable,
        "{{W}} must not be castable from an if-without-else mana ability"
    );
}

#[test]
fn branch_edge_cases_never_over_approximate_and_preserve_prefix_yield() {
    // Disjoint colours in if/else (W vs G) with no 4-power creature: the
    // predicate is proved false, so only the `otherwise` arm's G is guaranteed
    // (CR 605.3a).
    let (mut w, _, _) = World::new(false, &[DISJOINT], &[]);
    let _ = w.until_priority(0);
    let sup = w.potential(0).0;
    assert_eq!(sup.units(), 1, "the else arm's G is guaranteed");
    assert_eq!(
        sup.cells
            .iter()
            .filter(|&&c| unit::count(c) > 0 && unit::ty(unit::key_of(c)) == 4)
            .map(|&c| u32::from(unit::count(c)))
            .sum::<u32>(),
        1,
        "the guaranteed unit is green, the arm the predicate takes"
    );

    // Unconditional prefix W + optional bonus W: exactly 1 W guaranteed.
    let (mut w, _, hand) = World::new(false, &[PREFIX_PLUS_IF], &[SPELL_W, SPELL_WW]);
    let (s_w, s_ww) = (hand[0], hand[1]);
    let dec = w.until_priority(0);
    let sup = w.potential(0).0;
    assert_eq!(sup.units(), 1, "prefix W plus optional W guarantees 1 W");
    let castable: Vec<u16> = w
        .actions(&dec)
        .into_iter()
        .filter_map(|(_, a)| match a {
            Action::Cast { slot, .. } => Some(slot),
            _ => None,
        })
        .collect();
    assert!(castable.contains(&s_w), "{{W}} castable from prefix");
    assert!(!castable.contains(&s_ww), "{{W}}{{W}} not castable");

    // A nested branch and an early RET before the suffix are refused outright
    // (the analysis reads one forward `if / else` with no other control flow).
    let (mut w, _, _) = World::new(false, &[NESTED_IF, EARLY_RET], &[]);
    let _ = w.until_priority(0);
    assert_eq!(
        w.potential(0).0.units(),
        0,
        "nested branch and early-RET yield 0"
    );

    // Sacrifice-self branched mana source: guarantees 1 W (not 3 W).
    let (mut w, _, hand) = World::new(false, &[SAC_BRANCH], &[SPELL_W, SPELL_WW]);
    let (s_w, s_ww) = (hand[0], hand[1]);
    let dec = w.until_priority(0);
    assert_eq!(w.potential(0).0.units(), 1, "sac-branch guarantees 1 W");
    let castable: Vec<u16> = w
        .actions(&dec)
        .into_iter()
        .filter_map(|(_, a)| match a {
            Action::Cast { slot, .. } => Some(slot),
            _ => None,
        })
        .collect();
    assert!(castable.contains(&s_w));
    assert!(!castable.contains(&s_ww));
}
