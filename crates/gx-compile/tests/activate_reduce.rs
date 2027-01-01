//! Compiling "this ability costs {1} less to activate for each other artifact
//! you control" (CR 601.2f, 118.7): the `gx_ir::cost::CostPart::ManaChange`
//! part becomes one `gx_prog::spell::leg::MANA_CHANGE` leg that says where in
//! the ability's own routine its number is counted, and the ability's mana part
//! stays whole (the engine changes it). A power-up ability's reduction by its
//! source's mana cost (CR 702.193a) is a leg of its own.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::effect::{Body, Effect, Mana, Players, Target, TargetKind};
use gx_ir::filter::{
    CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone,
};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::{self, leg};

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

/// "Other artifacts": every artifact except the source.
fn other_artifacts() -> Vec<Filter> {
    vec![
        Filter::Type(CardType::Artifact),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]
}

/// {1} less for each permanent the activator controls that is what `of` says.
fn less_for_each(of: Vec<Filter>) -> CostPart {
    let mut all = vec![Filter::Controller(Relation::You)];
    all.extend(of);
    CostPart::ManaChange {
        more: false,
        colour: None,
        by: Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(all),
        })),
    }
}

fn cost() -> Cost {
    Cost {
        parts: vec![
            CostPart::Mana(ManaCost {
                pips: [0, 1, 0, 0, 0, 0],
                generic: 5,
                ..ManaCost::default()
            }),
            CostPart::Tap,
            less_for_each(other_artifacts()),
        ],
    }
}

fn card(cost: Cost) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost,
            limits: Limits::default(),
            body: body(),
        }],
        ..Card::default()
    }
}

/// CR 601.2f, 118.7: the part compiles to one `MANA_CHANGE` leg, less or more, whose number is counted
/// behind the routine's end, and the mana part is untouched.
#[test]
fn a_changed_cost_is_counted_behind_the_end_of_the_routine() {
    for costs_more in [false, true] {
        let mut cost = cost();
        if let Some(CostPart::ManaChange { more, .. }) = cost.parts.last_mut() {
            *more = costs_more;
        }
        let row = compile(&card(cost), &Subtypes::default()).expect("compiles");
        let ab = &row.abilities[0];
        assert_eq!(ab.legs.len(), 1, "one leg");
        assert_eq!(ab.legs[0].kind, leg::MANA_CHANGE);
        assert_eq!(ab.legs[0].n & leg::MORE != 0, costs_more);
        let at = usize::from(ab.legs[0].n & leg::CHANGE_AT);
        let code = |i: usize| Instr::decode(ab.ops[i]).expect("an op").op;
        assert_eq!(code(at - 1), Opcode::Ret, "the routine ends before it");
        let number: Vec<Opcode> = (at..ab.ops.len() - 1).map(code).collect();
        assert!(number.contains(&Opcode::ForEachObj), "{number:?}");
        assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
        assert_eq!(ab.cost[Colour::U as usize], 1);
    }
}

/// CR 107.3a, 106.6: the colour that pays for X is in the number of the `{X}` leg, beside its count of symbols; a
/// cost with no `{X}`, or a type of mana that is no colour, refuses by name.
#[test]
fn the_colour_of_an_x_is_in_its_leg() {
    let with = |x: u8, of: Mana| Cost {
        parts: vec![
            CostPart::Mana(ManaCost { x, ..ManaCost::default() }),
            CostPart::XOf(of),
        ],
    };
    let row = compile(&card(with(2, Mana::B)), &Subtypes::default()).expect("compiles");
    let [x] = &row.abilities[0].legs[..] else {
        panic!("one leg");
    };
    assert_eq!((x.kind, spell::x_symbols(x.n), spell::x_place(x.n)), (leg::X_MANA, 2, Colour::B as usize));
    assert_eq!(spell::x_place(2), spell::GENERIC, "any mana pays for a plain X");
    for cost in [with(0, Mana::B), with(1, Mana::C)] {
        let why = compile(&card(cost), &Subtypes::default()).err();
        assert_eq!(why.as_deref(), Some("engine:cost part x of a colour"));
    }
}

/// CR 601.2c, 601.2f: a number may ask about the first target and takes generic mana off alone; one of another
/// target, one that adds and one of a colour refuse by name.
#[test]
fn a_number_of_the_first_target_takes_generic_mana_off() {
    let power = |i| Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(i))));
    let change = |more, colour, i| CostPart::ManaChange {
        more,
        colour,
        by: power(i),
    };
    let made = |part| {
        let mut c = card(Cost { parts: vec![part] });
        if let Ability::Activated { body, .. } = &mut c.abilities[0] {
            let target = Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            };
            body.targets = vec![target.clone(), target];
        }
        compile(&c, &Subtypes::default()).map(|row| row.abilities[0].legs[0].n)
    };
    let n = made(change(false, None, 0)).expect("compiles");
    assert_ne!(n & leg::CHANGE_BY_TARGET, 0);
    for bad in [
        change(false, None, 1),
        change(true, None, 0),
        change(false, Some(Mana::U), 0),
    ] {
        let why = made(bad).err();
        assert_eq!(why.as_deref(), Some("engine:activation cost number"));
    }
}

/// CR 118.7, 118.7c: "{1}{U} less" is a number for each type, the second counted behind the first.
#[test]
fn a_coloured_change_names_its_type() {
    let less = |colour| CostPart::ManaChange {
        more: false,
        colour,
        by: Value::Fixed(1),
    };
    let parts = vec![less(None), less(Some(Mana::U))];
    let row = compile(&card(Cost { parts }), &Subtypes::default()).expect("compiles");
    let [one, two] = row.abilities[0].legs[..] else {
        panic!("two legs");
    };
    let of = |n: u16| (n & leg::CHANGE_TYPE) >> leg::CHANGE_TYPE.trailing_zeros();
    assert_eq!((of(one.n), of(two.n)), (0, 1 + Mana::U as u16));
    assert!(one.n & leg::CHANGE_AT < two.n & leg::CHANGE_AT);
}

/// CR 107.3a, 602.5e: "X can't be 0" is on the leg the X is announced for, refused where nothing announces one;
/// "only as an instant" is a leg of its own.
#[test]
fn a_least_x_and_a_time_are_on_legs() {
    let mana = |x| {
        CostPart::Mana(ManaCost {
            x,
            ..ManaCost::default()
        })
    };
    let made = |parts| compile(&card(Cost { parts }), &Subtypes::default());
    let row = made(vec![mana(2), CostPart::LeastX(1)]).expect("compiles");
    let l = row.abilities[0].legs[0];
    assert_eq!((l.kind, l.n), (leg::X_MANA, 1 << 8 | 2));
    assert_eq!(gx_prog::spell_legs::least_x(&l), 1);
    let why = made(vec![mana(0), CostPart::LeastX(1)]).err();
    assert_eq!(why.as_deref(), Some("engine:announced cost count"));
    let mut c = card(Cost::default());
    if let Ability::Activated { limits, .. } = &mut c.abilities[0] {
        limits.cond = Some(ActCond::AsInstant);
    }
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities[0].legs[0].kind, leg::INSTANT_ONLY);
}

/// CR 702.193a: "once" and the reduction by the source's own mana cost, the ability's mana whole;
/// a hybrid symbol in the ability's cost (CR 118.7e) refuses by name.
#[test]
fn a_power_up_compiles_to_the_reduction_by_its_own_cost_and_once_ever() {
    let power_up = |mana: ManaCost, own: Option<FlexPip>| {
        let mut c = card(Cost::default());
        let mut printed = ManaCost::default();
        assert!(own.is_none_or(|p| printed.flex.push(p)));
        c.cost = Some(printed);
        if let Ability::Activated { cost, limits, .. } = &mut c.abilities[0] {
            cost.parts = vec![CostPart::Mana(mana)];
            limits.once = true;
            limits.cond = Some(ActCond::PowerUp);
        }
        compile(&c, &Subtypes::default())
    };
    let generic = ManaCost {
        generic: 5,
        ..ManaCost::default()
    };
    let row = power_up(generic, None).expect("compiles");
    let ab = &row.abilities[0];
    assert_eq!(ab.legs.len(), 2);
    assert_eq!(ab.legs[0].kind, leg::LESS_BY_OWN_COST);
    assert_eq!(ab.legs[1].kind, gx_prog::spell_legs::ONCE_EVER);
    assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
    let mut hybrid = generic;
    assert!(hybrid.flex.push(FlexPip::Hybrid(Colour::U, Colour::G)));
    let why = power_up(hybrid, None).err();
    assert_eq!(why.as_deref(), Some("engine:power up of a hybrid symbol"));
    // CR 118.7e: a symbol of the card's own cost with a half to choose refuses too.
    let mut both = generic;
    (both.pips[1], both.pips[4]) = (1, 1);
    for own in [
        FlexPip::TwoGeneric(Colour::U),
        FlexPip::Hybrid(Colour::U, Colour::G),
    ] {
        let why = power_up(both, Some(own)).err();
        assert_eq!(why.as_deref(), Some("engine:power up by a hybrid symbol"));
    }
    assert!(power_up(both, Some(FlexPip::Hybrid(Colour::U, Colour::W))).is_ok());
}
