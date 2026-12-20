//! The picks of an X-bounded target word (`ObjSet::RunWord`, CR 601.2c, 107.3,
//! 608.2b; design 05 "X-bounded target word past eight places") lower to a set
//! register read by `RUN_WORD`, looped like any word, and the row names where its
//! picks start (`Program::run_word`). Invented bodies only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::{layout, routine};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Target, TargetBase, TargetCount, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};

/// "<effect> X target lands": one place, then the run word's picks.
fn body(effect: fn(ObjSet) -> Effect) -> Body {
    Body {
        targets: vec![Target {
            kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
            filter: Filter::Type(CardType::Land),
            players: Players::All,
        }],
        effects: vec![effect(ObjSet::RunWord)],
        counts: vec![TargetCount { start: 0, places: 1, min_x: true, max_x: true }],
        ..Body::default()
    }
}

fn names(c: &routine::Compiled) -> Vec<&'static str> {
    c.ops
        .iter()
        .filter_map(|&o| gx_prog::op::Instr::decode(o).ok().map(|i| i.op.name()))
        .collect()
}

/// CR 601.2c, 608.2b: the body reads the picks with `RUN_WORD` and loops them.
#[test]
fn a_run_word_is_gathered_by_run_word_and_looped() {
    let b = body(Effect::Untap);
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let ops = names(&c);
    assert!(ops.contains(&"RUN_WORD"), "{ops:?}");
    assert!(ops.contains(&"FOR_EACH_IN"), "{ops:?}");
    assert!(!ops.contains(&"SET_ADD"), "{ops:?}");
    // The picks start after the one place: entry 1, so the row says 2.
    assert_eq!(routine::run_index(&b), 2);
}

/// A body with no run word has none; a run word with no counted word refuses.
#[test]
fn only_a_counted_run_word_lowers() {
    let mut b = body(Effect::Untap);
    b.effects = vec![Effect::Untap(ObjSet::Union(vec![]))];
    assert_eq!(routine::run_index(&b), 0);
    let mut b = body(Effect::Untap);
    b.counts.clear();
    assert!(routine::compile(&b, &Subtypes::default()).is_err());
    assert_eq!(routine::run_index(&b), 0);
}

/// The spell row names the run word's entry (`Program::run_word`); a spell with no
/// run word has 0.
#[test]
fn the_row_names_the_run_word() {
    let card = |body| Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost { x: 1, ..ManaCost::default() }),
        abilities: vec![Ability::Spell(body)],
        ..Default::default()
    };
    let row = layout::compile(&card(body(Effect::Untap)), &Subtypes::default()).expect("compiles");
    assert_eq!((row.run_word, row.targets.len()), (2, 1));
    let mut plain = body(Effect::Untap);
    plain.effects = vec![Effect::Untap(ObjSet::One(gx_ir::filter::ObjRef::Target(0)))];
    plain.counts.clear();
    let row = layout::compile(&card(plain), &Subtypes::default()).expect("compiles");
    assert_eq!(row.run_word, 0);
}

/// CR 115.1d, 601.2c: an "any number" run word's count has neither X flag: it sets no bit
/// of the count mask, and the row still names the run. With no run word to hold its
/// picks, such a count refuses (the one place would hold one target).
#[test]
fn an_any_number_count_needs_its_run_word() {
    let mut b = body(Effect::Untap);
    b.counts[0].min_x = false;
    b.counts[0].max_x = false;
    assert_eq!(layout::upto::counts(&b).expect("compiles"), 0);
    assert_eq!(routine::run_index(&b), 2);
    b.effects = vec![Effect::Untap(ObjSet::One(gx_ir::filter::ObjRef::Target(0)))];
    assert!(layout::upto::counts(&b).is_err());
    let mut up = body(Effect::Untap);
    up.counts[0].min_x = false;
    assert_eq!(layout::upto::counts(&up).expect("compiles"), 1);
}
