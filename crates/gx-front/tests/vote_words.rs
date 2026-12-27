//! Votes for words (CR 701.38): each word has a bound number, and "the most votes" compares them.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::ability::ability;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::flow::Cond;
use gx_ir::players::Seats;
use gx_ir::value::{Cmp, Value as Num};

/// A spell whose players, starting with you, vote for one of `words`; then `cond` draws a card.
fn vote(words: &str, more: &str, cond: &str) -> Result<Vec<Effect>, String> {
    let you = r#"{"kind":"AbilityController"}"#;
    let text = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{}},"body":{{"instructions":[
        {{"kind":"ForEachPlayer","args":{{"binding":0,"players":{{"kind":"All"}},"starting_with":{you},
          "body":{{"instructions":[{{"kind":"Effect","args":{{"result":9,"operation":{{"kind":"Vote","args":{{
            "actor":{{"kind":"One","args":{{"kind":"Bound","args":0}}}},"ballot":{{"Words":[{words}]}}{more}}}}}}}}}]}}}}}},
        {{"kind":"If","args":{{"condition":{cond},"otherwise":{{"instructions":[]}},"then":{{"instructions":[
          {{"kind":"Effect","args":{{"result":8,"operation":{{"kind":"Draw","args":{{
            "amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{you}}}}}}}}}}}]}}}}}}]}}}}}}"#
    );
    match ability(&json::parse(text.as_bytes()).expect("json"))? {
        Ability::Spell(b) => Ok(b.effects),
        other => panic!("a spell: {other:?}"),
    }
}

fn most(word: &str, tied: bool) -> String {
    format!(
        r#"{{"kind":"MostVotes","args":{{"option":{{"Word":"{word}"}},"tied":{tied}}}}}"#
    )
}

fn test(e: &[Effect]) -> &Cond {
    let Some(Effect::If { cond, .. }) = e.last() else {
        panic!("a condition last: {e:?}");
    };
    cond
}

fn than(k: u8, cmp: Cmp, j: u8) -> Cond {
    Cond::Compare(Num::Bound(k), cmp, Num::Bound(j))
}

const TWO: &str = r#""North","South""#;
const THREE: &str = r#""North","South","West""#;

#[test]
fn each_player_from_you_adds_one_to_the_number_of_a_word() {
    let e = vote(TWO, "", &most("North", false)).expect("lowers");
    assert_eq!(e[0], Effect::BindValue(200, Num::Fixed(0)));
    assert_eq!(e[1], Effect::BindValue(201, Num::Fixed(0)));
    let Effect::ForEachPlayer(x) = &e[2] else {
        panic!("a loop: {e:?}");
    };
    assert_eq!(x.seats, Seats::AllFromYou);
    let [Effect::ChooseAmongBy(PlayerRef::Bound(0), lists)] = &x.body[..] else {
        panic!("the voter chooses: {:?}", x.body);
    };
    assert!(matches!(lists[0][..], [Effect::BindValue(200, _)]));
    assert!(matches!(lists[1][..], [Effect::BindValue(201, _)]));
    assert_eq!(*test(&e), than(200, Cmp::Gt, 201));
    let tied = vote(TWO, "", &most("South", true)).expect("lowers");
    assert_eq!(*test(&tied), than(201, Cmp::Ge, 200));
}

/// Of three words, one has the most votes when it beats both others: two that tie for the most have
/// it neither. "Or the vote is tied" would have to tell which two tie, so it is refused.
#[test]
fn of_three_words_the_most_votes_beat_each_other_word() {
    let e = vote(THREE, "", &most("South", false)).expect("lowers");
    let want = [than(201, Cmp::Gt, 200), than(201, Cmp::Gt, 202)];
    assert_eq!(*test(&e), Cond::All(want.to_vec()));
    vote(THREE, "", &most("South", true)).expect_err("a tie of three words");
}

#[test]
fn a_secret_vote_and_an_unknown_word_are_refused() {
    vote(TWO, r#","secret":true"#, &most("North", false)).expect_err("a secret vote");
    vote(TWO, "", &most("East", false)).expect_err("a word of no ballot");
}
