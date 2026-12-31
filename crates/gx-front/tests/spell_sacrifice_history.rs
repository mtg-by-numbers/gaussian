//! Lowering of per-turn spell-cast (`SpellsCast`, `NoncreatureSpellsCast`,
//! `InstantSorcerySpellsCast`) and sacrifice (`Sacrifices`) `Expr::EventHistory`
//! expressions in `gx-front::lower::history` (CR 500.4, 601.2i,
//! 602.5b, 608.2c, 611.3a, 701.21a; #4070).

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::ability;
use gx_front::lower::filter::number;
use gx_front::lower::flow::condition;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, ActCond};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::statics::StaticCond;
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn spell_ev(players: &str, spells: &str, measure: &str, window: &str) -> String {
    format!(
        r#"{{"args":{{"event":{{"Spell":{{"event":"Cast","players":{players},"spells":{spells}}}}},"measure":{measure:?},"window":{window:?}}},"kind":"EventHistory"}}"#
    )
}

fn sac_ev(players: &str, objects: &str, measure: &str, window: &str) -> String {
    format!(
        r#"{{"args":{{"event":{{"Player":{{"event":"Sacrifices","objects":{objects},"players":{players}}}}},"measure":{measure:?},"window":{window:?}}},"kind":"EventHistory"}}"#
    )
}

fn turn_hist(who: PlayerSet, h: History) -> Num {
    Num::Expr(Box::new(Expr::TurnHistory(who, h)))
}

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const SUBJ: &str = r#"{"args":{"kind":"EventSubject"},"kind":"One"}"#;
const ALL: &str = r#"{"kind":"All"}"#;
const ANY: &str = r#"{"kind":"Any"}"#;
const NONCREATURE: &str = r#"{"args":{"args":"Creature","kind":"CardType"},"kind":"Not"}"#;
const INST_SORC: &str = r#"{"args":[{"args":"Instant","kind":"CardType"},{"args":"Sorcery","kind":"CardType"}],"kind":"AnyOf"}"#;
const SORC_INST: &str = r#"{"args":[{"args":"Sorcery","kind":"CardType"},{"args":"Instant","kind":"CardType"}],"kind":"AnyOf"}"#;

/// CR 500.4, 601.2i, 701.21a: `Spell(Cast)` and `Player(Sacrifices)`
/// `EventHistory` counts lower to `Expr::TurnHistory` and read every field.
#[test]
fn spell_cast_and_sacrifice_histories_lower_and_read_all_fields() {
    use History::{InstantSorcerySpellsCast as IS, NoncreatureSpellsCast as NC, Sacrifices as S, SpellsCast as C};
    let you = PlayerSet::One(PlayerRef::You);
    let subj = PlayerSet::One(PlayerRef::EventSubject);
    let cases = [
        (spell_ev(YOU, ANY, "Occurrences", "ThisTurn"), turn_hist(you, C)),
        (spell_ev(SUBJ, ANY, "Occurrences", "ThisTurn"), turn_hist(subj, C)),
        (spell_ev(ALL, ANY, "Occurrences", "ThisTurn"), turn_hist(PlayerSet::All, C)),
        (spell_ev(YOU, NONCREATURE, "Occurrences", "ThisTurn"), turn_hist(you, NC)),
        (spell_ev(SUBJ, NONCREATURE, "Occurrences", "ThisTurn"), turn_hist(subj, NC)),
        (spell_ev(YOU, INST_SORC, "Occurrences", "ThisTurn"), turn_hist(you, IS)),
        (spell_ev(ALL, SORC_INST, "Occurrences", "ThisTurn"), turn_hist(PlayerSet::All, IS)),
        (sac_ev(YOU, ANY, "Occurrences", "ThisTurn"), turn_hist(you, S)),
        (sac_ev(YOU, "null", "Occurrences", "ThisTurn"), turn_hist(you, S)),
        (sac_ev(ALL, ANY, "Occurrences", "ThisTurn"), turn_hist(PlayerSet::All, S)),
    ];
    for (raw, want) in cases {
        let v = json(&raw);
        let (res, ledger) = fields::armed(&v, || number(&v));
        assert_eq!(res.expect("history lowers"), want, "{raw}");
        assert!(ledger.unread(&v).is_empty(), "unread fields: {:?}", ledger.unread(&v));
    }
}

/// CR 602.5b, 611.3a, 102.2: activation limits, conditional static gates, and
/// `ExistsPlayer` opponent history conditions lower for spell-cast and
/// sacrifice tallies.
#[test]
fn activation_static_and_opponent_histories_lower() {
    let act_json = |h: &str, n: u8| {
        json(&format!(
            r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"amount":{{"args":1,"kind":"Constant"}},"players":{YOU}}},"kind":"Draw"}},"result":4294967295}},"kind":"Effect"}}]}},"cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":{{"args":{{"left":{h},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}},"kind":"Activated"}}"#
        ))
    };
    let st_json = |h: &str, n: u8| {
        json(&format!(
            r#"{{"args":{{"condition":{{"args":{{"left":{h},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"otherwise":[],"then":[{{"args":{{"affected":{{"Objects":{{"args":{{"kind":"Source"}},"kind":"One"}}}},"changes":[{{"args":{{"kind":"Flying"}},"kind":"GrantKeyword"}}],"kind":"Ordinary"}},"kind":"Static"}}]}},"kind":"Conditional"}}"#
        ))
    };
    for (h_json, want_h, n) in [
        (spell_ev(YOU, ANY, "Occurrences", "ThisTurn"), History::SpellsCast, 2),
        (spell_ev(YOU, NONCREATURE, "Occurrences", "ThisTurn"), History::NoncreatureSpellsCast, 1),
        (spell_ev(YOU, INST_SORC, "Occurrences", "ThisTurn"), History::InstantSorcerySpellsCast, 1),
        (sac_ev(YOU, ANY, "Occurrences", "ThisTurn"), History::Sacrifices, 1),
    ] {
        let Ok(Ability::Activated { limits, .. }) = ability(&act_json(&h_json, n)) else {
            panic!("expected activated ability for {want_h:?}");
        };
        assert_eq!(
            limits.cond,
            Some(ActCond::TurnHistory {
                who: PlayerSet::One(PlayerRef::You),
                history: want_h,
                cmp: Cmp::Ge,
                n,
            })
        );
        let Ok(Ability::Static(s)) = ability(&st_json(&h_json, n)) else {
            panic!("expected static ability for {want_h:?}");
        };
        assert_eq!(s.cond, Some(StaticCond::TurnHistory(want_h, n)));
    }
    let bound0 = r#"{"args":{"args":0,"kind":"Bound"},"kind":"One"}"#;
    let opp = |left: &str, n: i32| {
        json(&format!(
            r#"{{"args":{{"binding":0,"condition":{{"args":{{"left":{left},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"OpponentsOf"}}}},"kind":"ExistsPlayer"}}"#
        ))
    };
    for (left, want, n) in [
        (spell_ev(bound0, ANY, "Occurrences", "ThisTurn"), History::SpellsCast, 2),
        (spell_ev(bound0, NONCREATURE, "Occurrences", "ThisTurn"), History::NoncreatureSpellsCast, 1),
        (sac_ev(bound0, ANY, "Occurrences", "ThisTurn"), History::Sacrifices, 1),
    ] {
        assert_eq!(
            condition(&opp(&left, n)),
            Ok(Cond::OpponentHistory(want, Cmp::Ge, Num::Fixed(n)))
        );
    }
}

/// Out-of-scope spell-cast and sacrifice `EventHistory` shapes stay refused.
#[test]
fn out_of_scope_spell_and_sacrifice_histories_refuse() {
    let bad = [
        spell_ev(YOU, ANY, "Occurrences", "LastTurn"),
        spell_ev(YOU, ANY, "Occurrences", "ThisGame"),
        spell_ev(YOU, ANY, "TotalAmount", "ThisTurn"),
        sac_ev(YOU, ANY, "Occurrences", "LastTurn"),
        sac_ev(YOU, ANY, "TotalAmount", "ThisTurn"),
        spell_ev(YOU, r#"{"args":"Blue","kind":"Color"}"#, "TotalAmount", "ThisTurn"),
        spell_ev(YOU, r#"{"args":"Blue","kind":"Color"}"#, "Occurrences", "LastTurn"),
        spell_ev(ALL, r#"{"args":"Warped","kind":"State"}"#, "Occurrences", "LastTurn"),
        sac_ev(YOU, r#"{"args":"Artifact","kind":"CardType"}"#, "Occurrences", "LastTurn"),
        sac_ev(YOU, r#"{"args":"Artifact","kind":"CardType"}"#, "TotalAmount", "ThisTurn"),
        spell_ev(OPPONENTS, ANY, "TotalAmount", "ThisTurn"),
        spell_ev(OPPONENTS, ANY, "Occurrences", "LastTurn"),
    ];
    for raw in &bad {
        assert!(number(&json(raw)).is_err(), "expected refusal for {raw}");
    }
}

/// CR 601.2i, 102.3: "the spells your opponents have cast this turn" is a watch of their casts.
#[test]
fn the_spells_opponents_cast_this_turn_are_a_watch() {
    let raw = spell_ev(OPPONENTS, ANY, "Occurrences", "ThisTurn");
    let Ok(Num::Expr(e)) = number(&json(&raw)) else {
        panic!("expected a count for {raw}");
    };
    assert!(matches!(
        *e,
        Expr::WatchedBy {
            who: PlayerSet::Opponents(PlayerRef::You),
            edge: gx_ir::arith::WatchEdge::Cast,
            ..
        }
    ));
}

/// CR 601.2i: a kind of spell with no fixed tally is a watch of the casts: "your", every player's,
/// and "an opponent has cast one", the only number read of some opponent's.
#[test]
fn a_kind_of_spell_is_a_watch_of_the_casts() {
    use gx_front::ir::arith::{Expr, WatchEdge};
    use gx_front::ir::filter::{Colour, Filter};
    let blue = r#"{"args":"Blue","kind":"Color"}"#;
    let (edge, filter) = (WatchEdge::Cast, Box::new(Filter::Colour(Colour::U)));
    let of = |who: PlayerSet| Num::Expr(Box::new(Expr::WatchedBy { who, edge, filter: filter.clone() }));
    assert_eq!(
        number(&json(&spell_ev(YOU, blue, "Occurrences", "ThisTurn"))),
        Ok(Num::Expr(Box::new(Expr::Watched { edge, filter: filter.clone() })))
    );
    assert_eq!(number(&json(&spell_ev(ALL, blue, "Occurrences", "ThisTurn"))), Ok(of(PlayerSet::All)));
    let bound0 = r#"{"args":{"args":0,"kind":"Bound"},"kind":"One"}"#;
    let opp = |n: i32| {
        let left = spell_ev(bound0, blue, "Occurrences", "ThisTurn");
        condition(&json(&format!(
            r#"{{"args":{{"binding":0,"condition":{{"args":{{"left":{left},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"OpponentsOf"}}}},"kind":"ExistsPlayer"}}"#
        )))
    };
    assert_eq!(
        opp(1),
        Ok(Cond::Compare(of(PlayerSet::Opponents(PlayerRef::You)), Cmp::Ge, Num::Fixed(1)))
    );
    // Two by one opponent is not two by them all: each is asked alone.
    let Ok(Cond::SomePlayer(w)) = opp(2) else {
        panic!("{:?}", opp(2));
    };
    let own = of(PlayerSet::One(PlayerRef::Bound(w.binding)));
    assert_eq!(w.cond, Cond::Compare(own, Cmp::Ge, Num::Fixed(2)));
}

/// CR 701.21a: a sacrifice of one kind of permanent is a watch of the sacrifices.
#[test]
fn a_kind_of_sacrifice_is_a_watch() {
    use gx_front::ir::arith::{Expr, WatchEdge};
    use gx_front::ir::filter::{CardType, Filter};
    let artifact = r#"{"args":"Artifact","kind":"CardType"}"#;
    let (edge, filter) = (WatchEdge::Sacrificed, Box::new(Filter::Type(CardType::Artifact)));
    assert_eq!(
        number(&json(&sac_ev(YOU, artifact, "Occurrences", "ThisTurn"))),
        Ok(Num::Expr(Box::new(Expr::Watched { edge, filter })))
    );
}

/// CR 500.4, 601.2i, 608.2c, 701.21a: representative sole-blocker release
/// faces lower through `Index::open`; a sacrifice of one kind is a watch.
#[test]
fn release_spell_cast_and_sacrifice_history_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("spell_sacrifice_history: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for (id, needle) in [
        ("15030c1d-7c0a-4273-a022-eb98d6c7a1ce", "SpellsCast"),
        ("2e150f97-5688-4559-94b8-86c33fda28a0", "SpellsCast"),
        ("3084377f-73fb-4b00-9dd9-3844b1ecafc2", "SpellsCast"),
        ("76e6c0e7-593a-4b4a-9eb6-a912f9c3f26f", "SpellsCast"),
        ("064a2f4a-ff3f-4622-8727-24b22965416d", "NoncreatureSpellsCast"),
        ("0c38f159-367b-4e4b-94cd-bf1b0721c3a8", "NoncreatureSpellsCast"),
        ("9248f9b9-ddaa-459c-91e6-9045a65b0f07", "NoncreatureSpellsCast"),
        ("0bb896ba-e15e-43a9-9120-e674d7ba003c", "InstantSorcerySpellsCast"),
        ("6614dbe5-d7c7-4a51-91db-912764050269", "InstantSorcerySpellsCast"),
        ("5ec4f81e-ede4-4d45-b768-16583f6f5b8d", "Sacrifices"),
        ("7f42a05c-9e6d-4cbc-92f1-4433cd22f149", "Sacrifices"),
        ("8b69da01-3ba5-4a61-9e26-e879b6d8b63e", "Sacrifices"),
        ("96fd3ee0-84fb-439b-9e2d-b55afe6850a7", "Sacrifices"),
        ("91f7672c-3090-48f4-8586-0426341c3159", "Watched"),
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
}
