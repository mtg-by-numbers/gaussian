//! Compiling `Effect::ChooseCards` (CR 608.2d, 400.3, 609.3): the chooser
//! picks cards of their own hand or graveyard with `CHOOSE_HAND`, whose seat
//! operand carries the count word (`n` in bits 8-12, "up to" in bit 13, the
//! graveyard in bit 14), and `MOVE_SET` moves them, or the put loop puts them
//! onto the battlefield.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, ChooseCards, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_prog::op::choose_hand;

fn cards(zone: Zone, player: PlayerRef) -> ObjSet {
    ObjSet::Zone {
        zone,
        players: Some(PlayerSet::One(player)),
        filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
    }
}

fn choose(player: PlayerRef, zone: Zone, n: u8, upto: bool, to: Option<Destination>) -> Effect {
    Effect::ChooseCards(Box::new(ChooseCards {
        player,
        set: cards(zone, player),
        n,
        upto,
        to,
        tapped: false,
    }))
}

fn compiled(e: Effect) -> Result<String, String> {
    let b = Body {
        targets: Vec::new(),
        effects: vec![e],
        ..Default::default()
    };
    routine::compile(&b, &Subtypes::default()).map(|r| format!("{:?}", r.ops))
}

fn text(s: &str) -> String {
    format!("{:?}", assemble_text(s).expect("expected text assembles"))
}

/// "Return a creature card from your graveyard to your hand": one card
/// (256), from the graveyard (16384), to the hand (zone 1).
#[test]
fn a_card_of_your_graveyard_moves_to_your_hand() {
    let got = compiled(choose(
        PlayerRef::You,
        Zone::Graveyard,
        1,
        false,
        Some(Destination::Hand),
    ));
    let want =
        text("ADD r0, ctx.controller, k10\nCHOOSE_HAND r0, #0, r0\nMOVE_SET s0, #1, #0\nRET");
    assert_eq!(got.as_deref(), Ok(want.as_str()));
}

/// "Target opponent exiles two cards from their hand": two cards (512) of
/// the target's hand, exiled with the exile cause (zone 5, cause 3).
#[test]
fn a_target_exiles_two_cards_of_their_hand() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![choose(
            PlayerRef::Target(0),
            Zone::Hand,
            2,
            false,
            Some(Destination::Exile),
        )],
        ..Default::default()
    };
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let ops: Vec<(u16, u16, u16, u16)> =
        got.ops.iter().map(|o| (o.code(), o.a, o.b, o.c)).collect();
    assert_eq!(got.words[10], choose_hand::pack(2, 2, choose_hand::HAND));
    assert_eq!(
        (ops[1].0, ops[1].1, ops[1].3),
        (0x3B, 0, ops[0].1),
        "{ops:?}"
    );
    assert_eq!(
        (ops[2].0, ops[2].1, ops[2].2, ops[2].3),
        (0x56, 0, 5, 3),
        "{ops:?}"
    );
}

/// "Up to two" sets bit 13: 512 + 8192 + 16384 from the graveyard.
#[test]
fn up_to_sets_the_up_to_bit() {
    let got = compiled(choose(
        PlayerRef::You,
        Zone::Graveyard,
        2,
        true,
        Some(Destination::Hand),
    ));
    let want =
        text("ADD r0, ctx.controller, k10\nCHOOSE_HAND r0, #0, r0\nMOVE_SET s0, #1, #0\nRET");
    assert_eq!(got.as_deref(), Ok(want.as_str()));
}

/// Onto the battlefield: the chosen cards enter in one batch under your
/// control (CR 110.2a).
#[test]
fn onto_the_battlefield_puts_each_card_in_one_batch() {
    let got = compiled(choose(PlayerRef::You, Zone::Graveyard, 1, false, None));
    let want = text(
        "ADD r0, ctx.controller, k10\nCHOOSE_HAND r0, #0, r0\nBATCH_OPEN\n\
         FOR_EACH_IN r1, s0, #6\nPUT_ONTO_BATTLEFIELD r1, ctx.controller, #0\nNEXT #3\n\
         BATCH_CLOSE\nRET",
    );
    assert_eq!(got.as_deref(), Ok(want.as_str()));
}

/// Putting two cards from hand on top or bottom of a library compiles to one
/// `CHOOSE_HAND`, one initial `MOVE_SET`, and the owner's ordering loop over
/// `s1` (`SEARCH` with `0x8000`, CR 401.4).
#[test]
fn several_cards_to_library_emit_order_loop() {
    let got_top = compiled(choose(
        PlayerRef::You,
        Zone::Hand,
        2,
        false,
        Some(Destination::LibraryTop),
    ));
    let want_top = text(
        "ADD r0, ctx.controller, k10\n\
         CHOOSE_HAND r0, #0, r0\n\
         MOVE_SET s0, #0, #0\n\
         COUNT_SET r1, s0, #0\n\
         LE r1, r1, #1\n\
         JUMP_IF r1, #28\n\
         SET_OP s1, s0, #1\n\
         LOAD r0, #33025\n\
         SEARCH r0, #11, ctx.controller\n\
         COUNT_SET r1, s0, #0\n\
         JUMP_IF_NOT r1, #22\n\
         SET_OP s1, s0, #3\n\
         MOVE_SET s0, #0, #0\n\
         BATCH_OPEN\n\
         FOR_EACH_IN r1, s0, #17\n\
         LOOK_AT r1, ctx.controller\n\
         NEXT #14\n\
         BATCH_CLOSE\n\
         COUNT_SET r1, s1, #0\n\
         LE r1, r1, #1\n\
         JUMP_IF r1, #22\n\
         JUMP #8\n\
         MOVE_SET s1, #0, #0\n\
         BATCH_OPEN\n\
         FOR_EACH_IN r1, s1, #27\n\
         LOOK_AT r1, ctx.controller\n\
         NEXT #24\n\
         BATCH_CLOSE\n\
         RET",
    );
    assert_eq!(got_top.as_deref(), Ok(want_top.as_str()));

    let got_bottom = compiled(choose(
        PlayerRef::You,
        Zone::Hand,
        3,
        false,
        Some(Destination::LibraryBottom),
    ));
    let want_bottom = text(
        "ADD r0, ctx.controller, k10\n\
         CHOOSE_HAND r0, #0, r0\n\
         MOVE_SET s0, #256, #0\n\
         COUNT_SET r1, s0, #0\n\
         LE r1, r1, #1\n\
         JUMP_IF r1, #28\n\
         SET_OP s1, s0, #1\n\
         LOAD r0, #33025\n\
         SEARCH r0, #11, ctx.controller\n\
         COUNT_SET r1, s0, #0\n\
         JUMP_IF_NOT r1, #22\n\
         SET_OP s1, s0, #3\n\
         MOVE_SET s0, #256, #0\n\
         BATCH_OPEN\n\
         FOR_EACH_IN r1, s0, #17\n\
         LOOK_AT r1, ctx.controller\n\
         NEXT #14\n\
         BATCH_CLOSE\n\
         COUNT_SET r1, s1, #0\n\
         LE r1, r1, #1\n\
         JUMP_IF r1, #22\n\
         JUMP #8\n\
         MOVE_SET s1, #256, #0\n\
         BATCH_OPEN\n\
         FOR_EACH_IN r1, s1, #27\n\
         LOOK_AT r1, ctx.controller\n\
         NEXT #24\n\
         BATCH_CLOSE\n\
         RET",
    );
    assert_eq!(got_bottom.as_deref(), Ok(want_bottom.as_str()));
}

/// The shapes the engine does not build refuse by name: a chooser bound by
/// "each player" (CR 101.4), a battlefield or exile set, an unsupported
/// library position, and a count past 31.
#[test]
fn the_shapes_not_built_refuse_by_name() {
    let top = Some(Destination::LibraryTop);
    assert!(compiled(choose(PlayerRef::You, Zone::Hand, 1, false, top)).is_ok());
    assert_eq!(
        compiled(choose(
            PlayerRef::You,
            Zone::Hand,
            2,
            false,
            Some(Destination::LibraryFromTop(2)),
        )),
        Err("engine:choose cards destination".into())
    );
    assert_eq!(
        compiled(choose(
            PlayerRef::Bound(0),
            Zone::Hand,
            1,
            false,
            Some(Destination::Exile)
        )),
        Err("engine:each player chooses cards".into())
    );
    let mut x = ChooseCards {
        player: PlayerRef::You,
        set: cards(Zone::Exile, PlayerRef::You),
        n: 1,
        upto: false,
        to: Some(Destination::Hand),
        tapped: false,
    };
    assert_eq!(
        compiled(Effect::ChooseCards(Box::new(x.clone()))),
        Err("engine:choose cards set".into())
    );
    x.set = cards(Zone::Graveyard, PlayerRef::You);
    x.n = 32;
    assert_eq!(
        compiled(Effect::ChooseCards(Box::new(x))),
        Err("engine:choose cards count".into())
    );
}

/// "Each player puts a card from their hand somewhere": every seat chooses in
/// turn order into one gathered set, then one `MOVE_SET` moves them all
/// (CR 101.4, 608.2d); several cards into a library refuse by name.
#[test]
fn each_player_chooses_then_all_the_cards_move_at_once() {
    let each = |n: u8, to: Destination, seats: Seats| {
        Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats,
            body: vec![choose(PlayerRef::Bound(0), Zone::Hand, n, false, Some(to))],
        }))
    };
    let got = compiled(each(1, Destination::LibraryTop, Seats::All));
    let want = text(
        "SET_OP s1, s1, #0\n\
         FOR_EACH_SEAT r0, #0, #6\n\
         ADD r1, r0, k10\n\
         CHOOSE_HAND r0, #0, r1\n\
         SET_OP s1, s0, #2\n\
         NEXT #1\n\
         MOVE_SET s1, #0, #0\n\
         RET",
    );
    assert_eq!(got.as_deref(), Ok(want.as_str()));
    let opp = compiled(each(2, Destination::Exile, Seats::Opponents)).unwrap();
    assert!(opp.contains("opcode: 59"));
    assert_eq!(
        compiled(each(2, Destination::LibraryTop, Seats::All)),
        Err("engine:each player orders chosen cards".into())
    );
}

/// "Each player puts a creature card from their hand or graveyard onto the
/// battlefield": every seat's pick waits in a set register while the next seat
/// chooses, then one batch puts them all under their owners (CR 101.4, 603.2);
/// no put sits inside the seat loop. A host to attach to keeps the loop.
#[test]
fn each_player_chooses_then_all_the_cards_enter_in_one_batch() {
    let each = |zone: Zone, seats: Seats, tapped: bool, to: Option<Destination>| {
        let mut pick = choose(PlayerRef::Bound(0), zone, 1, true, to);
        if let Effect::ChooseCards(x) = &mut pick {
            x.tapped = tapped;
        }
        Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats,
            body: vec![pick],
        }))
    };
    // Opcodes: 8 `FOR_EACH_SEAT`, 10 `BATCH_OPEN`, 65 `PUT_ONTO_BATTLEFIELD`;
    // its `c` is the flags: 32 under the owner, 1 tapped.
    for zone in [Zone::Hand, Zone::Graveyard] {
        let got = compiled(each(zone, Seats::All, false, None)).unwrap();
        let (put, seats) = (got.find("opcode: 65,"), got.find("opcode: 8,"));
        assert!(seats < put && put.is_some(), "the put follows the loop: {got}");
        assert_eq!(got.matches("opcode: 10,").count(), 1, "{got}");
        assert!(got.contains("opcode: 65, modes: 28, a: 0, b: 1, c: 32"), "{got}");
    }
    let tapped = compiled(each(Zone::Hand, Seats::Opponents, true, None)).unwrap();
    assert!(tapped.contains("opcode: 65, modes: 28, a: 0, b: 1, c: 33"), "{tapped}");
}

/// "Put a creature card from your hand or graveyard onto the battlefield": one
/// `CHOOSE_OBJS` pick list over both zones (mode `HAND_GRAVE`, owner the chooser),
/// then the put loop; never a choice per zone (CR 608.2d, 400.3).
#[test]
fn a_card_of_your_hand_or_graveyard_is_one_pick_list() {
    use gx_prog::op::choose_objs;
    let both = ObjSet::Union(vec![
        cards(Zone::Hand, PlayerRef::You),
        cards(Zone::Graveyard, PlayerRef::You),
    ]);
    let e = Effect::ChooseCards(Box::new(ChooseCards {
        player: PlayerRef::You,
        set: both,
        n: 1,
        upto: false,
        to: None,
        tapped: true,
    }));
    let b = Body {
        targets: Vec::new(),
        effects: vec![e],
        ..Default::default()
    };
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    assert_eq!(
        got.words.last().copied(),
        Some(choose_objs::pack(
            1,
            1,
            choose_objs::HAND_GRAVE | choose_objs::ENTER
        ))
    );
    let choices = got.ops.iter().filter(|o| o.code() == 0x3B).count();
    assert_eq!(choices, 0, "no per-zone CHOOSE_HAND");
    // The second zone is not a second set: a hand and another player's yard refuses.
    let other = ObjSet::Union(vec![
        cards(Zone::Hand, PlayerRef::You),
        cards(Zone::Graveyard, PlayerRef::Target(0)),
    ]);
    let e = Effect::ChooseCards(Box::new(ChooseCards {
        player: PlayerRef::You,
        set: other,
        n: 1,
        upto: false,
        to: None,
        tapped: false,
    }));
    let b = Body {
        targets: Vec::new(),
        effects: vec![e],
        ..Default::default()
    };
    assert!(routine::compile(&b, &Subtypes::default()).is_err());
}

/// "Put an Aura or Equipment card from your hand or graveyard onto the battlefield
/// attached to this": the one pick list, then `PUT_ATTACHED` to the source (CR
/// 303.4h, 608.2d); never a plain `PUT_ONTO_BATTLEFIELD` of the pick.
#[test]
fn a_pick_from_hand_or_graveyard_enters_attached() {
    use gx_prog::op::choose_objs;
    let both = ObjSet::Union(vec![
        cards(Zone::Hand, PlayerRef::You),
        cards(Zone::Graveyard, PlayerRef::You),
    ]);
    let e = Effect::ChooseCards(Box::new(ChooseCards {
        player: PlayerRef::You,
        set: both,
        n: 1,
        upto: false,
        to: Some(Destination::BattlefieldAttached(ObjRef::Source)),
        tapped: false,
    }));
    let b = Body {
        targets: Vec::new(),
        effects: vec![e],
        ..Default::default()
    };
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    assert_eq!(
        got.words.last().copied(),
        Some(choose_objs::pack(
            1,
            1,
            choose_objs::HAND_GRAVE | choose_objs::ENTER
        ))
    );
    use gx_prog::op::{Instr, Opcode};
    let ops: Vec<Opcode> = got
        .ops
        .iter()
        .map(|o| Instr::decode(*o).unwrap().op)
        .collect();
    let n = |op: Opcode| ops.iter().filter(|o| **o == op).count();
    assert_eq!((n(Opcode::PutAttached), n(Opcode::PutOntoBattlefield)), (1, 0));
}

#[test]
fn pick_before_counter_attacking_or_attached_put_marks_enter() {
    use gx_ir::effect::{AttachHost, Counter, KEPT, Pick, Share};
    use gx_ir::library::{Chosen, Library};
    use gx_ir::value::Value;
    let pick = || {
        Effect::Pick(Box::new(Pick {
            by: PlayerRef::You,
            from: cards(Zone::Graveyard, PlayerRef::You),
            also: Vec::new(),
            share: Share::Apart,
            whole: None,
            n: Some(Value::Fixed(1)),
            up_to: true,
            at_random: false,
            rule: None,
            keep: KEPT,
            rest: None,
            each: None,
            pile: false,
            votes: false,
        }))
    };
    let nexts = [
        Effect::PutOntoBattlefieldWithCounters {
            set: ObjSet::Moved(KEPT),
            controller: PlayerRef::You,
            tapped: false,
            counter: Counter::PlusOne,
            count: Value::Fixed(1),
        },
        Effect::Library(Box::new(Library::PutAttacking {
            from: Chosen::Set(ObjSet::Moved(KEPT)),
            controller: PlayerRef::You,
            tapped: true,
            counters: None,
            at: None,
            walker: false,
        })),
        Effect::PutAttached {
            set: ObjSet::Moved(KEPT),
            controller: PlayerRef::You,
            host: AttachHost::Object(ObjRef::Source),
        },
    ];
    for put in nexts {
        let b = Body {
            effects: vec![pick(), put],
            ..Default::default()
        };
        let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
        assert!(
            got.words.iter().any(|&w| choose_hand::enters(w)),
            "expected choose_hand::ENTER in {:?}",
            got.words
        );
    }
    // `May([Pick(1), PutOntoBattlefieldWithCounters])` folds into one up-to-one pick with `ENTER`.
    let may_pick = Effect::May(vec![
        Effect::Pick(Box::new(Pick {
            by: PlayerRef::You,
            from: cards(Zone::Graveyard, PlayerRef::You),
            also: Vec::new(),
            share: Share::Apart,
            whole: None,
            n: Some(Value::Fixed(1)),
            up_to: false,
            at_random: false,
            rule: None,
            keep: KEPT,
            rest: None,
            each: None,
            pile: false,
            votes: false,
        })),
        Effect::PutOntoBattlefieldWithCounters {
            set: ObjSet::Moved(KEPT),
            controller: PlayerRef::You,
            tapped: false,
            counter: Counter::PlusOne,
            count: Value::Fixed(1),
        },
    ]);
    let got = routine::compile(
        &Body {
            effects: vec![may_pick],
            ..Default::default()
        },
        &Subtypes::default(),
    )
    .expect("compiles");
    assert!(
        got.words.iter().any(|&w| choose_hand::enters(w)),
        "expected choose_hand::ENTER in {:?}",
        got.words
    );
    assert!(
        !got.ops
            .iter()
            .any(|o| gx_prog::op::Instr::decode(*o).unwrap().op == gx_prog::op::Opcode::ChooseMay),
        "expected no CHOOSE_MAY before folded pick"
    );
}
