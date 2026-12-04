//! Chosen creature type and colour (CR 614.1c, 607.2, 205.3m, 105.1) as
//! program rows: the entry choice flags, the two filter atoms, the layer-4
//! part that adds the chosen type, and the chosen-colour mana code. Hand-built IR.

gx_alloc::install!();

use gx_compile::cda::effect_op;
use gx_compile::enter::{Rows, row};
use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::layout::compile;
use gx_compile::statics::{self, Op, Scope};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::enter::{Choose, Entry};
use gx_ir::filter::{CardType, Filter};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_prog::enter::flags;
use gx_prog::filter::{self as pf, atom, cmp};

fn entry_flags(e: &Entry) -> u8 {
    let mut rows = Rows::default();
    row(e, &Subtypes::default(), &mut rows).expect("the entry compiles");
    rows.entry().flags
}

/// CR 614.1c, 205.3m, 105.1: the choice is one flag, beside "tapped".
#[test]
fn the_entry_choice_sets_its_flag() {
    let choose = |c| Entry {
        choose: Some(c),
        ..Entry::default()
    };
    assert_eq!(
        entry_flags(&choose(Choose::CreatureType)),
        flags::CHOOSE_TYPE
    );
    assert_eq!(entry_flags(&choose(Choose::Colour)), flags::CHOOSE_COLOUR);
    let both = Entry {
        tapped: true,
        ..choose(Choose::CreatureType)
    };
    assert_eq!(entry_flags(&both), flags::TAPPED | flags::CHOOSE_TYPE);
    assert_eq!(entry_flags(&Entry::default()), 0);
}

/// A face that chooses a type and a colour as it enters is refused by name.
#[test]
fn two_different_entry_choices_are_refused() {
    let mut rows = Rows::default();
    let st = Subtypes::default();
    let one = |c| Entry {
        choose: Some(c),
        ..Entry::default()
    };
    row(&one(Choose::CreatureType), &st, &mut rows).expect("the first");
    row(&one(Choose::CreatureType), &st, &mut rows).expect("the same twice");
    assert_eq!(
        row(&one(Choose::Colour), &st, &mut rows).unwrap_err(),
        "engine:enter choices"
    );
}

fn atoms_of(f: &pf::Filter) -> Vec<(u8, u8, i16)> {
    f.atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .map(|a| (a.kind, a.cmp, a.value))
        .collect()
}

/// CR 607.2: the filter leaves are one atom each, the comparison flipped by `Not`.
#[test]
fn the_chosen_filters_are_atoms() {
    let st = Subtypes::default();
    let atoms = |f: &Filter| atoms_of(&filter::compile(f, Site::Other, &st).expect("compiles"));
    let not = |f: Filter| Filter::Not(Box::new(f));
    assert_eq!(
        atoms(&Filter::ChosenType),
        [(atom::CHOSEN_TYPE, cmp::EQ, 1)]
    );
    assert_eq!(
        atoms(&not(Filter::ChosenType)),
        [(atom::CHOSEN_TYPE, cmp::NE, 1)]
    );
    assert_eq!(
        atoms(&Filter::ChosenColour),
        [(atom::CHOSEN_COLOUR, cmp::EQ, 1)]
    );
    assert_eq!(
        atoms(&not(Filter::ChosenColour)),
        [(atom::CHOSEN_COLOUR, cmp::NE, 1)]
    );
}

/// CR 607.2, 613.1d: "it is also the chosen type" is the layer-4 part, as a
/// static (whether or not the release marks it characteristic-defining) and
/// as a resolved effect's change.
#[test]
fn adding_the_chosen_type_is_a_layer_part() {
    let st = Subtypes::default();
    for cda in [false, true] {
        let x = Cda {
            change: CdaChange::AddChosenType,
            cda,
        };
        let s = StaticAbility {
            scope: IrScope::This,
            changes: vec![Change::Cda(Box::new(x.clone()))],
            cond: None,
        };
        let r = statics::row(&s, &st, &mut Vec::new()).expect("compiles");
        let [p] = r.parts.as_slice() else {
            panic!("one part");
        };
        assert_eq!(p.op, Op::AddChosenType);
        assert_eq!(
            p.scope,
            Scope {
                self_only: true,
                ..Scope::default()
            }
        );
        assert_eq!(effect_op(&x, &st), Ok((!cda).then_some(Op::AddChosenType)));
    }
}

/// A static over the creatures of the chosen type compiles as a program scope.
#[test]
fn a_static_over_the_chosen_type_has_a_program_scope() {
    use gx_ir::filter::{ObjSet, Relation, Zone};
    let s = StaticAbility {
        scope: IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::ChosenType,
                Filter::Controller(Relation::You),
            ]),
        }),
        changes: vec![Change::Pump {
            power: gx_ir::change::Amount::Fixed(1),
            toughness: gx_ir::change::Amount::Fixed(1),
        }],
        cond: None,
    };
    let r = statics::row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
    let p = r.parts[0].scope.prog.expect("a program scope");
    assert!(atoms_of(&p).contains(&(atom::CHOSEN_TYPE, cmp::EQ, 1)));
}

/// CR 106.1, 607.2: "add one mana of the chosen colour" is the chosen mana
/// code, 7 (`gx_state`'s chosen type nibble), not a colour symbol.
#[test]
fn chosen_mana_is_code_seven() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddMana(vec![(Mana::Chosen, 1)])],
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities[0].adds, [(7, 1)]);
    assert!(row.abilities[0].mana);
    assert_eq!(
        row.identity, 0,
        "a chosen colour prints no symbol (CR 903.4)"
    );
}

/// The four pool cards that carry a chosen type or colour: three compile; the
/// one whose other creatures of the type enter with a counter (an entry grant
/// on the chosen type, which the grant record cannot carry yet) refuses by name.
#[test]
fn the_four_chosen_cards_compile_or_refuse_by_name() {
    use gx_front::{census::Schema, lower, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("chosen_value: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [(&str, Option<&str>); 4] = [
        ("4fb00dbe-1f82-4ba6-b18c-97e816d10d3a", None),
        ("3525e263-e29a-49bf-a29f-fb3ce43bbd33", None),
        ("8cf38025-5821-45a0-9483-266353b7e82d", None),
        (
            "1f91297a-ec2b-4ea8-9198-aa1daac20ff8",
            Some("engine:entry grant chosen"),
        ),
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let st = Subtypes::default();
    let mut seen = 0;
    rel.faces(|f, _| {
        let Some((id, want)) = IDS.iter().find(|(i, _)| *i == f.oracle_id) else {
            return;
        };
        seen += 1;
        let card = lower::judge(&schema, f).expect("lowers").card;
        let got = compile(&card, &st).map(|_| ());
        match want {
            None => assert_eq!(got, Ok(()), "{id}"),
            Some(w) => assert_eq!(got, Err((*w).to_owned()), "{id}"),
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 4);
}
