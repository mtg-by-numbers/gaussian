//! "Cards exiled with this" (CR 607.1, 607.2a), compile only, from hand-built
//! IR: a move out of exile of `Filter::ExiledWith { link }` reads the linked
//! set (`LINKED_SET`, then `MOVE_SET`), and an exile of a target on a face that
//! holds such a reader writes the link (`LINK` after `EXILE`), as do the exile of
//! chosen objects (a `LINK` of each member of the set `MOVE_SET` left). The op text is the sequence `gx-core`'s `tests/exiled_with.rs` runs. A test of one object
//! by the link (`atom::EXILED_WITH`) is a reader too; where no list is matched it refuses (`tests/ir_seam_core.rs`).
//!
//! The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, Limits};
use gx_ir::flow::Cond;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{
    Body, ChooseAct, ChooseActKind, ChooseCards, Destination, Effect, Players, Target, TargetKind,
};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Library, PlayUntil};
use gx_ir::pay::{Pay, PayBy};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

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

/// The refusals the slice keeps, by name.
#[test]
fn the_unbuilt_uses_refuse() {
    // A move of the linked cards into exile again.
    let got = face(vec![return_linked(0, Destination::Exile)]).err();
    assert_eq!(got.as_deref(), Some("engine:linked set moved to exile"));
}

/// CR 607.2a, 608.2f: cards exiled at the same time are moved as one set, and each gets its link.
#[test]
fn an_exile_of_two_targets_at_once_links_both() {
    let target = || Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Any,
        players: Players::All,
    };
    let go = |i| Effect::Move(ObjSet::One(ObjRef::Target(i)), Destination::Exile);
    let at_once = Cond::OnEvent(Box::new(Cond::All(Vec::new())));
    let body = Body {
        targets: vec![target(), target()],
        effects: vec![Effect::If {
            cond: at_once,
            then: vec![go(0), go(1)],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    };
    let row = face(vec![activated(body), return_linked(0, Destination::Hand)]).unwrap();
    let want = "SET_OP s0, s0, #0\nSET_ADD s0, r0, #0\nSET_ADD s0, r1, #0\nMOVE_SET s0, #5, #3\n\
        FOR_EACH_IN r2, s0, #7\nLINK r2, #0\nNEXT #4\nRET";
    assert_eq!(ops(&row, 0), text(want));
}

/// CR 607.2a: a target "exiled with this" is a reader, so the exile beside it writes the link; with
/// nothing on the face that writes one, the filter would find no card and refuses.
#[test]
fn a_target_exiled_with_this_is_a_reader() {
    let bury = || {
        activated(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Exile),
                filter: Filter::ExiledWith { link: 0 },
                players: Players::All,
            }],
            effects: vec![Effect::Move(
                ObjSet::One(ObjRef::Target(0)),
                Destination::Graveyard,
            )],
            ..Default::default()
        })
    };
    let row = face(vec![exile_target(), bury()]).unwrap();
    assert_eq!(ops(&row, 0), text("EXILE r0\nLINK r0, #0\nRET"));
    let alone = face(vec![bury()]).err();
    let want = "engine:exiled with the source by no instruction of its face";
    assert_eq!(alone.as_deref(), Some(want));
}

/// CR 607.2a: an exile of what no target names is one set, and each card that arrives is linked.
#[test]
fn an_exile_without_a_target_links_each_card() {
    let this = Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile);
    let body = Body {
        targets: Vec::new(),
        effects: vec![this],
        ..Default::default()
    };
    let row = face(vec![activated(body), return_linked(2, Destination::Hand)]).unwrap();
    let want = "SET_OP s0, s0, #0\nSET_ADD s0, ctx.self, #0\nMOVE_SET s0, #5, #3\n\
        FOR_EACH_IN r0, s0, #6\nLINK r0, #2\nNEXT #3\nRET";
    assert_eq!(ops(&row, 0), text(want));
}

/// CR 406.4: a card nobody may look at is chosen at random, and a pick of as many as the player likes is none.
#[test]
fn a_pick_among_cards_exiled_face_down_is_at_random() {
    let pick = |hidden: bool, upto: bool| {
        let (player, n) = (PlayerRef::You, Value::Fixed(2));
        let top = if hidden {
            Library::ExileTopFaceDown { player, n }
        } else {
            Library::ExileTop { player, n }
        };
        let choose = ChooseCards {
            player: PlayerRef::You,
            set: ObjSet::Zone {
                zone: Zone::Exile,
                players: None,
                filter: Filter::ExiledWith { link: 0 },
            },
            n: 1,
            upto,
            to: Some(Destination::Hand),
            tapped: false,
        };
        let row = face(vec![
            untargeted(Effect::Library(Box::new(top))),
            untargeted(Effect::ChooseCards(Box::new(choose))),
        ])?;
        let mut ops = (row.abilities[1].ops.iter()).filter_map(|o| Instr::decode(*o).ok());
        Ok::<_, String>(ops.any(|i| i.op == Opcode::ChooseRandom))
    };
    assert_eq!(pick(false, false), Ok(false));
    assert_eq!(pick(true, false), Ok(true));
    let want = "engine:pick among cards exiled face down";
    assert_eq!(pick(true, true).unwrap_err(), want);
}

/// The lands `players` control.
fn lands(players: Option<PlayerSet>) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players,
        filter: Filter::Type(CardType::Land),
    }
}

fn untargeted(effect: Effect) -> Ability {
    activated(Body {
        effects: vec![effect],
        ..Default::default()
    })
}

/// "Exile `n` lands you control."
fn exile_chosen(n: u8) -> Ability {
    untargeted(Effect::ChooseAct(Box::new(ChooseAct {
        player: PlayerRef::You,
        set: lands(None),
        n,
        act: ChooseActKind::Move(Destination::Exile),
    })))
}

/// The one loop a linked exile adds after its `MOVE_SET`, which is line `at - 1`.
fn loop_at(at: usize, link: u8) -> String {
    format!(
        "FOR_EACH_IN r0, s0, #{}\nLINK r0, #{link}\nNEXT #{at}",
        at + 3
    )
}

/// CR 607.2a, 607.3: every object the choice exiled gets the reader's link,
/// one or several.
#[test]
fn an_exile_of_chosen_objects_writes_the_link() {
    let one = "CHOOSE_OBJ r0, #0, ctx.controller\nMOVE_SET s0, #5, #3";
    let two = "ADD r0, ctx.controller, #512\nCHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #5, #3";
    for (n, exile, at) in [(1, one, 2), (2, two, 3)] {
        let row = face(vec![exile_chosen(n), return_linked(3, Destination::Hand)]).unwrap();
        let want = format!("{exile}\n{}\nRET", loop_at(at, 3));
        assert_eq!(ops(&row, 0), text(&want), "{n}");
        // CR 607.1: with no reader on the face, no link is written.
        let row = face(vec![exile_chosen(n)]).unwrap();
        assert_eq!(ops(&row, 0), text(&format!("{exile}\nRET")), "{n}");
    }
}

/// The wrong compile that links the exile of a target only leaves the choice
/// with no link.
#[test]
fn the_unlinked_choice_is_told_apart() {
    let abilities = || vec![exile_chosen(1), return_linked(0, Destination::Hand)];
    let good = face(abilities()).unwrap();
    let bad =
        gx_compile::toggle::with(Some("chosen-exile-unlinked"), || face(abilities())).unwrap();
    assert_ne!(ops(&good, 0), ops(&bad, 0));
    assert_eq!(ops(&good, 1), ops(&bad, 1));
}

/// "You may pay by moving `count` creatures to `to`", of the players `of`.
fn pays(of: Option<PlayerSet>, count: u8, to: Destination) -> Ability {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: of,
        filter: Filter::Type(CardType::Creature),
    };
    activated(Body {
        targets: Vec::new(),
        effects: vec![Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::Move { set, count, to }],
            },
        }))],
        ..Default::default()
    })
}

/// CR 607.2a: an optional single-object exile payment writes the reader's link,
/// both for `move_any` (`players: None`) and `move_one` (`players: You`); with
/// no reader, or when moving to hand, no link is written; and `paid-exile-unlinked`
/// drops the link.
#[test]
fn an_optional_single_object_payment_exile_writes_the_link() {
    for of in [None, Some(PlayerSet::One(PlayerRef::You))] {
        let with_reader = face(vec![
            pays(of, 1, Destination::Exile),
            return_linked(3, Destination::Hand),
        ])
        .expect("single-object paid exile compiles beside a reader");
        let without_reader = face(vec![pays(of, 1, Destination::Exile)]).expect("no reader");
        let to_hand = face(vec![
            pays(of, 1, Destination::Hand),
            return_linked(3, Destination::Hand),
        ])
        .expect("nothing is exiled");
        let link_op = assemble_text("LINK r1, #3").unwrap()[0];
        assert!(
            with_reader.abilities[0].ops.contains(&link_op),
            "writes LINK"
        );
        assert!(
            !without_reader.abilities[0].ops.contains(&link_op),
            "no reader"
        );
        assert!(!to_hand.abilities[0].ops.contains(&link_op), "move to hand");
        let bad = gx_compile::toggle::with(Some("paid-exile-unlinked"), || {
            face(vec![
                pays(of, 1, Destination::Exile),
                return_linked(3, Destination::Hand),
            ])
        })
        .unwrap();
        assert_eq!(ops(&bad, 0), ops(&without_reader, 0));
    }
}

/// CR 607.2a, 602.2b: so does an exile for the cost of an ability; its source alone is no card that the
/// ability exiled with it, and without a reader nothing is asked of the link.
#[test]
fn an_exile_for_the_cost_of_an_ability_beside_a_reader_refuses() {
    let gone = |set| Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Move {
                set,
                count: 1,
                to: Destination::Exile,
            }],
        },
        limits: Limits::default(),
        body: Body::default(),
    };
    let one = || ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let reader = || return_linked(0, Destination::Hand);
    assert_eq!(
        face(vec![gone(one()), reader()]).err().as_deref(),
        Some("engine:linked exile of a payment")
    );
    let refusal = |r: Result<Row, String>| r.err().filter(|e| e.contains("linked exile"));
    assert_eq!(refusal(face(vec![gone(one())])), None);
    let own = ObjSet::One(ObjRef::Source);
    assert_eq!(refusal(face(vec![gone(own), reader()])), None);
}

/// CR 607.2a: a `PAY_COST` exile payment (several cards, mandatory, or by
/// another player) writes no link and stays refused by name beside a reader.
#[test]
fn a_pay_cost_exile_beside_a_reader_still_refuses() {
    let reader = || return_linked(0, Destination::Hand);
    let multi = pays(Some(PlayerSet::One(PlayerRef::You)), 2, Destination::Exile);
    assert_eq!(
        face(vec![multi, reader()]).err().as_deref(),
        Some("engine:linked exile of a payment")
    );
    let must_cost = Cost {
        parts: vec![CostPart::Move {
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: Filter::Type(CardType::Creature),
            },
            count: 1,
            to: Destination::Exile,
        }],
    };
    let must = untargeted(Effect::PayMust(Box::new(Pay {
        cost: must_cost.clone(),
    })));
    assert_eq!(
        face(vec![must, reader()]).err().as_deref(),
        Some("engine:linked exile of a payment")
    );
    let by_other = activated(Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![Effect::PayBy(Box::new(PayBy {
            payer: PlayerRef::Target(0),
            pay: Pay { cost: must_cost },
            must: false,
        }))],
        ..Default::default()
    });
    assert_eq!(
        face(vec![by_other, reader()]).err().as_deref(),
        Some("engine:linked exile of a payment")
    );
}

/// CR 607.2a: a face whose reader is `Library::MayPlayLinked` also links its exiles.
#[test]
fn may_play_linked_makes_exiles_write_its_link() {
    let permit = untargeted(Effect::Library(Box::new(Library::MayPlayLinked {
        link: 2,
        until: PlayUntil::ThisTurn,
        cast_only: false,
        owned: true,
    })));
    let row = face(vec![exile_target(), permit]).unwrap();
    assert_eq!(
        ops(&row, 0),
        text(
            "EXILE r0
LINK r0, #2
RET"
        )
    );
}

/// "Create `count` tokens."
fn create(count: i32) -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(count),
        who: PlayerRef::You,
        face: TokenFace {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            ..TokenFace::default()
        },
    }))
}

/// "Destroy each token created with this", and `more` of it.
fn destroy_created(more: Vec<Filter>) -> Effect {
    let mut all = vec![Filter::CreatedWith, Filter::Token];
    all.extend(more);
    Effect::Destroy(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(all),
    })
}

fn does(effects: Vec<Effect>) -> Ability {
    activated(Body {
        effects,
        ..Body::default()
    })
}

/// CR 607.2c: a face that asks for the tokens created with it links each one it creates, and no other face does.
#[test]
fn a_creation_links_each_token_only_where_an_ability_asks() {
    let made = |row: &Row| {
        let link = |o: &&gx_prog::op::d02_ir_program_filters::Op| o.is(gx_prog::op::Opcode::Link);
        let of: Vec<u16> = row.abilities[0].ops.iter().filter(link).map(|o| o.b).collect();
        of
    };
    let row = face(vec![does(vec![create(2)]), does(vec![destroy_created(vec![])])]).unwrap();
    assert_eq!(made(&row), [gx_prog::enter::CREATED_WITH_LINK]);
    let row = face(vec![does(vec![create(2)])]).unwrap();
    assert_eq!(made(&row), []);
}

/// CR 607.2c: one bit of a candidate holds one mark, so a second one beside it refuses by name; so does a face that
/// creates none, a creation inside a choice, and a trigger on such a token.
#[test]
fn what_no_link_can_answer_refuses_by_name() {
    let beside = |f: Filter| {
        let asks = does(vec![destroy_created(vec![f])]);
        face(vec![does(vec![create(1)]), asks]).err()
    };
    let clash = Some("engine:filter two marks of one bit".to_string());
    assert_eq!(beside(Filter::HasDealtDamage { combat: false }), clash);
    assert_eq!(beside(Filter::AttackedLastTurn { yours: false }), clash);
    assert_eq!(beside(Filter::ExiledWith { link: 0 }), clash);
    assert_eq!(beside(Filter::Tapped), None);
    let none = face(vec![does(vec![destroy_created(vec![])])]).err();
    let want = "engine:exiled with the source by no instruction of its face";
    assert_eq!(none.as_deref(), Some(want));
}
