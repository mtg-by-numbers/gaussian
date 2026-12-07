//! Layout fixes (fx10): the per-ability token and effect tables stay
//! aligned with the compiled ability rows (B2), a colour choice splits only
//! a mana ability (#441, CR 605.1a, 106.1) and equip and fortify cost
//! symbols count in colour identity (#450, CR 903.4). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, identity};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Mana, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, PlayerRef, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

const FIVE: [Mana; 5] = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];

fn mana_cost(pips: [u8; 6], generic: u8) -> ManaCost {
    ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    }
}

fn activated(parts: Vec<CostPart>, body: Body) -> Ability {
    Ability::Activated {
        cost: Cost { parts },
        limits: Limits::default(),
        body,
    }
}

/// `{T}: add one mana of any of five colours`.
fn five_colour() -> Ability {
    activated(
        vec![CostPart::Tap],
        Body {
            targets: Vec::new(),
            effects: vec![Effect::AddManaChoice {
                colours: FIVE.to_vec(),
                amount: 1,
                identity: false,
            }],
            ..Default::default()
        },
    )
}

/// `{2}: create a 1/1 token`.
fn token_maker() -> Ability {
    let face = TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Beast".to_owned()],
        pt: Some((1, 1)),
        ..TokenFace::default()
    };
    activated(
        vec![CostPart::Mana(mana_cost([0; 6], 2))],
        Body {
            targets: Vec::new(),
            effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
                count: Value::Fixed(1),
                who: PlayerRef::You,
                face,
            }))],
            ..Default::default()
        },
    )
}

/// `{1}, {T}: target creature gets +1/+1 until end of turn`.
fn pumper() -> Ability {
    activated(
        vec![CostPart::Mana(mana_cost([0; 6], 1)), CostPart::Tap],
        Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Any,
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![Change::Pump {
                    power: Amount::Fixed(1),
                    toughness: Amount::Fixed(1),
                }],
                on: Recipient::Target(0),
            })],
            ..Default::default()
        },
    )
}

fn artifact(subtype: &str, abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Artifact],
        subtypes: if subtype.is_empty() {
            Vec::new()
        } else {
            vec![subtype.to_owned()]
        },
        cost: Some(mana_cost([0; 6], 2)),
        abilities,
        ..Card::default()
    }
}

/// B2, CR 605.1a, 106.1: a five-way colour choice compiles to five mana
/// rows; the token table of the ability after them sits on its own row.
#[test]
fn split_mana_ability_keeps_the_next_token_table_on_its_row() {
    let c = artifact("", vec![five_colour(), token_maker()]);
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 6);
    assert_eq!(row.tokens.abilities.len(), row.abilities.len());
    assert!(row.tokens.abilities[..5].iter().all(Vec::is_empty));
    assert_eq!(row.tokens.abilities[5].len(), 1);
    assert_eq!(row.effects.abilities.len(), row.abilities.len());
}

/// B2, CR 702.6a: an equip row ahead of an activated ability takes an empty
/// effect table; the ability's table sits on its own row.
#[test]
fn equip_row_keeps_the_next_effect_table_on_its_row() {
    let equip = Ability::Keyword(Keyword::Equip(mana_cost([0; 6], 1)));
    let c = artifact("Equipment", vec![equip, pumper()]);
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 2);
    assert_eq!(row.effects.abilities.len(), 2);
    assert!(row.effects.abilities[0].is_empty());
    assert_eq!(row.effects.abilities[1].len(), 1);
    assert_eq!(row.tokens.abilities.len(), 2);
}

/// B2: a split ability's own table is cloned onto every row of the split.
#[test]
fn a_split_ability_repeats_its_own_table() {
    let mut body = token_maker();
    if let Ability::Activated { body: b, .. } = &mut body {
        b.effects.push(Effect::AddManaChoice {
            colours: FIVE.to_vec(),
            amount: 1,
            identity: false,
        });
    }
    let c = artifact("", vec![body]);
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 5);
    assert!(row.tokens.abilities.iter().all(|t| t.len() == 1));
}

/// #441, CR 605.1a, 608.2d: a targeted ability is not a mana ability, so its
/// colour choice is not split into per-colour abilities; it is made on
/// resolution, one ability.
#[test]
fn targeted_colour_choice_is_one_ability() {
    let mut a = five_colour();
    if let Ability::Activated { body, .. } = &mut a {
        body.targets.push(Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Any,
            players: Players::All,
        });
    }
    let c = artifact("", vec![a]);
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    assert!(!row.abilities[0].mana);
}

/// #441, CR 605.1a: an untargeted choice ability that is a mana ability
/// still splits, one row per colour (CR 106.1).
#[test]
fn mana_choice_still_splits() {
    let c = artifact("", vec![five_colour()]);
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 5);
    assert!(row.abilities.iter().all(|a| a.mana));
}

/// #450, CR 903.4: an equip cost's coloured symbol is in the identity.
#[test]
fn equip_cost_symbol_is_identity() {
    let equip = Ability::Keyword(Keyword::Equip(mana_cost([0, 0, 0, 1, 0, 0], 1)));
    let c = artifact("Equipment", vec![equip]);
    assert_eq!(identity(&c), 0b0_1000, "R from the equip cost");
}

/// #450, CR 903.4: so is a fortify cost's.
#[test]
fn fortify_cost_symbol_is_identity() {
    let f = Ability::Keyword(Keyword::Fortify(mana_cost([0, 0, 0, 0, 1, 0], 2)));
    let c = artifact("Fortification", vec![f]);
    assert_eq!(identity(&c), 0b1_0000, "G from the fortify cost");
}

/// #item4, CR 903.4: a choice of any colour prints no mana symbol, so a
/// colourless card with one has no identity; what it may produce stays.
#[test]
fn any_colour_choice_adds_no_identity() {
    let c = artifact("", vec![five_colour()]);
    assert_eq!(identity(&c), 0);
    let f = gx_compile::layout::deck_facts(gx_prog::table::NameId(1), &[&c]);
    assert_eq!(
        f.produces.bits(),
        0b1_1111,
        "it still produces five colours"
    );
}

/// CR 903.4: a coloured symbol the ability names does count.
#[test]
fn named_mana_symbol_keeps_its_colour() {
    let a = activated(
        vec![CostPart::Tap],
        Body {
            targets: Vec::new(),
            effects: vec![Effect::AddMana(vec![(Mana::G, 1)])],
            ..Default::default()
        },
    );
    let c = artifact("", vec![a, five_colour()]);
    assert_eq!(identity(&c), 0b1_0000);
}

fn may_gain() -> Effect {
    Effect::May(vec![Effect::GainLife(
        gx_ir::filter::PlayerSet::One(PlayerRef::You),
        Value::Fixed(1),
    )])
}

fn mana_with(effects: Vec<Effect>, targeted: bool) -> Card {
    let targets = if targeted {
        vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Any,
            players: Players::All,
        }]
    } else {
        Vec::new()
    };
    artifact(
        "",
        vec![activated(
            vec![CostPart::Tap],
            Body {
                targets,
                effects,
                ..Default::default()
            },
        )],
    )
}

/// CR 605.1a: a `May` anywhere in a mana ability refuses, before or after
/// the mana, and in either branch of an `If`.
#[test]
fn may_in_a_mana_ability_refuses_in_any_order() {
    let add = || Effect::AddMana(vec![(Mana::G, 1)]);
    let cond = || gx_ir::flow::Cond::Is(gx_ir::filter::ObjRef::Source, Filter::Any);
    let forms = [
        vec![add(), may_gain()],
        vec![may_gain(), add()],
        vec![Effect::If {
            cond: cond(),
            then: vec![may_gain()],
            otherwise: vec![add()],
        }],
    ];
    for effects in forms {
        let e = compile(&mana_with(effects, false), &Subtypes::default());
        assert_eq!(e.expect_err("refused"), "engine:may in a mana ability");
    }
}

/// CR 605.1a: a targeted ability that adds mana is not a mana ability, so
/// a `May` in it compiles.
#[test]
fn may_with_mana_in_a_targeted_ability_compiles() {
    let effects = vec![may_gain(), Effect::AddMana(vec![(Mana::G, 1)])];
    let row = compile(&mana_with(effects, true), &Subtypes::default()).expect("compiles");
    assert!(!row.abilities[0].mana);
}

/// CR 118.6, 202.1b: a face with no mana cost (`cost: None`) sets `no_cost`
/// distinct from `{0}` (`cost: Some(ManaCost::default())`).
#[test]
fn no_mana_cost_is_distinct_from_zero() {
    let mut none = Card::default();
    none.types.push(CardType::Instant);
    none.cost = None;
    let r_none = compile(&none, &Subtypes::default()).expect("compiles");
    assert!(r_none.no_cost);
    assert_eq!(r_none.cost, [0; 8]);
    assert_eq!(r_none.mana_value, 0);

    let mut zero = Card::default();
    zero.types.push(CardType::Instant);
    zero.cost = Some(gx_ir::cost::ManaCost::default());
    let r_zero = compile(&zero, &Subtypes::default()).expect("compiles");
    assert!(!r_zero.no_cost);
    assert_eq!(r_zero.cost, [0; 8]);
    assert_eq!(r_zero.mana_value, 0);
}
