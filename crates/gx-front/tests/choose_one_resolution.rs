//! "Choose one: A or B" inside a resolving ability (CR 608.2d, 700.2): an
//! `Instruction::ChooseOne` lowers to `Effect::ChooseOne`, and an `Optional`
//! around it to `May([ChooseOne])`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::flow;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const DRAW: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{
    "amount":{"kind":"Constant","args":1},
    "players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":0}}"#;

fn choose_one(decider: &str, offered: &str, options: &str) -> Value {
    json(&format!(
        r#"{{"kind":"ChooseOne","args":{{"decider":{{"kind":"{decider}"}},
            "offered":{offered},"options":[{options}]}}}}"#
    ))
}

fn option(body: &str) -> String {
    format!(r#"{{"instructions":[{body}]}}"#)
}

#[test]
fn choose_one_registers_its_kind() {
    assert!(flow::KINDS.contains(&"Instruction::ChooseOne"));
}

/// CR 608.2d: the controller's choice between two lists lowers to one effect.
#[test]
fn a_two_option_choice_by_the_controller_lowers() {
    let opts = format!("{},{}", option(DRAW), option(""));
    let i = choose_one("AbilityController", "null", &opts);
    let Some(Ok(Effect::ChooseOne(arms))) = flow::instruction(&i) else {
        panic!("a ChooseOne lowers: {:?}", flow::instruction(&i));
    };
    assert!(matches!(arms[0].as_slice(), [Effect::Draw(..)]));
    assert!(arms[1].is_empty());
}

/// The landfall shape: an `Optional` around a `ChooseOne`.
#[test]
fn an_optional_choice_lowers_to_a_may_of_the_choice() {
    let opts = format!("{},{}", option(DRAW), option(DRAW));
    let c = format!(
        r#"{{"kind":"ChooseOne","args":{{"decider":{{"kind":"AbilityController"}},
            "offered":null,"options":[{opts}]}}}}"#
    );
    let i = json(&format!(
        r#"{{"kind":"Optional","args":{{"decider":{{"kind":"AbilityController"}},
            "body":{{"instructions":[{c}]}}}}}}"#
    ));
    // The nested instruction is a non-`Effect` instruction: it goes through
    // `ability::instructions`, which reaches `flow::instruction`.
    let Some(Ok(Effect::May(steps))) = flow::instruction(&i) else {
        panic!("an Optional lowers: {:?}", flow::instruction(&i));
    };
    assert!(matches!(steps.as_slice(), [Effect::ChooseOne(_)]));
}

/// CR 608.2d: a player the ability names chooses, the lists in the order written; a word that is
/// no one player refuses.
#[test]
fn another_player_chooses_or_the_decider_refuses() {
    let opts = format!("{},{}", option(DRAW), option(DRAW));
    let i = choose_one("GiftedPlayer", "null", &opts);
    let r = flow::instruction(&i).expect("the family answers");
    assert!(
        matches!(&r, Ok(Effect::ChooseAmongBy(who, l)) if *who == PlayerRef::GiftedPlayer && l.len() == 2),
        "{r:?}"
    );
    let i = choose_one("EachOpponent", "null", &opts);
    let r = flow::instruction(&i).expect("the family answers");
    assert_eq!(r.err().as_deref(), Some("shape:choose one decider"));
}

/// CR 608.2d: three to eight lists are one choice too.
#[test]
fn three_options_are_one_choice() {
    let opts = [option(DRAW), option(DRAW), option("")].join(",");
    let i = choose_one("AbilityController", "null", &opts);
    let Some(Ok(Effect::ChooseAmong(lists))) = flow::instruction(&i) else {
        panic!("a ChooseOne lowers: {:?}", flow::instruction(&i));
    };
    assert_eq!(lists.len(), 3);
    assert!(lists[2].is_empty());
}

/// An offered list, one option and nine options are not built.
#[test]
fn another_shape_refuses() {
    let two = format!("{},{}", option(DRAW), option(DRAW));
    let i = choose_one("AbilityController", "[]", &two);
    let r = flow::instruction(&i).expect("the family answers");
    assert_eq!(r.err().as_deref(), Some("shape:choose one options"));
    let i = choose_one("AbilityController", "null", &option(DRAW));
    let r = flow::instruction(&i).expect("the family answers");
    assert_eq!(r.err().as_deref(), Some("shape:choose one options"));
    let nine = vec![option(DRAW); 9].join(",");
    let i = choose_one("AbilityController", "null", &nine);
    let r = flow::instruction(&i).expect("the family answers");
    assert_eq!(r.err().as_deref(), Some("shape:choose one options"));
}

/// A `ChooseAction` by `who` of `options`, as a spell's one instruction.
fn choose_action(who: &str, options: &str, villainous: bool) -> Result<Effect, String> {
    let i = json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{}},"body":{{"instructions":[{{"kind":"Effect","args":{{
            "result":9,"operation":{{"kind":"ChooseAction","args":{{"actor":{{"kind":"One","args":{{"kind":"{who}"}}}},
            "options":[{options}],"villainous":{villainous}}}}}}}}}]}}}}}}"#
    ));
    match gx_front::lower::ability::ability(&i)? {
        gx_ir::ability::Ability::Spell(b) => Ok(b.effects.into_iter().next().expect("one effect")),
        other => panic!("a spell: {other:?}"),
    }
}

const DISCARD: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Discard","args":{
    "amount":{"kind":"Constant","args":1},"random":false,
    "players":{"kind":"One","args":{"kind":"GiftedPlayer"}}}},"result":0}}"#;

/// CR 608.2d, 701.55b: an option may be several programs; one that can be impossible is not
/// offered to a player who has no way to do it, so it is read only of a villainous choice.
#[test]
fn an_action_choice_reads_programs_and_lists_of_them() {
    let program = |b: &str| format!(r#"{{"kind":"Program","args":{{"instructions":[{b}]}}}}"#);
    let both = format!(
        r#"{},{{"kind":"List","args":[{},{}]}}"#,
        program(DRAW),
        program(DRAW),
        program(DRAW)
    );
    let e = choose_action("GiftedPlayer", &both, false).expect("lowers");
    let Effect::ChooseAmongBy(_, lists) = e else {
        panic!("another player's choice: {e:?}");
    };
    assert_eq!((lists[0].len(), lists[1].len()), (1, 2));
    let e = choose_action("AbilityController", &both, false).expect("lowers");
    assert!(matches!(e, Effect::ChooseOne(_)), "{e:?}");
    let other = r#"{"kind":"Mana","args":[]}"#;
    assert_eq!(
        choose_action("GiftedPlayer", &format!("{},{other}", program(DRAW)), false).err(),
        Some("shape:choose action option".into())
    );
    let hard = format!("{},{}", program(DRAW), program(DISCARD));
    assert_eq!(
        choose_action("GiftedPlayer", &hard, false).err(),
        Some("shape:choice of an option that can be impossible".into())
    );
    let e = choose_action("GiftedPlayer", &hard, true);
    assert!(matches!(e, Ok(Effect::ChooseAmongBy(..))), "{e:?}");
}
