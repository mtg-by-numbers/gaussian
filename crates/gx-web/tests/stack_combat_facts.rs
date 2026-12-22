//! A stack object's source and trigger kind, and an attacker's blockers, in
//! the reference view (CR 113.7, 509.1, 509.1h, 602.2, 603.3). Hand-built
//! board, no card data.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_front::json::{self, Value};
use gx_web::board::{Board, End, Names, Obj, SeatRow, view};

fn ability(slot: u16, trig: bool, src: Option<u16>) -> Obj {
    Obj {
        slot,
        ctl: 1,
        own: 1,
        trig,
        src,
        ..Obj::default()
    }
}

fn permanent(slot: u16, blk: &[u16], blocked: bool) -> Obj {
    Obj {
        slot,
        ctl: 0,
        own: 0,
        blk: blk.to_vec(),
        blocked,
        ..Obj::default()
    }
}

fn read() -> Value {
    let defs = BTreeMap::new();
    let moves = [0u32; 32];
    let n = Names {
        defs: &defs,
        moves: &moves,
    };
    let b = Board {
        seat: 0,
        seats: vec![SeatRow::default(); 4],
        zones: vec![
            (
                "stack".into(),
                None,
                vec![
                    ability(20, true, Some(10)),
                    ability(21, false, Some(10)),
                    ability(22, true, None),
                ],
            ),
            (
                "battlefield".into(),
                None,
                vec![
                    permanent(10, &[11, 12], true),
                    permanent(13, &[], true),
                    permanent(14, &[], false),
                ],
            ),
        ],
        ..Board::default()
    };
    let names = vec![String::new(); 4];
    let text = view(&n, &b, &names, End::default(), None);
    json::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"))
}

fn id(slot: i64) -> i64 {
    slot + 1
}

/// A triggered ability is `trigger`, an activated one `ability`; each names
/// its source's id while it has one.
#[test]
fn stack_objects_name_their_kind_and_source() {
    let v = read();
    let st = v.get("stack").and_then(Value::arr).expect("stack");
    let kind = |i: usize| st[i].get("kind").and_then(Value::str).unwrap_or("");
    let src = |i: usize| st[i].get("source").and_then(Value::int);
    assert_eq!((kind(0), src(0)), ("trigger", Some(id(10))));
    assert_eq!((kind(1), src(1)), ("ability", Some(id(10))));
    assert_eq!((kind(2), src(2)), ("trigger", None));
}

/// Two blockers are both listed; an attacker whose blockers left stays
/// `blocked` (CR 509.1h) with no list; an unblocked one has neither.
#[test]
fn an_attacker_lists_blockers_and_stays_blocked() {
    let v = read();
    let ps = v.get("players").and_then(Value::arr).expect("players");
    let bf = ps[0].get("battlefield").and_then(Value::arr).expect("bf");
    let by = |slot: i64| {
        bf.iter()
            .find(|c| c.get("id").and_then(Value::int) == Some(id(slot)))
            .unwrap_or_else(|| panic!("slot {slot}"))
    };
    let list: Vec<i64> = by(10)
        .get("blocked_by")
        .and_then(Value::arr)
        .expect("list")
        .iter()
        .filter_map(Value::int)
        .collect();
    assert_eq!(list, [id(11), id(12)]);
    assert!(by(10).get("blocked").is_some());
    assert!(by(13).get("blocked_by").is_none() && by(13).get("blocked").is_some());
    assert!(by(14).get("blocked_by").is_none() && by(14).get("blocked").is_none());
}

/// Each attacker names the seat it attacks (CR 508.1b), from which the page
/// draws its arrow; a creature that does not attack names none.
#[test]
fn an_attacker_names_the_seat_it_attacks() {
    let row = r#"{"seat":0,"active":0,"priority":0,"left":0,"turn":5,"step":6,"seats":[{},{},{},{}],
        "zones":[{"z":"battlefield","objs":[
            {"o":10,"own":0,"ctl":0,"st":256,"atk":3},{"o":11,"own":0,"ctl":0,"st":0}]}]}"#;
    let b = Board::read(&json::parse(row.as_bytes()).unwrap_or_else(|e| panic!("{e:?}")));
    let defs = BTreeMap::new();
    let n = Names {
        defs: &defs,
        moves: &[0u32; 32],
    };
    let text = view(&n, &b, &vec![String::new(); 4], End::default(), None);
    let v = json::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"));
    let ps = v.get("players").and_then(Value::arr).expect("players");
    let bf = ps[0].get("battlefield").and_then(Value::arr).expect("bf");
    let at = |i: usize| bf[i].get("attacking_player").and_then(Value::int);
    assert_eq!((at(0), at(1)), (Some(3), None), "{text}");
}

/// CR 106.1, 106.4: the pool the page shows is units by type. The session
/// writes cells of a key and a count: two black, one restricted black, one
/// green.
#[test]
fn a_mana_pool_is_shown_as_units_of_each_type() {
    use gx_state::event::emit::mana::{GENERIC, key, word};
    let cells = [
        word(key(0, 2, GENERIC), 2),
        word(key(0, 4, GENERIC), 1),
        word(key(3, 2, GENERIC), 1),
    ];
    let row = format!(
        r#"{{"seat":0,"active":0,"priority":0,"left":0,"turn":5,"step":3,"zones":[],
        "seats":[{{"seat":0,"pool":[{},{},{},0,0,0,0,0,0,0,0,0]}},{{}},{{}},{{}}]}}"#,
        cells[0], cells[1], cells[2]
    );
    let b = Board::read(&json::parse(row.as_bytes()).unwrap_or_else(|e| panic!("{e:?}")));
    assert_eq!(b.seats[0].pool, [0, 0, 3, 0, 1, 0]);
    assert!(b.seats[1].pool.is_empty());
}
