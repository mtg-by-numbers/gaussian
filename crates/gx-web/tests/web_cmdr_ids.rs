//! Commander ids in a seat's `View`: damage keyed by a commander the
//! viewer cannot see names the same number as that commander's roster
//! element, and a visible commander keeps its object id (CR 903.3,
//! 903.10a). No card data is needed: the board is written by hand.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_front::json::{self, Value};
use gx_web::board::{Board, End, Names, Obj, SeatRow, view};

fn board() -> Board {
    let row = |cmdrs: &[u16], dmg: &[i64]| SeatRow {
        life: 40,
        cmdrs: cmdrs.to_vec(),
        cmd_dmg: dmg.to_vec(),
        ..SeatRow::default()
    };
    Board {
        seat: 0,
        seats: vec![
            // Seat 0 took damage from seat 1's two commanders (cells 2, 3)
            // and from its own first one (cell 0).
            row(&[10], &[3, 0, 5, 2, 0, 0, 0, 0]),
            row(&[11, 12], &[]),
            row(&[], &[]),
            row(&[], &[]),
        ],
        // Seat 1's first commander is on a battlefield the viewer sees;
        // its second, and seat 0's own, are in libraries.
        zones: vec![(
            "battlefield".into(),
            None,
            vec![Obj {
                slot: 7,
                card: Some(11),
                own: 1,
                ctl: 1,
                cmdr: true,
                ..Obj::default()
            }],
        )],
        ..Board::default()
    }
}

fn players(text: &str) -> Vec<Value> {
    let v = json::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"));
    v.get("players")
        .and_then(Value::arr)
        .unwrap_or_default()
        .to_vec()
}

/// Every `cmd_damage` key is a number equal to the roster id of the
/// commander it names; the visible one keeps its object id.
#[test]
fn commander_damage_keys_match_the_roster_ids() {
    let defs = BTreeMap::new();
    let moves = [0u32; 16];
    let n = Names {
        defs: &defs,
        moves: &moves,
    };
    let b = board();
    let names = vec![String::new(); 4];
    let ps = players(&view(&n, &b, &names, End::default(), None));
    let roster = |s: usize, k: usize| {
        ps[s]
            .get("commanders")
            .and_then(Value::arr)
            .and_then(|a| a.get(k))
            .and_then(|c| c.get("id"))
            .and_then(Value::int)
            .unwrap_or(-1)
    };
    let dmg = ps[0].get("cmd_damage").and_then(Value::obj).unwrap_or(&[]);
    let keys: Vec<(i64, i64)> = dmg
        .iter()
        .map(|(k, v)| {
            let id = k.parse::<i64>();
            assert!(id.is_ok(), "key {k:?} must read as a number");
            (id.unwrap_or(-1), v.int().unwrap_or(0))
        })
        .collect();
    assert_eq!(keys.len(), 3, "three commanders dealt damage");
    let want = [(roster(0, 0), 3), (roster(1, 0), 5), (roster(1, 1), 2)];
    for w in want {
        assert!(keys.contains(&w), "{w:?} in {keys:?}");
    }
    assert_eq!(
        roster(1, 0),
        n.id(7),
        "a visible commander keeps its object id"
    );
    let (a, c) = (roster(0, 0), roster(1, 1));
    assert!(a > 0 && c > 0 && a != c, "unseen ids: {a}, {c}");
    assert!(a > n.id(u16::MAX), "unseen ids sit above every object id");
}
