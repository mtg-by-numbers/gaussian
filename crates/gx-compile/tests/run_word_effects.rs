//! A move and a continuous effect over an X-bounded or "any number" target word's
//! picks (`ObjSet::RunWord`, #4344 design B slice 3) compile as the word's other
//! effects do: `RUN_WORD` gathers the picks and one loop applies the effect to each
//! (CR 400.6, 601.2c, 608.2f, 611.2c), as do an own-card shuffle and an exile returned at the
//! next end step (CR 701.24a, 603.7c). Invented bodies only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{
    Body, Counter, Destination, Effect, Players, Recipient, Target, TargetBase, TargetCount,
    TargetKind,
};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::keyword::Keyword;

/// "<effects> X target creatures": one place, then the run word's picks.
fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: vec![Target {
            kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        }],
        effects,
        counts: vec![TargetCount { start: 0, places: 1, min_x: true, max_x: true }],
        ..Body::default()
    }
}

/// The op names of `b` compiled; it must compile.
fn names(b: &Body) -> Vec<&'static str> {
    let c = routine::compile(b, &Subtypes::default()).expect("compiles");
    c.ops
        .iter()
        .filter_map(|&o| gx_prog::op::Instr::decode(o).ok().map(|i| i.op.name()))
        .collect()
}

/// CR 400.6, 608.2f: "return X target creatures to their owners' hands" reads the picks
/// with `RUN_WORD` and moves each in one batch; the row names the picks' entry.
#[test]
fn a_move_of_the_run_word_is_one_looped_batch() {
    let b = body(vec![Effect::Move(ObjSet::RunWord, Destination::Hand)]);
    let ops = names(&b);
    for op in ["RUN_WORD", "BATCH_OPEN", "FOR_EACH_IN", "NEXT", "BATCH_CLOSE"] {
        assert!(ops.contains(&op), "{op}: {ops:?}");
    }
    assert!(!ops.contains(&"SET_ADD"), "{ops:?}");
    assert_eq!(routine::run_index(&b), 2);
}

/// CR 608.2n: the spell exiling itself beside the move stays an op of its own.
#[test]
fn a_move_of_the_run_word_beside_the_spell_exiling_itself_compiles() {
    let b = body(vec![
        Effect::Move(ObjSet::RunWord, Destination::Hand),
        Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile),
    ]);
    let ops = names(&b);
    assert!(ops.contains(&"RUN_WORD") && ops.contains(&"FOR_EACH_IN"), "{ops:?}");
    assert_eq!(routine::run_index(&b), 2);
}

/// CR 611.2c, 608.2f: "X target creatures gain haste until end of turn" makes the
/// continuous effect on each pick, in the loop over the picks.
#[test]
fn a_continuous_effect_on_the_run_word_is_looped() {
    let haste = Effect::Continuous(Continuous {
        on: Recipient::Objects(ObjSet::RunWord),
        changes: vec![Change::GrantKeyword(Keyword::Haste)],
        duration: Duration::EndOfTurn,
    });
    let b = body(vec![haste, Effect::Untap(ObjSet::RunWord)]);
    let ops = names(&b);
    assert!(ops.contains(&"RUN_WORD") && ops.contains(&"FOR_EACH_IN"), "{ops:?}");
    let at = |op| ops.iter().position(|&x| x == op);
    let (head, effect) = (at("FOR_EACH_IN"), at("ADD_EFFECT"));
    assert!(head.is_some() && head < effect, "{ops:?}");
    assert_eq!(routine::run_index(&b), 2);
}

/// "<effects> any number of target creature cards from your graveyard": one place of the
/// controller's own cards, then the run word's picks.
fn own_cards(effects: Vec<Effect>) -> Body {
    Body {
        targets: vec![Target {
            kind: TargetKind::UpTo(TargetBase::Object(Zone::Graveyard), 0),
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Zone(Zone::Graveyard),
                Filter::Owner(Relation::You),
            ]),
            players: Players::All,
        }],
        effects,
        counts: vec![TargetCount { start: 0, places: 1, min_x: false, max_x: false }],
        ..Body::default()
    }
}

/// CR 701.24a, 608.2f: a shuffle of the controller's own cards on the run word moves each
/// pick in one loop and shuffles the one library once after the batch.
#[test]
fn a_shuffle_of_your_own_cards_on_the_run_word_shuffles_once() {
    let b = own_cards(vec![Effect::Move(ObjSet::RunWord, Destination::LibraryShuffled)]);
    let ops = names(&b);
    for op in ["RUN_WORD", "BATCH_OPEN", "FOR_EACH_IN", "BATCH_CLOSE", "SHUFFLE"] {
        assert!(ops.contains(&op), "{op}: {ops:?}");
    }
    assert_eq!(ops.iter().filter(|&&o| o == "SHUFFLE").count(), 1, "{ops:?}");
    assert_eq!(routine::run_index(&b), 2);
}

/// CR 603.7c, 608.2f: "exile any number of target creatures you control, return them at the
/// beginning of the next end step" exiles the picks in one `MOVE_SET` and one delayed trigger
/// holds them all.
#[test]
fn an_exile_of_the_run_word_returned_at_the_end_step_is_one_held_return() {
    let mut b = body(vec![
        Effect::Move(ObjSet::RunWord, Destination::Exile),
        Effect::ReturnAtNextEndStep { set: ObjSet::Moved(0), under_owner: true },
    ]);
    b.counts[0] = TargetCount { start: 0, places: 1, min_x: false, max_x: false };
    let ops = names(&b);
    for op in ["RUN_WORD", "MOVE_SET", "DELAY"] {
        assert!(ops.contains(&op), "{op}: {ops:?}");
    }
    assert_eq!(ops.iter().filter(|&&o| o == "DELAY").count(), 1, "{ops:?}");
    assert_eq!(routine::run_index(&b), 2);
}

/// The op texts of `b` compiled; it must compile.
fn texts(b: &Body) -> Vec<String> {
    let c = routine::compile(b, &Subtypes::default()).expect("compiles");
    c.ops
        .iter()
        .filter_map(|&o| gx_prog::op::Instr::decode(o).ok().map(|i| i.to_string()))
        .collect()
}

/// CR 701.10e, 608.2f: "double the number of each kind of counter on any number of target
/// permanents" doubles each pick's counters in one loop over the run word.
#[test]
fn doubling_the_counters_of_the_run_word_is_looped() {
    let mut b = body(vec![Effect::CountersWhole(ObjSet::RunWord, Counter::EachKind, false)]);
    b.counts[0] = TargetCount { start: 0, places: 1, min_x: false, max_x: false };
    let ops = names(&b);
    for op in ["RUN_WORD", "BATCH_OPEN", "FOR_EACH_IN", "ADD_COUNTERS", "NEXT", "BATCH_CLOSE"] {
        assert!(ops.contains(&op), "{op}: {ops:?}");
    }
    assert_eq!(routine::run_index(&b), 2);
}

/// "<effects> <word> from target player's graveyard": the player's place, then the word's
/// place and its picks (CR 115.1, 601.2c).
fn beside_player(effects: Vec<Effect>, open: bool) -> Body {
    Body {
        targets: vec![
            Target { kind: TargetKind::Player, filter: Filter::Any, players: Players::All },
            Target {
                kind: TargetKind::UpTo(TargetBase::Object(Zone::Graveyard), 0),
                filter: Filter::AllOf(vec![
                    Filter::Zone(Zone::Graveyard),
                    Filter::Owner(Relation::TargetPlayer(0)),
                ]),
                players: Players::All,
            },
        ],
        effects,
        counts: vec![TargetCount { start: 1, places: 1, min_x: !open, max_x: !open }],
        ..Body::default()
    }
}

/// CR 701.24a, 400.3: a shuffle of a word of the cards one target player owns moves each
/// pick in one loop and shuffles that player's library (the player's register) once.
#[test]
fn a_shuffle_of_a_target_players_cards_on_the_run_word_shuffles_that_library() {
    let b = beside_player(vec![Effect::Move(ObjSet::RunWord, Destination::LibraryShuffled)], true);
    let ops = texts(&b);
    assert!(ops.iter().any(|o| o.starts_with("RUN_WORD")), "{ops:?}");
    let shuffles: Vec<&String> = ops.iter().filter(|o| o.starts_with("SHUFFLE")).collect();
    assert_eq!(shuffles, ["SHUFFLE r0"], "{ops:?}");
    assert_eq!(routine::run_index(&b), 3);
}

/// CR 120.3, 608.2f: "target creature deals 2 damage to each of X target creatures" loops the
/// damage over the run word, from the creature's place; the picks follow both places.
#[test]
fn damage_from_another_place_to_each_pick_is_looped() {
    let mut b = body(vec![Effect::DamageFrom {
        source: ObjRef::Target(0),
        to: Recipient::Objects(ObjSet::RunWord),
        amount: gx_ir::value::Value::Fixed(2),
    }]);
    b.targets.insert(0, b.targets[0].clone());
    b.targets[0].kind = TargetKind::Object(Zone::Battlefield);
    b.counts[0].start = 1;
    let ops = texts(&b);
    assert!(ops.iter().any(|o| o.starts_with("DEAL_DAMAGE r0, r1")), "{ops:?}");
    assert!(ops.iter().any(|o| o.starts_with("FOR_EACH_IN r1")), "{ops:?}");
    assert_eq!(routine::run_index(&b), 3);
}
