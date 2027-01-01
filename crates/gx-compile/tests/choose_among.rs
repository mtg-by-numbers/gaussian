//! Compiling `Effect::ChooseAmong` (CR 608.2d): one `CHOOSE_VALUE` that offers
//! the lists as numbered options ("the colour of your choice" is five, CR
//! 105.1), each list compiled once behind its option's test; fewer than two
//! or more than `OPTION_MAX` lists refuse.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::library::{Dest, Library, Rest, Take};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, OPTION_BASE, Opcode, choose_option};

fn sorcery_with(effect: Effect) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![effect],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn gain(n: i32) -> Vec<Effect> {
    vec![Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(n),
    )]
}

fn lists(n: i32) -> Effect {
    Effect::ChooseAmong((1..=n).map(gain).collect())
}

/// Five lists are five numbered options of one decision, each list compiled once.
#[test]
fn five_lists_are_one_five_option_decision() {
    let row = layout::compile(&sorcery_with(lists(5)), &Subtypes::default())
        .expect("ChooseAmong compiles");
    let ops: Vec<Instr> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    let picks: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::ChooseValue).collect();
    assert_eq!(picks.len(), 1, "one decision: {ops:?}");
    assert_eq!(picks[0].args[1], Arg::Imm(OPTION_BASE + 5), "five options");
    assert!(ops.iter().all(|i| i.op != Opcode::ChooseMay), "no yes/no");
    assert_eq!(
        ops.iter().filter(|i| i.op == Opcode::GainLife).count(),
        5,
        "each list once"
    );
}

/// "You may" around a choice of a colour is a yes or no first, whose no reaches none of the lists
/// (CR 608.2d); only a choice of two lists takes "neither" as an option of its own.
#[test]
fn a_may_around_five_lists_is_asked_before_the_choice() {
    let row = layout::compile(
        &sorcery_with(Effect::May(vec![lists(5)])),
        &Subtypes::default(),
    )
    .expect("compiles");
    let ops: Vec<Instr> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    let at = |op| ops.iter().position(|i| i.op == op);
    let (may, pick) = (at(Opcode::ChooseMay), at(Opcode::ChooseValue));
    assert!(may.is_some() && may < pick, "{ops:?}");
    assert!(
        ops.iter()
            .any(|i| i.op == Opcode::ChooseValue && i.args[1] == Arg::Imm(OPTION_BASE + 5)),
        "five options, no sixth: {ops:?}"
    );
}

/// `ChooseSubset` of five options is one decision of one to five, 31 lists each compiled once,
/// tested against the mask of its set (CR 105.1, 608.2d).
#[test]
fn a_subset_of_five_is_one_pick_list_with_a_list_per_mask() {
    let subset = Effect::ChooseSubset((1..=31).map(gain).collect());
    let row = layout::compile(&sorcery_with(subset), &Subtypes::default()).expect("compiles");
    let ops: Vec<Instr> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    let picks: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::ChooseValue).collect();
    assert_eq!(picks.len(), 1, "one decision: {ops:?}");
    assert_eq!(
        picks[0].args[1],
        Arg::Imm(choose_option::pack(5, 1, 5)),
        "one to five of five"
    );
    assert_eq!(ops.iter().filter(|i| i.op == Opcode::GainLife).count(), 31);
    let masks: Vec<&Arg> = ops
        .iter()
        .filter(|i| i.op == Opcode::Eq)
        .map(|i| &i.args[2])
        .collect();
    assert_eq!(masks.len(), 30, "the last list is unguarded");
    assert_eq!(masks[0], &Arg::Imm(1));
    assert_eq!(masks[29], &Arg::Imm(30));
}

/// A list count that is not `2^n - 1` for `n` in `2..=8` refuses.
#[test]
fn a_subset_of_any_other_count_refuses() {
    for n in [1, 2, 4, 30, 32] {
        let e = Effect::ChooseSubset((1..=n).map(gain).collect());
        assert!(
            layout::compile(&sorcery_with(e), &Subtypes::default()).is_err(),
            "{n} lists refuse"
        );
    }
    let ok = Effect::ChooseSubset((1..=3).map(gain).collect());
    assert!(layout::compile(&sorcery_with(ok), &Subtypes::default()).is_ok());
}

/// One list or more lists than the decision offers refuse.
#[test]
fn too_few_or_too_many_lists_refuse() {
    for n in [1, 10] {
        let r = layout::compile(&sorcery_with(lists(n)), &Subtypes::default());
        assert!(r.is_err(), "{n} lists refuse");
    }
}

/// Mutually exclusive `ChooseAmong` arms may each use a library set (`s1`);
/// two looks in one arm or one after `ChooseAmong` still refuse.
#[test]
fn each_arm_may_use_its_own_library_set() {
    let rev = |ct: CardType| {
        Effect::Library(Box::new(Library::RevealArrange {
            player: PlayerRef::You,
            n: Value::Fixed(4),
            pick: Filter::Type(ct),
            take: Take::Exactly(100),
            to: Dest::Zone(Destination::Hand),
            tapped: false,
            rest: Rest::Graveyard,
        }))
    };
    let both = Effect::ChooseAmong(vec![
        vec![rev(CardType::Creature)],
        vec![rev(CardType::Land)],
    ]);
    let row = layout::compile(&sorcery_with(both.clone()), &Subtypes::default()).unwrap();
    let cnt = |op| {
        row.ops
            .iter()
            .filter(|&&o| Instr::decode(o).is_ok_and(|i| i.op == op))
            .count()
    };
    assert_eq!(
        (
            cnt(Opcode::ChooseValue),
            cnt(Opcode::TakeTop),
            cnt(Opcode::Search)
        ),
        (1, 2, 2)
    );
    let same = Effect::ChooseAmong(vec![
        vec![rev(CardType::Creature), rev(CardType::Land)],
        vec![rev(CardType::Land)],
    ]);
    let mut after = sorcery_with(both);
    if let Ability::Spell(b) = &mut after.abilities[0] {
        b.effects.push(rev(CardType::Land));
    }
    for bad in [sorcery_with(same), after] {
        assert_eq!(
            layout::compile(&bad, &Subtypes::default()).unwrap_err(),
            "engine:two library sets"
        );
    }
}

/// CR 608.2d, 701.55a: the player named is asked, and the lists are the same.
#[test]
fn a_choice_by_another_player_asks_that_seat() {
    let ask = |e: Effect| {
        let each = Effect::ForEachPlayer(Box::new(gx_ir::players::ForEach {
            binding: 0,
            seats: gx_ir::players::Seats::Opponents,
            body: vec![e],
        }));
        let row = layout::compile(&sorcery_with(each), &Subtypes::default()).expect("compiles");
        let ops = row.ops.iter().filter_map(|o| Instr::decode(*o).ok());
        let picks: Vec<Instr> = ops.filter(|i| i.op == Opcode::ChooseValue).collect();
        assert_eq!(picks.len(), 1);
        assert_eq!(picks[0].args[1], Arg::Imm(OPTION_BASE + 2));
        picks[0].args[2]
    };
    let two = vec![gain(1), gain(2)];
    let theirs = ask(Effect::ChooseAmongBy(PlayerRef::Bound(0), two.clone()));
    let yours = ask(Effect::ChooseAmong(two));
    assert!(matches!(theirs, Arg::Reg(_)), "{theirs:?}");
    assert!(matches!(yours, Arg::Ctx(_)), "{yours:?}");
}
