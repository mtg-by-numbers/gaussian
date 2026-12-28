//! A player chosen and named inside one resolution (CR 608.2c, 608.2d): invented
//! shapes lowered by `gx-front::lower::players::chosen`.

gx_alloc::install!();

use gx_front::ir::effect::{Effect, KeywordAct};
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::json::parse;
use gx_front::lower::ability;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const THEM: &str = r#"{"kind":"Chosen"}"#;

fn set(kind: &str) -> String {
    match kind {
        "All" => r#"{"kind":"All"}"#.into(),
        k => format!(r#"{{"kind":"{k}","args":{YOU}}}"#),
    }
}

/// "Choose a player" among `from`, `n` of them, with the extra term `more`.
fn choose(from: &str, n: u8, more: &str) -> String {
    let from = set(from);
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"ChooseValue","args":{{"choosers":{{"kind":"One","args":{YOU}}},"kind":"Player","terms":{{"count":{{"Exactly":{{"kind":"Constant","args":{n}}}}},"options":[{{"kind":"Players","args":{from}}}]{more}}}}}}},"result":4294967295}}}}"#
    )
}

/// `who` draws `n` cards.
fn draw(who: &str, n: u8) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":{n}}},"players":{{"kind":"One","args":{who}}}}}}},"result":4294967295}}}}"#
    )
}

fn lower(ins: &[String]) -> Result<Vec<Effect>, String> {
    let s = format!(r#"{{"instructions":[{}]}}"#, ins.join(","));
    let v = parse(s.as_bytes()).expect("sample JSON parses");
    ability::body(Some(&v), Vec::new()).map(|b| b.effects)
}

fn pick(e: &Effect) -> (u8, PlayerRef, PlayerSet) {
    let Effect::KeywordAct(k) = e else { panic!("a choice, got {e:?}") };
    let KeywordAct::ChosePlayer { binding, chooser, from, .. } = &**k else {
        panic!("a choice, got {k:?}")
    };
    (*binding, *chooser, *from)
}

fn drawer(e: &Effect) -> PlayerSet {
    let Effect::Draw(p, _) = e else { panic!("a draw, got {e:?}") };
    *p
}

/// Each choice binds the player the instructions after it name, and the second one
/// takes over from there.
#[test]
fn the_chosen_player_is_the_latest_one_chosen() {
    let e = lower(&[
        choose("OpponentsOf", 1, ""),
        draw(THEM, 1),
        choose("All", 1, ""),
        draw(THEM, 2),
        draw(YOU, 3),
    ])
    .expect("lowers");
    let [a, first, b, second, own] = e.as_slice() else { panic!("five effects, got {e:?}") };
    let (one, by, from) = pick(a);
    assert_eq!((by, from), (PlayerRef::You, PlayerSet::Opponents(PlayerRef::You)));
    let (two, _, from) = pick(b);
    assert_eq!(from, PlayerSet::All);
    assert_ne!(one, two);
    assert_eq!(drawer(first), PlayerSet::One(PlayerRef::Bound(one)));
    assert_eq!(drawer(second), PlayerSet::One(PlayerRef::Bound(two)));
    assert_eq!(drawer(own), PlayerSet::One(PlayerRef::You));
}

/// Where the text names the player before any choice, it is the one kept on the source
/// (CR 607.2d); a face that keeps none refuses as a whole (`chosen_value.rs`).
#[test]
fn a_player_named_before_a_choice_is_the_kept_one() {
    let e = lower(&[draw(THEM, 1), choose("All", 1, ""), draw(THEM, 1)]).expect("lowers");
    assert_eq!(drawer(&e[0]), PlayerSet::One(PlayerRef::Chosen));
    let (binding, ..) = pick(&e[1]);
    assert_eq!(drawer(&e[2]), PlayerSet::One(PlayerRef::Bound(binding)));
}

/// Two players at once and a secret choice are other questions.
#[test]
fn what_is_no_single_open_choice_refuses() {
    assert!(lower(&[choose("All", 2, ""), draw(THEM, 1)]).is_err());
    assert!(lower(&[choose("All", 1, r#","secret":true"#), draw(THEM, 1)]).is_err());
}

/// "Choose an opponent at random": the same bound player, whom nobody chooses. Any other set
/// of players refuses.
#[test]
fn a_player_chosen_at_random_is_named_the_same_way() {
    let random = |set: &str| {
        format!(
            r#"{{"kind":"Effect","args":{{"operation":{{"kind":"ChooseAtRandom","args":{{"kind":"Player","options":[{{"kind":"Players","args":{set}}}]}}}},"result":4294967295}}}}"#
        )
    };
    let e = lower(&[random(&set("OpponentsOf")), draw(THEM, 1)]).expect("lowers");
    let (binding, _, from) = pick(&e[0]);
    assert_eq!(from, PlayerSet::Opponents(PlayerRef::You));
    assert_eq!(drawer(&e[1]), PlayerSet::One(PlayerRef::Bound(binding)));
    let by_chance = |e: &Effect| matches!(e, Effect::KeywordAct(k) if matches!(**k, KeywordAct::ChosePlayer { at_random: true, .. }));
    assert!(by_chance(&e[0]));
    assert!(!by_chance(&lower(&[choose("All", 1, ""), draw(THEM, 1)]).expect("lowers")[0]));
    let one = format!(r#"{{"kind":"One","args":{YOU}}}"#);
    assert!(lower(&[random(&one), draw(THEM, 1)]).is_err());
}
