//! End-to-end NDJSON protocol tests for `gx-server::spellbench::proto`.

gx_alloc::install!();

use std::io::Cursor;

use gx_server::spellbench::proto::{BuiltGame, CardCatalog, CardStatus, Server};
use gx_server::wire::{self, Value};
use gx_view::ce::part::{Face, Program};

const GROVE_ID: u16 = 1;
const BEAR_ID: u16 = 2;

struct TestProg;
impl Program for TestProg {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face::default();
        if card == GROVE_ID {
            f.types = gx_prog::subtype_kinds::ty::LAND;
        } else if card == BEAR_ID {
            (f.types, f.power, f.toughness) = (gx_prog::subtype_kinds::ty::CREATURE, 2, 2);
        }
        f
    }
}

struct TestCatalog;
impl CardCatalog for TestCatalog {
    type Prog = TestProg;
    fn check_card(&self, name: &str) -> CardStatus {
        match name {
            "Standin Land" | "Standin Creature" => CardStatus::Ok,
            "Standin Blocked" => CardStatus::Unsupported(vec!["compile:test_blocked".into()]),
            _ => CardStatus::Unknown,
        }
    }
    fn build_game(&self, decks: [&[String]; 2]) -> Result<BuiltGame<TestProg>, String> {
        let map = |d: &[String]| -> Result<Vec<u16>, String> {
            d.iter()
                .map(|n| match n.as_str() {
                    "Standin Land" => Ok(GROVE_ID),
                    "Standin Creature" => Ok(BEAR_ID),
                    other => Err(format!("unknown card: {other}")),
                })
                .collect()
        };
        let names = vec!["Standin Land".into(), "Standin Creature".into()];
        Ok(BuiltGame {
            prog: TestProg,
            decks: [map(decks[0])?, map(decks[1])?],
            names,
        })
    }
}

fn run_lines(srv: &mut Server<TestCatalog>, lines: &[&str]) -> Vec<(String, Value)> {
    let (mut out, input) = (Vec::new(), lines.join("\n") + "\n");
    srv.serve_lines(Cursor::new(input.as_bytes()), &mut out)
        .unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| (l.to_owned(), wire::read(l).unwrap()))
        .collect()
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::str)
}

#[test]
fn hello_and_validate_deck() {
    let res = run_lines(
        &mut Server::new(TestCatalog),
        &[
            r#"{"cmd":"hello","id":1}"#,
            r#"{"type":"hello","id":"req-2"}"#,
            r#"{"cmd":"validate_deck","deck":["Standin Land","Standin Creature"]}"#,
            r#"{"cmd":"validate_deck","cards":[{"name":"Standin Land","count":10},{"name":"Standin Creature","count":10}],"min_cards":20}"#,
            r#"{"cmd":"validate_deck","deck":["Standin Land","No Such Card","Standin Blocked"],"min_cards":5}"#,
        ],
    );
    assert_eq!(res.len(), 5);
    assert_eq!(
        (
            res[0].1.get("ok"),
            s(&res[0].1, "protocol"),
            s(&res[0].1, "engine")
        ),
        (
            Some(&Value::Bool(true)),
            Some("spellbench/2"),
            Some("gaussian")
        )
    );
    assert_eq!(
        (res[0].1.get("id").and_then(Value::uint), s(&res[1].1, "id")),
        (Some(1), Some("req-2"))
    );
    for (_, v) in [&res[2], &res[3]] {
        assert_eq!(
            (
                v.get("valid"),
                v.get("unknown").unwrap().arr().unwrap().len()
            ),
            (Some(&Value::Bool(true)), 0)
        );
    }
    assert_eq!(res[3].1.get("total_cards").and_then(Value::uint), Some(20));
    assert_eq!(res[4].1.get("valid"), Some(&Value::Bool(false)));
    assert_eq!(
        res[4].1.get("unknown").unwrap().arr().unwrap(),
        &[Value::Str("No Such Card".into())]
    );
    assert_eq!(res[4].1.get("errors").unwrap().arr().unwrap().len(), 3);
}

#[test]
fn lifecycle_determinism_and_error_recovery() {
    let deck = r#"[{"name":"Standin Land","count":10},{"name":"Standin Creature","count":10}]"#;
    let reset =
        format!(r#"{{"cmd":"reset","decks":[{deck},{deck}],"seed":42,"mode":"spellbench_v2"}}"#);
    let a = run_lines(
        &mut Server::new(TestCatalog),
        &[&reset, r#"{"cmd":"step","action":0}"#],
    );
    let b = run_lines(
        &mut Server::new(TestCatalog),
        &[&reset, r#"{"cmd":"step","action":0}"#],
    );
    assert_eq!((&a[0].0, &a[1].0), (&b[0].0, &b[1].0));

    let res = run_lines(
        &mut Server::new(TestCatalog),
        &[
            r#"not json {"#,
            r#"{"cmd":"bogus","id":9}"#,
            r#"{"cmd":"step","action":0}"#,
            &reset,
            r#"{"cmd":"step","action":9999}"#,
            r#"{"cmd":"step","action":0}"#,
            r#"{"cmd":"step","action_id":0}"#,
            r#"{"cmd":"concede","player":"p0"}"#,
            r#"{"cmd":"step","action":0}"#,
            r#"{"cmd":"hello"}"#,
        ],
    );
    assert_eq!(
        (
            s(&res[0].1, "error"),
            s(&res[1].1, "error"),
            s(&res[2].1, "error")
        ),
        (
            Some("invalid_request"),
            Some("unknown_command"),
            Some("no_session")
        )
    );
    assert_eq!(res[1].1.get("id").and_then(Value::uint), Some(9));
    assert_eq!(
        (res[3].1.get("ok"), s(&res[4].1, "error")),
        (Some(&Value::Bool(true)), Some("invalid_action"))
    );
    assert_eq!(
        (res[5].1.get("ok"), res[6].1.get("ok")),
        (Some(&Value::Bool(true)), Some(&Value::Bool(true)))
    );
    let f = res[7].1.get("frame").unwrap();
    assert_eq!(
        (f.get("done"), s(f, "winner")),
        (Some(&Value::Bool(true)), Some("p1"))
    );
    assert_eq!(
        (s(&res[8].1, "error"), res[9].1.get("ok")),
        (Some("game_over"), Some(&Value::Bool(true)))
    );
}
