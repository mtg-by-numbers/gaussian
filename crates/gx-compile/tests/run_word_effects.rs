//! A move and a continuous effect over an X-bounded or "any number" target word's
//! picks (`ObjSet::RunWord`, #4344 design B slice 3) compile as the word's other
//! effects do: `RUN_WORD` gathers the picks and one loop applies the effect to each
//! (CR 400.6, 601.2c, 608.2f, 611.2c). Invented bodies only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{
    Body, Destination, Effect, Players, Recipient, Target, TargetBase, TargetCount, TargetKind,
};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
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
