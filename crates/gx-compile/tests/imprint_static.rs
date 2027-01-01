//! The imprint pairing (CR 607.2a, 611.3a), compile only, from hand-built IR:
//! a face holding a static with `LinkedCreatureCard(link)` and an exile of a
//! target writes `LINK` on that exile, since the static is the face's reader.
//! Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, Limits};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop, Zone};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::Value;

/// "Exile target card from a graveyard."
fn exile_target() -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Graveyard),
                filter: Filter::Any,
                players: Players::All,
            }],
            effects: vec![Effect::Move(
                ObjSet::One(ObjRef::Target(0)),
                Destination::Exile,
            )],
            ..Default::default()
        },
    }
}

/// The imprint static over link `n`.
fn imprint_static(n: u8) -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::SetPtFromLinked(n), Change::AddTypesFromLinked(n)],
        cond: Some(StaticCond::LinkedCreatureCard(n)),
    })
}

fn face(abilities: Vec<Ability>) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Artifact, CardType::Creature],
        abilities,
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn text(t: &str) -> String {
    format!("{:?}", assemble_text(t).unwrap())
}

/// The static is the reader: the exile writes the static's link.
#[test]
fn the_exile_writes_the_statics_link() {
    for link in [0, 2] {
        let row = face(vec![exile_target(), imprint_static(link)]).expect("compiles");
        assert_eq!(
            format!("{:?}", row.abilities[0].ops),
            text(&format!("EXILE r0\nLINK r0, #{link}\nRET"))
        );
    }
}

/// Without the static the same exile writes no link.
#[test]
fn no_reader_no_link() {
    let row = face(vec![exile_target()]).expect("compiles");
    assert_eq!(format!("{:?}", row.abilities[0].ops), text("EXILE r0\nRET"));
}

/// A static of `c` on the source itself.
fn sized(c: Change) -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![c],
        cond: None,
    })
}

/// The cards exiled with the source under link `link`, all of type `t` if one is named.
fn exiled_with(link: u8, t: Option<CardType>) -> ObjSet {
    let mut all = vec![Filter::ExiledWith { link }];
    all.extend(t.map(Filter::Type));
    ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::AllOf(all),
    }
}

/// CR 607.2a, 604.3a, 208.3a: a size by those cards, a pump's or a defining one, is a reader too,
/// so the exile writes its link; the word names the link and whether only creature cards count.
#[test]
fn a_size_by_the_exiled_cards_is_a_reader() {
    use gx_compile::statics::Op;
    use gx_prog::count::{amount, amount_word};
    let sum = |p, s| Value::Expr(Box::new(Expr::Sum(p, s)));
    let count = |s| Value::Count(Box::new(s));
    let cases = [
        (count(exiled_with(3, None)), Ok(amount_word(amount::LINKED, 3))),
        (
            sum(Prop::Power, exiled_with(1, None)),
            Ok(amount_word(amount::LINKED_POWER, 1)),
        ),
        (
            sum(Prop::Toughness, exiled_with(2, Some(CardType::Creature))),
            Ok(amount_word(amount::LINKED_CREATURE_TOUGHNESS, 2)),
        ),
        (count(exiled_with(3, Some(CardType::Land))), Err(())),
        (sum(Prop::Power, exiled_with(1, Some(CardType::Land))), Err(())),
    ];
    for (v, want) in cases {
        let pump = sized(Change::PumpExpr {
            power: v.clone(),
            toughness: v.clone(),
        });
        let own = sized(Change::Cda(Box::new(Cda {
            change: CdaChange::SetBasePtCount(v),
            cda: true,
        })));
        for (a, cda) in [(pump, false), (own, true)] {
            let got = face(vec![exile_target(), a]);
            let Ok(arg) = want else {
                let e = got.expect_err("refused");
                assert_eq!(e, if cda { "engine:cda count" } else { "engine:static amount" });
                continue;
            };
            let row = got.expect("compiles");
            let link = arg as u8;
            let exile = text(&format!("EXILE r0\nLINK r0, #{link}\nRET"));
            assert_eq!(format!("{:?}", row.abilities[0].ops), exile);
            let op = row.statics[0].parts[0].op;
            assert_eq!(op, if cda { Op::SetPtCount(arg) } else { Op::ModPtCount(arg) });
        }
    }
}
