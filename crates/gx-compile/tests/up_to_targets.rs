//! "Up to N target ..." lowers and compiles (CR 115.1, 601.2c): the word is
//! spread one target per place, each compiled as its plain spec, and the row
//! keeps the up-to mask the engine reads (`Program::up_to_targets`): bit `i`
//! when target `i` may be left unchosen, bit `8 + i` when it continues the
//! word of target `i - 1`. References to the word read every target of it
//! (one union batch), and later slots move up.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::filter::{atom, cmp};

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

/// A target spec of `count` permanents on the battlefield at `slot`.
fn spec(slot: u8, count: &str) -> String {
    format!(
        r#"{{"chooser": null, "constraints": [], "count": {count}, "distribute": null,
            "filter": {{"args": "Artifact", "kind": "CardType"}},
            "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
            "players": null, "slot": {slot}}}"#
    )
}

fn up_to(n: u8) -> String {
    format!(r#"{{"UpTo": {{"args": {n}, "kind": "Constant"}}}}"#)
}

/// An instruction exiling the objects of `objects`.
fn exile(objects: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "Move",
            "args": {{"destination": {{"Exile": {{"arrival": {{"counters": [], "states": []}},
            "visibility": "FaceUp"}}}}, "objects": {objects}, "qualifiers": []}}}}}}}}"#
    )
}

/// A sorcery with these target specs and instructions.
fn sorcery(specs: &[String], body: &[String]) -> String {
    format!(
        r#"{{"characteristics": {{"card_types": ["Sorcery"], "supertypes": [], "subtypes": [],
            "mana_cost": [{{"Generic": 1}}], "power_toughness": null, "loyalty": null}},
            "abilities": [{{"kind": "Spell", "args": {{
                "announcement": {{"modes": null, "targets": [{}]}},
                "body": {{"instructions": [{}]}}}}}}]}}"#,
        specs.join(","),
        body.join(",")
    )
}

/// An artifact creature whose enters trigger has these specs and instructions.
fn enters(specs: &[String], body: &[String]) -> String {
    format!(
        r#"{{"characteristics": {{"card_types": ["Artifact", "Creature"], "supertypes": [],
            "subtypes": [], "mana_cost": [{{"Generic": 3}}], "power_toughness": [2, 2],
            "loyalty": null}},
            "abilities": [{{"kind": "Triggered", "args": {{
                "announcement": {{"modes": null, "targets": [{}]}},
                "body": {{"instructions": [{}]}},
                "event": {{"ZoneChange": {{"from": null, "objects": {{"args": {{"kind": "Source"}},
                    "kind": "SameObject"}}, "to": "Battlefield"}}}},
                "intervening_if": null, "limits": {{"per_turn": null, "total": null}}}}}}]}}"#,
        specs.join(","),
        body.join(",")
    )
}

fn compile(face: &str) -> Result<layout::Row, String> {
    let card = lower::lower(&face_rec(face))?;
    layout::compile(&card, &Subtypes::default())
}

fn targets(slot: u8) -> String {
    format!(r#"{{"args": {slot}, "kind": "Targets"}}"#)
}

/// CR 115.1, 601.2c: "exile up to two target artifacts" is two targets, both
/// optional, the second continuing the first's word.
#[test]
fn up_to_two_targets_of_one_spec_spread_into_two_optional_targets() {
    let row = compile(&enters(&[spec(0, &up_to(2))], &[exile(&targets(0))])).expect("compiles");
    let t = &row.triggers[0];
    assert_eq!(t.targets.len(), 2);
    assert_eq!(t.targets[0], t.targets[1]);
    assert_eq!(t.up_to, 0b11 | 1 << 9);
}

/// CR 601.2c: "up to one target" is one optional target; a plain target
/// after it keeps its own word and stays required.
#[test]
fn up_to_one_target_is_one_optional_target_and_later_slots_stay_required() {
    let face = sorcery(
        &[spec(0, &up_to(1)), spec(1, "null")],
        &[exile(&targets(0)), exile(&targets(1))],
    );
    let row = compile(&face).expect("compiles");
    assert_eq!(row.targets.len(), 2);
    assert_eq!(row.up_to, 0b01);
}

/// A later slot moves up past the spread word: `Targets(1)` after an "up to
/// two" word at slot 0 is target 2, and every target compiles.
#[test]
fn a_slot_after_an_up_to_word_moves_up() {
    let face = sorcery(
        &[spec(0, &up_to(2)), spec(1, "null")],
        &[exile(&targets(0)), exile(&targets(1))],
    );
    let row = compile(&face).expect("compiles");
    assert_eq!(row.targets.len(), 3);
    assert_eq!(row.up_to, 0b011 | 1 << 9);
}

/// A word of five to eight is read as one gathered set (CR 601.2c, 608.2b); a
/// constant count past eight lowers as a run word with a read cap (`xrun::read`),
/// while zero and an unannounced X keep a refusal.
#[test]
fn other_up_to_counts_still_refuse() {
    let five = sorcery(&[spec(0, &up_to(5))], &[exile(&targets(0))]);
    assert_eq!(compile(&five).expect("compiles").targets.len(), 5);
    let nine = sorcery(&[spec(0, &up_to(9))], &[exile(&targets(0))]);
    let row = compile(&nine).expect("constant > 8 compiles as a run word");
    assert_ne!(row.run_word, 0);
    assert!(row.count_read.is_some());
    let zero = sorcery(&[spec(0, &up_to(0))], &[exile(&targets(0))]);
    assert!(compile(&zero).is_err());
    let x = r#"{"UpTo": {"kind": "AnnouncedX"}}"#;
    let face = sorcery(&[spec(0, x)], &[exile(&targets(0))]);
    assert!(compile(&face).is_err());
}

/// `spec` with the one constraint "different from target `j`".
fn other_spec(slot: u8, count: &str, j: u8) -> String {
    spec(slot, count).replace(
        r#""constraints": []"#,
        &format!(r#""constraints": [{{"DifferentFromTarget": {j}}}]"#),
    )
}

/// CR 115.3, 601.2c: "exile target artifact and up to two other target
/// artifacts": the "other" word continues the plain target before it, so
/// both of its places are optional and continue (bits 9 and 10), and none may
/// be target 0 again.
#[test]
fn up_to_two_other_targets_continue_the_plain_target_before_them() {
    let face = sorcery(
        &[spec(0, "null"), other_spec(1, &up_to(2), 0)],
        &[exile(&targets(0)), exile(&targets(1))],
    );
    let row = compile(&face).expect("compiles");
    assert_eq!(row.targets.len(), 3);
    assert_eq!(row.up_to, 0b110 | 1 << 9 | 1 << 10);
}

/// CR 601.2c, 115.3: "one to three targets" is a required target and two places that
/// continue its word; a word after it stands alone.
#[test]
fn a_range_word_is_a_required_target_and_optional_places_of_its_word() {
    let k = |n: u8| format!(r#"{{"args": {n}, "kind": "Constant"}}"#);
    let count = format!(r#"{{"Between": {{"maximum": {}, "minimum": {}}}}}"#, k(3), k(1));
    let face = sorcery(
        &[spec(0, &count), spec(1, &up_to(1))],
        &[exile(&targets(0)), exile(&targets(1))],
    );
    let row = compile(&face).expect("compiles");
    assert_eq!(row.targets.len(), 4);
    assert_eq!(row.up_to, 0b1110 | 1 << 9 | 1 << 10);

    // Inside a mode of a modal spell (CR 700.2c, 601.2c): mode 0 takes target 0,
    // mode 1's 1..=3 range takes targets 1..4 (1 required, 2..4 optional continuations),
    // and mode 2 takes target 4 (required, standalone).
    let modes = format!(
        r#"{{"budget":null,"count":{{"maximum":{{"args":1,"kind":"Constant"}},"minimum":{{"args":1,"kind":"Constant"}}}},"mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},"options":[{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}},{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}},{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}}],"rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}}"#,
        spec(0, "null"),
        exile(&targets(0)),
        spec(0, &count),
        exile(&targets(0)),
        spec(0, "null"),
        exile(&targets(0)),
    );
    let modal = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}],"power_toughness":null,"loyalty":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":{modes},"targets":[]}},"body":{{"instructions":[]}}}}}}]}}"#
    );
    let mrow = compile(&modal).expect("modal range compiles");
    assert_eq!(mrow.modes, 3);
    assert_eq!(mrow.mode_targets, vec![0, 1, 4, 5]);
    assert_eq!(mrow.up_to, 0b01100 | 1 << 10 | 1 << 11);
}

/// CR 115.3, 601.2c: "exile target artifact and another target artifact": two targets that must be
/// chosen, each a word of its own, and the second may not be the first.
#[test]
fn another_target_may_not_be_the_target_it_names() {
    let two = |second: String| {
        let face = sorcery(
            &[spec(0, "null"), second],
            &[exile(&targets(0)), exile(&targets(1))],
        );
        compile(&face).expect("compiles")
    };
    let (row, same) = (two(other_spec(1, "null", 0)), two(spec(1, "null")));
    assert_eq!((row.targets.len(), row.up_to), (2, 0));
    assert_eq!(row.targets[0], same.targets[0]);
    // The second is the plain target with one test more: not target 0 (CR 115.3).
    let (other, plain) = (&row.targets[1].filter, &same.targets[1].filter);
    assert_eq!((other.clauses, plain.atoms_n), (plain.clauses, 0));
    let first = &other.atoms[0];
    assert_eq!(other.atoms_n, 1);
    assert_eq!(
        (first.kind, first.cmp, first.value),
        (atom::TARGET_REF, cmp::NE, 0)
    );
}

/// "Other" this lane does not lower keeps its refusal: "up to two" of them, naming a target that
/// is not just before the word, and after an optional target (DONE there would end the "other"
/// word too).
#[test]
fn other_targets_this_lane_does_not_lower_still_refuse() {
    let far = sorcery(
        &[
            spec(0, "null"),
            spec(1, "null"),
            other_spec(2, &up_to(2), 0),
        ],
        &[exile(&targets(0)), exile(&targets(1)), exile(&targets(2))],
    );
    assert!(compile(&far).is_err());
    let after_optional = sorcery(
        &[spec(0, &up_to(1)), other_spec(1, &up_to(2), 0)],
        &[exile(&targets(0)), exile(&targets(1))],
    );
    assert!(compile(&after_optional).is_err());
}

/// CR 115.1, 115.3, 601.2c: fixed multi-target counts `2..=8` compile; words
/// past `MAX_TARGET_REFS`, `DamageRecipient`/`Player`, and modal modes promote
/// pairwise exclusions to required continuation bits (high byte set, low byte 0).
#[test]
fn fixed_multi_targets_up_to_eight_modal_player_and_triggered_compile() {
    let ex = |n: u8| format!(r#"{{"Exactly":{{"args":{n},"kind":"Constant"}}}}"#);
    let destroy = |s: u8| format!(r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Destroy","args":{{"objects":{{"args":{s},"kind":"Targets"}},"regeneration":true}}}}}}}}"#);
    let six = compile(&sorcery(&[spec(0, &ex(6))], &[destroy(0)])).expect("6");
    let eight = compile(&sorcery(&[spec(0, &ex(8))], &[destroy(0)])).expect("8");
    assert_eq!((six.targets.len(), six.up_to, eight.targets.len(), eight.up_to), (6, 0x3E00, 8, 0xFE00));
    let modes = format!(
        r#"{{"budget":null,"count":{{"maximum":{{"args":1,"kind":"Constant"}},"minimum":{{"args":1,"kind":"Constant"}}}},"mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},"options":[{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}},{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}}],"rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}}"#,
        spec(0, &ex(4)), destroy(0), spec(0, &ex(2)), destroy(0),
    );
    let ms = compile(&format!(r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":3}}],"power_toughness":null,"loyalty":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":{modes},"targets":[]}},"body":{{"instructions":[]}}}}}}]}}"#)).expect("modal");
    assert_eq!((ms.modes, ms.mode_targets, ms.up_to), (2, vec![0, 4, 6], 0x2E00));
    let dmg = format!(r#"{{"chooser":null,"constraints":[],"count":{},"distribute":null,"filter":{{"kind":"Any"}},"kind":"DamageRecipient","players":null,"slot":0}}"#, ex(2));
    let deal = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"DealDamage","args":{"additional":[],"amount":{"args":2,"kind":"Constant"},"preventable":true,"recipients":{"args":0,"kind":"Targets"},"rider":null,"source":{"kind":"Source"}}}}}"#;
    let dr = compile(&sorcery(&[dmg], &[deal.into()])).expect("dmg");
    assert_eq!((dr.targets.len(), dr.targets[0].players, dr.up_to), (2, true, 1 << 9));
    let pl = format!(r#"{{"chooser":null,"constraints":[],"count":{},"distribute":null,"filter":{{"kind":"Any"}},"kind":"Player","players":{{"kind":"All"}},"slot":0}}"#, ex(2));
    let draw = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Draw","args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":0,"kind":"Targets"}}}}}"#;
    let pr = compile(&sorcery(&[pl], &[draw.into()])).expect("player");
    assert_eq!((pr.targets.len(), pr.targets[0].zones, pr.up_to), (2, 0, 1 << 9));
    let tr = compile(&enters(&[spec(0, &ex(6))], &[destroy(0)])).expect("triggered");
    assert_eq!((tr.triggers[0].targets.len(), tr.triggers[0].up_to), (6, 0x3E00));
}
