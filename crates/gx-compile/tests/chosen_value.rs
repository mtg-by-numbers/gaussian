//! Chosen creature type and colour (CR 614.1c, 607.2, 205.3m, 105.1) as
//! program rows: the entry choice flags, an entry grant on the chosen type,
//! the two filter atoms, the layer-4 part that adds the chosen type, and the
//! chosen-colour mana code. Hand-built IR.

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
use gx_ir::filter::{CardType, Colour, Filter};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_prog::chosen::kind;
use gx_prog::enter::flags;
use gx_prog::filter::{self as pf, atom, cmp};

fn entry_asks(e: &Entry) -> (u8, u8) {
    let mut rows = Rows::default();
    row(e, &Subtypes::default(), &mut rows).expect("the entry compiles");
    let e = rows.entry();
    assert_eq!(e.choose[1], kind::NONE);
    (e.flags, e.choose[0])
}

/// CR 614.1c, 205.3m, 105.1: the choice is one kind, beside "tapped".
#[test]
fn the_entry_choice_names_its_kind() {
    let choose = |c| Entry {
        choose: Some(c),
        ..Entry::default()
    };
    assert_eq!(
        entry_asks(&choose(Choose::CreatureType)),
        (0, kind::TYPE)
    );
    assert_eq!(entry_asks(&choose(Choose::Colour)), (0, kind::COLOUR));
    let both = Entry {
        tapped: true,
        ..choose(Choose::CreatureType)
    };
    assert_eq!(entry_asks(&both), (flags::TAPPED, kind::TYPE));
    assert_eq!(entry_asks(&Entry::default()), (0, kind::NONE));
}

/// CR 614.12, 102.3: "a player" and "an opponent" are one kind; the second
/// leaves its chooser out.
#[test]
fn a_player_choice_says_whether_the_chooser_is_offered() {
    for (c, except) in [(Choose::Player, 0), (Choose::Opponent, 1)] {
        let e = Entry {
            choose: Some(c),
            ..Entry::default()
        };
        let mut rows = Rows::default();
        row(&e, &Subtypes::default(), &mut rows).expect("the entry compiles");
        let e = rows.entry();
        assert_eq!((e.choose, e.except), ([kind::PLAYER, kind::NONE], except));
    }
}

/// CR 614.12, 607.2: a face keeps two choices of two kinds as it enters. It has one place for each kind, so
/// a second choice of a kind it has already, with another meaning, is refused, and so is a third kind.
#[test]
fn two_entry_choices_are_of_two_kinds_and_there_is_no_third() {
    let st = Subtypes::default();
    let asks = |list: &[Choose]| {
        let mut rows = Rows::default();
        for &c in list {
            let e = Entry {
                choose: Some(c),
                ..Entry::default()
            };
            row(&e, &st, &mut rows)?;
        }
        Ok::<_, String>(rows.entry().choose)
    };
    let (kin, colour) = (Choose::CreatureType, Choose::Colour);
    assert_eq!(asks(&[kin, kin]), Ok([kind::TYPE, kind::NONE]), "the same twice");
    assert_eq!(asks(&[kin, colour]), Ok([kind::TYPE, kind::COLOUR]));
    assert_eq!(asks(&[colour, Choose::Opponent]), Ok([kind::COLOUR, kind::PLAYER]));
    let refused = Err("engine:enter choices".to_owned());
    assert_eq!(asks(&[colour, Choose::Opponent, kin]), refused, "three kinds");
    assert_eq!(asks(&[Choose::Player, Choose::Opponent]), refused);
    assert_eq!(asks(&[colour, Choose::ColourExcept(Colour::W)]), refused);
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
    let atoms = |f: &Filter| atoms_of(&filter::compile_with(f, Site::Static, &st, filter::fills::SCOPE).expect("compiles"));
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
                ..Default::default()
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

/// CR 105.1, 614.1c: "choose a colour other than X" is the colour flag and the
/// excluded colour's index plus 1 in its own field; a choice of any colour
/// excludes none.
#[test]
fn the_excluded_colour_is_its_own_field() {
    let entry = |c| {
        let mut rows = Rows::default();
        let e = Entry {
            choose: Some(c),
            ..Entry::default()
        };
        row(&e, &Subtypes::default(), &mut rows).expect("the entry compiles");
        rows.entry()
    };
    for (c, want) in [
        (Colour::W, 1),
        (Colour::U, 2),
        (Colour::B, 3),
        (Colour::R, 4),
        (Colour::G, 5),
    ] {
        let e = entry(Choose::ColourExcept(c));
        assert_eq!((e.choose, e.except), ([kind::COLOUR, 0], want));
    }
    let any = entry(Choose::Colour);
    assert_eq!((any.choose, any.except), ([kind::COLOUR, 0], 0));
    let mut rows = Rows::default();
    let st = Subtypes::default();
    let one = |c| Entry {
        choose: Some(c),
        ..Entry::default()
    };
    row(&one(Choose::ColourExcept(Colour::B)), &st, &mut rows).expect("the first");
    assert_eq!(
        row(&one(Choose::ColourExcept(Colour::R)), &st, &mut rows).unwrap_err(),
        "engine:enter choices"
    );
}

/// CR 106.1, 605.1a, 607.2: "{T}: add {B} or one mana of the chosen colour"
/// is two mana abilities, black and the chosen colour; the commander identity
/// is black alone (the chosen colour prints no symbol, CR 903.4).
#[test]
fn a_fixed_colour_or_the_chosen_colour_is_two_abilities() {
    let card = Card {
        types: vec![CardType::Land],
        abilities: vec![
            Ability::Enter(Box::new(Entry {
                tapped: true,
                choose: Some(Choose::ColourExcept(Colour::B)),
                ..Entry::default()
            })),
            Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::AddManaChoice {
                        colours: vec![Mana::B, Mana::Chosen],
                        amount: 1,
                        identity: false,
                    }],
                    ..Default::default()
                },
            },
        ],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    let adds: Vec<_> = row.abilities.iter().map(|a| a.adds.clone()).collect();
    assert_eq!(adds, [vec![(2, 1)], vec![(7, 1)]]);
    assert!(row.abilities.iter().all(|a| a.mana));
    assert_eq!(row.identity, 1 << 2);
}

/// The ten pool cards that choose a colour other than a named one compile.
#[test]
fn the_ten_other_colour_cards_compile() {
    use gx_front::{census::Schema, lower, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("chosen_value: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 10] = [
        "15f1fe23-5af4-4fc4-8cde-2e0bf9f9be0c",
        "1999b5ac-21fb-4d99-ad72-58bf507f9a59",
        "69fc70b8-b143-4662-ac95-e2743037239d",
        "91fceb34-0f2d-4392-be27-00dcd765637f",
        "a8052556-8962-4130-86a8-6fb7b6a324f7",
        "b574c540-9f8a-4fd4-8809-d02c9b099ddc",
        "bff416bb-d193-4c45-b2c1-7c297dbfad08",
        "d1946630-e224-40db-8f0d-388b09622288",
        "dd6e67c0-66a1-49b7-8a86-3cf4b209fd07",
        "dde6bce5-8bbe-4866-b5aa-2c05c7d37241",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let st = Subtypes::default();
    let mut seen = 0;
    rel.faces(|f, _| {
        if !IDS.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        let card = lower::judge(&schema, f).expect("lowers").card;
        assert_eq!(compile(&card, &st).map(|_| ()), Ok(()), "{}", f.oracle_id);
    })
    .expect("faces decode");
    assert_eq!(seen, 10);
}

/// The four pool cards that carry a chosen type or colour all compile: the one
/// whose other creatures of the type enter with a counter is an entry grant on
/// the granter's chosen creature type (CR 614.1c, 607.2), a `Grant` flag, not
/// a refusal.
#[test]
fn the_four_chosen_cards_compile() {
    use gx_front::{census::Schema, lower, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("chosen_value: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 4] = [
        "4fb00dbe-1f82-4ba6-b18c-97e816d10d3a",
        "3525e263-e29a-49bf-a29f-fb3ce43bbd33",
        "8cf38025-5821-45a0-9483-266353b7e82d",
        "1f91297a-ec2b-4ea8-9198-aa1daac20ff8",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let st = Subtypes::default();
    let mut seen = 0;
    rel.faces(|f, _| {
        let Some(id) = IDS.iter().find(|i| **i == f.oracle_id) else {
            return;
        };
        seen += 1;
        let card = lower::judge(&schema, f).expect("lowers").card;
        assert_eq!(compile(&card, &st).map(|_| ()), Ok(()), "{id}");
    })
    .expect("faces decode");
    assert_eq!(seen, 4);
}

/// CR 105.3, 607.2d, 613.1e: "is the chosen color" (set or add) compiles to a
/// layer-5 `Op::ChosenColor` part whether or not the release marks it
/// characteristic-defining; all three lowered pool cards (including the aura
/// whose trigger adds mana of the chosen colour) compile in full.
#[test]
fn static_chosen_colour_compiles_and_pool_cards_compile() {
    use gx_compile::cda::CHOSEN_COLOUR;
    use gx_front::{census::Schema, lower, ogram};
    use gx_ir::cda::Mode;
    let st = Subtypes::default();
    for (mode, want) in [
        (Mode::Set, Op::SetColors(CHOSEN_COLOUR)),
        (Mode::Add, Op::AddColors(CHOSEN_COLOUR)),
    ] {
        for cda in [false, true] {
            let x = Cda {
                change: CdaChange::ChosenColor(mode),
                cda,
            };
            let s = StaticAbility {
                scope: IrScope::This,
                changes: vec![Change::Cda(Box::new(x))],
                cond: None,
            };
            let r = statics::row(&s, &st, &mut Vec::new()).expect("compiles");
            let [p] = r.parts.as_slice() else {
                panic!("one part");
            };
            assert_eq!(p.op, want);
        }
    }
    let Some(dir) = ogram::default_dir() else {
        println!("chosen_value: SKIP: {}", ogram::ABSENT);
        return;
    };
    const COMPILE_IDS: [&str; 3] = [
        "410b7faf-365c-4b73-a64d-bddbe49cfded",
        "4634fd4e-5b38-4cfb-ab73-bf3b14b3bdee",
        "c63402b2-1f8c-4004-82d8-48ea26bfe3fc",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        let Some(id) = COMPILE_IDS.iter().find(|i| **i == f.oracle_id) else {
            return;
        };
        seen += 1;
        let card = lower::judge(&schema, f).expect("lowers").card;
        assert_eq!(compile(&card, &st).map(|_| ()), Ok(()), "{id}");
    })
    .expect("faces decode");
    assert_eq!(seen, COMPILE_IDS.len());
}

/// CR 607.2d, 603.2: a step's row names the chosen player with a seat byte of its own, and the
/// filter "the chosen player controls" is one atom.
#[test]
fn the_chosen_player_is_a_seat_byte_and_an_atom() {
    use gx_ir::ability::{Step, TriggerEvent};
    use gx_ir::filter::{PlayerRef, PlayerSet, Relation};
    let upkeep = |p| Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step { step: Step::Upkeep, players: PlayerSet::One(p) },
            body: Body::default(),
        }],
        ..Card::default()
    };
    let st = Subtypes::default();
    let seat = |p| compile(&upkeep(p), &st).expect("compiles").triggers[0].seat;
    assert_eq!(seat(PlayerRef::Chosen), gx_prog::spell::seat::CHOSEN_PLAYER);
    assert_ne!(seat(PlayerRef::You), seat(PlayerRef::Chosen));
    let theirs = Filter::Controller(Relation::ChosenPlayer);
    let f = filter::compile_with(&theirs, Site::Static, &st, filter::fills::SCOPE).expect("compiles");
    assert_eq!(atoms_of(&f), [(atom::CHOSEN_PLAYER, cmp::EQ, 1)]);
    let owned = Filter::Owner(Relation::ChosenPlayer);
    assert!(filter::compile_with(&owned, Site::Static, &st, filter::fills::SCOPE).is_err());
}

/// CR 608.2c, 603.7c, 611.2a: a choice made as something resolves is gone with it. A delayed trigger on damage
/// keeps the card name as its number; any other lasting reader of the choice is refused by name.
#[test]
fn a_name_chosen_in_a_resolution_is_kept_or_refused() {
    use gx_ir::ability::{DelayedTrigger, TriggerEvent};
    use gx_ir::continuous::Duration;
    use gx_ir::costred::{CostMod, Scale, Who};
    use gx_ir::effect::SeatAbility;
    use gx_ir::enter::CardNames;
    use gx_ir::filter::{PlayerRef, PlayerSet};
    use gx_ir::value::Value;
    let spell = |choice: Effect, then: Effect| {
        compile(
            &Card {
                types: vec![CardType::Sorcery],
                abilities: vec![Ability::Spell(Body {
                    effects: vec![choice, then],
                    ..Body::default()
                })],
                ..Card::default()
            },
            &Subtypes::default(),
        )
    };
    let cheaper = |f: Filter| {
        Effect::SeatAbility(Box::new(SeatAbility {
            seat: PlayerRef::You,
            ability: Ability::CostMod(Box::new(CostMod {
                of: gx_ir::costred::Priced::Spells,
                who: Who::All,
                spells: f,
                pips: vec![(None, 1)],
                increase: false,
                scale: Scale::Fixed,
                coloured_only: false,
                cond: None,
            })),
            until: Duration::EndOfTurn,
            next_spell: false,
        }))
    };
    let on_cast = |f: Filter| {
        Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event: TriggerEvent::Cast {
                players: PlayerSet::One(PlayerRef::You),
                spells: f,
            },
            body: Body {
                effects: vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
                ..Body::default()
            },
            subject: None,
            once: false,
            next: false,
            hold: None,
            player: None,
            number: None,
            first: false,
            waits: None,
            combat: false,
        }))
    };
    let name = || Effect::ChooseCardName(PlayerRef::You, CardNames::default());
    for (choice, f) in [
        (name(), Filter::ChosenName),
        (Effect::ChooseCreatureType(None), Filter::ChosenType),
    ] {
        for then in [cheaper(f.clone()), on_cast(f)] {
            let got = spell(choice.clone(), then);
            assert_eq!(got.err().as_deref(), Some(filter::CHOSEN_SITE));
        }
    }
    let creature = Filter::Type(CardType::Creature);
    assert!(spell(name(), cheaper(creature.clone())).is_ok());
    assert!(spell(name(), on_cast(creature)).is_ok());
}
