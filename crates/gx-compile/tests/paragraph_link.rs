//! Linked abilities of one printed paragraph (CR 603.11, 607.2h), compile
//! only, from hand-built IR: each ability that has a paragraph in
//! `Card::paragraphs` reads and writes the link of its own paragraph, so two
//! paragraphs of one face never share a pool of exiled cards. An ability with
//! no paragraph keeps the face's link (`tests/linked_exile.rs`).
//!
//! The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::routine::assemble_text;
use gx_compile::statics::{Op, StaticRow, cond};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{
    Body, ChooseAct, ChooseActKind, Destination, Effect, Players, Target, TargetKind,
};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::pay::Pay;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

fn activated(effect: Effect, targets: Vec<Target>) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets,
            effects: vec![effect],
            ..Default::default()
        },
    }
}

/// "Exile target card from a graveyard."
fn exile_target() -> Ability {
    let target = Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Any,
        players: Players::All,
    };
    let mv = Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile);
    activated(mv, vec![target])
}

/// "Put each card exiled with this into your hand", reading link 0.
fn return_linked() -> Ability {
    let set = ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::ExiledWith { link: 0 },
    };
    activated(Effect::Move(set, Destination::Hand), Vec::new())
}

fn face(abilities: Vec<Ability>, paragraphs: Vec<u8>) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities,
        paragraphs,
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn ops(row: &Row, i: usize) -> String {
    format!("{:?}", row.abilities[i].ops)
}

fn text(t: &str) -> String {
    format!("{:?}", assemble_text(t).unwrap())
}

fn two_paragraphs() -> Result<Row, String> {
    let abilities = vec![
        exile_target(),
        return_linked(),
        exile_target(),
        return_linked(),
    ];
    face(abilities, vec![1, 1, 2, 2])
}

/// CR 603.11: each paragraph's exile writes its own link and its reader
/// reads that link only.
#[test]
fn two_paragraphs_keep_two_links() {
    let row = two_paragraphs().expect("compiles");
    assert_eq!(ops(&row, 0), text("EXILE r0\nLINK r0, #1\nRET"));
    assert_eq!(
        ops(&row, 1),
        text("LINKED_SET s0, #1\nMOVE_SET s0, #1, #0\nRET")
    );
    assert_eq!(ops(&row, 2), text("EXILE r0\nLINK r0, #2\nRET"));
    assert_eq!(
        ops(&row, 3),
        text("LINKED_SET s0, #2\nMOVE_SET s0, #1, #0\nRET")
    );
}

/// CR 607.2a, 607.2h: the exile of a chosen object writes its own paragraph's
/// link too, so the two pairs of one card stay apart.
#[test]
fn two_paragraphs_keep_two_links_of_chosen_objects() {
    let chosen = || {
        let choice = ChooseAct {
            player: PlayerRef::You,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Land),
            },
            n: 1,
            act: ChooseActKind::Move(Destination::Exile),
        };
        activated(Effect::ChooseAct(Box::new(choice)), Vec::new())
    };
    let abilities = vec![chosen(), return_linked(), chosen(), return_linked()];
    let row = face(abilities, vec![1, 1, 2, 2]).expect("compiles");
    for (i, link) in [(0, 1), (2, 2)] {
        let want = format!(
            "CHOOSE_OBJ r0, #0, ctx.controller\nMOVE_SET s0, #5, #3\n\
             FOR_EACH_IN r0, s0, #5\nLINK r0, #{link}\nNEXT #2\nRET"
        );
        assert_eq!(ops(&row, i), text(&want));
        assert_eq!(
            ops(&row, i + 1),
            text(&format!("LINKED_SET s0, #{link}\nMOVE_SET s0, #1, #0\nRET"))
        );
    }
}

/// CR 607.2a, 607.2h: an optional single-object exile payment writes its own
/// paragraph's link too, keeping two paragraphs apart.
#[test]
fn two_paragraphs_keep_two_links_of_paid_objects() {
    let paid = || {
        let set = ObjSet::Zone {
            zone: Zone::Battlefield,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::Type(CardType::Creature),
        };
        let pay = Pay {
            cost: Cost {
                parts: vec![CostPart::Move {
                    set,
                    count: 1,
                    to: Destination::Exile,
                }],
            },
        };
        activated(Effect::Pay(Box::new(pay)), Vec::new())
    };
    let abilities = vec![paid(), return_linked(), paid(), return_linked()];
    let row = face(abilities, vec![1, 1, 2, 2]).expect("compiles");
    for (i, link) in [(0, 1), (2, 2)] {
        let link_op = assemble_text(&format!("LINK r1, #{link}")).unwrap()[0];
        assert!(row.abilities[i].ops.contains(&link_op));
        assert_eq!(
            ops(&row, i + 1),
            text(&format!("LINKED_SET s0, #{link}
MOVE_SET s0, #1, #0
RET"))
        );
    }
}

/// The wrong compile that links the whole face once (the paragraphs ignored)
/// has the second paragraph read the first one's exiles.
#[test]
fn the_face_wide_link_is_told_apart() {
    let row = gx_compile::toggle::with(Some("paragraph-link-is-face-wide"), two_paragraphs)
        .expect("compiles");
    assert_ne!(ops(&row, 2), text("EXILE r0\nLINK r0, #2\nRET"));
    assert_eq!(
        ops(&row, 3),
        text("LINKED_SET s0, #0\nMOVE_SET s0, #1, #0\nRET")
    );
}

/// A paragraph that reads no link writes none, though other paragraphs of
/// the face read one.
#[test]
fn a_paragraph_without_a_reader_writes_no_link() {
    let abilities = vec![
        exile_target(),
        return_linked(),
        exile_target(),
        return_linked(),
        exile_target(),
    ];
    let row = face(abilities, vec![1, 1, 2, 2, 3]).expect("compiles");
    assert_eq!(ops(&row, 4), text("EXILE r0\nRET"));
}

/// One paragraph that reads a link is the face's link: nothing tells the
/// paragraph's id from the face's (CR 607.2h), so the face keeps link 0.
#[test]
fn one_reading_paragraph_keeps_the_face_link() {
    let row = face(vec![exile_target(), return_linked()], vec![1, 1]).unwrap();
    assert_eq!(ops(&row, 0), text("EXILE r0\nLINK r0, #0\nRET"));
}

/// An ability with no paragraph recorded keeps the face's link (0 here), and
/// so does a card whose `paragraphs` list is short.
#[test]
fn no_paragraph_keeps_the_face_link() {
    let row = face(vec![exile_target(), return_linked()], Vec::new()).unwrap();
    assert_eq!(ops(&row, 0), text("EXILE r0\nLINK r0, #0\nRET"));
    let row = face(vec![exile_target(), return_linked()], vec![0, 7]).unwrap();
    assert_eq!(ops(&row, 0), text("EXILE r0\nLINK r0, #0\nRET"));
}

/// The static of a paragraph reads its paragraph's link (CR 603.11).
#[test]
fn a_static_reads_its_paragraph_link() {
    let imprint = Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::SetPtFromLinked(0)],
        cond: Some(StaticCond::LinkedCreatureCard(0)),
    });
    let abilities = vec![exile_target(), imprint, exile_target(), return_linked()];
    let row = face(abilities, vec![4, 4, 5, 5]).expect("compiles");
    let s: &StaticRow = &row.statics[0];
    assert_eq!((s.cond, s.arg), (cond::LINKED_CREATURE_CARD, (0, 4)));
    assert_eq!(s.parts[0].op, Op::SetPtLinked(4));
    assert_eq!(ops(&row, 0), text("EXILE r0\nLINK r0, #4\nRET"));
    assert_eq!(ops(&row, 1), text("EXILE r0\nLINK r0, #5\nRET"));
}
