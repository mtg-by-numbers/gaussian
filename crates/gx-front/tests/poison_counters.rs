//! Lowering of `CounterName::PoisonCounter` for player counter placement,
//! player counter counts, and Corrupted conditions across routines, casting
//! reductions, and static abilities (CR 122.1f, 122.6, 601.2f, 611.3a, 704.5c;
//! #3950). Invented JSON and pinned release oracle IDs only (no card names).

gx_alloc::install!();

use gx_front::fields;
use gx_front::ir::ability::Ability;
use gx_front::ir::arith::Expr;
use gx_front::ir::casting::Casting;
use gx_front::ir::effect::{Counter, Effect};
use gx_front::ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_front::ir::flow::Cond;
use gx_front::ir::statics::StaticCond;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{ability, filter, flow};
use gx_front::ogram::{self, Release};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const POISON: &str = r#"{"Named":"PoisonCounter"}"#;
const STUN: &str = r#"{"Named":"StunCounter"}"#;
const ENERGY: &str = r#"{"Named":"EnergyCounter"}"#;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OPPS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
const ALL: &str = r#"{"kind":"All"}"#;
const TARGET_P0: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
const CTRL_T0: &str = r#"{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Target","args":{"slot":0,"index":0}}}}"#;
const EV_SUBJ: &str = r#"{"kind":"One","args":{"kind":"EventSubject"}}"#;
const SRC_OBJ: &str = r#"{"kind":"Objects","args":{"kind":"One","args":{"kind":"Source"}}}"#;

fn put_counters(kind: &str, recipients: &str, amount: &str) -> Value {
    json(&format!(
        r#"{{"kind":"PutCounters","args":{{"placements":[{{"amount":{amount},"kind":{kind},"recipients":{recipients},"selection":null}}]}}}}"#
    ))
}

fn players_rec(players: &str) -> String {
    format!(r#"{{"kind":"Players","args":{players}}}"#)
}

fn count_counters(kind: &str, recipients: &str) -> Value {
    json(&format!(
        r#"{{"kind":"CountCounters","args":{{"information":"CurrentOrLastKnown","kind":{kind},"recipients":{recipients}}}}}"#
    ))
}

fn corrupted_exists(cmp: &str, n: i32, kind: &str) -> String {
    let bound = r#"{"kind":"Players","args":{"kind":"One","args":{"kind":"Bound","args":0}}}"#;
    let left = format!(
        r#"{{"kind":"CountCounters","args":{{"information":"CurrentOrLastKnown","kind":{kind},"recipients":{bound}}}}}"#
    );
    let test = format!(
        r#"{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{n}}}}}}}"#
    );
    format!(
        r#"{{"kind":"ExistsPlayer","args":{{"binding":0,"players":{OPPS},"condition":{{"kind":"Compare","args":{{"left":{left},"test":{test}}}}}}}}}"#
    )
}

/// CR 122.1f, 122.6: `PutCounters` with `PoisonCounter` on `Players` lowers to
/// `Effect::PutPlayerCounters` across player sets and reads every JSON field.
#[test]
fn put_poison_counters_on_players_lowers_and_reads_all_fields() {
    let k1 = r#"{"kind":"Constant","args":1}"#;
    let k3 = r#"{"kind":"Constant","args":3}"#;
    let cases = [
        (
            put_counters(POISON, &players_rec(OPPS), k1),
            Effect::PutPlayerCounters {
                players: PlayerSet::Opponents(PlayerRef::You),
                counter: Counter::Poison,
                count: Num::Fixed(1),
            },
        ),
        (
            put_counters(POISON, &players_rec(TARGET_P0), k3),
            Effect::PutPlayerCounters {
                players: PlayerSet::One(PlayerRef::Target(0)),
                counter: Counter::Poison,
                count: Num::Fixed(3),
            },
        ),
        (
            put_counters(POISON, &players_rec(CTRL_T0), k1),
            Effect::PutPlayerCounters {
                players: PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Target(0))),
                counter: Counter::Poison,
                count: Num::Fixed(1),
            },
        ),
        (
            put_counters(POISON, &players_rec(EV_SUBJ), k1),
            Effect::PutPlayerCounters {
                players: PlayerSet::One(PlayerRef::EventSubject),
                counter: Counter::Poison,
                count: Num::Fixed(1),
            },
        ),
        (
            put_counters(POISON, &players_rec(ALL), k1),
            Effect::PutPlayerCounters {
                players: PlayerSet::All,
                counter: Counter::Poison,
                count: Num::Fixed(1),
            },
        ),
    ];
    for (v, want) in cases {
        let (res, ledger) = fields::armed(&v, || ability::effect(&v));
        assert_eq!(res.expect("put poison lowers"), want);
        assert!(ledger.unread(&v).is_empty(), "unread fields: {:?}", ledger.unread(&v));
    }
}

/// CR 122.1f: `CountCounters` with `PoisonCounter` on `Players` lowers to
/// `Expr::PlayerCounters(Counter::Poison, players)`.
#[test]
fn count_poison_counters_on_players_lowers_and_reads_all_fields() {
    let cases = [
        (YOU, PlayerSet::One(PlayerRef::You)),
        (TARGET_P0, PlayerSet::One(PlayerRef::Target(0))),
        (OPPS, PlayerSet::Opponents(PlayerRef::You)),
        (ALL, PlayerSet::All),
    ];
    for (players, want) in cases {
        let v = count_counters(POISON, &players_rec(players));
        let (res, ledger) = fields::armed(&v, || filter::number(&v));
        assert_eq!(
            res.expect("count poison lowers"),
            Num::Expr(Box::new(Expr::PlayerCounters(Counter::Poison, want)))
        );
        assert!(ledger.unread(&v).is_empty(), "unread fields: {:?}", ledger.unread(&v));
    }
}

/// CR 122.1f, 601.2f, 611.3a: Corrupted `ExistsPlayer` lowers in routine
/// conditions (`Cond::OpponentCounters`), conditional casting reductions
/// (`Casting::If`), and conditional static abilities (`StaticCond::OpponentCountersAtLeast`).
#[test]
fn corrupted_conditions_lower_in_flow_casting_and_statics() {
    let cond_v = json(&corrupted_exists("GreaterOrEqual", 3, POISON));
    let (res, ledger) = fields::armed(&cond_v, || flow::condition(&cond_v));
    assert_eq!(
        res.expect("corrupted flow cond lowers"),
        Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Num::Fixed(3))
    );
    assert!(
        ledger.unread(&cond_v).is_empty(),
        "unread fields: {:?}",
        ledger.unread(&cond_v)
    );

    let cast_v = json(&format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"Casting","args":{{"If":{{"condition":{},"rule":{{"ReduceCost":[{{"amount":{{"kind":"Constant","args":2}},"color":null}}]}}}}}}}},"label":"Corrupted","reminder":false}}}}"#,
        corrupted_exists("GreaterOrEqual", 3, POISON)
    ));
    assert_eq!(
        ability::ability(&cast_v).expect("corrupted casting lowers"),
        Ability::Casting(Box::new(Casting::If(
            Box::new(Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Num::Fixed(3))),
            Box::new(Casting::ReduceSelf(vec![(None, 2)])),
        )))
    );

    let static_v = json(&format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"Conditional","args":{{"condition":{},"otherwise":[],"then":[{{"kind":"Static","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},"changes":[{{"kind":"GrantKeyword","args":{{"kind":"DoubleStrike"}}}}],"kind":"Ordinary"}}}}]}}}},"label":"Corrupted","reminder":false}}}}"#,
        corrupted_exists("GreaterOrEqual", 3, POISON)
    ));
    let Ability::Static(s) = ability::ability(&static_v).expect("corrupted static lowers") else {
        panic!("expected static ability");
    };
    assert_eq!(s.cond, Some(StaticCond::OpponentCountersAtLeast(Counter::Poison, 3)));
}

/// Poison counters on objects, object counters on players, and unlowered player
/// counters stay cleanly refused.
#[test]
fn invalid_poison_and_player_counter_shapes_refuse() {
    let k1 = r#"{"kind":"Constant","args":1}"#;
    assert_eq!(
        ability::effect(&put_counters(POISON, SRC_OBJ, k1)).unwrap_err(),
        "shape:poison counter on object"
    );
    assert_eq!(
        ability::effect(&put_counters(STUN, &players_rec(OPPS), k1)).unwrap_err(),
        "Recipients::Players"
    );
    assert_eq!(
        ability::effect(&put_counters(ENERGY, &players_rec(OPPS), k1)).unwrap_err(),
        "CounterName::EnergyCounter"
    );
    assert_eq!(
        filter::number(&count_counters(POISON, SRC_OBJ)).unwrap_err(),
        "shape:poison counter on object"
    );
    assert_eq!(
        filter::number(&count_counters(STUN, &players_rec(YOU))).unwrap_err(),
        "shape:player counter kind"
    );
    assert_eq!(
        filter::number(&count_counters("null", &players_rec(YOU))).unwrap_err(),
        "shape:player counter kind"
    );
    assert_eq!(
        filter::number(&count_counters(ENERGY, &players_rec(YOU))).unwrap_err(),
        "CounterName::EnergyCounter"
    );
    let bad_static = json(&format!(
        r#"{{"kind":"Conditional","args":{{"condition":{},"otherwise":[],"then":[{{"kind":"Static","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},"changes":[{{"kind":"GrantKeyword","args":{{"kind":"DoubleStrike"}}}}],"kind":"Ordinary"}}}}]}}}}"#,
        corrupted_exists("Less", 3, POISON)
    ));
    assert_eq!(ability::ability(&bad_static).unwrap_err(), "Condition::ExistsPlayer");
}

/// CR 122.1f, 122.6, 601.2f, 611.3a: representative issue #3950 release faces
/// lower cleanly through `Index::open`.
#[test]
fn release_poison_and_corrupted_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("poison_counters: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for (id, needle) in [
        ("3f661b58-e8ca-412c-bdac-af151162de12", "PutPlayerCounters"),
        ("8253fcac-0c07-41e8-afa4-34021f9ef6f4", "PutPlayerCounters"),
        ("0e3a11f4-c880-4932-bc7e-7aea8a9472bc", "PutPlayerCounters"),
        ("138f9daa-19d4-4290-94a7-09e00dbcebb0", "PutPlayerCounters"),
        ("c42833e6-3e42-4bd6-acbc-d8e284e9833e", "OpponentCountersAtLeast(Poison, 3)"),
        ("6ebbf025-2996-46f2-ac23-992909251525", "OpponentCounters(Poison, Ge, Fixed(3))"),
        ("d56f1543-2b2d-4ce3-bcfe-41224a0cece4", "OpponentCountersAtLeast(Poison, 3)"),
        ("90109cb4-1e16-4d54-9332-b5fb1e71042c", "OpponentCounters(Poison, Ge, Fixed(3))"),
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
}
