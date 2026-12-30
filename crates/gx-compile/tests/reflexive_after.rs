//! A reflexive trigger after a move, a discard, a mill, a draw, a token or a
//! sacrifice of this (CR 603.12, 608.2c): the instruction writes the register
//! the trigger's guard reads, and the kinds that do not refuse by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Carries, Counter, Destination, Effect, Mana, Recipient};
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::library::Library;
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

/// The index that names what the instruction a reflexive trigger follows moved (`routine::reflexive::CARRIED`).
const CARRIED: u8 = u8::MAX;

/// `step`, then a reflexive trigger with an empty body, inside a `May`.
fn after(step: Effect) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::May(vec![
            step,
            Effect::Reflexive {
                after: 0,
                body: Box::new(Body::default()),
            },
        ])],
        ..Default::default()
    }
}

/// The opcodes `body` compiles to.
fn ops(body: &Body) -> Result<Vec<Opcode>, String> {
    let c = compile(body, &Subtypes::default())?;
    Ok(c.ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok().map(|i| i.op))
        .collect())
}

/// Whether `want` occurs in `ops` in this order, not necessarily adjacent.
fn in_order(ops: &[Opcode], want: &[Opcode]) -> bool {
    let mut it = ops.iter();
    want.iter().all(|w| it.any(|o| o == w))
}

/// The guard every kind ends in: a jump on the register, then `REFLEX`.
const GUARDED: [Opcode; 3] = [Opcode::JumpIf, Opcode::Jump, Opcode::Reflex];

#[test]
fn a_move_is_counted_before_the_guard() {
    // CR 603.12, 608.2c: the reflexive trigger follows only a move that was done.
    let body = after(Effect::Move(
        ObjSet::One(ObjRef::Source),
        Destination::Exile,
    ));
    let ops = ops(&body).expect("a move before a reflexive trigger compiles");
    let want = [Opcode::MoveSet, Opcode::CountSet];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_discard_is_measured_before_the_guard() {
    // CR 701.9a, 603.12: a multi-card discard measures the cards that left every hand.
    let body = after(Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::One(PlayerRef::You),
        count: Value::Fixed(2),
        random: false,
    })));
    let ops_two = ops(&body).expect("a multi-card discard before a reflexive trigger compiles");
    let want = [Opcode::Count, Opcode::Discard, Opcode::Count, Opcode::Sub, Opcode::Le];
    assert!(in_order(&ops_two, &want), "{ops_two:?}");
    assert!(in_order(&ops_two, &GUARDED), "{ops_two:?}");

    // CR 608.2d, 701.9a: an optional one-card discard inside `May` folds into
    // one up-to-one `CHOOSE_HAND` pick list with no `CHOOSE_MAY`.
    let one = after(Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::One(PlayerRef::You),
        count: Value::Fixed(1),
        random: false,
    })));
    let ops_one =
        ops(&one).expect("an optional one-card discard before a reflexive trigger compiles");
    assert!(!ops_one.contains(&Opcode::ChooseMay), "{ops_one:?}");
    assert!(
        in_order(
            &ops_one,
            &[Opcode::ChooseHand, Opcode::MoveSet, Opcode::CountSet]
        ),
        "{ops_one:?}"
    );
    assert!(in_order(&ops_one, &GUARDED), "{ops_one:?}");
}

#[test]
fn sacrificing_this_is_counted_before_the_guard() {
    // CR 701.21a, 603.12: the source in the graveyard says it was sacrificed.
    let body = after(Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::One(ObjRef::Source),
        one: false,
    });
    let ops = ops(&body).expect("a sacrifice of this before a reflexive trigger compiles");
    let want = [Opcode::MoveSet, Opcode::CountSet];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_mill_is_counted_before_the_guard() {
    // CR 701.17b, 603.12: as many cards as named reached the graveyard.
    let body = after(Effect::Mill(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(2),
    ));
    let ops = ops(&body).expect("a mill before a reflexive trigger compiles");
    let want = [Opcode::TakeTop, Opcode::CountSet, Opcode::MoveSet, Opcode::Le];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_draw_is_measured_before_the_guard() {
    // CR 121.2, 603.12: the draws of the turn say how many of them were made.
    let body = after(Effect::Draw(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(4),
    ));
    let ops = ops(&body).expect("a draw before a reflexive trigger compiles");
    let want = [Opcode::Draw, Opcode::Sub, Opcode::Le];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_token_is_counted_before_the_guard() {
    // CR 111.1, 608.2c, 603.12: the tokens that were made say it was done.
    let body = after(Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(1),
        who: PlayerRef::You,
        face: TokenFace::default(),
    })));
    let ops = ops(&body).expect("a token before a reflexive trigger compiles");
    let want = [Opcode::CollectNext, Opcode::CreateToken, Opcode::CountSet];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn one_token_made_has_a_trigger_for_each_that_came_of_it() {
    // CR 603.12, 614.6: only the tokens the creation right before the test names, and one trigger for each. An
    // instruction for two tokens has one trigger.
    let made = |n| {
        let body = after(Effect::CreateTokens(Box::new(CreateTokens {
            count: Value::Fixed(n),
            who: PlayerRef::You,
            face: TokenFace::default(),
        })));
        ops(&body).expect("tokens before a reflexive trigger compile")
    };
    let one = made(1);
    let at = one.iter().position(|&o| o == Opcode::CreateToken).unwrap();
    assert_eq!(one.get(at + 1), Some(&Opcode::SetOp), "{one:?}");
    let each = [Opcode::ForEachIn, Opcode::Reflex, Opcode::Next];
    assert!(one.windows(3).any(|w| w == each), "{one:?}");
    let two = made(2);
    let close = two.iter().position(|&o| o == Opcode::BatchClose).unwrap();
    assert_eq!(two.get(close + 1), Some(&Opcode::SetOp), "{two:?}");
    assert!(!two.contains(&Opcode::ForEachIn), "{two:?}");
    let five = made(5);
    let close = five.iter().position(|&o| o == Opcode::BatchClose).unwrap();
    assert_eq!(five.get(close + 1), Some(&Opcode::SetOp), "{five:?}");
    assert!(!five.contains(&Opcode::ForEachIn), "{five:?}");
}

#[test]
fn a_surveil_or_scry_is_done_whatever_the_library_holds() {
    // CR 701.22d, 701.25d: nothing asks how many cards the library holds.
    for act in [Library::Surveil, Library::Scry] {
        let body = after(Effect::Library(Box::new(act(PlayerRef::You, Value::Fixed(2)))));
        let ops = ops(&body).expect("a surveil or scry before a reflexive trigger compiles");
        assert!(!ops.contains(&Opcode::Count), "{ops:?}");
        assert!(in_order(&ops, &GUARDED), "{ops:?}");
    }
}

#[test]
fn a_shuffle_sets_done_before_the_guard() {
    // CR 701.24a, 603.12: shuffling your library performs the shuffle.
    let body = after(Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(
        PlayerRef::You,
    )))));
    let ops = ops(&body).expect("a shuffle before a reflexive trigger compiles");
    let want = [Opcode::Shuffle, Opcode::Load];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn added_mana_is_measured_before_the_guard() {
    // CR 106.3, 603.12: the pool before and after says mana was added.
    let body = after(Effect::AddMana(vec![(Mana::R, 1)]));
    let ops = ops(&body).expect("adding mana before a reflexive trigger compiles");
    let want = [
        Opcode::PoolCount,
        Opcode::AddMana,
        Opcode::PoolCount,
        Opcode::Sub,
    ];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn player_damage_is_measured_before_the_guard() {
    // CR 120.3a, 603.12: life before and after says damage was dealt.
    let body = after(Effect::Damage {
        to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
        amount: Value::Fixed(2),
    });
    let ops = ops(&body).expect("damage before a reflexive trigger compiles");
    let want = [Opcode::Get, Opcode::DealDamage, Opcode::Get, Opcode::Sub];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn removed_counters_are_measured_before_the_guard() {
    // CR 122.1, 603.12: counters before and after say all N were removed.
    let body = after(Effect::RemoveCounters(
        ObjSet::One(ObjRef::Source),
        Counter::PlusOne,
        Value::Fixed(2),
    ));
    let ops = ops(&body).expect("removing counters before a reflexive trigger compiles");
    let want = [
        Opcode::CountCounters,
        Opcode::RemoveCounters,
        Opcode::CountCounters,
        Opcode::Sub,
        Opcode::Le,
    ];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn a_tap_is_tested_before_and_after_the_guard() {
    // CR 701.26a, 603.12: untapped before and tapped after says it was tapped.
    let body = after(Effect::Tap(ObjSet::One(ObjRef::Source)));
    let ops = ops(&body).expect("a tap before a reflexive trigger compiles");
    let want = [Opcode::Test, Opcode::Tap, Opcode::Test, Opcode::Mul];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn an_attachment_is_counted_before_and_after_it() {
    // CR 603.12, 701.3b: attached to it before is not becoming attached.
    let body = after(Effect::Attach {
        what: ObjRef::Source,
        to: ObjRef::Target(0),
    });
    let ops = ops(&body).expect("an attachment before a reflexive trigger compiles");
    let want = [Opcode::Count, Opcode::AttachTo, Opcode::Count, Opcode::Sub];
    assert!(in_order(&ops, &want), "{ops:?}");
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
}

#[test]
fn one_object_of_the_text_before_goes_along() {
    // CR 603.12, 608.2c: "that creature" is a target of the ability that puts the trigger.
    let along = |carries| {
        ops(&Body {
            effects: vec![
                Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                Effect::Reflexive {
                    after: 0,
                    body: Box::new(Body {
                        carries,
                        ..Body::default()
                    }),
                },
            ],
            ..Default::default()
        })
        .expect("a trigger with an object along compiles")
    };
    let want = [Opcode::SetOp, Opcode::SetAdd, Opcode::Reflex];
    assert!(in_order(&along(Carries::Object(ObjRef::Target(0))), &want));
    assert!(!in_order(&along(Carries::Nothing), &want));
}

#[test]
fn a_gift_is_asked_for_only_while_it_can_be_made() {
    // CR 608.2d: the count of the permanent there comes before the question.
    let ops = ops(&Body {
        effects: vec![Effect::May(vec![Effect::GainControlThen(
            PlayerRef::Target(0),
            ObjRef::Target(1),
            Vec::new(),
        )])],
        ..Default::default()
    })
    .expect("a gift that may be made compiles");
    assert!(in_order(&ops, &[Opcode::Count, Opcode::JumpIf, Opcode::ChooseMay]), "{ops:?}");
}

#[test]
fn other_shapes_refuse_by_name() {
    // A mill of every player has no one set to count.
    let all = after(Effect::Mill(PlayerSet::All, Value::Fixed(2)));
    assert_eq!(ops(&all).unwrap_err(), "engine:reflexive after Mill");
    // A random discard, another player's discard, a move that shuffles in.
    let random = after(Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::One(PlayerRef::You),
        count: Value::Fixed(1),
        random: true,
    })));
    assert_eq!(ops(&random).unwrap_err(), "engine:reflexive after Discard");
    let other = after(Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::All,
        count: Value::Fixed(1),
        random: false,
    })));
    assert_eq!(ops(&other).unwrap_err(), "engine:reflexive after Discard");
    // A draw by every player has no one hand to read.
    let every = after(Effect::Draw(PlayerSet::All, Value::Fixed(1)));
    assert_eq!(ops(&every).unwrap_err(), "engine:reflexive after Draw");
    let shuffled = after(Effect::Move(
        ObjSet::One(ObjRef::Source),
        Destination::LibraryShuffled,
    ));
    assert_eq!(ops(&shuffled).unwrap_err(), "engine:reflexive after Move");
}

/// A sacrifice of `count` creatures you choose, then "when you do, gain life" of `reads`.
fn life_after_sacrifice(count: u8, reads: Value) -> Result<Vec<Opcode>, String> {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Any,
    };
    let players = PlayerSet::One(PlayerRef::You);
    let step = match count {
        1 => Effect::Sacrifice {
            players,
            set,
            one: true,
        },
        count => Effect::SacrificeN {
            players,
            set,
            count,
        },
    };
    let mut body = after(step);
    if let Effect::May(steps) = &mut body.effects[0]
        && let Effect::Reflexive { body, .. } = &mut steps[1]
    {
        body.effects = vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), reads)];
    }
    ops(&body)
}

/// CR 603.12, 608.2h: the number a reflexive trigger reads of the object sacrificed is taken
/// before the object moves; one number goes along, of one object.
#[test]
fn a_number_of_the_sacrificed_object_is_read_before_it_moves() {
    let of = |p| Value::Expr(Box::new(Expr::Sum(p, ObjSet::Moved(CARRIED))));
    let ops = life_after_sacrifice(1, of(Prop::Power)).expect("one creature's power is carried");
    assert!(
        in_order(&ops, &[Opcode::Get, Opcode::Max, Opcode::MoveSet, Opcode::CountSet]),
        "{ops:?}"
    );
    assert!(in_order(&ops, &GUARDED), "{ops:?}");
    let two = Value::Expr(Box::new(Expr::Add(of(Prop::Power), of(Prop::Toughness))));
    assert_eq!(
        life_after_sacrifice(1, two).unwrap_err(),
        "engine:reflexive two numbers"
    );
    assert!(life_after_sacrifice(2, of(Prop::Power)).is_err());
}

/// A land whose activated ability does `step`, then may put a reflexive
/// trigger that returns "another target permanent card from your graveyard".
fn land_with(step: Effect) -> gx_ir::card::Card {
    use gx_ir::ability::{Ability, Limits};
    use gx_ir::effect::{Players, Target, TargetKind};
    use gx_ir::filter::{CardType, Filter, Zone};
    let another = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    let reflexive = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Graveyard),
            filter: another,
            players: Players::All,
        }],
        effects: vec![Effect::Move(
            ObjSet::One(ObjRef::Target(0)),
            Destination::Hand,
        )],
        ..Default::default()
    };
    gx_ir::card::Card {
        types: vec![CardType::Land],
        abilities: vec![Ability::Activated {
            cost: gx_ir::cost::Cost::default(),
            limits: Limits::default(),
            body: Body {
                effects: vec![Effect::May(vec![
                    step,
                    Effect::Reflexive {
                        after: 0,
                        body: Box::new(reflexive),
                    },
                ])],
                ..Default::default()
            },
        }],
        ..Default::default()
    }
}

/// The atom kinds of the reflexive trigger row's one target filter.
fn target_atoms(card: &gx_ir::card::Card) -> Vec<u8> {
    let r = gx_compile::layout::compile(card, &Subtypes::default()).expect("compiles");
    let row = r.triggers.last().expect("the reflexive trigger's row");
    let f = row.targets[0].filter;
    f.atoms[..usize::from(f.atoms_n)]
        .iter()
        .map(|a| a.kind)
        .collect()
}

#[test]
fn another_after_sacrificing_this_is_the_card_it_became() {
    use gx_prog::filter::atom;
    // CR 400.7, 603.12: the land that was sacrificed is a new object in the
    // graveyard, so "another" excludes that card, not the object that left.
    let sacrificed = land_with(Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::One(ObjRef::Source),
        one: false,
    });
    let kinds = target_atoms(&sacrificed);
    assert!(kinds.contains(&atom::SOURCE_CARD), "{kinds:?}");
    assert!(!kinds.contains(&atom::SOURCE), "{kinds:?}");
    // A source that did not move keeps the plain "this object" test.
    let tapped = target_atoms(&land_with(Effect::Tap(ObjSet::One(ObjRef::Source))));
    assert!(tapped.contains(&atom::SOURCE), "{tapped:?}");
    assert!(!tapped.contains(&atom::SOURCE_CARD), "{tapped:?}");
}

/// CR 107.1c, 603.12: tapping any number may be tapping none, and the trigger comes all the same; a
/// "you may" around it would let its controller choose none without the trigger, so it refuses.
#[test]
fn an_optional_tap_of_any_number_refuses() {
    let tap = Effect::Tap(ObjSet::ChosenUpTo(Box::new(gx_ir::filter::ChosenUpTo {
        player: PlayerRef::You,
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::Not(Box::new(Filter::Tapped)),
            ]),
        },
        n: u8::MAX,
    })));
    let optional = after(tap);
    let [Effect::May(steps)] = &optional.effects[..] else {
        panic!("one optional step");
    };
    let plain = Body {
        effects: steps.clone(),
        ..Default::default()
    };
    ops(&plain).expect("a tap of any number compiles");
    assert_eq!(
        ops(&optional).unwrap_err(),
        "compile:reflexive after an optional tap of any number"
    );
}
