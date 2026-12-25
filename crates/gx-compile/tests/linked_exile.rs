//! "Cards exiled with this" (CR 607.1, 607.2a), compile only, from hand-built
//! IR: a move out of exile of `Filter::ExiledWith { link }` reads the linked
//! set (`LINKED_SET`, then `MOVE_SET`), and an exile of a target on a face that
//! holds such a reader writes the link (`LINK` after `EXILE`). The op text is
//! the sequence `gx-core`'s `tests/exiled_with.rs` runs. The per-object filter
//! use keeps its refusal (`tests/ir_seam_core.rs`).
//!
//! The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::pay::Pay;

/// "Exile target card from a graveyard."
fn exile_target() -> Ability {
    activated(Body {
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
    })
}

/// "Put each card exiled with this into `d`."
fn return_linked(link: u8, d: Destination) -> Ability {
    activated(Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(
            ObjSet::Zone {
                zone: Zone::Exile,
                players: None,
                filter: Filter::ExiledWith { link },
            },
            d,
        )],
        ..Default::default()
    })
}

fn activated(body: Body) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body,
    }
}

fn face(abilities: Vec<Ability>) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities,
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

/// The ops of ability `i` of `row`, as the assembler's text would give them.
fn ops(row: &Row, i: usize) -> String {
    format!("{:?}", row.abilities[i].ops)
}

fn text(t: &str) -> String {
    format!("{:?}", assemble_text(t).unwrap())
}

/// CR 607.2a: the exile writes the link of the card it made, and the return
/// reads the linked set and moves it.
#[test]
fn exile_writes_and_return_reads_the_link() {
    let row = face(vec![exile_target(), return_linked(0, Destination::Hand)])
        .expect("a face with a linked exile and its reader compiles");
    assert_eq!(ops(&row, 0), text("EXILE r0\nLINK r0, #0\nRET"));
    assert_eq!(
        ops(&row, 1),
        text("LINKED_SET s0, #0\nMOVE_SET s0, #1, #0\nRET")
    );
}

/// The link id is the reader's own: a face that reads link 3 writes link 3.
#[test]
fn the_link_id_is_the_readers() {
    let row = face(vec![
        exile_target(),
        return_linked(3, Destination::Graveyard),
    ])
    .unwrap();
    assert_eq!(ops(&row, 0), text("EXILE r0\nLINK r0, #3\nRET"));
    assert_eq!(
        ops(&row, 1),
        text("LINKED_SET s0, #3\nMOVE_SET s0, #3, #0\nRET")
    );
}

/// A face with no reader exiles with no `LINK`: no pool row is made for a card
/// nothing reads (CR 607.1).
#[test]
fn a_face_without_a_reader_writes_no_link() {
    let row = face(vec![exile_target()]).unwrap();
    assert_eq!(ops(&row, 0), text("EXILE r0\nRET"));
}

/// The refusals the slice keeps, each by name.
#[test]
fn the_unbuilt_uses_refuse() {
    // A move of the linked cards into exile again.
    let got = face(vec![return_linked(0, Destination::Exile)]).err();
    assert_eq!(got.as_deref(), Some("engine:linked set moved to exile"));
    // A face that reads a link exiles only a target, whose card the link names.
    let this = Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile);
    let body = Body {
        targets: Vec::new(),
        effects: vec![this],
        ..Default::default()
    };
    let got = face(vec![activated(body), return_linked(0, Destination::Hand)]).err();
    assert_eq!(got.as_deref(), Some("engine:linked exile of this object"));
}

/// "You may pay by moving a creature to `to`", of the players `of`.
fn pays(of: Option<PlayerSet>, to: Destination) -> Ability {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: of,
        filter: Filter::Type(CardType::Creature),
    };
    activated(Body {
        targets: Vec::new(),
        effects: vec![Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::Move { set, count: 1, to }],
            },
        }))],
        ..Default::default()
    })
}

/// CR 607.2a: a payment that exiles a permanent writes no link yet, so beside a reader of "the
/// exiled card" it is refused by name, whichever way the payment would compile. The payment
/// alone, and one that returns the permanent to hand beside the same reader, still compile.
#[test]
fn a_payment_that_exiles_beside_a_reader_refuses() {
    for of in [None, Some(PlayerSet::One(PlayerRef::You))] {
        let reader = || return_linked(0, Destination::Hand);
        let got = face(vec![pays(of.clone(), Destination::Exile), reader()]).err();
        assert_eq!(got.as_deref(), Some("engine:linked exile of a payment"));
        face(vec![pays(of.clone(), Destination::Exile)]).expect("no reader");
        face(vec![pays(of, Destination::Hand), reader()]).expect("nothing is exiled");
    }
}
