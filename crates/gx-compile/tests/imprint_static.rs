//! The imprint pairing (CR 607.2a, 611.3a), compile only, from hand-built IR:
//! a face holding a static with `LinkedCreatureCard(link)` and an exile of a
//! target writes `LINK` on that exile, since the static is the face's reader.
//! Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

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
