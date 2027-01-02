//! Compilation of battlefield replacement and prevention definitions
//! (`gx_compile::replace`, CR 614.1, 614.1a, 615.1): the two `gx_ir` variants
//! become the `ReplDef` row codes `gx-view::repl_index` reads, in printed
//! order, and a card with none carries an empty list.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::replace::{DIE, ProgFilters, ReplDef, class, filter, flags, kind, qual, routine};
use gx_ir::enter::{Changed, Entering};
use gx_ir::ability::{Ability, CounterRider, DamageClass, Repl};
use gx_ir::card::Card;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::shield::{DamageEdit, DamageHow, FromThen};

/// All combat damage to this is prevented (CR 615.1, 510.2).
fn no_combat_damage() -> Repl {
    Repl::PreventDamage {
        sources: Filter::Any,
        objects: Filter::SameObject(ObjRef::Source),
        players: None,
        kind: DamageClass::Combat,
    }
}

fn row(abilities: Vec<Ability>) -> Vec<ReplDef> {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities,
        ..Card::default()
    };
    compile(&card, &Subtypes::default())
        .expect("the card compiles")
        .repl
}

/// CR 615.1, 510.2: "prevent all combat damage that would be dealt to this
/// permanent" is one prevention row, combat damage only, affected the source.
#[test]
fn prevent_combat_damage_to_self_compiles() {
    assert_eq!(
        row(vec![Ability::Replacement(no_combat_damage())]),
        vec![ReplDef {
            kind: kind::DAMAGE_DEALT,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL),
            affected: filter::SELF,
            source: filter::ANY,
        }]
    );
}

/// CR 614.1a: "if you would gain life, you gain that much plus N instead" is
/// one modified-amount row, affected the source's controller.
#[test]
fn gain_life_plus_compiles() {
    assert_eq!(
        row(vec![Ability::Replacement(Repl::GainLifePlus(1))]),
        vec![ReplDef {
            kind: kind::GAIN_LIFE,
            zq: 0,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ADD, 1),
            affected: filter::YOU,
            source: filter::ANY,
        }]
    );
    assert_eq!(
        row(vec![Ability::Replacement(Repl::GainLifePlus(3))])[0].routine,
        routine::code(routine::ADD, 3)
    );
}

/// CR 614.1a, 111.1: "twice that many tokens" is one row on a token creation
/// (`qual::CREATED`) of the controller, or of anyone, repeating the row `n` times.
#[test]
fn tokens_times_compiles() {
    for (r, affected) in [
        (Repl::TokensTimes(2), filter::YOU),
        (Repl::AnyTokensTimes(2), filter::ANY),
    ] {
        assert_eq!(
            row(vec![Ability::Replacement(r)]),
            vec![ReplDef {
                kind: kind::ZONE_MOVE,
                zq: 1,
                qualifier: qual::CREATED,
                class: class::OTHER,
                flags: 0,
                routine: routine::code(routine::REPEAT, 2),
                affected,
                source: filter::ANY,
            }]
        );
    }
}

/// CR 614.1a, 111.1: a token rider is a creation row of the controller whose
/// `REPEAT` argument carries its mode bits and its rider index; the next rider
/// takes the next index, an exile rider's included.
#[test]
fn token_change_compiles_with_rider_indices() {
    let face = || {
        Box::new(gx_ir::tokens::CreateTokens {
            count: gx_ir::value::Value::Fixed(1),
            who: gx_ir::filter::PlayerRef::You,
            face: gx_ir::tokens::TokenFace::default(),
        })
    };
    let defs = row(vec![
        Ability::Replacement(Repl::TokensChange {
            token: face(),
            instead: false,
        }),
        Ability::Replacement(Repl::TokensChange {
            token: face(),
            instead: true,
        }),
    ]);
    let code = |mode: u16, rider: u16| routine::code(routine::REPEAT, mode | rider);
    assert_eq!(defs[0].routine, code(routine::TOKEN_PLUS, 0));
    assert_eq!(defs[1].routine, code(routine::TOKEN_SWAP, 1));
    assert!(
        defs.iter()
            .all(|d| d.qualifier == qual::CREATED && d.affected == filter::YOU)
    );
}

/// CR 614.1a, 111.1: a kind-limited token replacement keeps its rider row but
/// names the token kind under you as its affected side; "that many" sets the
/// rider's bit and a plain kind-less wrapper keeps `YOU`.
#[test]
fn token_change_of_a_kind_compiles() {
    let face = || {
        Box::new(gx_ir::tokens::CreateTokens {
            count: gx_ir::value::Value::Fixed(1),
            who: gx_ir::filter::PlayerRef::You,
            face: gx_ir::tokens::TokenFace::default(),
        })
    };
    let of = |kind: gx_ir::filter::Filter, that_many: bool| {
        Ability::Replacement(Repl::TokensOf {
            kind: Box::new(kind),
            that_many,
            change: Box::new(Repl::TokensChange {
                token: face(),
                instead: false,
            }),
        })
    };
    let defs = row(vec![
        of(
            gx_ir::filter::Filter::Type(gx_ir::filter::CardType::Creature),
            false,
        ),
        of(gx_ir::filter::Filter::Any, true),
    ]);
    assert_eq!(
        defs[0].routine,
        routine::code(routine::REPEAT, routine::TOKEN_PLUS)
    );
    assert!(defs[0].affected & filter::PROGRAM != 0);
    let many = routine::TOKEN_PLUS | routine::TOKEN_THAT_MANY | 1;
    assert_eq!(defs[1].routine, routine::code(routine::REPEAT, many));
    assert_eq!(defs[1].affected, filter::YOU);
}

/// CR 614.1a, 616.1: an optional token replacement is one optional "instead"
/// rider row for each face, in the order of its faces.
#[test]
fn optional_token_replacement_compiles_one_optional_row_for_each_face() {
    let face = || {
        Box::new(gx_ir::tokens::CreateTokens {
            count: gx_ir::value::Value::Fixed(1),
            who: gx_ir::filter::PlayerRef::You,
            face: gx_ir::tokens::TokenFace::default(),
        })
    };
    let defs = row(vec![
        Ability::Replacement(Repl::TokensChange {
            token: face(),
            instead: false,
        }),
        Ability::Replacement(Repl::TokensMay(vec![face(), face()])),
    ]);
    assert_eq!(defs.len(), 3);
    let swap = |rider: u16| routine::code(routine::REPEAT, routine::TOKEN_SWAP | rider);
    assert_eq!((defs[1].routine, defs[2].routine), (swap(1), swap(2)));
    assert_eq!(defs[0].flags, 0);
    assert!(
        defs[1..]
            .iter()
            .all(|d| d.flags == 1 && d.affected == filter::YOU)
    );
}

/// CR 614.1a, 614.5, 111.2: a "one of each" replacement is one row, which names its first face
/// and how many follow it; the next rider of the card takes the index past all of them.
#[test]
fn one_of_each_token_replacement_compiles_one_row() {
    let face = || {
        Box::new(gx_ir::tokens::CreateTokens {
            count: gx_ir::value::Value::Fixed(1),
            who: gx_ir::filter::PlayerRef::You,
            face: gx_ir::tokens::TokenFace::default(),
        })
    };
    let each = |n: usize| {
        Ability::Replacement(Repl::TokensEach {
            kind: Box::new(gx_ir::filter::Filter::Subtype("Food".into())),
            tokens: (0..n).map(|_| face()).collect(),
        })
    };
    let defs = row(vec![each(3), each(2)]);
    assert_eq!(defs.len(), 2);
    let code = |first: u16, more: u16| {
        let arg = routine::TOKEN_EACH | more << routine::EACH_MORE | first;
        routine::code(routine::REPEAT, arg)
    };
    assert_eq!(defs[0].routine, code(0, 2));
    assert_eq!(defs[1].routine, code(3, 1));
    assert!(defs.iter().all(|d| d.affected != filter::YOU));
}

/// A face keeps its definitions in printed order and a face with none keeps
/// an empty list.
#[test]
fn definitions_keep_print_order() {
    let defs = row(vec![
        Ability::Replacement(Repl::GainLifePlus(2)),
        Ability::Keyword(gx_ir::keyword::Keyword::Flying),
        Ability::Replacement(no_combat_damage()),
    ]);
    assert_eq!(defs.len(), 2);
    assert_eq!(defs[0].kind, kind::GAIN_LIFE);
    assert_eq!(defs[1].kind, kind::DAMAGE_DEALT);
    assert!(row(Vec::new()).is_empty());
    assert_eq!(routine::code(routine::ADD, 0xFFF), 0x4FFF);
}

/// CR 614.1, 615.1: the filters the fixed table names keep their codes and add
/// no row; any other compiles onto the next row, named by a program code.
#[test]
fn a_program_filter_takes_the_next_row() {
    let st = Subtypes::default();
    let mut rows = Vec::new();
    let mut pf = ProgFilters::new(&st, &mut rows);
    assert_eq!(pf.code(&Filter::Any), Ok(filter::ANY));
    assert_eq!(
        pf.code(&Filter::SameObject(ObjRef::Source)),
        Ok(filter::SELF)
    );
    assert_eq!(
        pf.code(&Filter::SameObject(ObjRef::AttachedToSource)),
        Ok(filter::HOST)
    );
    let artifact = Filter::Type(CardType::Artifact);
    let yours = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    assert_eq!(pf.code(&artifact), Ok(filter::PROGRAM));
    assert_eq!(pf.code(&yours), Ok(filter::PROGRAM | 1));
    assert_eq!(rows.len(), 2);
}

/// A filter that reads what the replacement probe does not fill refuses by
/// name, and adds no row: it never silently matches nothing.
#[test]
fn a_program_filter_that_reads_an_unfilled_value_refuses() {
    let st = Subtypes::default();
    let mut rows = Vec::new();
    let mut pf = ProgFilters::new(&st, &mut rows);
    let defending = Filter::Controller(Relation::DefendingPlayerOfSource);
    assert!(pf.code(&defending).is_err());
    assert!(rows.is_empty());
}

fn compile_repl(r: Repl) -> Result<Vec<ReplDef>, String> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Replacement(r)],
        ..Card::default()
    };
    compile(&card, &Subtypes::default()).map(|row| row.repl)
}

/// CR 614.1a, 609.7: a source filter no fixed code names is a program row, the
/// objects and the players of the one effect are one entry, so it applies once
/// to damage redirected between them (CR 614.5), and "another" stays in the
/// source row.
#[test]
fn a_damage_plus_over_objects_and_players_is_one_row_holding_both() {
    let rows = compile_repl(Repl::DamagePlus {
        sources: Filter::AllOf(vec![
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ]),
        objects: Filter::Controller(Relation::Opponent),
        players: PlayerSet::Opponents(PlayerRef::You),
        kind: DamageClass::Any,
        amount: 1,
    })
    .expect("compiles");
    let codes: Vec<_> = rows.iter().map(|d| (d.affected, d.source)).collect();
    // The union code: the player relation's offset from `PLAYER_YOU` in bits 10
    // and 11, bit 9 for a program row, the objects' row number below it.
    let players = filter::PLAYER_OPPONENT - filter::PLAYER_YOU;
    let both = filter::UNION_BASE | players << 10 | 1 << 9 | 1;
    assert_eq!(codes, [(both, filter::PROGRAM)]);
    assert!(
        rows.iter()
            .all(|d| d.routine == routine::code(routine::ADD, 1))
    );
}

/// CR 113.7a, 608.2h, 609.7: a damage source that has left is read from its
/// last-known characteristics, so a source filter that reads the state it does
/// not keep refuses by name; as the recipients, which are live, it compiles.
#[test]
fn a_source_filter_that_reads_state_a_departed_source_lacks_refuses() {
    let prevent = |sources, objects| {
        compile_repl(Repl::PreventDamage {
            sources,
            objects,
            players: None,
            kind: DamageClass::Any,
        })
    };
    let me = Filter::SameObject(ObjRef::Source);
    for f in [Filter::Tapped, Filter::AttackedThisTurn, Filter::Enchanted] {
        let want = Err("engine:damage source reads state of a source that has left".to_string());
        assert_eq!(
            prevent(Filter::Not(Box::new(f.clone())), me.clone()),
            want,
            "{f:?}"
        );
    }
    for f in [Filter::EnteredThisTurn, Filter::Attacking] {
        assert!(prevent(f, me.clone()).is_ok());
    }
    assert!(prevent(Filter::Any, Filter::Tapped).is_ok());
}

/// CR 615.1, 615.5: a prevention with a counter rider is one row.
#[test]
fn prevention_with_counters_compiles() {
    let others = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    let cases = [
        (
            Filter::SameObject(ObjRef::Source),
            DamageClass::Any,
            CounterRider::RemoveOne,
            (qual::ANY, filter::SELF, routine::ALL_REMOVE_COUNTER),
        ),
        (
            others,
            DamageClass::Noncombat,
            CounterRider::PutPerPrevented,
            (
                qual::NONCOMBAT,
                filter::OTHER_CREATURE_YOU,
                routine::ALL_PUT_COUNTERS,
            ),
        ),
    ];
    for (objects, kind, rider, (qualifier, affected, arg)) in cases {
        let got = row(vec![Ability::Replacement(Repl::PreventDamageCounters {
            objects,
            kind,
            rider,
        })]);
        assert_eq!(
            got,
            vec![ReplDef {
                kind: kind::DAMAGE_DEALT,
                zq: 0,
                qualifier,
                class: class::OTHER,
                flags: flags::PREVENTION,
                routine: routine::code(routine::PREVENT, arg),
                affected,
                source: filter::ANY,
            }]
        );
    }
}

/// CR 614.1a, 615.1: the combat-only doubler and the halved prevention are one
/// damage row each, with the qualifier and routine of the change; "creatures enter
/// tapped" is an entering row over a compiled filter (CR 614.12).
#[test]
fn damage_edits_and_a_filtered_entering_row_compile() {
    let edit = |how, kind| {
        Ability::Replacement(Repl::DamageEdit(Box::new(DamageEdit {
            sources: Filter::SameObject(ObjRef::AttachedToSource),
            objects: Some(Filter::Any),
            players: Some(PlayerSet::All),
            kind,
            how,
        })))
    };
    let times = row(vec![edit(DamageHow::Times(2), DamageClass::Combat)]);
    let [t] = times.as_slice() else {
        panic!("one row")
    };
    assert_eq!(
        (t.qualifier, t.source, t.flags, t.routine),
        (
            qual::COMBAT,
            filter::HOST,
            0,
            routine::code(routine::MULTIPLY, 2)
        )
    );
    let half = row(vec![edit(DamageHow::PreventHalfUp, DamageClass::Any)]);
    let [h] = half.as_slice() else {
        panic!("one row")
    };
    assert_eq!(h.flags, flags::PREVENTION);
    assert_eq!(h.routine, routine::code(routine::PREVENT, routine::HALF_UP));
    let all_but = row(vec![edit(DamageHow::PreventAllBut(1), DamageClass::Any)]);
    let [b] = all_but.as_slice() else {
        panic!("one row")
    };
    assert_eq!(b.flags, flags::PREVENTION);
    assert_eq!(routine::all_but(b.routine), Some(1));
    let tapped = row(vec![Ability::Replacement(Changed::plain(Filter::Type(
        CardType::Creature,
    ), Entering::Tapped))]);
    let [e] = tapped.as_slice() else {
        panic!("one row")
    };
    assert!(e.affected & filter::PROGRAM != 0, "a program row: {e:?}");
    // What an entering object has not got yet is refused by name.
    let refused = compile(
        &Card {
            types: vec![CardType::Artifact],
            abilities: vec![Ability::Replacement(Changed::plain(Filter::Token, Entering::Tapped))],
            ..Card::default()
        },
        &Subtypes::default(),
    );
    assert!(refused.is_err());
}

/// CR 615.5, 122.1: "while it has a +1/+1 counter" puts the test on a program
/// row of the affected filter, and "that many" removes by the damage.
#[test]
fn prevention_while_it_has_a_counter_names_a_program_row() {
    let objects = Filter::AllOf(vec![
        Filter::SameObject(ObjRef::Source),
        Filter::Counters {
            kind: gx_ir::effect::Counter::PlusOne,
            cmp: gx_ir::value::Cmp::Gt,
            value: gx_ir::value::Value::Fixed(0),
        },
    ]);
    let rows = compile_repl(Repl::PreventDamageCounters {
        objects,
        kind: DamageClass::Any,
        rider: CounterRider::RemoveThatMany,
    })
    .expect("compiles");
    let [r] = rows.as_slice() else {
        panic!("one row: {rows:?}")
    };
    assert_eq!(
        r.routine,
        routine::code(routine::PREVENT, routine::ALL_REMOVE_THAT_MANY)
    );
    assert_eq!(r.affected, filter::PROGRAM);
    // A counter test on another object is not a recipient shape.
    let other = Filter::AllOf(vec![Filter::Type(CardType::Creature)]);
    assert!(
        compile_repl(Repl::PreventDamageCounters {
            objects: other,
            kind: DamageClass::Any,
            rider: CounterRider::RemoveOne,
        })
        .is_err()
    );
}

/// CR 615.5, 701.17a: "prevent that damage and each opponent mills that many
/// cards" is one prevention row affected any opponent, from a program row of
/// the source filter; the mill's count is the routine's argument. A count the
/// routine cannot hold and a source that reads a departed source's state refuse.
#[test]
fn prevention_from_your_source_then_each_opponent_mills_is_one_row() {
    let from = |sources: Filter, n: u8| {
        compile_repl(Repl::PreventDamageFrom {
            sources,
            kind: DamageClass::Any,
            then: FromThen::EachOpponentMills(n),
        })
    };
    let mine = Filter::Controller(Relation::You);
    let rows = from(mine.clone(), 2).expect("compiles");
    let [r] = rows.as_slice() else {
        panic!("one row: {rows:?}")
    };
    assert_eq!(r.routine, routine::code(routine::PREVENT, 0xFD2));
    assert_eq!(r.affected, filter::PLAYER_OPPONENT);
    assert_eq!(r.flags, flags::PREVENTION);
    assert_ne!(r.source, filter::ANY);
    assert!(from(mine.clone(), 0).is_err());
    assert!(from(mine, 10).is_err());
    assert!(from(Filter::Tapped, 1).is_err());
}

/// CR 615.1, 102.1, 500.1: "during your turn, prevent all damage dealt to you
/// (to this)" is the inner prevention's row with the turn-gated affected code;
/// another recipient refuses by name.
#[test]
fn a_prevention_during_your_turn_gates_its_recipient_code() {
    let inner = |objects, players| Repl::PreventDamage {
        sources: Filter::Any,
        objects,
        players,
        kind: DamageClass::Any,
    };
    let none = Filter::Not(Box::new(Filter::Any));
    let you = Some(PlayerSet::One(PlayerRef::You));
    for (r, want) in [
        (
            inner(none, you),
            gx_compile::replace::turn::PLAYER_YOU_ACTIVE,
        ),
        (
            inner(Filter::SameObject(ObjRef::Source), None),
            gx_compile::replace::turn::SELF_ACTIVE,
        ),
    ] {
        let rows = compile_repl(Repl::OnYourTurn(Box::new(r))).expect("compiles");
        let [d] = rows.as_slice() else {
            panic!("one row")
        };
        assert_eq!(
            (d.affected, d.source, d.flags),
            (want, filter::ANY, flags::PREVENTION)
        );
    }
    let host = inner(Filter::SameObject(ObjRef::AttachedToSource), None);
    assert!(compile_repl(Repl::OnYourTurn(Box::new(host))).is_err());
}

/// CR 614.17, 614.17b: a face says "can't move" with a printed definition or one its spell, an activated or a triggered
/// ability creates; that counters can't be put or removed counts too. A card that exiles instead and one that can't enter
/// say no such thing.
#[test]
fn a_row_knows_whether_it_forbids_a_move() {
    use gx_compile::replace::ENTER;
    use gx_ir::ability::TriggerEvent;
    let def = |class, zq| ReplDef {
        kind: kind::ZONE_MOVE,
        zq,
        qualifier: qual::ANY,
        class,
        flags: 0,
        routine: routine::code(routine::DROP, 0),
        affected: filter::ANY,
        source: filter::ANY,
    };
    let counters = |class, kind| ReplDef {
        kind,
        ..def(class, 0)
    };
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![
            Ability::Activated {
                cost: Default::default(),
                limits: Default::default(),
                body: Default::default(),
            },
            Ability::Triggered {
                event: TriggerEvent::BecomesBlocked(Filter::SameObject(ObjRef::Source)),
                body: Default::default(),
            },
        ],
        ..Card::default()
    };
    let plain = compile(&card, &Subtypes::default()).expect("the card compiles");
    assert!(!plain.cant_move());
    for (d, want) in [
        (def(class::CANT, DIE), true),
        (def(class::CANT, DIE | ENTER), true),
        (def(class::CANT, ENTER), false),
        (def(class::OTHER, DIE), false),
        (counters(class::CANT, kind::ADD_COUNTERS), true),
        (counters(class::CANT, kind::REMOVE_COUNTERS), true),
        (counters(class::OTHER, kind::ADD_COUNTERS), false),
        (counters(class::CANT, kind::GAIN_LIFE), false),
    ] {
        let mut rows = [plain.clone(), plain.clone(), plain.clone(), plain.clone()];
        rows[0].repl.push(d);
        rows[1].created.push(d);
        rows[2].abilities[0].created.push(d);
        rows[3].triggers[0].created.push(d);
        assert!(rows.iter().all(|r| r.cant_move() == want), "{d:?}");
    }
}

/// CR 119.3, 614.1a: a gain of life that becomes none is dropped, one that becomes a
/// loss is a `GAIN_INSTEAD` of the event's amount.
#[test]
fn a_gain_of_life_that_becomes_none_or_a_loss_compiles() {
    let of = |lose| {
        let players = PlayerSet::Opponents(PlayerRef::You);
        let d = compile_repl(Repl::GainLifeInstead { players, lose }).expect("compiles")[0];
        (d.kind, d.affected, d.routine)
    };
    let loss = routine::code(
        routine::GAIN_INSTEAD,
        gx_compile::replace::less::LOSE_THAT_MUCH,
    );
    let none = routine::code(routine::DROP, 0);
    assert_eq!(of(false), (kind::GAIN_LIFE, filter::OPPONENT, none));
    assert_eq!(of(true), (kind::GAIN_LIFE, filter::OPPONENT, loss));
}

/// CR 119.3, 614.1a: a loss of life made twice as much multiplies the `LoseLife` event of
/// the players it names, and of no other event.
#[test]
fn a_loss_of_life_made_twice_as_much_compiles() {
    let players = PlayerSet::Opponents(PlayerRef::You);
    let d = compile_repl(Repl::LoseLifeTimes { players, factor: 2 }).expect("compiles")[0];
    assert_eq!(d.kind, kind::LOSE_LIFE);
    assert_eq!(d.affected, filter::OPPONENT);
    assert_eq!(d.routine, routine::code(routine::MULTIPLY, 2));
    // CR 303.4b: the player the source is attached to.
    let players = PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source));
    let d = compile_repl(Repl::LoseLifeTimes { players, factor: 2 }).expect("compiles")[0];
    assert_eq!(d.affected, filter::PLAYER_ENCHANTED);
}

/// CR 614.1a: damage minus a number and damage halved are the adding and the
/// multiplying routine with the bit that turns them round.
#[test]
fn damage_that_becomes_less_compiles() {
    let of = |how| {
        compile_repl(Repl::DamageEdit(Box::new(DamageEdit {
            sources: Filter::Any,
            objects: Some(Filter::SameObject(ObjRef::Source)),
            players: None,
            kind: DamageClass::Any,
            how,
        })))
        .expect("compiles")[0]
            .routine
    };
    let less = gx_compile::replace::less::LESS;
    assert_eq!(
        of(DamageHow::Minus(1)),
        routine::code(routine::ADD, less | 1)
    );
    assert_eq!(
        of(DamageHow::HalfDown),
        routine::code(routine::MULTIPLY, less | 2)
    );
}

/// CR 104.2b, 121.6, 614.11: each thing a draw becomes is one row on the draw, and a
/// number of cards the row can't hold refuses by name.
#[test]
fn a_draw_that_becomes_something_else_compiles() {
    use gx_compile::replace::drawn;
    use gx_ir::ability::DrawnInstead;
    let of = |instead| {
        let players = PlayerSet::One(PlayerRef::You);
        let later = false;
        let r = Repl::DrawInstead {
            players,
            later,
            instead,
            optional: false,
        };
        compile_repl(r).map(|d| (d[0].kind, d[0].affected, d[0].routine))
    };
    let row = |form, arg| Ok((kind::DRAW, filter::YOU, routine::code(form, arg)));
    assert_eq!(of(DrawnInstead::Nothing), row(routine::DROP, 0));
    assert_eq!(of(DrawnInstead::Draw(2)), row(routine::REPEAT, 2));
    assert_eq!(
        of(DrawnInstead::Win),
        row(routine::GAIN_INSTEAD, drawn::WIN)
    );
    let both = drawn::AND_LOSE | 2 << 4 | 1;
    assert_eq!(
        of(DrawnInstead::DrawAndLose(2, 1)),
        row(routine::GAIN_INSTEAD, both)
    );
    let refused = Err("engine:replaced draw count".to_string());
    assert_eq!(of(DrawnInstead::Draw(8)), refused);
    assert_eq!(of(DrawnInstead::DrawAndLose(2, 16)), refused);
}

/// CR 614.11a: a replaced draw corrects a count of hand or library for the
/// earlier draws of its batch, and no comparison between the seats, which
/// refuses by name rather than read a stale hand on the second draw.
#[test]
fn a_replaced_draw_under_a_seat_comparison_is_refused() {
    use gx_ir::ability::DrawnInstead;
    use gx_ir::flow::{Cond, Measure};
    use gx_ir::value::{Cmp, Value};
    let hand = Filter::Zone(Zone::Hand);
    for (cond, name) in [
        (
            Cond::OpponentHasMore(Measure::Count(hand.clone())),
            "OPP_MORE_COUNT",
        ),
        (
            Cond::OpponentCount(hand.clone(), Cmp::Ge, Value::Fixed(6)),
            "OPP_COUNT",
        ),
    ] {
        let inner = Repl::DrawInstead {
            players: PlayerSet::One(PlayerRef::You),
            later: false,
            instead: DrawnInstead::Draw(2),
            optional: false,
        };
        assert_eq!(
            compile_repl(Repl::When {
                cond: Box::new(cond),
                repl: Box::new(inner),
            })
            .map(|rows| rows.len()),
            Err(format!("engine:condition {name} on a replaced draw"))
        );
    }
}

/// CR 122.6, 614.12: "if counters would be put on this permanent" also applies
/// as the permanent enters with counters, which no row does yet: refused by
/// name. The same change for a set of permanents is a row.
#[test]
fn another_number_of_counters_on_itself_alone_is_refused() {
    use gx_ir::put_counters::{CounterChange, PutCounters, Putter};
    let card = |objects: Filter| Card {
        types: vec![CardType::Creature],
        pt: Some((3, 3)),
        abilities: vec![Ability::Replacement(Repl::PutCounters(Box::new(
            PutCounters {
                kind: None,
                objects: Some(objects),
                players: None,
                by_effect: false,
                by: Putter::Any,
                change: CounterChange::Plus(1),
            },
        )))],
        ..Card::default()
    };
    assert_eq!(
        compile(
            &card(Filter::SameObject(ObjRef::Source)),
            &Subtypes::default()
        )
        .err(),
        Some("engine:replaced counters on itself as it enters".to_string())
    );
    assert!(
        compile(
            &card(Filter::Type(CardType::Creature)),
            &Subtypes::default()
        )
        .is_ok()
    );
}

/// CR 614.6, 615.5: what a permanent does in place of damage is one body row of its face, which
/// the damage row's routine names; one with a token takes a rider index.
#[test]
fn damage_that_is_replaced_names_a_body_row() {
    use gx_ir::shield::{BodyAct, BodyOn, BodyStep, DamageBody};
    use gx_prog::repl::body::{BODY, BODY_TOKENS, Step, act, on};
    let body = |act| {
        Repl::DamageBody(Box::new(DamageBody {
            sources: Filter::Any,
            objects: Some(Filter::SameObject(ObjRef::Source)),
            players: None,
            kind: DamageClass::Any,
            when: gx_ir::shield::BodyWhen::Always,
            prevents: false,
            steps: vec![BodyStep {
                act,
                times: 1,
                fixed: 0,
                prevented: false,
            }],
        }))
    };
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![
            Ability::Replacement(body(BodyAct::Put(
                gx_ir::effect::Counter::MinusOne,
                BodyOn::Source,
            ))),
            Ability::Replacement(body(BodyAct::Mill(BodyOn::You))),
        ],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    let names: Vec<_> = row.repl.iter().map(|d| d.routine).collect();
    let name = |a| routine::code(routine::PREVENT, a);
    assert_eq!(names, [name(BODY), name(BODY | 1)]);
    assert_eq!((row.repl[0].affected, row.repl[0].flags), (filter::SELF, 0));
    let first = row.repl_bodies[0].steps[0];
    assert_eq!(
        (first.act, first.on, first.times),
        (act::PUT, on::SOURCE, 1)
    );
    assert_eq!(row.repl_bodies[1].steps[1], Step::NONE);
    assert_eq!(routine::riders(name(BODY)), 0);
    assert_eq!(routine::riders(name(BODY_TOKENS | 2)), 1);
}

/// CR 614.1a, 615.1: a number read as the damage would be dealt is named in the body row; only a
/// prevention carries the flag of one.
#[test]
fn a_number_the_board_gives_is_named_in_the_body_row() {
    use gx_ir::shield::{BodyAct, BodyNumber, BodyStep, DamageBody};
    use gx_prog::repl::body::{act, number};
    for (step, prevents, want) in [
        (
            BodyAct::More(BodyNumber::Power),
            false,
            (act::MORE, number::POWER),
        ),
        (
            BodyAct::PreventSome(BodyNumber::Creatures),
            true,
            (act::PREVENT, number::CREATURES),
        ),
        (
            BodyAct::SetTo(BodyNumber::Power),
            false,
            (act::SET, number::POWER),
        ),
    ] {
        let card = Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            abilities: vec![Ability::Replacement(Repl::DamageBody(Box::new(
                DamageBody {
                    sources: Filter::Any,
                    objects: Some(Filter::SameObject(ObjRef::Source)),
                    players: None,
                    kind: DamageClass::Any,
                    when: gx_ir::shield::BodyWhen::Always,
                    prevents,
                    steps: vec![BodyStep {
                        act: step,
                        times: 1,
                        fixed: 0,
                        prevented: false,
                    }],
                },
            )))],
            ..Card::default()
        };
        let row = compile(&card, &Subtypes::default()).expect("compiles");
        let first = row.repl_bodies[0].steps[0];
        assert_eq!((first.act, first.what), want);
        assert_eq!(row.repl_bodies[0].prevents, prevents);
        assert_eq!(row.repl[0].flags != 0, prevents);
    }
}

/// CR 614.1a: the amount a body applies to, and the amount the damage becomes, stand in the body row.
#[test]
fn the_amount_a_body_applies_to_is_in_the_body_row() {
    use gx_ir::shield::{BodyAct, BodyStep, BodyWhen, DamageBody};
    use gx_prog::repl::body::{act, when};
    for (of, want) in [
        (BodyWhen::Always, (when::ALWAYS, 0)),
        (BodyWhen::AtLeast(4), (when::AT_LEAST, 4)),
        (BodyWhen::AtMost(3), (when::AT_MOST, 3)),
        (BodyWhen::SharesColour, (when::SHARES_COLOUR, 0)),
        (BodyWhen::BelowSet, (when::BELOW_SET, 0)),
    ] {
        let card = Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            abilities: vec![Ability::Replacement(Repl::DamageBody(Box::new(
                DamageBody {
                    sources: Filter::Any,
                    objects: Some(Filter::SameObject(ObjRef::Source)),
                    players: None,
                    kind: DamageClass::Any,
                    when: of,
                    prevents: false,
                    steps: vec![BodyStep {
                        act: BodyAct::Set,
                        times: 0,
                        fixed: 2,
                        prevented: false,
                    }],
                },
            )))],
            ..Card::default()
        };
        let row = compile(&card, &Subtypes::default()).expect("compiles");
        let body = &row.repl_bodies[0];
        assert_eq!((body.when, body.than), want);
        assert_eq!((body.steps[0].act, body.steps[0].fixed), (act::SET, 2));
    }
}

/// "Can't become untapped and can't have counters put on it" (CR 614.17, 122.1): one row of the can't
/// class for each event, and what else the static says stays a layer part. One on counters that named
/// every object would pass a player too: it refuses by name.
#[test]
fn an_event_that_cant_happen_to_a_permanent_is_a_row() {
    use gx_ir::change::Change;
    use gx_ir::effect::Counter;
    use gx_ir::rule::{Happening, Rule};
    use gx_ir::statics::{Scope, StaticAbility};
    use gx_prog::repl::put_counters as pack;
    let card = |scope: Scope, changes: Vec<Change>| Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![Ability::Static(StaticAbility {
            scope,
            changes,
            cond: None,
        })],
        ..Card::default()
    };
    let cant = |h| Change::Rule(Box::new(Rule::CantHappen(h)));
    let of = |c: &Card| compile(c, &Subtypes::default());
    let row = |kind, qualifier, arg| ReplDef {
        kind,
        zq: 0,
        qualifier,
        class: class::CANT,
        flags: 0,
        routine: routine::code(routine::DROP, arg),
        affected: filter::HOST,
        source: filter::ANY,
    };
    let plus = Happening::ReceiveCounters(Some(Counter::PlusOne));
    let all = card(
        Scope::Attached,
        vec![
            cant(Happening::Untap),
            cant(plus),
            Change::Rule(Box::new(Rule::CantAttack)),
        ],
    );
    let got = of(&all).expect("the card compiles");
    let want = [
        row(kind::UNTAP, qual::ANY, 0),
        row(kind::ADD_COUNTERS, qual::PUT_COUNTERS, pack::arg(1, 0)),
    ];
    assert_eq!(got.repl, want);
    assert_eq!(got.statics.len(), 1);
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Any,
    };
    let every = card(Scope::Objects(set.clone()), vec![cant(plus)]);
    assert_eq!(
        of(&every).map(|r| r.repl),
        Err("engine:ban on counters on every permanent".to_owned())
    );
    // CR 701.60a, 708.7: the one designation; CR 702.26b: of what is phased out no filter tells.
    let acts = vec![cant(Happening::TurnFaceUp), cant(Happening::BecomeSuspected)];
    let got = of(&card(Scope::Attached, acts)).expect("the card compiles");
    let want = [
        row(kind::TURN_FACE_UP, qual::ANY, 0),
        row(kind::DESIGNATE, qual::SUSPECTED, 0),
    ];
    assert_eq!(got.repl, want);
    // CR 701.21a: only the move of a sacrifice, which no other move to a graveyard is.
    let kept = card(Scope::Attached, vec![cant(Happening::Sacrificed)]);
    let kept = of(&kept).expect("the card compiles");
    let want = ReplDef {
        zq: DIE,
        ..row(kind::ZONE_MOVE, qual::SACRIFICED, 0)
    };
    assert_eq!(kept.repl, [want]);
    assert!(kept.cant_move(), "a cost asks for it");
    let phase = |s: Scope| of(&card(s, vec![cant(Happening::PhaseIn)])).map(|r| r.repl);
    let all = phase(Scope::Objects(set)).expect("the card compiles");
    assert_eq!((all[0].kind, all[0].affected), (kind::PHASE_IN, filter::ANY));
    assert_eq!(phase(Scope::Attached), Err("engine:phase-in ban scope".to_owned()));
}

/// CR 611.3a: a ban with a condition is a row under that condition, which holds what the ban affects.
#[test]
fn an_event_ban_stands_under_its_condition() {
    use gx_ir::change::Change;
    use gx_ir::rule::{Happening, Rule};
    use gx_ir::statics::{Scope, StaticAbility, StaticCond};
    let ban = StaticAbility {
        scope: Scope::Attached,
        changes: vec![Change::Rule(Box::new(Rule::CantHappen(Happening::TurnFaceUp)))],
        cond: Some(StaticCond::DuringYourTurn),
    };
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Static(ban)],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("the card compiles");
    assert_eq!((row.repl.len(), row.repl_conds.len()), (1, 1));
    assert_eq!(row.repl[0].affected, gx_prog::repl::program::COND_BASE);
    assert_eq!(row.repl_conds[0].1, filter::HOST);
}
