//! `gx-front::lower::lanes::coin_flip`: lowering for called (`Won`/`Lost`) and
//! uncalled (`Heads`/`Tails`) coin flips by the controller or another player
//! (CR 705.1, 705.2). Invented JSON samples: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, FlipTimes, Flips};
use gx_front::ir::filter::PlayerRef;
use gx_front::ir::flow::Cond;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::ability::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};

fn flip_spell(player: &str, protocol: &str, outcome: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[
            {{"kind":"Effect","args":{{"operation":{{"kind":"FlipCoin","args":{{"player":{player},"protocol":"{protocol}"}}}},"result":0}}}},
            {{"kind":"If","args":{{"condition":{{"kind":"CoinFlip","args":{{"outcome":"{outcome}","result":0}}}},
              "then":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}},"result":4294967295}}}}]}},
              "otherwise":{{"instructions":[]}}}}}}
        ]}}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn called_and_uncalled_flips_lower_for_controller_and_other_players() {
    let you = r#"{"kind":"AbilityController"}"#;
    let ev = r#"{"kind":"EventSubject"}"#;
    let extract = |v: Result<Ability, String>| match v.expect("lowers") {
        Ability::Spell(b) => match b.effects.as_slice() {
            [Effect::If { cond, .. }] => cond.clone(),
            other => panic!("expected one If, got {other:?}"),
        },
        other => panic!("expected Spell, got {other:?}"),
    };
    assert_eq!(extract(ability(&flip_spell(you, "Called", "Won"))), Cond::FlipWon);
    assert_eq!(
        extract(ability(&flip_spell(you, "Called", "Lost"))),
        Cond::Not(Box::new(Cond::FlipWon))
    );
    // CR 705.2: a flip for heads or tails is won by nobody, so what it showed is counted.
    for (face, side) in [("Heads", Flips::WON), ("Tails", Flips::LOST)] {
        let Ok(Ability::Spell(b)) = ability(&flip_spell(you, "Uncalled", face)) else {
            panic!("{face} lowers to a spell");
        };
        let [Effect::FlipCoins(f), Effect::If { cond, .. }] = b.effects.as_slice() else {
            panic!("expected a flip and an If, got {:?}", b.effects);
        };
        assert!(!f.called && f.times == FlipTimes::Number(Num::Fixed(1)));
        assert_eq!(*cond, Cond::Compare(Num::Bound(side), Cmp::Ge, Num::Fixed(1)));
    }
    assert_eq!(
        extract(ability(&flip_spell(ev, "Called", "Lost"))),
        Cond::Not(Box::new(Cond::FlipWonBy(PlayerRef::EventSubject)))
    );
    // Mismatched protocol/outcome stays refused.
    assert!(ability(&flip_spell(you, "Called", "Heads")).is_err());
    assert!(ability(&flip_spell(you, "Uncalled", "Won")).is_err());
}

fn has_flip_cond(cond: &Cond) -> bool {
    match cond {
        Cond::FlipWon | Cond::FlipWonBy(_) => true,
        Cond::Not(c) => has_flip_cond(c),
        Cond::All(cs) | Cond::Any(cs) => cs.iter().any(has_flip_cond),
        _ => false,
    }
}

fn effects_have_flip(effects: &[Effect]) -> bool {
    effects.iter().any(|e| match e {
        Effect::If { cond, then, otherwise } => {
            has_flip_cond(cond) || effects_have_flip(then) || effects_have_flip(otherwise)
        }
        Effect::FlipCoins(_) => true,
        Effect::DelayedTrigger(d) => effects_have_flip(&d.body.effects),
        _ => false,
    })
}

fn ability_has_flip(a: &Ability) -> bool {
    match a {
        Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. } => effects_have_flip(&b.effects),
        _ => false,
    }
}

#[test]
fn real_lost_event_subject_and_uncalled_coin_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("coin_flip: SKIP: {}", ogram::ABSENT);
        return;
    };
    let ix = Index::open(&Release::open(&dir).expect("release")).expect("index");
    for oid in [
        "2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a",
        "5209e1da-aeed-45b3-9640-c2db121d6612",
        "6efd11c8-be8a-4d44-a776-66d058638ad1",
        "82922f3a-a444-49cf-b136-f30a3c85f791",
        "ba14d185-9432-4a67-8bfb-544c2cebe71d",
        "ba47a07e-890c-411a-9fd0-947c2f738da2",
        "ee45c80c-699c-4e37-97e6-1859c6601c99",
        "f0864dbb-4d91-4282-a774-7b225e649ca8",
    ] {
        let l = ix
            .lower_one(oid)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("{oid} refused"));
        let all = l.card.abilities.iter().chain(l.faces.iter().flat_map(|f| f.abilities.iter()));
        assert!(all.clone().any(ability_has_flip), "{oid}: {:?}", l.card.abilities);
    }
}
