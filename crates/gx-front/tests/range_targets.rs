//! A target word with a lowest and a highest number (`Between(1, m)`, CR 115.1, 115.3,
//! 601.2c, 603.3d): `lanes::m1_t4_range` keeps the first target required and makes the rest
//! optional places of the same word. Hand-written shapes, and every real card the shape
//! frees, cited by Oracle id (those skip, saying so, when the release is absent).

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Effect, TargetBase, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram;

fn number(n: i64) -> String {
    format!(r#"{{"args":{n},"kind":"Constant"}}"#)
}

fn between(lo: &str, hi: &str) -> String {
    format!(r#"{{"Between":{{"maximum":{hi},"minimum":{lo}}}}}"#)
}

fn spec(slot: usize, count: &str, card_type: &str) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{count},"distribute":null,
        "filter":{{"args":"{card_type}","kind":"CardType"}},
        "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},
        "players":null,"slot":{slot}}}"#
    )
}

fn destroy(objects: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{objects},"regeneration":true}},
        "kind":"Destroy"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

fn regenerate(objects: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{objects}}},
        "kind":"CreateRegenerationShields"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

fn targets(slot: usize) -> String {
    format!(r#"{{"args":{slot},"kind":"Targets"}}"#)
}

fn spell(specs: &[String], body: &[String]) -> Value {
    let s = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "body":{{"instructions":[{}]}}}}}}"#,
        specs.join(","),
        body.join(","),
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn body(a: &Value) -> Body {
    match ability::ability(a) {
        Ok(Ability::Spell(b)) => b,
        other => panic!("not a spell: {other:?}"),
    }
}

const BATTLEFIELD: TargetBase = TargetBase::Object(Zone::Battlefield);

/// One to three: a required target, then places 1 and 2 of its word (CR 601.2c, 115.3).
#[test]
fn a_range_keeps_its_first_target_required_and_continues_its_word() {
    let a = spell(
        &[spec(0, &between(&number(1), &number(3)), "Creature")],
        &[destroy(&targets(0))],
    );
    let b = body(&a);
    let kinds: Vec<TargetKind> = b.targets.iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        [
            TargetKind::Object(Zone::Battlefield),
            TargetKind::UpTo(BATTLEFIELD, 1),
            TargetKind::UpTo(BATTLEFIELD, 2),
        ]
    );
    for t in &b.targets {
        assert_eq!(t.filter, Filter::Type(CardType::Creature));
    }
}

/// A word after the range, and the reference to it, move up by the places the range added
/// (CR 115.1); a range after a plain word starts at its own first target.
#[test]
fn a_word_after_a_range_moves_up_and_a_range_after_a_word_is_its_own() {
    let one = |r| ObjSet::One(ObjRef::Target(r));
    let range = between(&number(1), &number(2));
    let b = body(&spell(
        &[spec(0, &range, "Creature"), spec(1, "null", "Artifact")],
        &[regenerate(&targets(0)), regenerate(&targets(1))],
    ));
    assert_eq!(b.targets.len(), 3);
    assert_eq!(b.targets[2].kind, TargetKind::Object(Zone::Battlefield));
    assert_eq!(b.targets[2].filter, Filter::Type(CardType::Artifact));
    assert_eq!(b.effects[0], Effect::Regenerate(ObjSet::Union(vec![one(0), one(1)])));
    assert_eq!(b.effects[1], Effect::Regenerate(one(2)));

    let b = body(&spell(
        &[spec(0, "null", "Artifact"), spec(1, &range, "Creature")],
        &[regenerate(&targets(0)), regenerate(&targets(1))],
    ));
    assert_eq!(b.targets[1].kind, TargetKind::Object(Zone::Battlefield));
    assert_eq!(b.targets[2].kind, TargetKind::UpTo(BATTLEFIELD, 1));
    assert_eq!(b.effects[1], Effect::Regenerate(ObjSet::Union(vec![one(1), one(2)])));
}

/// What the lane does not take still refuses: another lowest number, a number that is not
/// constant, a chooser, a constraint, more than eight targets in all.
#[test]
fn a_range_the_lane_does_not_take_refuses() {
    let range = between(&number(1), &number(2));
    let x = r#"{"args":null,"kind":"AnnouncedX"}"#;
    let plain = spec(0, &range, "Creature");
    for bad in [
        spec(0, &between(&number(0), &number(2)), "Creature"),
        spec(0, &between(&number(2), &number(3)), "Creature"),
        spec(0, &between(&number(1), &number(9)), "Creature"),
        spec(0, &between(&number(1), x), "Creature"),
        plain.replace(r#""chooser":null"#, r#""chooser":{"kind":"Opponent"}"#),
        plain.replace(r#""constraints":[]"#, r#""constraints":["SameController"]"#),
    ] {
        assert!(
            ability::ability(&spell(std::slice::from_ref(&bad), &[destroy(&targets(0))])).is_err(),
            "{bad}"
        );
    }
    let four = between(&number(1), &number(4));
    let specs: Vec<String> = (0..3).map(|s| spec(s, &four, "Creature")).collect();
    let acts: Vec<String> = (0..3).map(|s| destroy(&targets(s))).collect();
    assert!(ability::ability(&spell(&specs, &acts)).is_err());
}

/// A mode's range word keeps its first place required, marks later places as continuations,
/// and shifts following modes' target references past all places of the range (CR 700.2c, 601.2c).
#[test]
fn a_range_word_in_a_mode_spreads_and_shifts_later_modes() {
    let one = |r| ObjSet::One(ObjRef::Target(r));
    let range = between(&number(1), &number(3));
    let modal_json = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{{"budget":null,
        "count":{{"maximum":{{"args":1,"kind":"Constant"}},"minimum":{{"args":1,"kind":"Constant"}}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[
            {{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}},
            {{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}},
            {{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}}
        ],
        "rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}},
        "targets":[]}},"body":{{"instructions":[]}}}}}}"#,
        spec(0, "null", "Artifact"),
        regenerate(&targets(0)),
        spec(0, &range, "Creature"),
        regenerate(&targets(0)),
        spec(0, "null", "Enchantment"),
        regenerate(&targets(0)),
    );
    let b = body(&parse(modal_json.as_bytes()).expect("modal JSON parses"));
    let kinds: Vec<TargetKind> = b.targets.iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        [
            TargetKind::Object(Zone::Battlefield),
            TargetKind::Object(Zone::Battlefield),
            TargetKind::UpTo(BATTLEFIELD, 1),
            TargetKind::UpTo(BATTLEFIELD, 2),
            TargetKind::Object(Zone::Battlefield),
        ]
    );
    let [Effect::Modal(m)] = b.effects.as_slice() else {
        panic!("expected modal effect: {:?}", b.effects);
    };
    assert_eq!(m.modes[0], (0, vec![Effect::Regenerate(one(0))]));
    assert_eq!(
        m.modes[1],
        (
            1,
            vec![Effect::Regenerate(ObjSet::Union(vec![one(1), one(2), one(3)]))]
        )
    );
    assert_eq!(m.modes[2], (4, vec![Effect::Regenerate(one(4))]));
}

/// Per-player "up to one target" with `players: All` spreads to 8 seat-filtered optional targets
/// (`Relation::You`, then `Relation::OpponentSeat(0..7)`, CR 115.1c, 101.4).
#[test]
fn per_player_all_seats_spreads_to_controller_and_seven_opponent_seats() {
    use gx_front::ir::filter::Relation;
    let pp_all = r#"{"PerPlayer":{"each":{"UpTo":{"args":1,"kind":"Constant"}},"players":{"kind":"All"}}}"#;
    let b = body(&spell(&[spec(0, pp_all, "Creature")], &[regenerate(&targets(0))]));
    assert_eq!(b.targets.len(), 8);
    for (i, t) in b.targets.iter().enumerate() {
        assert_eq!(t.kind, TargetKind::UpTo(BATTLEFIELD, 0));
        let rel = if i == 0 {
            Relation::You
        } else {
            Relation::OpponentSeat((i - 1) as u8)
        };
        assert_eq!(
            t.filter,
            Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Controller(rel)])
        );
    }
    let gy = spec(0, pp_all, "Creature").replace(
        r#""kind":"Permanent","zones":["Battlefield"]"#,
        r#""kind":"Card","zones":["Graveyard"]"#,
    );
    assert!(ability::ability(&spell(&[gy], &[regenerate(&targets(0))])).is_err());
}

fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("range_targets: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// The cards of one face the lane frees and the highest number their text states, as a person
/// read it, with the number of abilities that hold the word. (The two whose range sits on a second face have a scenario each.)
const ROWS: [(&str, usize, usize); 25] = [
    ("0466f23c-d07c-4015-82d5-eab4b226f1ff", 2, 1),
    ("05a1e1ee-67f0-4158-a012-01612bc9cc70", 2, 1),
    ("0c4e64d1-cdcf-4e96-8bf4-ed1414f6ad62", 2, 1),
    ("1d6f4573-d2f6-4771-a748-291846ef14b9", 2, 1),
    ("22f259b3-9de1-44a1-a89d-f2f1b1249d4d", 2, 1),
    ("2c49d24a-98a4-43c2-bb59-1ef13d4214c2", 2, 1),
    ("3a92b235-196b-4f46-9d20-06f4d3653d36", 3, 1),
    ("43306a78-85b5-4df4-a018-75dd75aa8997", 2, 1),
    ("73992788-8084-459c-8375-9ccc8579c5d7", 2, 1),
    ("75fffc1b-db65-4c6b-9503-db50fccb837c", 2, 1),
    ("7e1da4a1-5922-4a2e-8bbc-25fbcbf20935", 2, 1),
    ("8ea8ee52-30e1-415c-af52-66b209f05f0a", 2, 2),
    ("adbbb968-5721-427c-a15a-320d49ab4c3e", 2, 1),
    ("b2f3c27e-b646-4449-901a-8b809cdfa84e", 2, 1),
    ("c3c25a2c-f71c-4cb7-9117-0bcda9248bfd", 2, 1),
    ("c5648a32-98b0-4625-aae1-ae56e0ef0197", 2, 1),
    ("c7502366-1a13-473a-b952-a26ce2e21cf2", 2, 1),
    ("c7fb6ff0-4555-4bd1-b00d-ba2ed1cb4afc", 2, 1),
    ("c95bedcc-911f-4c0f-a148-1cf5787e82bd", 2, 1),
    ("cea09261-41a2-43e5-bf43-c4097e6615c6", 2, 1),
    ("d06a5642-861b-4b0d-9ea5-07046b7e1d37", 2, 1),
    ("d5021db4-64d3-4a0f-9167-499ccbe16e1e", 2, 1),
    ("ecc4e230-a546-4cb4-987c-87300060bbe2", 2, 1),
    ("edcb0248-e7c9-4df9-8dba-982048654fd2", 2, 1),
    ("fd57dfa5-f29d-4b79-8748-c34a73efb7f0", 2, 1),
];

/// Cards whose range the lane leaves alone, and the reason each reports.
const REFUSED: [(&str, &str); 2] = [
    // Non-kicker cost branch site.
    ("8025313d-048d-4a43-bc01-22398939a7e7", "shape:target range site"),
    // Divided (CR 601.2d).
    ("30812870-87c0-469c-95a5-811d5a181e72", "shape:divided target range"),
];

/// Red before: each of the first table refused with `Count::Between`.
#[test]
fn real_cards_with_a_range_word_read_the_number_their_text_states() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("range_targets.rs"))
    else {
        return;
    };
    let of = |id: &'static str| faces.iter().filter(move |f| f.oracle_id == id);
    for (id, most, words) in ROWS {
        let read: String = of(id)
            .map(|f| lower::judge(&schema, f).unwrap_or_else(|e| panic!("{id}: {e:?}")))
            .map(|l| format!("{:?}", l.card))
            .collect();
        assert_eq!(read.matches("UpTo(").count(), (most - 1) * words, "{id}: {read}");
        assert!(!read.contains(", 0)"), "{id}: a first target left optional: {read}");
    }
    for (id, why) in REFUSED {
        let named = of(id).any(|f| {
            lower::judge(&schema, f).is_err_and(|e| e.iter().any(|r| r == why))
        });
        assert!(named, "{id}: not refused with {why}");
    }
}
